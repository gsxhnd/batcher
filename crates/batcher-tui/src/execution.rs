use std::path::PathBuf;
use std::time::{Duration, Instant};

use batcher_core::command::{check_output, input_paths};
use batcher_core::model::{Attempt, LogLevel, LogLine, Status, now_string};
use batcher_core::queue::{QueueEvent, QueueJob, RunHandle, spawn_jobs};

use crate::app::{App, Mode, TaskRow, format_elapsed, log};

pub struct ActiveBatch {
    id: String,
    item: usize,
    run: Option<RunHandle>,
    timer: Duration,
    since: Option<Instant>,
    attempt_started: Instant,
    failure: Option<String>,
}

impl ActiveBatch {
    pub fn is_running(&self) -> bool {
        self.run.is_some()
    }

    fn elapsed(&self) -> Duration {
        self.timer + self.since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    fn pause_timer(&mut self) {
        self.timer = self.elapsed();
        self.since = None;
    }
}

impl App {
    pub fn is_active(&self, id: &str) -> bool {
        self.active.as_ref().is_some_and(|batch| batch.id == id)
    }

    fn selected_active(&self) -> bool {
        self.selected_task()
            .is_some_and(|task| self.is_active(&task.id))
    }

    pub fn start_selected(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        if self.is_active(&task.id) {
            if self
                .active
                .as_ref()
                .is_some_and(|batch| batch.failure.is_some())
            {
                self.cancel_selected(false);
            }
            return;
        }
        if self.row != TaskRow::Batch || !matches!(task.status, Status::Queued | Status::Paused) {
            self.status = "选择等待中的主任务开始；已结束的任务请按 r 重试".into();
            return;
        }
        if !task.commands.iter().any(|args| args.len() >= 2) {
            self.status = "该任务没有可执行命令".into();
            return;
        }
        let id = task.id.clone();
        if !self.scheduled.contains(&id) {
            self.scheduled.push_back(id);
        }
        if self.active.is_some() {
            self.status = "已安排执行，当前任务结束后开始".into();
        }
        self.advance_queue();
    }

    fn advance_queue(&mut self) {
        while !self.should_quit && self.mode != Mode::ConfirmQuit && self.active.is_none() {
            let Some(id) = self.scheduled.pop_front() else {
                break;
            };
            let Some(index) = self.tasks.iter().position(|task| task.id == id) else {
                continue;
            };
            let task = &mut self.tasks[index];
            for item in &mut task.subtasks {
                if matches!(item.status, Status::Paused | Status::Failed) {
                    item.status = Status::Queued;
                }
            }
            self.active = Some(ActiveBatch {
                id,
                item: 0,
                run: None,
                timer: Duration::ZERO,
                since: Some(Instant::now()),
                attempt_started: Instant::now(),
                failure: None,
            });
            self.next_item(index);
        }
    }

    fn next_item(&mut self, index: usize) {
        let task = &self.tasks[index];
        if let Some(item) = task
            .subtasks
            .iter()
            .position(|item| item.status == Status::Queued)
        {
            self.launch_item(index, item, false);
        } else {
            self.finish_batch(index, Status::Done);
        }
    }

    fn launch_item(&mut self, index: usize, item: usize, overwrite: bool) {
        let Some(batch) = &mut self.active else {
            return;
        };
        let task = &mut self.tasks[index];
        let argv = task.commands.get(item).cloned().unwrap_or_default();
        let output = task
            .outputs
            .get(item)
            .map(PathBuf::from)
            .unwrap_or_default();
        batch.item = item;
        batch.failure = None;
        batch.attempt_started = Instant::now();
        batch.since.get_or_insert(batch.attempt_started);
        task.status = Status::Running;
        task.command = argv.clone();
        let sub = &mut task.subtasks[item];
        sub.status = Status::Running;
        sub.progress = 0.0;
        sub.duration.clear();
        task.attempts.resize_with(task.subtasks.len(), Vec::new);
        task.attempts[item].push(Attempt {
            status: Status::Running,
            duration: String::new(),
            logs: Vec::new(),
        });
        self.status = format!("正在执行第 {}/{} 条命令", item + 1, task.subtasks.len());
        if !self.save_execution(index) {
            self.pause_for_failure(index, "无法保存此次执行记录".into());
            return;
        }
        let task = &self.tasks[index];
        if argv.len() < 2 || output.as_os_str().is_empty() {
            self.pause_for_failure(index, "缺少命令或输出路径".into());
            return;
        }
        if let Err(error) = check_output(
            &output,
            task.commands.iter().flat_map(|argv| input_paths(argv)),
        ) {
            self.pause_for_failure(index, error);
            return;
        }
        let job = QueueJob::with_output(argv, output, overwrite).with_input_probe();
        if let Some(batch) = &mut self.active {
            batch.run = Some(spawn_jobs(
                task.id.clone(),
                vec![job],
                self.event_tx.clone(),
            ));
        }
    }

