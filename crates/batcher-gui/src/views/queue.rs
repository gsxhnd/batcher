//! 任务队列页：左侧任务列表，右侧当前任务的进度、子任务、命令与日志。

mod detail;
mod list;

use crate::app::{DELETE_TASK, Shell};
use crate::components::{ghost_icon, primary_icon, search_input};
use crate::i18n::tr;
use batcher_core::command::format_command;
use batcher_core::model::Task;
use cpui::{IconName, Ui};
use detail::{DetailAction, queue_detail};
use list::{QueueRowAction, empty_queue, queue_filters, queue_list, visible_tasks};

impl Shell {
    pub fn queue_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let mut open_new = false;
        let mut refresh = false;
        let narrow = ui.window_size().0 < 1100.0;
        super::chrome::toolbar(ui, lang, |ui| {
            queue_filters(ui, lang, &self.engine.tasks, &mut self.queue_filter);
            ui.spacer();
            ui.row()
                .w(if narrow { 142.0 } else { 176.0 })
                .children(|ui| {
                    search_input(
                        ui,
                        &mut self.queue_query,
                        tr(lang, "搜索任务…", "Search tasks…"),
                    );
                });
            refresh = ghost_icon(
                ui,
                IconName::Refresh,
                tr(lang, "从数据库重新加载", "Reload from database"),
            );
            open_new = primary_icon(ui, IconName::Plus, tr(lang, "新建任务", "New Task"));
        });
        if refresh {
            self.refresh();
            ui.toast(tr(lang, "已从数据库重新加载", "Reloaded from database"))
                .success();
        }
        if open_new {
            self.open_new_task(ui);
        }

        if self.engine.tasks.is_empty() {
            super::chrome::content_pane(ui, |ui| empty_queue(self, ui, lang));
            return;
        }

        let mut action = DetailAction::None;
        let mut row_action: Option<(usize, QueueRowAction)> = None;
        let detail_id;
        {
            let Shell {
                engine,
                queue_query,
                queue_filter,
                selected_task,
                queue_width,
                detail_tab,
                ..
            } = self;
            let tasks_ref: &[Task] = engine.tasks.as_slice();
            let visible = visible_tasks(tasks_ref, queue_query, *queue_filter);
            let selected_now = visible
                .contains(selected_task)
                .then_some(*selected_task)
                .or_else(|| visible.first().copied());
            let mut selected_next = selected_now;
            let mut width = *queue_width;
            super::chrome::content_pane(ui, |ui| {
                ui.row().fill().min_h(0).children(|ui| {
                    ui.resizable(&mut width)
                        .min(228.0)
                        .max(380.0)
                        .min_rest(425.0)
                        .first(|ui| {
                            if let Some((index, row)) = queue_list(
                                ui,
                                lang,
                                tasks_ref,
                                &visible,
                                selected_now.unwrap_or(usize::MAX),
                            ) {
                                selected_next = Some(index);
                                row_action = Some((index, row));
                            }
                        })
                        .second(|ui| {
                            if let Some(index) = selected_now {
                                let task = &tasks_ref[index];
                                ui.key(("queue-detail", &task.id), |ui| {
                                    action = queue_detail(ui, lang, task, detail_tab);
                                });
                            } else {
                                ui.column()
                                    .fill()
                                    .items_center()
                                    .justify_center()
                                    .p(16)
                                    .children(|ui| {
                                        ui.empty(tr(lang, "没有可显示的任务", "No task to show"));
                                    });
                            }
                        });
                });
            });
            *queue_width = width;
            if let Some(next) = selected_next {
                if next != *selected_task {
                    *detail_tab = if tasks_ref[next].status == batcher_core::model::Status::Failed {
                        2
                    } else {
                        0
                    };
                    ui.request_repaint();
                }
                *selected_task = next;
            }
            detail_id = selected_now.map(|index| tasks_ref[index].id.clone());
        }

        // 任务行的左键选中与右键菜单动作：借用块结束后再改 Shell 状态。
        if let Some((index, row)) = row_action
            && let Some(id) = self.engine.tasks.get(index).map(|task| task.id.clone())
        {
            match row {
                QueueRowAction::Select => {}
                QueueRowAction::Edit => self.open_edit_task(ui, &id),
                QueueRowAction::Rename => {
                    if let Some(task) = self.engine.task(&id) {
                        self.rename_text = task.title.clone();
                        self.rename_target = Some(id);
                        ui.open_dialog(crate::app::RENAME_TASK);
                    }
                }
                QueueRowAction::Rerun => match self.engine.rerun(&id) {
                    Ok(()) => {
                        ui.toast(tr(lang, "已重新执行任务", "Task started again"))
                            .success();
                    }
                    Err(error) => {
                        ui.toast(error).danger();
                    }
                },
                QueueRowAction::Delete => {
                    self.delete_target = Some(id);
                    ui.open_dialog(DELETE_TASK);
                }
            }
        }

        match action {
            DetailAction::Primary => {
                if let Some(id) = detail_id.clone() {
                    self.task_primary_action(&id);
                    if !self.form_error.is_empty() {
                        ui.toast(self.form_error.clone()).danger();
                        self.form_error.clear();
                    }
                }
            }
            DetailAction::CopyCmd => {
                if let Some(task) = detail_id.as_deref().and_then(|id| self.engine.task(id)) {
                    let command = format_command(&task.command);
                    ui.copy_text(command);
                    ui.toast(tr(lang, "已复制命令", "Command copied")).success();
                }
            }
            DetailAction::Rename => {
                if let Some(task) = detail_id.as_deref().and_then(|id| self.engine.task(id)) {
                    self.rename_text = task.title.clone();
                    self.rename_target = Some(task.id.clone());
                    ui.open_dialog(crate::app::RENAME_TASK);
                }
            }
            DetailAction::Delete => {
                self.delete_target = detail_id;
                ui.open_dialog(DELETE_TASK);
            }
            DetailAction::OpenOutput => {
                if let Some(task) = detail_id.as_deref().and_then(|id| self.engine.task(id)) {
                    let output = std::path::Path::new(&task.output);
                    let directory = if output.is_dir() {
                        Some(output)
                    } else {
                        output.parent().filter(|path| path.is_dir())
                    };
                    if let Some(directory) = directory {
                        super::workspace::open_in_file_manager(directory, ui, lang);
                    } else {
                        ui.toast(tr(
                            lang,
                            "输出目录尚不存在",
                            "Output folder does not exist yet",
                        ))
                        .warning();
                    }
                }
            }
            DetailAction::None => {}
        }
    }
}
