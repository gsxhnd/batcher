use std::time::{Duration, Instant};

use batcher_core::media::format_elapsed;
use batcher_core::model::{LogLevel, Status};
use batcher_core::queue::{self, QueueEvent, QueueJob, RunHandle};

use super::Engine;

pub(super) struct ActiveRun {
    pub(super) handle: RunHandle,
    started_at: Instant,
    first_item: usize,
}

impl Engine {
    /// 有任务在跑时界面需要持续重绘。
    pub fn is_active(&self) -> bool {
        !self.runs.is_empty()
            || self
                .tasks
                .iter()
                .any(|task| matches!(task.status, Status::Running | Status::Paused))
    }

    /// 收集后台线程回报的队列事件与探测结果。
    pub fn drain(&mut self) {
        self.drain_probes();

        while let Ok(event) = self.events_rx.try_recv() {
            self.apply_event(event);
        }

        // 执行中的任务刷新已用时，界面直接读 elapsed 字段。
        for task in &mut self.tasks {
            if let Some(run) = self.runs.get(&task.id) {
                task.elapsed = format_elapsed(run.started_at.elapsed());
            }
        }
    }

    fn task_item_index(&self, id: &str, index: usize) -> Option<usize> {
        self.runs.get(id).map(|run| run.first_item + index)
    }