    fn save_execution(&mut self, index: usize) -> bool {
        if let Err(error) = self.store.save_task(&self.tasks[index]) {
            self.dirty_tasks.insert(self.tasks[index].id.clone());
            self.status = format!("保存任务状态失败：{error}");
            return false;
        }
        self.dirty_tasks.remove(&self.tasks[index].id);
        true
    }

    fn finish_attempt(&mut self, index: usize, status: Status) {
        let Some(batch) = &mut self.active else {
            return;
        };
        let item = batch.item;
        batch.run.take();
        let task = &mut self.tasks[index];
        let duration = format_elapsed(batch.attempt_started.elapsed());
        if let Some(attempt) = task
            .attempts
            .get_mut(item)
            .and_then(|attempts| attempts.last_mut())
        {
            attempt.status = status;
            attempt.duration = duration.clone();
        }
        let sub = &mut task.subtasks[item];
        sub.status = status;
        sub.duration = duration;
        if status == Status::Done {
            sub.progress = 1.0;
        }
        task.elapsed = format_elapsed(batch.elapsed());
        task.speed = "—".into();
    }

    fn finish_batch(&mut self, index: usize, status: Status) {
        let task = &mut self.tasks[index];
        if let Some(batch) = self.active.take() {
            task.elapsed = format_elapsed(batch.elapsed());
        }
        task.status = status;
        if status == Status::Cancelled {
            for item in &mut task.subtasks {
                if matches!(item.status, Status::Queued | Status::Paused) {
                    item.status = Status::Cancelled;
                }
            }
        }
        self.status = format!("任务「{}」{}", task.queue, status.label());
        self.save_execution(index);
    }

    fn pause_for_failure(&mut self, index: usize, message: String) {
        self.log_attempt(index, LogLevel::Error, message.clone());
        self.finish_attempt(index, Status::Failed);
        if let Some(batch) = &mut self.active {
            batch.pause_timer();
            batch.failure = Some(message.clone());
        }
        self.tasks[index].status = Status::Paused;
        self.status = format!(
            "{message} · r 重试 / s 跳过 / x 中止{}",
            if output_exists(&message) {
                " / o 覆盖"
            } else {
                ""
            }
        );
        self.save_execution(index);
    }

    fn log_attempt(&mut self, index: usize, level: LogLevel, line: String) {
        let task = &mut self.tasks[index];
        if let Some(item) = self.active.as_ref().map(|batch| batch.item)
            && let Some(attempt) = task
                .attempts
                .get_mut(item)
                .and_then(|attempts| attempts.last_mut())
        {
            if attempt.logs.len() >= 500 {
                attempt.logs.remove(0);
            }
            attempt.logs.push(LogLine {
                time: now_string(),
                level,
                text: line.clone(),
            });
        }
        log(task, level, line);
    }

    fn failed_item(&self) -> Option<(usize, usize, &str)> {
        let batch = self.active.as_ref()?;
        let message = batch.failure.as_deref()?;
        let index = self.tasks.iter().position(|task| task.id == batch.id)?;
        (index == self.selected && self.row.item().is_none_or(|item| item == batch.item))
            .then_some((index, batch.item, message))
    }

    pub fn retry_failed(&mut self, overwrite: bool) {
        if let Some((index, item, message)) = self.failed_item()
            && (!overwrite || output_exists(message))
        {
            self.launch_item(index, item, overwrite);
        }
    }

