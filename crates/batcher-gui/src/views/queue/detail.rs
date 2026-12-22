use crate::components::{divider, ghost_icon, segmented_progress};
use crate::i18n::{Lang, tr};
use crate::model::{LogLevelExt, StatusExt};
use crate::settings::selected_fill;
use crate::tf;
use batcher_core::command::format_command;
use batcher_core::model::{LogLevel, Status, Task};
use cpui::{Align, IconName, Ui};
use std::path::Path;

pub enum DetailAction {
    None,
    Primary,
    Rename,
    CopyCmd,
    Delete,
    OpenOutput,
}

pub(super) fn queue_detail(
    ui: &mut Ui<'_>,
    lang: Lang,
    task: &Task,
    tab: &mut usize,
) -> DetailAction {
    let t = ui.theme();
    let mut action = DetailAction::None;
    let (primary_label, primary_icon) = match task.status {
        Status::Queued => (tr(lang, "开始", "Start"), IconName::Play),
        Status::Running => (tr(lang, "中止", "Stop"), IconName::Stop),
        Status::Paused => (tr(lang, "继续", "Resume"), IconName::Play),
        Status::Failed => (tr(lang, "重试", "Retry"), IconName::RotateCcw),
        Status::Done | Status::Skipped | Status::Cancelled => {
            (tr(lang, "再次运行", "Run Again"), IconName::RotateCcw)
        }
    };
    ui.column().fill().min_w(0).min_h(0).children(|ui| {
        ui.column()
            .w_fill()
            .px(16)
            .pt(12)
            .pb(7)
            .gap(8)
            .children(|ui| {
                ui.row().w_fill().gap(7).items_center().children(|ui| {
                    ui.text(&task.title)
                        .text_size(t.font_size + 4.0)
                        .font_semibold()
                        .w_fill()
                        .truncate()
                        .tooltip(&task.title);
                    let status = task.status.label_for(lang);
                    ui.text(status).text_sm().text_color(task.status.color(&t));
                    let more = tr(lang, "任务操作", "Task actions");
                    let trigger = ui
                        .button(more)
                        .icon(IconName::More)
                        .small()
                        .ghost()
                        .icon_only()
                        .tooltip(more)
                        .response();
                    if let Some(item) = ui.dropdown_menu(&trigger).children(|ui| {
                        if ui
                            .menu_item(tr(lang, "重命名任务", "Rename task"))
                            .icon(IconName::Edit)
                            .clicked()
                        {
                            return DetailAction::Rename;
                        }
                        if ui
                            .menu_item(tr(lang, "复制当前命令", "Copy current command"))
                            .icon(IconName::Copy)
                            .clicked()
                        {
                            return DetailAction::CopyCmd;
                        }
                        if ui
                            .menu_item(tr(lang, "删除任务", "Delete task"))
                            .icon(IconName::Trash)
                            .disabled(task.status == Status::Running)
                            .danger()
                            .clicked()
                        {
                            return DetailAction::Delete;
                        }
                        DetailAction::None
                    }) {
                        action = item;
                    }
                    let button = ui.button(primary_label).icon(primary_icon).small();
                    let pressed = if task.status == Status::Running {
                        button.outline().clicked()
                    } else {
                        button.primary().clicked()
                    };
                    if pressed {
                        action = DetailAction::Primary;
                    }
                });
                if !task.output.is_empty() {
                    let output = Path::new(&task.output);
                    let label = output
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(&task.output);
                    ui.row().w_fill().gap(4).items_center().children(|ui| {
                        ui.text(tf!(lang, "输出：{label}", "Output: {label}"))
                            .text_sm()
                            .muted()
                            .truncate()
                            .tooltip(&task.output);
                        if ghost_icon(
                            ui,
                            IconName::ExternalLink,
                            tr(lang, "打开输出位置", "Open output location"),
                        ) {
                            action = DetailAction::OpenOutput;
                        }
                    });
                }
                if task.status == Status::Failed {
                    let reason = task
                        .logs
                        .iter()
                        .rev()
                        .find(|line| line.level == LogLevel::Error)
                        .map(|line| line.text.as_str())
                        .unwrap_or(tr(
                            lang,
                            "任务失败，查看日志了解原因。",
                            "Task failed. Check the logs for details.",
                        ));
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(7)
                        .gap(8)
                        .items_center()
                        .rounded(t.radius)
                        .bg(t.danger.alpha(0.08))
                        .children(|ui| {
                            ui.icon(IconName::Warning).size(15).text_color(t.danger);
                            ui.text(reason)
                                .text_sm()
                                .line_clamp(2)
                                .w_fill()
                                .text_color(t.danger)
                                .tooltip(reason);
                            if ui
                                .button(tr(lang, "查看日志", "View logs"))
                                .small()
                                .ghost()
                                .clicked()
                            {
                                *tab = 2;
                            }
                        });
                } else {
                    let done = task.done();
                    let total = task.total();
                    ui.row().w_fill().gap(9).items_center().children(|ui| {
                        ui.text(format!("{:.0}%", task.progress() * 100.0))
                            .text_size(t.font_size + 9.0)
                            .font_semibold()
                            .tabular_nums(true);
                        ui.text(tf!(
                            lang,
                            "已完成 {done} / {total}",
                            "{done} / {total} done"
                        ))
                        .text_sm()
                        .muted();
                        ui.spacer();
                        ui.text(tf!(lang, "已用时 {}", "Elapsed {}", task.elapsed))
                            .text_sm()
                            .muted()
                            .tabular_nums(true);
                        if task.status == Status::Running
                            && !task.speed.is_empty()
                            && task.speed != "—"
                        {
                            ui.text(&task.speed)
                                .text_sm()
                                .font_medium()
                                .tabular_nums(true);
                        }
                    });
                    segmented_progress(ui, task, 6.0);
                }
                ui.segmented(tab)
                    .small()
                    .aria_label(tr(lang, "任务详情", "Task details"))
                    .children(|group| {
                        group
                            .item(0, tr(lang, "子任务", "Subtasks"))
                            .badge(task.total());
                        group.item(1, tr(lang, "命令行", "Command"));
                        group
                            .item(2, tr(lang, "运行日志", "Logs"))
                            .badge(task.logs.len());
                    });
            });
        divider(ui);
        ui.key(*tab, |ui| match *tab {
            0 => subtasks_panel(ui, lang, task),
            1 => command_panel(ui, lang, task, &mut action),
            _ => logs_panel(ui, lang, task),
        });
    });
    action
}