    pub(super) fn apply_event(&mut self, event: QueueEvent) {
        match event {
            QueueEvent::Started { task_id } => {
                if let Some(task) = self.task_mut(&task_id) {
                    task.status = Status::Running;
                }
            }
            QueueEvent::CommandStarted {
                task_id,
                index,
                total,
            } => {
                let Some(item) = self.task_item_index(&task_id, index) else {
                    return;
                };
                if let Some(task) = self.task_mut(&task_id) {
                    if let Some(sub) = task.subtasks.get_mut(item) {
                        sub.status = Status::Running;
                        sub.progress = sub.progress.max(0.02);
                    }
                    if let Some(argv) = task.commands.get(item) {
                        task.command = argv.clone();
                    }
                    task.push_log(
                        LogLevel::Info,
                        format!("开始执行子任务 {}/{}", index + 1, total),
                    );
                }
            }
            QueueEvent::Progress {
                task_id,
                index,
                fraction,
                out_time,
                speed,
            } => {
                let Some(item) = self.task_item_index(&task_id, index) else {
                    return;
                };
                if let Some(task) = self.task_mut(&task_id) {
                    if let Some(sub) = task.subtasks.get_mut(item) {
                        sub.status = Status::Running;
                        if let Some(fraction) = fraction {
                            sub.progress = sub.progress.max(fraction);
                        }
                        sub.duration = format_elapsed(Duration::from_secs_f64(out_time.max(0.0)));
                    }
                    if let Some(speed) = speed {
                        task.speed = format!("{speed:.2}x");
                    }
                }
            }
            QueueEvent::CommandFinished { task_id, index, .. } => {
                if let Some(item) = self.task_item_index(&task_id, index)
                    && let Some(task) = self.task_mut(&task_id)
                    && let Some(sub) = task.subtasks.get_mut(item)
                {
                    sub.status = Status::Done;
                    sub.progress = 1.0;
                }
                self.persist(&task_id);
            }
            QueueEvent::Log { task_id, line } => {
                if let Some(task) = self.task_mut(&task_id) {
                    task.push_log(LogLevel::Info, line);
                }
            }
            QueueEvent::Finished { task_id } => {
                if self.runs.remove(&task_id).is_none() {
                    return;
                }
                if let Some(task) = self.task_mut(&task_id) {
                    task.finish();
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.status = format!("任务 {task_id} 已完成");
            }
            QueueEvent::Failed { task_id, message } => {
                if self.runs.remove(&task_id).is_none() {
                    return;
                }
                if let Some(task) = self.task_mut(&task_id) {
                    task.fail(message.clone());
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.status = format!("任务 {task_id} 失败: {message}");
            }
            QueueEvent::Cancelled { task_id } => {
                if self.runs.remove(&task_id).is_none() {
                    return;
                }
                if let Some(task) = self.task_mut(&task_id) {
                    if matches!(task.status, Status::Running | Status::Queued) {
                        task.status = Status::Paused;
                    }
                    for sub in &mut task.subtasks {
                        if sub.status == Status::Running {
                            sub.status = Status::Paused;
                        }
                    }
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.status = format!("任务 {task_id} 已中止");
            }
        }
    }

    /// 任务是否正在执行（有运行中的 ffmpeg 队列）。
    pub fn is_running(&self, task_id: &str) -> bool {
        self.runs.contains_key(task_id)
    }

    /// 启动（或继续）一个任务：按快照里的命令逐条执行。
    pub fn start(&mut self, task_id: &str) -> Result<(), String> {
        self.start_with(task_id, false)
    }

    /// 重新执行：把全部子任务重置为等待后从头启动，并允许覆盖已有输出。
    pub fn rerun(&mut self, task_id: &str) -> Result<(), String> {
        if self.runs.contains_key(task_id) {
            return Err("任务已在执行".into());
        }
        let Some(task) = self.task_mut(task_id) else {
            return Err("任务不存在".into());
        };
        if task.commands.is_empty() {
            return Err("该任务没有可执行命令".into());
        }
        task.status = Status::Queued;
        task.elapsed = "—".into();
        task.speed = "—".into();
        for sub in &mut task.subtasks {
            sub.status = Status::Queued;
            sub.progress = 0.0;
            sub.duration.clear();
        }
        task.push_log(LogLevel::Info, "重新执行：已重置全部子任务");
        self.persist(task_id);
        self.start_with(task_id, true)
    }

    /// 启动（或继续）一个任务；`force_overwrite` 时忽略命令里的 `-y`，一律允许覆盖已有输出。
    fn start_with(&mut self, task_id: &str, force_overwrite: bool) -> Result<(), String> {
        if self.runs.contains_key(task_id) {
            return Err("任务已在执行".into());
        }
        let Some(index) = self.tasks.iter().position(|task| task.id == task_id) else {
            return Err("任务不存在".into());
        };
        let task = &mut self.tasks[index];
        if task.commands.is_empty() {
            return Err("该任务没有可执行命令".into());
        }
        // 队列回报的索引从零开始；继续执行时要映射回任务快照的索引。
        let resume_from = task
            .subtasks
            .iter()
            .position(|sub| sub.status != Status::Done)
            .unwrap_or(0);
        let jobs: Vec<_> = task
            .commands
            .iter()
            .enumerate()
            .skip(resume_from)
            .map(|(item, argv)| {
                let overwrite = force_overwrite
                    || argv
                        .iter()
                        .take_while(|arg| arg.as_str() != "-i")
                        .any(|arg| arg == "-y");
                QueueJob::for_task_item(task, item, overwrite)
            })
            .collect::<Result<_, _>>()?;
        if jobs.is_empty() {
            return Err("没有需要执行的命令".into());
        }
        let mut started = task.clone();
        started.start();
        started.push_log(
            LogLevel::Info,
            format!("已启动 ffmpeg（{} 条命令）", jobs.len()),
        );
        self.store
            .save_task(&started)
            .map_err(|error| format!("保存执行状态失败：{error}"))?;
        *task = started;
        let handle = queue::spawn_jobs(task_id.to_string(), jobs, self.events_tx.clone());
        self.runs.insert(
            task_id.to_owned(),
            ActiveRun {
                handle,
                started_at: Instant::now(),
                first_item: resume_from,
            },
        );
        self.status = format!("任务 {task_id} 已启动");
        Ok(())
    }

    /// 中止正在执行的任务。
    pub fn stop(&mut self, task_id: &str) {
        if let Some(run) = self.runs.get(task_id) {
            run.handle.stop();
        }
    }

    /// 关闭时中止所有仍在跑的进程并释放数据库锁。
    pub fn close(&mut self) {
        for run in self.runs.values() {
            run.handle.stop();
        }
        for run in self.runs.values_mut() {
            run.handle.wait();
        }
        self.drain();
        let _ = self.store.close();
    }
}