    pub fn confirm_overwrite(&mut self) {
        if let Some((index, item, message)) = self.failed_item()
            && output_exists(message)
        {
            self.text_input = self.tasks[index].outputs[item].clone();
            self.mode = Mode::ConfirmOverwrite;
        } else {
            self.status = "只有暂停在输出已存在的子任务上才能覆盖".into();
        }
    }

    pub fn skip_failed(&mut self) {
        if let Some((index, item, _)) = self.failed_item() {
            self.tasks[index].subtasks[item].status = Status::Skipped;
            log(
                &mut self.tasks[index],
                LogLevel::Warn,
                format!("已跳过第 {} 条命令", item + 1),
            );
            if self.save_execution(index) {
                self.next_item(index);
                self.advance_queue();
            }
        } else {
            self.status = "请选择暂停的主任务或失败的子任务".into();
        }
    }

    pub fn retry_selected(&mut self) {
        if self.failed_item().is_some() {
            self.retry_failed(false);
            return;
        }
        let Some(task) = self.selected_task() else {
            return;
        };
        if self.row != TaskRow::Batch || self.is_active(&task.id) || task.status == Status::Queued {
            self.status = "请选择已结束的主任务或暂停的失败项".into();
            return;
        }
        let mut task = task.clone();
        for item in &mut task.subtasks {
            if !matches!(item.status, Status::Done | Status::Skipped) {
                item.status = Status::Queued;
                item.progress = 0.0;
            }
        }
        if !task
            .subtasks
            .iter()
            .any(|item| item.status == Status::Queued)
        {
            self.status = "没有需要重试的未完成子任务".into();
            return;
        }
        task.status = Status::Queued;
        match self.store.save_task(&task) {
            Ok(()) => {
                self.tasks[self.selected] = task;
                self.start_selected();
            }
            Err(error) => self.status = format!("重新排队失败：{error}"),
        }
    }

    pub fn cancel_selected(&mut self, active_only: bool) {
        let index = if active_only {
            self.active
                .as_ref()
                .and_then(|batch| self.tasks.iter().position(|task| task.id == batch.id))
        } else {
            self.selected_task().map(|_| self.selected)
        };
        let Some(index) = index else { return };
        let id = self.tasks[index].id.clone();
        if let Some(batch) = &self.active
            && batch.id == id
        {
            if let Some(run) = &batch.run {
                run.stop();
                self.status = "已请求中止当前任务".into();
            } else {
                self.finish_batch(index, Status::Cancelled);
                self.advance_queue();
            }
        } else if matches!(self.tasks[index].status, Status::Queued | Status::Paused) {
            self.scheduled.retain(|scheduled| *scheduled != id);
            self.finish_waiting_cancel(index);
        }
    }

    fn finish_waiting_cancel(&mut self, index: usize) {
        let task = &mut self.tasks[index];
        task.status = Status::Cancelled;
        for item in &mut task.subtasks {
            if matches!(item.status, Status::Queued | Status::Paused) {
                item.status = Status::Cancelled;
            }
        }
        self.status = "已取消等待的任务".into();
        self.save_execution(index);
    }

    pub fn delete_selected(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        if self.selected_active() && self.active.as_ref().is_some_and(ActiveBatch::is_running) {
            self.status = "执行中的任务不能删除，请先中止".into();
            return;
        }
        let id = task.id.clone();
        let Some(item) = self.row.item() else {
            if let Err(error) = self.store.delete_task(&id) {
                self.status = format!("删除任务失败：{error}");
                return;
            }
            if self.selected_active() {
                self.active.take();
            }
            self.dirty_tasks.remove(&id);
            self.scheduled.retain(|queued| *queued != id);
            self.expanded.remove(&id);
            self.tasks.remove(self.selected);
            self.selected = self.selected.min(self.tasks.len().saturating_sub(1));
            self.status = "已删除主任务".into();
            self.advance_queue();
            return;
        };
        if matches!(self.row, TaskRow::Attempt(_, _)) {
            self.status = "请在子任务行删除，执行记录随子任务删除".into();
            return;
        }
        if item >= task.commands.len() || item >= task.outputs.len() {
            self.status = "任务记录不完整，无法单独删除该子任务".into();
            return;
        }
        let mut task = task.clone();
        task.commands.remove(item);
        task.outputs.remove(item);
        task.subtasks.remove(item);
        if item < task.attempts.len() {
            task.attempts.remove(item);
        }
        task.command = task.commands.first().cloned().unwrap_or_default();
        let empty = task.commands.is_empty();
        if empty {
            task.status = Status::Cancelled;
        }
        if let Err(error) = self.store.save_task(&task) {
            self.status = format!("删除子任务失败：{error}");
            return;
        }
        self.tasks[self.selected] = task;
        if empty {
            self.scheduled.retain(|queued| *queued != id);
            if self.selected_active() {
                self.active.take();
                self.advance_queue();
            }
        }
        self.row = TaskRow::Batch;
        self.status = "已删除子任务".into();
        if let Some(batch) = &mut self.active
            && batch.id == id
        {
            if item == batch.item {
                self.next_item(self.selected);
                self.advance_queue();
            } else if item < batch.item {
                batch.item -= 1;
            }
        }
    }