fn subtasks_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task) {
    let t = ui.theme();
    let row_height = 34.0_f32.max(t.control_height_sm + 4.0);
    let narrow = ui.window_size().0 < 1100.0;
    let status_width = t.font_size * 6.8;
    let time_width = t.font_size * 5.4;
    let progress_width = (t.font_size * 4.7).max(55.0);
    ui.row()
        .w_fill()
        .h(row_height)
        .min_h(row_height)
        .px(16)
        .gap(8)
        .items_center()
        .bg(t.surface)
        .children(|ui| {
            if !narrow {
                ui.text("#").text_sm().muted().w(28);
            }
            ui.text(tr(lang, "文件", "File"))
                .text_sm()
                .muted()
                .w_fill()
                .truncate();
            ui.text(tr(lang, "状态", "Status"))
                .text_sm()
                .muted()
                .w(status_width);
            ui.text(tr(lang, "进度", "Progress"))
                .text_sm()
                .muted()
                .w(progress_width)
                .text_align(Align::End)
                .truncate();
            ui.text(tr(lang, "已处理", "Processed"))
                .text_sm()
                .muted()
                .w(time_width)
                .text_align(Align::End);
        });
    divider(ui);
    if task.subtasks.is_empty() {
        ui.column()
            .fill()
            .p(16)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.empty(tr(lang, "没有子任务", "No subtasks"));
            });
        return;
    }
    ui.list(task.subtasks.len())
        .estimated_row_height(row_height)
        .fill()
        .show(|ui, index| {
            let sub = &task.subtasks[index];
            let running = sub.status == Status::Running;
            let color = sub.status.color(&t);
            ui.column().w_fill().children(|ui| {
                ui.row()
                    .w_fill()
                    .h(row_height - 1.0)
                    .px(16)
                    .gap(8)
                    .items_center()
                    .bg(if running {
                        selected_fill(&t)
                    } else {
                        t.background
                    })
                    .children(|ui| {
                        if !narrow {
                            ui.text(format!("{:02}", index + 1))
                                .text_sm()
                                .muted()
                                .w(28)
                                .tabular_nums(true);
                        }
                        ui.text(&sub.name)
                            .text_sm()
                            .w_fill()
                            .truncate()
                            .tooltip(&sub.name);
                        ui.row()
                            .w(status_width)
                            .min_w(status_width)
                            .gap(5)
                            .items_center()
                            .children(|ui| {
                                ui.icon(sub.status.icon()).size(13).text_color(color);
                                ui.text(sub.status.label_for(lang))
                                    .text_sm()
                                    .text_color(color)
                                    .truncate();
                            });
                        let percent = if sub.status == Status::Queued {
                            "—".into()
                        } else {
                            format!("{:.0}%", sub.fraction() * 100.0)
                        };
                        ui.text(percent)
                            .text_sm()
                            .text_color(if running { color } else { t.muted_foreground })
                            .w(progress_width)
                            .text_align(Align::End)
                            .tabular_nums(true);
                        ui.text(&sub.duration)
                            .text_sm()
                            .muted()
                            .w(time_width)
                            .text_align(Align::End)
                            .tabular_nums(true)
                            .truncate();
                    });
                divider(ui);
            });
        });
}

