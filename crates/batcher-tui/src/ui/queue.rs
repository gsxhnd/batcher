use super::frame_areas;
use crate::app::{App, TaskRow};
use crate::ui::theme::{FAINT, SELECT_BG, WARN};
use crate::ui::widgets::{
    fit, key_span, kv, level_color, level_label, panel, progress_bar, split_panes, status_badge,
    status_color, wrap_command,
};
use batcher_core::command::format_command;
use batcher_core::model::Status;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph, Wrap};

fn queue_rows(app: &App, list: Rect) -> (Vec<(usize, TaskRow)>, usize, usize) {
    let rows = app.task_rows();
    let selected = rows
        .iter()
        .position(|row| *row == (app.selected, app.row))
        .unwrap_or(0);
    let visible = list.height.saturating_sub(2) as usize;
    let start = selected
        .saturating_sub(visible / 2)
        .min(rows.len().saturating_sub(visible));
    (rows, selected, start)
}

pub fn queue_hit(area: Rect, app: &App, x: u16, y: u16) -> (Option<(usize, TaskRow)>, bool) {
    let (list, detail) = split_panes(frame_areas(area)[1], 40);
    let position = ratatui::layout::Position::new(x, y);
    let row = if list.contains(position) && y > list.y && y + 1 < list.bottom() {
        let (rows, _, start) = queue_rows(app, list);
        rows.get(start + (y - list.y - 1) as usize).copied()
    } else {
        None
    };
    (row, detail.contains(position))
}

