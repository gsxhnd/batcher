use crate::app::Shell;
use crate::components::{divider, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{Page, StatusExt};
use crate::settings::selected_fill;
use batcher_core::model::{Status, Task};
use cpui::{CursorIcon, IconName, Style, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum QueueGroup {
    Running = 1,
    Waiting,
    Failed,
    History,
}

impl QueueGroup {
    const FILTERS: [Self; 4] = [Self::Running, Self::Waiting, Self::Failed, Self::History];
    const ORDER: [Self; 4] = [Self::Running, Self::Failed, Self::Waiting, Self::History];

    fn of(status: Status) -> Self {
        match status {
            Status::Running => Self::Running,
            Status::Queued | Status::Paused => Self::Waiting,
            Status::Failed => Self::Failed,
            Status::Done | Status::Skipped | Status::Cancelled => Self::History,
        }
    }

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Running => tr(lang, "执行中", "Running"),
            Self::Waiting => tr(lang, "等待与暂停", "Waiting / paused"),
            Self::Failed => tr(lang, "失败", "Failed"),
            Self::History => tr(lang, "已结束", "Finished"),
        }
    }

    fn section(self, lang: Lang) -> &'static str {
        match self {
            Self::Failed => tr(lang, "需要处理", "Needs attention"),
            Self::History => tr(lang, "历史记录", "History"),
            _ => self.label(lang),
        }
    }
}

pub(super) fn queue_filters(ui: &mut Ui<'_>, lang: Lang, tasks: &[Task], filter: &mut usize) {
    let mut counts = [0; 5];
    for task in tasks {
        counts[QueueGroup::of(task.status) as usize] += 1;
    }
    // 大字号时保留搜索与窗口按钮的位置，将筛选折叠为下拉。
    if ui.window_size().0 < 1180.0 && ui.theme().font_size > 16.0 {
        let mut options = vec![(0, format!("{} {}", tr(lang, "全部", "All"), tasks.len()))];
        options.extend(QueueGroup::FILTERS.map(|category| {
            let index = category as usize;
            (index, format!("{} {}", category.label(lang), counts[index]))
        }));
        ui.select(filter, &options).small().w(180).aria_label(tr(
            lang,
            "任务状态筛选",
            "Filter by task status",
        ));
        return;
    }
    ui.segmented(filter)
        .small()
        .aria_label(tr(lang, "任务状态筛选", "Filter by task status"))
        .children(|group| {
            group.item(0, tr(lang, "全部", "All")).badge(tasks.len());
            for category in QueueGroup::FILTERS {
                let index = category as usize;
                group.item(index, category.label(lang)).badge(counts[index]);
            }
        });
}

pub(super) fn visible_tasks(tasks: &[Task], query: &str, filter: usize) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    tasks
        .iter()
        .enumerate()
        .filter(|(_, task)| {
            (filter == 0 || QueueGroup::of(task.status) as usize == filter)
                && (query.is_empty()
                    || [&task.title, &task.queue, &task.summary]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&query)))
        })
        .map(|(index, _)| index)
        .collect()
}

/// 任务行上的一次操作：选中，或右键菜单里选中的动作。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum QueueRowAction {
    Select,
    Edit,
    Rename,
    Rerun,
    Delete,
}

pub(super) fn queue_list(
    ui: &mut Ui<'_>,
    lang: Lang,
    tasks: &[Task],
    visible: &[usize],
    selected: usize,
) -> Option<(usize, QueueRowAction)> {
    let t = ui.theme();
    let mut clicked = None;
    ui.column().fill().min_h(0).bg(t.surface).children(|ui| {
        if visible.is_empty() {
            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .p(14)
                .children(|ui| {
                    ui.empty(tr(lang, "没有匹配的任务", "No matching tasks"))
                        .icon(IconName::Search);
                });
            return;
        }
        ui.scroll().fill().px(8).py(6).children(|ui| {
            for category in QueueGroup::ORDER {
                let mut rows = visible
                    .iter()
                    .copied()
                    .filter(|&index| QueueGroup::of(tasks[index].status) == category)
                    .peekable();
                if rows.peek().is_none() {
                    continue;
                }
                ui.column()
                    .w_fill()
                    .px(8)
                    .py(8)
                    .children(|ui| section_label(ui, category.section(lang)));
                for index in rows {
                    ui.key(("queue-list", index), |ui| {
                        if let Some(action) = task_row(ui, lang, &tasks[index], index == selected) {
                            clicked = Some((index, action));
                        }
                    });
                }
                ui.column().w_fill().px(8).py(4).children(divider);
            }
        });
    });
    clicked
}