fn command_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task, action: &mut DetailAction) {
    let command = format_command(&task.command);
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().p(16).gap(10).children(|ui| {
            if command.is_empty() {
                ui.empty(tr(lang, "这个任务没有命令", "This task has no command"));
                return;
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let title = task
                    .current()
                    .map_or(tr(lang, "当前命令", "Current command"), |sub| {
                        sub.name.as_str()
                    });
                ui.text(title)
                    .text_sm()
                    .font_medium()
                    .w_fill()
                    .truncate()
                    .tooltip(title);
                if ghost_icon(ui, IconName::Copy, tr(lang, "复制命令", "Copy command")) {
                    *action = DetailAction::CopyCmd;
                }
            });
            let t = ui.theme();
            ui.column()
                .w_fill()
                .p(12)
                .rounded(t.radius)
                .bg(t.surface)
                .children(|ui| {
                    ui.text(&command)
                        .mono()
                        .text_sm()
                        .line_height(20.0)
                        .w_fill()
                        .selectable();
                });
        });
    });
}

fn logs_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task) {
    let t = ui.theme();
    if task.logs.is_empty() {
        ui.column()
            .fill()
            .p(16)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.empty(tr(lang, "还没有日志", "No logs yet"));
            });
        return;
    }
    ui.list(task.logs.len())
        .estimated_row_height(31)
        .fill()
        .show(|ui, index| {
            let line = &task.logs[index];
            ui.row()
                .w_fill()
                .gap(10)
                .px(16)
                .py(5)
                .items_start()
                .children(|ui| {
                    ui.text(&line.time)
                        .mono()
                        .text_sm()
                        .muted()
                        .w(60)
                        .line_height(20.0);
                    ui.text(line.level.tag())
                        .mono()
                        .text_sm()
                        .font_medium()
                        .text_color(line.level.color(&t))
                        .w(40)
                        .line_height(20.0);
                    ui.text(&line.text)
                        .mono()
                        .text_sm()
                        .w_fill()
                        .line_height(20.0)
                        .selectable();
                });
        });
}
