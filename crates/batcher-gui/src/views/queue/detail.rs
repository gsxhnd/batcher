use crate::components::{
    card_style, divider, ghost_icon, mini_progress, segmented_progress, status_pill,
};
use crate::i18n::{Lang, tr};
use crate::model::{LogLevelExt, StatusExt};
use crate::tf;
use batcher_core::command::format_command;
use batcher_core::model::{Status, Task};
use cpui::{Align, IconName, Style, Ui};

pub enum DetailAction {
    None,
    Primary,
    Rename,
    CopyCmd,
    Delete,
}

pub(super) fn queue_detail(
    ui: &mut Ui<'_>,
    lang: Lang,
    task: &Task,
    tab: &mut usize,
) -> DetailAction {
    let t = ui.theme();
    let mut action = DetailAction::None;
    let progress = task.progress();
    let done = task.done();
    let failed = task.failed();
    let status_color = task.status.color(&t);
    let (primary_label, primary_icon) = match task.status {
        Status::Queued => (tr(lang, "开始", "Start"), IconName::Play),
        Status::Running => (tr(lang, "中止", "Stop"), IconName::Pause),
        Status::Paused => (tr(lang, "继续", "Resume"), IconName::Play),
        Status::Failed => (tr(lang, "重试", "Retry"), IconName::RotateCcw),
        Status::Done | Status::Skipped | Status::Cancelled => {
            (tr(lang, "再次运行", "Run Again"), IconName::RotateCcw)
        }
    };
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().p(14).gap(12).children(|ui| {
            ui.column().w_fill().gap(3).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(task.title.as_str())
                        .text_size(18.0)
                        .line_height(24.0)
                        .font_semibold()
                        .w_fill()
                        .truncate()
                        .tooltip(task.title.as_str());
                    status_pill(ui, task.status, lang);
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    let output = tf!(
                        lang,
                        "队列：{} · 输出：{}",
                        "Queue: {} · Output: {}",
                        task.queue,
                        task.output
                    );
                    ui.text(&output)
                        .text_sm()
                        .muted()
                        .w_fill()
                        .truncate()
                        .tooltip(&output);
                    ui.row().gap(3).items_center().children(|ui| {
                        if ghost_icon(ui, IconName::Edit, tr(lang, "重命名任务", "Rename task"))
                        {
                            action = DetailAction::Rename;
                        }
                        if ghost_icon(
                            ui,
                            IconName::Copy,
                            tr(lang, "复制当前命令", "Copy current command"),
                        ) {
                            action = DetailAction::CopyCmd;
                        }
                        if ghost_icon(ui, IconName::Trash, tr(lang, "删除任务", "Delete task"))
                        {
                            action = DetailAction::Delete;
                        }
                        let button = ui.button(primary_label).icon(primary_icon).small();
                        let clicked = match task.status {
                            Status::Running | Status::Done => button.outline().clicked(),
                            _ => button.primary().clicked(),
                        };
                        if clicked {
                            action = DetailAction::Primary;
                        }
                    });
                });
            });

            ui.container(card_style(&t)).children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(lang, "任务进度", "Task progress")).font_medium();
                        ui.text(format!("{:.0}%", progress * 100.0))
                            .font_semibold()
                            .text_color(status_color);
                    });
                segmented_progress(ui, task, 8.0);
                ui.grid_cols(4).gap(10).children(|ui| {
                    metric(
                        ui,
                        tr(lang, "子任务进度", "Subtasks"),
                        &format!("{} / {}", done, task.total()),
                        None,
                    );
                    metric(
                        ui,
                        tr(lang, "失败", "Failed"),
                        &format!("{failed}"),
                        (failed > 0).then_some(t.danger),
                    );
                    metric(ui, tr(lang, "已用时", "Elapsed"), &task.elapsed, None);
                    metric(
                        ui,
                        tr(lang, "速度", "Speed"),
                        if task.speed.is_empty() || task.speed == "—" {
                            "—"
                        } else {
                            &task.speed
                        },
                        None,
                    );
                });
                if failed > 0 {
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .items_center()
                        .p(10)
                        .rounded(t.radius)
                        .bg(t.danger.alpha(0.08))
                        .children(|ui| {
                            ui.icon(IconName::Warning).size(14).text_color(t.danger);
                            ui.text(tf!(
                                lang,
                                "{failed} 个子任务失败，重试会从失败的子任务继续。",
                                "{failed} subtask(s) failed; retry resumes from the failed one."
                            ))
                            .text_sm()
                            .text_color(t.danger);
                        });
                }
            });

            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.segmented(tab)
                    .small()
                    .aria_label(tr(lang, "任务详情", "Task details"))
                    .children(|group| {
                        let total = task.total();
                        let logs = task.logs.len();
                        group.item(0, tr(lang, "子任务", "Subtasks")).badge(total);
                        group.item(1, tr(lang, "命令行", "Command"));
                        group.item(2, tr(lang, "运行日志", "Logs")).badge(logs);
                    });
                if task.status == Status::Running {
                    ui.spinner().size(12);
                    ui.text(tr(lang, "ffmpeg 正在运行", "ffmpeg is running"))
                        .text_sm()
                        .muted();
                }
            });

            match *tab {
                0 => subtasks_panel(ui, lang, task),
                1 => command_panel(ui, lang, task, &mut action),
                _ => logs_panel(ui, lang, task),
            }
        });
    });
    action
}

