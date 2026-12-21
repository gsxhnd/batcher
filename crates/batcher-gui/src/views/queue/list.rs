use crate::app::Shell;
use crate::components::{divider, icon_tile, pill, search_input, segmented_progress};
use crate::i18n::{Lang, tr};
use crate::model::StatusExt;
use crate::model::{Page, is_finished};
use crate::settings::selected_fill;
use crate::tf;
use batcher_core::model::{Status, Task};
use cpui::{CursorIcon, IconName, Style, Ui};

pub(super) fn queue_overview(ui: &mut Ui<'_>, lang: Lang, tasks: &[Task]) {
    let t = ui.theme();
    let mut counts = [0; 4];
    for task in tasks {
        let index = match task.status {
            Status::Queued | Status::Paused => 0,
            Status::Running => 1,
            Status::Done | Status::Skipped => 2,
            Status::Failed | Status::Cancelled => 3,
        };
        counts[index] += 1;
    }
    ui.column().w_fill().px(16).py(8).children(|ui| {
        ui.grid_cols(4).w_fill().gap(10).children(|ui| {
            for (status, count) in [
                Status::Queued,
                Status::Running,
                Status::Done,
                Status::Failed,
            ]
            .into_iter()
            .zip(counts)
            {
                let label = if status == Status::Queued {
                    tr(lang, "等待 / 暂停", "Queued / paused")
                } else {
                    status.label_for(lang)
                };
                let color = status.color(&t);
                ui.row()
                    .w_fill()
                    .min_w(0)
                    .px(10)
                    .py(7)
                    .gap(7)
                    .items_center()
                    .rounded(t.radius)
                    .bg(t.muted)
                    .children(|ui| {
                        ui.icon(status.icon()).size(14).text_color(color);
                        ui.text(count)
                            .text_size(16.0)
                            .font_semibold()
                            .tabular_nums(true);
                        ui.text(label).text_sm().muted().truncate();
                    });
            }
        });
    });
    divider(ui);
}

pub(super) fn queue_list(
    ui: &mut Ui<'_>,
    lang: Lang,
    tasks: &[Task],
    query: &mut String,
    filter: &mut usize,
    selected: usize,
) -> Option<usize> {
    let t = ui.theme();
    let mut clicked = None;
    ui.column().w_fill().h_fill().bg(t.surface).children(|ui| {
        ui.column().w_fill().px(10).py(10).gap(7).children(|ui| {
            search_input(
                ui,
                query,
                tr(lang, "搜索任务名称或队列…", "Search tasks or queues…"),
            );
            ui.segmented(filter)
                .small()
                .w_fill()
                .aria_label(tr(lang, "任务筛选", "Task filter"))
                .children(|group| {
                    group.item(0, tr(lang, "全部", "All"));
                    group.item(1, tr(lang, "进行中", "Active"));
                    group.item(2, tr(lang, "已结束", "Finished"));
                });
        });
        divider(ui);
        let q = query.trim().to_lowercase();
        let visible: Vec<usize> = tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                let status_ok = match *filter {
                    0 => true,
                    1 => !is_finished(task),
                    _ => is_finished(task),
                };
                let query_ok = q.is_empty()
                    || task.title.to_lowercase().contains(&q)
                    || task.queue.to_lowercase().contains(&q)
                    || task.summary.to_lowercase().contains(&q);
                status_ok && query_ok
            })
            .map(|(i, _)| i)
            .collect();

        if visible.is_empty() {
            ui.column().w_fill().p(24).items_center().children(|ui| {
                ui.empty(tr(lang, "没有匹配的任务", "No matching tasks"))
                    .description(tr(
                        lang,
                        "试试调整筛选条件或搜索关键词",
                        "Try changing the filter or search query",
                    ));
            });
        } else {
            ui.scroll().fill().px(7).py(6).gap(3).children(|ui| {
                for idx in visible {
                    let task = &tasks[idx];
                    let is_selected = idx == selected;
                    ui.key(idx, |ui| {
                        if task_card(ui, lang, task, is_selected) {
                            clicked = Some(idx);
                        }
                    });
                }
            });
        }
    });
    clicked
}

fn task_card(ui: &mut Ui<'_>, lang: Lang, task: &Task, selected: bool) -> bool {
    let t = ui.theme();
    let color = task.status.color(&t);
    let progress = task.progress();
    let meta = match task.status {
        Status::Queued => tr(lang, "尚未开始", "Not started").to_string(),
        Status::Done => tf!(lang, "耗时 {}", "Took {}", task.elapsed),
        Status::Running => format!("{} · {}", task.elapsed, task.speed),
        Status::Paused | Status::Failed | Status::Skipped | Status::Cancelled => {
            tf!(lang, "已用 {}", "Elapsed {}", task.elapsed)
        }
    };
    let (_, response) = ui
        .container(
            Style::column()
                .w_fill()
                .px(8)
                .py(7)
                .gap(5)
                .rounded(t.radius)
                .bg(if selected {
                    selected_fill(&t)
                } else {
                    t.surface
                }),
        )
        .hover(|s| {
            s.bg(if selected {
                t.accent.alpha(0.22)
            } else {
                t.muted
            })
        })
        .children_with_response(|ui| {
            ui.row().w_fill().gap(10).items_start().children(|ui| {
                icon_tile(ui, task.status.icon(), color, 24.0);
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(task.title.as_str())
                            .text_sm()
                            .font_semibold()
                            .w_fill()
                            .truncate();
                        pill(ui, task.status.label_for(lang), color);
                    });
                    ui.text(task.summary.as_str())
                        .text_sm()
                        .muted()
                        .w_fill()
                        .truncate();
                });
            });
            segmented_progress(ui, task, 4.0);
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.text(format!(
                        "{}/{} · {:.0}%",
                        task.done(),
                        task.total(),
                        progress * 100.0
                    ))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
                    ui.text(meta).text_sm().muted().tabular_nums(true);
                });
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

pub(super) fn empty_queue(shell: &mut Shell, ui: &mut Ui<'_>, lang: Lang) {
    let t = ui.theme();
    ui.column()
        .fill()
        .items_center()
        .justify_center()
        .gap(9)
        .children(|ui| {
            icon_tile(ui, IconName::ListTree, t.accent, 42.0);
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