    pub fn follow_running(&mut self) {
        if let Some(batch) = &self.active
            && let Some(index) = self.tasks.iter().position(|task| task.id == batch.id)
        {
            self.expanded.insert(batch.id.clone());
            self.select_row(index, TaskRow::Item(batch.item));
        }
    }

    pub fn tick(&mut self) {
        if let Some(batch) = &self.active
            && batch.is_running()
            && let Some(task) = self.tasks.iter_mut().find(|task| task.id == batch.id)
        {
            task.elapsed = format_elapsed(batch.elapsed());
            task.subtasks[batch.item].duration = format_elapsed(batch.attempt_started.elapsed());
        }
        self.poll_extract();
        self.poll_new_task_probe();
    }

    pub fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            let Some(batch) = &self.active else { continue };
            let Some(index) = self.tasks.iter().position(|task| task.id == batch.id) else {
                continue;
            };
            let item = batch.item;
            match event {
                QueueEvent::Progress {
                    task_id,
                    fraction,
                    speed,
                    ..
                } if task_id == batch.id => {
                    let task = &mut self.tasks[index];
                    if let Some(fraction) = fraction {
                        task.subtasks[item].progress = fraction;
                    }
                    if let Some(speed) = speed {
                        task.speed = format!("{speed:.2}x");
                    }
                }
                QueueEvent::Log { task_id, line } if task_id == batch.id => {
                    self.log_attempt(index, LogLevel::Info, line)
                }
                QueueEvent::Finished { task_id } if task_id == batch.id => {
                    self.finish_attempt(index, Status::Done);
                    if self.should_quit {
                        if self.tasks[index]
                            .subtasks
                            .iter()
                            .all(|sub| matches!(sub.status, Status::Done | Status::Skipped))
                        {
                            self.finish_batch(index, Status::Done);
                        } else {
                            self.finish_batch(index, Status::Cancelled);
                        }
                    } else if self.save_execution(index) {
                        self.next_item(index);
                    } else {
                        self.finish_batch(index, Status::Paused);
                        self.scheduled.clear();
                    }
                }
                QueueEvent::Failed { task_id, message } if task_id == batch.id => {
                    self.pause_for_failure(index, message)
                }
                QueueEvent::Cancelled { task_id } if task_id == batch.id => {
                    self.finish_attempt(index, Status::Cancelled);
                    self.finish_batch(index, Status::Cancelled);
                }
                _ => {}
            }
        }
        self.advance_queue();
    }

    pub fn close(&mut self) -> Result<(), batcher_core::store::StoreError> {
        self.should_quit = true;
        if let Some(run) = self.active.as_mut().and_then(|batch| batch.run.take()) {
            run.stop();
            run.join();
            self.drain_events();
        }
        if let Some(batch) = self.active.take()
            && let Some(task) = self.tasks.iter_mut().find(|task| task.id == batch.id)
        {
            if task.status == Status::Running {
                task.pause();
            }
            self.store.save_task(task)?;
        }
        for task in &self.tasks {
            if self.dirty_tasks.contains(&task.id) {
                self.store.save_task(task)?;
            }
        }
        self.store.close()
    }
}

fn output_exists(message: &str) -> bool {
    message.starts_with("输出文件已存在，需要覆盖授权:")
}