fn metric(ui: &mut Ui<'_>, label: &str, value: &str, color: Option<cpui::Color>) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .min_w(0)
        .gap(3)
        .px(8)
        .py(6)
        .rounded(t.radius_sm)
        .bg(t.muted)
        .children(|ui| {
            ui.text(label).text_sm().muted().truncate();
            ui.text(value)
                .text_size(15.0)
                .line_height(19.0)
                .font_semibold()
                .tabular_nums(true)
                .text_color(color.unwrap_or(t.foreground))
                .truncate();
        });
}

fn subtasks_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task) {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .px(14)
            .py(9)
            .gap(10)
            .items_center()
            .bg(t.muted)
            .rounded_t(t.radius_lg)
            .children(|ui| {
                ui.text(tr(lang, "文件", "File"))
                    .text_sm()
                    .muted()
                    .font_medium()
                    .w_fill();
                ui.text(tr(lang, "状态", "Status"))
                    .text_sm()
                    .muted()
                    .font_medium()
                    .w(84.0);
                ui.text(tr(lang, "进度", "Progress"))
                    .text_sm()
                    .muted()
                    .font_medium()
                    .w(128.0);
                ui.text(tr(lang, "已处理", "Processed"))
                    .text_sm()
                    .muted()
                    .font_medium()
                    .w(58.0)
                    .text_align(Align::End);
            });
        if task.subtasks.is_empty() {
            ui.column().w_fill().p(20).items_center().children(|ui| {
                ui.text(tr(lang, "这个任务没有子任务", "This task has no subtasks"))
                    .text_sm()
                    .muted();
            });
            return;
        }
        let total = task.subtasks.len();
        for (i, sub) in task.subtasks.iter().enumerate() {
            let color = sub.status.color(&t);
            ui.key(("sub", i), |ui| {
                ui.row()
                    .w_fill()
                    .px(14)
                    .py(10)
                    .gap(10)
                    .items_center()
                    .children(|ui| {
                        ui.icon(IconName::FileVideo)
                            .size(15)
                            .text_color(t.muted_foreground);
                        if sub.status == Status::Failed {
                            ui.text(sub.name.as_str())
                                .text_sm()
                                .font_medium()
                                .text_color(t.danger)
                                .w_fill()
                                .truncate();
                        } else {
                            ui.text(sub.name.as_str()).text_sm().w_fill().truncate();
                        }
                        ui.row().w(84.0).gap(6).items_center().children(|ui| {
                            ui.container(Style::default().w(6).h(6).rounded(3).bg(color))
                                .children(|_| {});
                            ui.text(sub.status.label_for(lang))
                                .text_sm()
                                .text_color(color);
                        });
                        ui.row().w(128.0).gap(8).items_center().children(|ui| {
                            mini_progress(ui, sub.fraction(), color, 70.0);
                            ui.text(if sub.status == Status::Queued {
                                "—".to_string()
                            } else {
                                format!("{:.0}%", sub.fraction() * 100.0)
                            })
                            .text_sm()
                            .muted()
                            .tabular_nums(true);
                        });
                        ui.text(sub.duration.as_str())
                            .text_sm()
                            .muted()
                            .mono()
                            .w(58.0)
                            .text_align(Align::End);
                    });
                if i + 1 < total {
                    divider(ui);
                }
            });
        }
    });
}