pub(super) fn render_queue(frame: &mut Frame, app: &App, area: Rect) {
    let (list, detail) = split_panes(area, 40);
    let (rows, selected, start) = queue_rows(app, list);
    let label = format!("任务列表 · {} 个", app.tasks.len());
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("  队列是空的 · 按 n 新建").block(panel(&label, !app.detail_focus)),
            list,
        );
    } else {
        let room = (list.width as usize).saturating_sub(16);
        let items: Vec<_> = rows
            .iter()
            .skip(start)
            .take(list.height.saturating_sub(2) as usize)
            .map(|&(index, row)| {
                let task = &app.tasks[index];
                let (name, status, progress) = match row {
                    TaskRow::Batch => (
                        format!(
                            "{} {}",
                            if app.expanded.contains(&task.id) {
                                "▾"
                            } else {
                                "▸"
                            },
                            task.title
                        ),
                        task.status,
                        task.progress(),
                    ),
                    TaskRow::Item(item) => {
                        let sub = &task.subtasks[item];
                        (format!("  ├ {}", sub.name), sub.status, sub.fraction())
                    }
                    TaskRow::Attempt(item, attempt) => {
                        let state = &task.attempts[item][attempt];
                        (
                            format!("    └ 第 {} 次 · {}", attempt + 1, state.duration),
                            state.status,
                            f32::from(state.status == Status::Done),
                        )
                    }
                };
                let color = status_color(status);
                ListItem::new(Line::from(vec![
                    Span::styled(format!("{} ", status.marker()), Style::default().fg(color)),
                    Span::raw(fit(&name, room)),
                    Span::styled(
                        format!("  {:>3.0}%", progress * 100.0),
                        Style::default().fg(color),
                    ),
                ]))
            })
            .collect();
        let mut state = ListState::default().with_selected(Some(selected.saturating_sub(start)));
        frame.render_stateful_widget(
            List::new(items)
                .block(panel(&label, !app.detail_focus))
                .highlight_style(Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD))
                .highlight_symbol("▎"),
            list,
            &mut state,
        );
    }
    let Some(task) = app.selected_task() else {
        frame.render_widget(
            Paragraph::new(format!(
                "启动目录：{}\nn 新建批处理 · E 逐轨提取",
                app.startup_dir.display()
            ))
            .wrap(Wrap { trim: false })
            .block(panel("任务详情", false)),
            detail,
        );
        return;
    };
    let block = panel(
        if app.detail_tab == 0 {
            "命令 · Tab 切换日志"
        } else {
            "运行日志 · Tab 切换命令"
        },
        app.detail_focus,
    );
    let inner = block.inner(detail);
    frame.render_widget(block, detail);
    let layout = Layout::vertical([Constraint::Length(inner.height.min(5)), Constraint::Min(0)])
        .split(inner);
    let width = inner.width;
    let is_batch = app.row == TaskRow::Batch;
    let mut status = task.status;
    let mut elapsed = task.elapsed.as_str();
    let mut fraction = task.progress();
    let mut title = task.title.clone();
    let mut logs = task.logs.as_slice();
    let mut command = task.command.as_slice();
    if let Some(index) = app.row.item()
        && let Some(sub) = task.subtasks.get(index)
    {
        status = sub.status;
        elapsed = &sub.duration;
        fraction = sub.fraction();
        title = sub.name.clone();
        command = task
            .commands
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(attempts) = task.attempts.get(index)
            && let Some(attempt) = match app.row {
                TaskRow::Attempt(_, n) => attempts.get(n),
                _ => attempts.last(),
            }
        {
            logs = &attempt.logs;
            if let TaskRow::Attempt(_, n) = app.row {
                title = format!("{title} · 第 {} 次", n + 1);
                elapsed = &attempt.duration;
                status = attempt.status;
                fraction = f32::from(status == Status::Done);
            }
        } else {
            logs = &[];
        }
    }
    let header = vec![
        Line::from(vec![
            Span::raw(fit(&title, width.saturating_sub(12) as usize)),
            Span::raw("  "),
            status_badge(status),
        ]),
        Line::from({
            let mut spans = vec![key_span(if is_batch {
                "主任务进度"
            } else {
                "子任务进度"
            })];
            spans.extend(progress_bar(
                fraction,
                (width as usize).saturating_sub(26).min(14),
                status_color(status),
            ));
            spans.push(Span::raw(format!(
                " {:.0}%  ·  {}",
                fraction * 100.0,
                task.speed
            )));
            spans
        }),
        kv(
            if is_batch {
                "主任务耗时"
            } else {
                "子任务耗时"
            },
            if elapsed.is_empty() { "—" } else { elapsed },
            width,
        ),
        kv(
            "输出",
            app.row
                .item()
                .and_then(|index| task.outputs.get(index))
                .unwrap_or(&task.output),
            width,
        ),
        if app.detail_tab == 1 {
            kv("当前命令", format_command(command), width)
        } else {
            kv(
                "子任务",
                format!(
                    "完成 {} / {}  失败 {}",
                    task.done(),
                    task.total(),
                    task.failed()
                ),
                width,
            )
        },
    ];
    frame.render_widget(Paragraph::new(header), layout[0]);
    let mut lines = Vec::new();
    if app.detail_tab == 0 {
        lines.extend(
            wrap_command(&format_command(command), width)
                .into_iter()
                .map(|line| Line::styled(line, Style::default().fg(WARN))),
        );
    } else {
        for log in logs {
            let prefix = format!("{} {:<5} ", log.time, level_label(log.level));
            let mut parts = wrap_command(&log.text, width.saturating_sub(15)).into_iter();
            let color = level_color(log.level);
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(FAINT)),
                Span::styled(parts.next().unwrap_or_default(), Style::default().fg(color)),
            ]));
            lines.extend(parts.map(|line| {
                Line::styled(format!("              {line}"), Style::default().fg(color))
            }));
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(if app.detail_tab == 0 {
            "没有可显示的命令"
        } else {
            "暂无运行日志"
        }));
    }
    let limit = lines.len().saturating_sub(layout[1].height as usize);
    let scroll = if app.detail_tab == 0 {
        (app.detail_scroll as usize).min(limit)
    } else {
        limit.saturating_sub(app.detail_scroll as usize)
    };
    frame.render_widget(
        Paragraph::new(lines).scroll((scroll.min(u16::MAX as usize) as u16, 0)),
        layout[1],
    );
}