fn task_row(ui: &mut Ui<'_>, lang: Lang, task: &Task, selected: bool) -> Option<QueueRowAction> {
    let t = ui.theme();
    let fill = if selected {
        selected_fill(&t)
    } else {
        t.surface
    };
    let color = if task.status == Status::Done {
        t.muted_foreground
    } else {
        task.status.color(&t)
    };
    let (_, response) = ui
        .container(
            Style::column()
                .w_fill()
                .px(8)
                .py(8)
                .gap(4)
                .rounded(t.radius)
                .bg(fill),
        )
        .hover(|s| s.bg(if selected { fill } else { t.muted }))
        .children_with_response(|ui| {
            ui.row().w_fill().gap(7).items_center().children(|ui| {
                ui.text(&task.title)
                    .text_sm()
                    .font_semibold()
                    .w_fill()
                    .truncate()
                    .tooltip(&task.title);
                ui.icon(task.status.icon()).size(13).text_color(color);
                ui.text(task.status.label_for(lang))
                    .text_sm()
                    .text_color(color);
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(&task.summary)
                    .text_sm()
                    .muted()
                    .w_fill()
                    .truncate()
                    .tooltip(&task.summary);
                ui.text(format!("{} / {}", task.done(), task.total()))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
            });
        });
    // 左键或右键都先选中这一行，让右侧详情跟着切换。
    let mut action =
        (response.clicked() || response.secondary_clicked()).then_some(QueueRowAction::Select);
    // 执行中的任务不能改、不能重跑、不能删；没有表单快照的任务点“修改任务”会给出提示。
    let running = task.status == Status::Running;
    if let Some(chosen) = ui
        .context_menu(&response)
        .children(|ui| {
            let mut chosen = None;
            if ui
                .menu_item(tr(lang, "修改任务", "Edit task"))
                .icon(IconName::Settings)
                .disabled(running)
                .clicked()
            {
                chosen = Some(QueueRowAction::Edit);
            }
            if ui
                .menu_item(tr(lang, "重命名任务", "Rename task"))
                .icon(IconName::Edit)
                .clicked()
            {
                chosen = Some(QueueRowAction::Rename);
            }
            if ui
                .menu_item(tr(lang, "重新执行任务", "Run task again"))
                .icon(IconName::RotateCcw)
                .disabled(running)
                .clicked()
            {
                chosen = Some(QueueRowAction::Rerun);
            }
            ui.menu_separator();
            if ui
                .menu_item(tr(lang, "删除任务", "Delete task"))
                .icon(IconName::Trash)
                .disabled(running)
                .danger()
                .clicked()
            {
                chosen = Some(QueueRowAction::Delete);
            }
            chosen
        })
        .flatten()
    {
        action = Some(chosen);
    }
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    action
}
pub(super) fn empty_queue(shell: &mut Shell, ui: &mut Ui<'_>, lang: Lang) {
    let t = ui.theme();
    ui.column()
        .fill()
        .items_center()
        .justify_center()
        .gap(9)
        .children(|ui| {
            ui.icon(IconName::ListTree)
                .size(32)
                .text_color(t.muted_foreground);
            ui.text(tr(lang, "还没有任务", "No tasks yet"))
                .text_size(17.0)
                .font_semibold();
            ui.text(tr(
                lang,
                "直接新建任务，或先从文件工作区选择视频。",
                "Create a task now or select videos in the File Workspace.",
            ))
            .text_sm()
            .muted();
            ui.row().gap(8).pt(3).children(|ui| {
                if ui
                    .button(tr(lang, "文件工作区", "File Workspace"))
                    .icon(IconName::FolderOpen)
                    .outline()
                    .small()
                    .clicked()
                {
                    shell.page = Page::Workspace;
                    ui.request_repaint();
                }
                if ui
                    .button(tr(lang, "新建任务", "New Task"))
                    .icon(IconName::Plus)
                    .primary()
                    .small()
                    .clicked()
                {
                    shell.open_new_task(ui);
                }
            });
        });
}