fn command_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task, action: &mut DetailAction) {
    let t = ui.theme();
    let current_name = task.current().map(|s| s.name.as_str()).unwrap_or(tr(
        lang,
        "未选择子任务",
        "No subtask selected",
    ));
    let command = format_command(&task.command);
    ui.container(
        Style::column()
            .w_fill()
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(10)
            .items_center()
            .justify_between()
            .bg(t.muted)
            .rounded_t(t.radius_lg)
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Terminal)
                        .size(15)
                        .text_color(t.muted_foreground);
                    ui.text(tf!(
                        lang,
                        "当前命令 · {current_name}",
                        "Current command · {current_name}"
                    ))
                    .text_sm()
                    .font_medium()
                    .w_fill()
                    .truncate();
                });
                if ui
                    .button(tr(lang, "复制命令", "Copy command"))
                    .icon(IconName::Copy)
                    .outline()
                    .small()
                    .clicked()
                {
                    *action = DetailAction::CopyCmd;
                }
            });
        divider(ui);
        ui.column().w_fill().p(16).gap(4).children(|ui| {
            if command.is_empty() {
                ui.text(tr(lang, "这个任务没有命令", "This task has no command"))
                    .text_sm()
                    .muted();
            } else {
                ui.text(command.as_str())
                    .mono()
                    .text_sm()
                    .line_height(20.0)
                    .w_fill()
                    .selectable();
            }
        });
        divider(ui);
        ui.row()
            .w_fill()
            .px(14)
            .py(9)
            .gap(7)
            .items_center()
            .children(|ui| {
                ui.icon(IconName::Info)
                    .size(13)
                    .text_color(t.muted_foreground);
                ui.text(tr(
                    lang,
                    "规划阶段只生成命令，不创建输出目录、不启动进程；所有输入参数位于编码选项之前。",
                    "Planning only builds the command: no output folders or processes. All inputs come before encoder options.",
                ))
                .text_sm()
                .muted()
                .w_fill();
            });
    });
}

fn logs_panel(ui: &mut Ui<'_>, lang: Lang, task: &Task) {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg),
    )
    .children(|ui| {
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(8)
            .items_center()
            .justify_between()
            .bg(t.muted)
            .rounded_t(t.radius_lg)
            .children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Terminal)
                        .size(14)
                        .text_color(t.muted_foreground);
                    ui.text(tr(lang, "运行日志", "Run Log"))
                        .text_sm()
                        .font_medium();
                });
                ui.row().gap(8).items_center().children(|ui| {
                    if task.status == Status::Running {
                        ui.spinner().size(11);
                        ui.text(tr(lang, "实时", "Live")).text_sm().muted();
                    }
                    let count = task.logs.len();
                    ui.text(tf!(lang, "{count} 行", "{count} lines"))
                        .text_sm()
                        .muted()
                        .tabular_nums(true);
                });
            });
        divider(ui);
        if task.logs.is_empty() {
            ui.column().w_fill().p(20).items_center().children(|ui| {
                ui.text(tr(lang, "还没有日志", "No logs yet"))
                    .text_sm()
                    .muted();
            });
            return;
        }
        ui.column().w_fill().p(12).gap(7).children(|ui| {
            for (i, line) in task.logs.iter().enumerate() {
                let level_color = line.level.color(&t);
                ui.key(("log", i), |ui| {
                    ui.row().w_fill().gap(10).items_start().children(|ui| {
                        ui.text(line.time.as_str())
                            .mono()
                            .text_sm()
                            .muted()
                            .w(54.0)
                            .line_height(19.0);
                        ui.text(line.level.tag())
                            .mono()
                            .text_sm()
                            .font_medium()
                            .text_color(level_color)
                            .w(38.0)
                            .line_height(19.0);
                        ui.text(line.text.as_str())
                            .mono()
                            .text_sm()
                            .w_fill()
                            .line_height(19.0)
                            .selectable();
                    });
                });
            }
        });
    });
}
