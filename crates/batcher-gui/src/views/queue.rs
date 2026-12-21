//! 任务队列页：左侧任务列表，右侧当前任务的进度、子任务、命令与日志。

mod detail;
mod list;

use crate::app::{DELETE_TASK, Shell};
use crate::components::{outline_icon, page_header};
use crate::i18n::tr;
use crate::model::is_active;
use crate::tf;
use batcher_core::command::format_command;
use batcher_core::model::Task;
use cpui::{IconName, Ui};
use detail::{DetailAction, queue_detail};
use list::{empty_queue, queue_list, queue_overview};

impl Shell {
    pub fn queue_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let active = self
            .engine
            .tasks
            .iter()
            .filter(|task| is_active(task))
            .count();
        let total = self.engine.tasks.len();
        let mut open_new = false;
        let mut refresh = false;
        page_header(
            ui,
            tr(lang, "任务队列", "Task Queue"),
            tf!(
                lang,
                "{total} 个任务 · {active} 个活动",
                "{total} tasks · {active} active"
            ),
            |ui| {
                if outline_icon(
                    ui,
                    IconName::Refresh,
                    tr(lang, "从数据库重新加载", "Reload from database"),
                ) {
                    refresh = true;
                }
                if total > 0
                    && ui
                        .button(tr(lang, "新建任务", "New Task"))
                        .icon(IconName::Plus)
                        .primary()
                        .small()
                        .clicked()
                {
                    open_new = true;
                }
            },
        );
        if refresh {
            self.refresh();
            ui.toast(tr(lang, "已从数据库重新加载", "Reloaded from database"))
                .success();
        }
        if open_new {
            self.open_new_task(ui);
        }

        if self.engine.tasks.is_empty() {
            empty_queue(self, ui, lang);
            return;
        }
        queue_overview(ui, lang, &self.engine.tasks);

        let mut action = DetailAction::None;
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
            let selected_now = (*selected_task).min(tasks_ref.len().saturating_sub(1));
            let mut selected_next = selected_now;
            let mut width = *queue_width;
            ui.row().fill().min_h(0).children(|ui| {
                ui.resizable(&mut width)
                    .min(268.0)
                    .max(420.0)
                    .min_rest(470.0)
                    .first(|ui| {
                        if let Some(next) =
                            queue_list(ui, lang, tasks_ref, queue_query, queue_filter, selected_now)
                        {
                            selected_next = next;
                        }
                    })
                    .second(|ui| {
                        action = queue_detail(ui, lang, &tasks_ref[selected_now], detail_tab);
                    });
            });
            *queue_width = width;
            *selected_task = selected_next;
            detail_id = tasks_ref.get(selected_now).map(|task| task.id.clone());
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
            DetailAction::None => {}
        }
    }
}
