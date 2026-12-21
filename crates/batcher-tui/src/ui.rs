//! TUI 渲染层。
//!
//! 视觉约定：
//! - 一套统一的调色板（[`theme`]），状态色、边框、选中行、键位提示都从这里取；
//! - 所有面板用圆角边框，标题居左并带强调色；
//! - 任务与子任务都带进度条，状态用徽标而不是裸符号；
//! - 底栏固定显示键位提示，键名用反色胶囊；
//! - 所有对齐都按**显示宽度**算（中文占两列），否则键值列会错位；
//! - 宽度小于 90 列时双栏改为上下堆叠，弹窗打开时主界面整体压暗。

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use batcher_core::command::format_command;
use batcher_core::media::{MediaInfo, StreamKind, format_bitrate, format_size};
use batcher_core::model::{LogLevel, Status};

use crate::app::{App, Draft, FieldKey, Mode, Page, THEMES, TaskRow};

use crate::extract::FIELD_LABELS;

/// 统一调色板。
mod theme {
    use ratatui::style::Color;

    pub const ACCENT: Color = Color::Rgb(96, 165, 250);
    pub const ACCENT_DIM: Color = Color::Rgb(59, 130, 246);
    pub const BORDER: Color = Color::Rgb(62, 66, 78);
    pub const BORDER_FOCUS: Color = Color::Rgb(96, 165, 250);
    pub const MUTED: Color = Color::Rgb(130, 137, 152);
    pub const FAINT: Color = Color::Rgb(88, 94, 108);
    pub const TEXT: Color = Color::Rgb(226, 232, 240);
    pub const SELECT_BG: Color = Color::Rgb(38, 44, 58);
    pub const OK: Color = Color::Rgb(74, 222, 128);
    pub const WARN: Color = Color::Rgb(251, 191, 36);
    pub const ERR: Color = Color::Rgb(248, 113, 113);
    pub const RUN: Color = Color::Rgb(96, 165, 250);
    pub const IDLE: Color = Color::Rgb(130, 137, 152);
    pub const CMD: Color = Color::Rgb(192, 132, 252);
    pub const BAR_BG: Color = Color::Rgb(46, 50, 62);
    pub const STATUS_BG: Color = Color::Rgb(24, 26, 32);
}

use theme::*;

/// 键值行的键列宽度（显示列）。
const KEY_W: usize = 10;
/// 窄于这个宽度时双栏改成上下堆叠。
const STACK_BELOW: u16 = 90;

/// 显示宽度：中文、全角符号占两列。
fn dw(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// 右侧补空格到指定显示宽度。
fn pad(text: &str, width: usize) -> String {
    let used = dw(text);
    if used >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - used))
    }
}

/// 截断到指定显示宽度，超出部分用 `…` 收尾。
fn fit(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if dw(text) <= max {
        return text.to_string();
    }
    if max == 1 {
        return "…".into();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + width > max - 1 {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

fn frame_areas(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(area)
}

fn apply_palette(frame: &mut Frame, theme: usize) {
    if theme == 0 {
        return;
    }
    let recolor = |color: Color, background: bool| {
        if theme == 3 {
            return match color {
                ACCENT | ACCENT_DIM => Color::Rgb(27, 82, 168),
                TEXT => Color::Rgb(28, 37, 53),
                MUTED | FAINT | BORDER => Color::Rgb(86, 97, 116),
                SELECT_BG | BAR_BG => Color::Rgb(218, 229, 247),
                STATUS_BG => Color::Rgb(229, 236, 246),
                OK => Color::Rgb(22, 110, 61),
                WARN => Color::Rgb(136, 80, 9),
                ERR => Color::Rgb(179, 37, 59),
                CMD => Color::Rgb(93, 45, 169),
                Color::Black if !background => Color::White,
                Color::Reset if background => Color::Rgb(249, 251, 254),
                _ => color,
            };
        }
        match (theme, color) {
            (1, ACCENT | ACCENT_DIM) => Color::Rgb(79, 211, 162),
            (2, ACCENT | ACCENT_DIM) => Color::Rgb(181, 149, 247),
            (4, ACCENT | ACCENT_DIM) => Color::Rgb(252, 151, 83),
            (5, ACCENT | ACCENT_DIM) => Color::Rgb(192, 201, 215),
            (1 | 2, SELECT_BG) => {
                if theme == 1 {
                    Color::Rgb(35, 65, 58)
                } else {
                    Color::Rgb(57, 45, 81)
                }
            }
            _ => color,
        }
    };
    for cell in &mut frame.buffer_mut().content {
        cell.fg = recolor(cell.fg, false);
        cell.bg = recolor(cell.bg, true);
    }
}
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let chunks = frame_areas(area);

    render_header(frame, app, chunks[0]);
    match app.page {
        Page::Queue => render_queue(frame, app, chunks[1]),
        Page::Presets => render_presets(frame, app, chunks[1]),
    }
    render_status(frame, app, chunks[2]);

    if app.mode != Mode::Normal {
        frame
            .buffer_mut()
            .set_style(area, Style::default().add_modifier(Modifier::DIM));
    }
    match app.mode {
        Mode::NewTask => render_new_task(frame, app),
        Mode::Extract => render_extract(frame, app),
        Mode::PresetEdit => render_preset_edit(frame, app),
        Mode::ConfirmDelete => render_confirm(frame, app),
        Mode::ConfirmDeletePreset => render_confirm_preset(frame, app),
        Mode::Help => render_help(frame, app),
        Mode::Preview => render_preview(frame, app),
        Mode::ConfirmOverwrite => render_simple_dialog(
            frame,
            "覆盖已有文件",
            &format!("{}\nEnter 确认一次覆盖并重试 · Esc 取消", app.text_input),
        ),
        Mode::ConfirmQuit => render_simple_dialog(
            frame,
            "中止任务并退出？",
            "当前任务正在执行。\nEnter 中止并退出 · Esc 返回",
        ),
        Mode::Rename => render_simple_dialog(
            frame,
            "重命名任务",
            &format!("{}▏\nEnter 保存 · Esc 取消", app.text_input),
        ),
        Mode::Theme => render_theme(frame, app),
        Mode::Probe => render_probe(frame, app),
        Mode::Normal => {}
    }
    apply_palette(frame, app.theme);
}

/// 圆角面板边框。`focused` 时用强调色描边。
fn panel(title: &str, focused: bool) -> Block<'static> {
    let border = if focused { BORDER_FOCUS } else { BORDER };
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ))
}

/// 警示边框（删除确认）。
fn danger_panel(title: &str) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ERR))
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(ERR).add_modifier(Modifier::BOLD),
        ))
}

/// 双栏或上下堆叠，返回 (列表区, 详情区)。
fn split_panes(area: Rect, list_percent: u16) -> (Rect, Rect) {
    if area.width < STACK_BELOW {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(list_percent),
                Constraint::Percentage(100 - list_percent),
            ])
            .split(area);
        (rows[0], rows[1])
    } else {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(list_percent),
                Constraint::Percentage(100 - list_percent),
            ])
            .split(area);
        (columns[0], columns[1])
    }
}

/// 定宽进度条。`width` 为字符数。
fn progress_bar(fraction: f32, width: usize, color: Color) -> Vec<Span<'static>> {
    let fraction = fraction.clamp(0.0, 1.0);
    let filled = ((fraction * width as f32).round() as usize).min(width);
    let empty = width.saturating_sub(filled);
    vec![
        Span::styled("█".repeat(filled), Style::default().fg(color)),
        Span::styled("░".repeat(empty), Style::default().fg(BAR_BG)),
    ]
}

fn status_color(status: Status) -> Color {
    match status {
        Status::Queued => IDLE,
        Status::Running => RUN,
        Status::Paused => WARN,
        Status::Done => OK,
        Status::Failed => ERR,
        Status::Skipped | Status::Cancelled => MUTED,
    }
}

fn status_badge(status: Status) -> Span<'static> {
    let label = status.label();
    let color = status_color(status);
    Span::styled(
        format!(" {label} "),
        Style::default().fg(Color::Black).bg(color),
    )
}

fn level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Info => "INFO",
        LogLevel::Ok => "OK",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERR",
        LogLevel::Command => "CMD",
    }
}

fn level_color(level: LogLevel) -> Color {
    match level {
        LogLevel::Info => MUTED,
        LogLevel::Ok => OK,
        LogLevel::Warn => WARN,
        LogLevel::Error => ERR,
        LogLevel::Command => CMD,
    }
}

/// 键标签（暗色定宽）。
fn key_span(key: &str) -> Span<'static> {
    Span::styled(pad(key, KEY_W), Style::default().fg(MUTED))
}

/// 键值行：键名定宽对齐，值按可用宽度截断。
fn kv(key: &str, value: impl Into<String>, avail: u16) -> Line<'static> {
    let value = value.into();
    let room = (avail as usize).saturating_sub(KEY_W);
    Line::from(vec![
        key_span(key),
        Span::styled(fit(&value, room), Style::default().fg(TEXT)),
    ])
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let pages = [
        ("1", "任务队列", Page::Queue),
        ("2/p", "转码预设", Page::Presets),
    ];
    let running = app
        .tasks
        .iter()
        .filter(|task| task.status == Status::Running)
        .count();
    let mut spans = vec![
        Span::styled(
            " ◆ Batcher ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    for (key, label, page) in pages {
        if app.page == page {
            spans.push(Span::styled(
                format!(" {key} {label} "),
                Style::default()
                    .fg(ACCENT)
                    .bg(SELECT_BG)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(format!(" {key} "), Style::default().fg(FAINT)));
            spans.push(Span::styled(
                format!("{label} "),
                Style::default().fg(MUTED),
            ));
        }
    }
    let used: usize = spans.iter().map(|span| dw(&span.content)).sum();
    let status = if running > 0 {
        Span::styled(
            format!("● {running} 个任务执行中 "),
            Style::default().fg(RUN).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled("○ 空闲 ".to_string(), Style::default().fg(MUTED))
    };
    let inner = area.width.saturating_sub(2) as usize;
    let status_width = dw(&status.content);
    if inner > used + status_width {
        spans.push(Span::raw(" ".repeat(inner - used - status_width)));
        spans.push(status);
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(BORDER)),
        ),
        area,
    );
}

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

fn render_queue(frame: &mut Frame, app: &App, area: Rect) {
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
/// 把长命令按显示宽度折行，优先在空格处断开。
fn wrap_command(command: &str, width: u16) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let width = width as usize;
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in command.split(' ') {
        if current.is_empty() {
            current.push_str(word);
        } else if dw(&current) + 1 + dw(word) <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
        .into_iter()
        .flat_map(|line| {
            let mut parts = Vec::new();
            let mut part = String::new();
            let mut used = 0;
            for ch in line.chars() {
                let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
                if used + char_width > width && !part.is_empty() {
                    parts.push(std::mem::take(&mut part));
                    used = 0;
                }
                part.push(ch);
                used += char_width;
            }
            if !part.is_empty() {
                parts.push(part);
            }
            parts
        })
        .collect()
}

fn stream_lines(info: &MediaInfo, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from("")];
    lines.push(Line::from(Span::styled(
        format!("流清单 · {} 条", info.streams.len()),
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )));
    let total = info.streams.len();
    let room = (width as usize).saturating_sub(2);
    for (i, stream) in info.streams.iter().enumerate() {
        let kind = stream.kind.unwrap_or(StreamKind::Other);
        let color = match kind {
            StreamKind::Video => ACCENT,
            StreamKind::Audio => Color::Rgb(56, 189, 248),
            StreamKind::Subtitle => WARN,
            _ => MUTED,
        };
        let last = i + 1 == total;
        let branch = if last { "└ " } else { "├ " };
        lines.push(Line::from(vec![
            Span::styled(branch, Style::default().fg(FAINT)),
            Span::styled(
                format!("{} ", kind.label()),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                fit(&stream.headline(), room.saturating_sub(4)),
                Style::default().fg(TEXT),
            ),
        ]));
        let spec = stream.spec_line();
        if !spec.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(if last { "  " } else { "│ " }, Style::default().fg(FAINT)),
                Span::styled(fit(&spec, room), Style::default().fg(MUTED)),
            ]));
        }
        let meta = stream.meta_line();
        if !meta.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(if last { "  " } else { "│ " }, Style::default().fg(FAINT)),
                Span::styled(fit(&meta, room), Style::default().fg(FAINT)),
            ]));
        }
    }
    lines
}

fn render_presets(frame: &mut Frame, app: &App, area: Rect) {
    let (list_area, detail_area) = split_panes(area, 40);

    // 列表行：类别符 + 名称（定宽补齐）+ 类型标记，标记列因此对齐。
    let inner = list_area.width.saturating_sub(2) as usize;
    let tag_w = 8;
    let name_room = inner.saturating_sub(2 + tag_w).max(6);
    let items: Vec<ListItem> = app
        .presets
        .iter()
        .map(|preset| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    if preset.builtin { "◆ " } else { "◇ " },
                    Style::default().fg(if preset.builtin { ACCENT } else { MUTED }),
                ),
                Span::styled(
                    pad(&fit(&preset.name, name_room), name_room),
                    Style::default().fg(TEXT),
                ),
                Span::styled(
                    if preset.builtin {
                        " 内置"
                    } else {
                        " 自定义"
                    },
                    Style::default().fg(if preset.builtin { FAINT } else { OK }),
                ),
            ]))
        })
        .collect();
    let mut state = ListState::default();
    if !app.presets.is_empty() {
        state.select(Some(app.preset_selected.min(app.presets.len() - 1)));
    }
    let list = List::new(items)
        .block(panel(
            &format!("转码预设 · {} 个", app.presets.len()),
            false,
        ))
        .highlight_style(Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD))
        .highlight_symbol("▎");
    frame.render_stateful_widget(list, list_area, &mut state);

    let width = detail_area.width.saturating_sub(2);
    let mut lines = vec![];
    if let Some(preset) = app.presets.get(app.preset_selected) {
        lines.push(Line::from(Span::styled(
            fit(&preset.name, width as usize),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            fit(&preset.description, width as usize),
            Style::default().fg(MUTED),
        )));
        lines.push(Line::from(""));
        lines.extend(
            wrap_command(&batcher_core::preset_args(preset), width)
                .into_iter()
                .map(Line::from),
        );
        lines.push(kv(
            "类型",
            if preset.builtin {
                "内置"
            } else {
                "自定义"
            },
            width,
        ));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "a 新建  c 复制  e 编辑  d 删除  J/K 排序",
            Style::default().fg(FAINT),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "暂无预设。按 a 新建。",
            Style::default().fg(MUTED),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("预设详情", true))
            .wrap(Wrap { trim: true }),
        detail_area,
    );
}

/// 表单字段行：当前字段带 ▶ 标记和强调色，并显示光标。
fn field_line(index: usize, current: usize, label: &str, value: &str, width: u16) -> Line<'static> {
    let active = index == current;
    let marker = if active { "▶" } else { " " };
    let label_style = if active {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(MUTED)
    };
    let value_text = if active {
        format!("{value}▏")
    } else {
        value.to_string()
    };
    let room = (width as usize).saturating_sub(14).max(8);
    Line::from(vec![
        Span::styled(format!("{marker} "), Style::default().fg(ACCENT)),
        Span::styled(pad(label, 12), label_style),
        Span::styled(
            fit(&value_text, room),
            if active {
                Style::default().fg(TEXT)
            } else {
                Style::default().fg(MUTED)
            },
        ),
    ])
}

fn render_preset_edit(frame: &mut Frame, app: &App) {
    let area = centered_lines(85, 8, frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let fields = [
        ("预设名称", app.preset_draft.name.as_str()),
        ("说明", app.preset_draft.description.as_str()),
        ("FFmpeg 参数", app.preset_draft.args.as_str()),
    ];
    let mut lines = vec![Line::from("")];
    for (index, (label, value)) in fields.iter().enumerate() {
        lines.push(field_line(
            index,
            app.preset_draft.field,
            label,
            value,
            width,
        ));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab 切换字段 · Ctrl+S 保存 · Esc 取消",
        Style::default().fg(FAINT),
    )));
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("编辑预设", true))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_confirm_preset(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, 4, frame.area());
    frame.render_widget(Clear, area);
    let title = app
        .presets
        .get(app.preset_selected)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "预设".into());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("确认删除预设 ", Style::default().fg(TEXT)),
            Span::styled(
                format!("「{}」", fit(&title, 24)),
                Style::default().fg(ERR).add_modifier(Modifier::BOLD),
            ),
            Span::styled("？", Style::default().fg(TEXT)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Enter / y 确认 · n / Esc 取消",
            Style::default().fg(FAINT),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(danger_panel("删除预设"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    let mut spans = vec![
        Span::styled(
            " 状态 ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT_DIM)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {} ", app.status), Style::default().fg(TEXT)),
        Span::styled("│ ", Style::default().fg(FAINT)),
    ];
    let used: usize = spans.iter().map(|span| dw(&span.content)).sum();
    let room = (area.width as usize).saturating_sub(used);
    spans.push(Span::styled(
        fit(app.status_line(), room),
        Style::default().fg(MUTED),
    ));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(STATUS_BG)),
        area,
    );
}

fn task_modal_area(area: Rect) -> Rect {
    let width = area.width.saturating_sub(10).clamp(40, 72).min(area.width);
    let content_h = if area.height > 0 {
        area.height.saturating_sub(10).clamp(12, 20)
    } else {
        20
    };
    let height = (content_h + 2).min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn field_index(draft: &Draft, key: FieldKey, group: Option<usize>) -> Option<usize> {
    draft
        .field_list()
        .iter()
        .position(|field| field.key == key && group.is_none_or(|group| field.group == Some(group)))
}

fn source_has_text(value: &str) -> bool {
    !value.trim().is_empty()
}

fn task_field_value(draft: &Draft, key: FieldKey, group: Option<usize>) -> (String, String) {
    // 返回（显示值，空值时的灰色占位提示）。
    match key {
        FieldKey::BatchName => {
            if source_has_text(&draft.queue) {
                (draft.queue.clone(), String::new())
            } else {
                let placeholder = {
                    let name = crate::task_form::default_batch_name(&draft.source);
                    if name.is_empty() {
                        "留空则用源目录名".into()
                    } else {
                        name
                    }
                };
                (String::new(), placeholder)
            }
        }
        FieldKey::InputPath => (draft.source.clone(), String::new()),
        FieldKey::InputFormat => (draft.input_format.clone(), "mp4".into()),
        FieldKey::OutputPath => (draft.output.clone(), String::new()),
        FieldKey::OutputFormat => (draft.output_format.clone(), "mkv".into()),
        FieldKey::Advance => (
            draft.advance.clone(),
            "例如: -c:v libx265 -crf 26 -c:a copy".into(),
        ),
        FieldKey::FontsPath => (draft.fonts_path.clone(), "fonts".into()),
        FieldKey::ExtractAudioFormat => (draft.extract_audio_format.clone(), "m4a".into()),
        FieldKey::ExtractSubFormat => (
            draft.extract_sub_format.clone(),
            "留空则跟随源视频后缀".into(),
        ),
        FieldKey::SubSuffix => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.suffix.clone(), "ass".into())
            } else {
                (String::new(), "ass".into())
            }
        }
        FieldKey::SubLang => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.lang.clone(), "chi".into())
            } else {
                (String::new(), "chi".into())
            }
        }
        FieldKey::SubTitle => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.title.clone(), "简体中文".into())
            } else {
                (String::new(), "简体中文".into())
            }
        }
        _ => (String::new(), String::new()),
    }
}

fn task_field_extra(draft: &Draft, field: crate::task_form::Field) -> &'static str {
    match field.key {
        FieldKey::OpConvert => "重新编码，勾选后显示转码选项",
        FieldKey::OpSubtitle => "封装外挂字幕，新字幕排在原字幕之前",
        FieldKey::OpFonts => "把字体文件夹里的字体打进容器",
        FieldKey::OpExtractAudio => "把视频里的音轨原样复制成独立文件，不重编码",
        FieldKey::OpExtractSubtitle => "把视频里的字幕原样复制成独立文件，不重编码",
        FieldKey::Recursive => "space 勾选后扫描输入目录下的全部子目录",
        FieldKey::ExtractAudioFormat => "aac 用 m4a/mp4，pcm 用 mkv",
        FieldKey::ExtractSubFormat => "留空跟随源视频后缀最稳妥",
        FieldKey::RemoveExtracted => {
            if draft.remove_extracted {
                "勾选后额外生成一份去掉该轨道的视频，原视频不动"
            } else {
                ""
            }
        }
        FieldKey::SubDefault => "同一任务里只能有一条",
        _ => "",
    }
}

fn task_field_line(
    draft: &Draft,
    index: usize,
    field: crate::task_form::Field,
    width: usize,
) -> Line<'static> {
    let focused = index == draft.field;
    let lead = if focused { "▌ " } else { "  " };
    let label_style = if focused {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(TEXT)
    };
    let label = pad(field.label(), 14);
    let mut spans = vec![
        Span::styled(lead.to_string(), Style::default().fg(ACCENT)),
        Span::styled(label, label_style),
    ];
    let extra = task_field_extra(draft, field);
    match field.kind() {
        crate::task_form::FieldKind::Bool => {
            let checked = match field.key {
                FieldKey::OpConvert => draft.convert,
                FieldKey::OpSubtitle => draft.add_subtitle,
                FieldKey::OpFonts => draft.add_fonts,
                FieldKey::OpExtractAudio => draft.extract_audio,
                FieldKey::OpExtractSubtitle => draft.extract_subtitle,
                FieldKey::Recursive => draft.recursive,
                FieldKey::RemoveExtracted => draft.remove_extracted,
                FieldKey::SubDefault => field
                    .group
                    .and_then(|g| draft.groups.get(g))
                    .map(|group| group.default_track)
                    .unwrap_or(false),
                _ => false,
            };
            spans.push(Span::styled(
                if checked { "[✔]" } else { "[ ]" },
                Style::default().fg(if checked { OK } else { FAINT }),
            ));
            if !extra.is_empty() {
                spans.push(Span::styled(
                    format!("  {extra}"),
                    Style::default().fg(if focused { TEXT } else { MUTED }),
                ));
            }
        }
        crate::task_form::FieldKind::Choice => {
            let text = if field.key == FieldKey::Preset {
                if draft.preset == 0 {
                    "手动输入".to_string()
                } else {
                    format!("预设 #{}", draft.preset)
                }
            } else {
                String::new()
            };
            spans.push(Span::styled(text, Style::default().fg(CMD)));
            spans.push(Span::styled(
                if draft.picking {
                    "  ↑/↓ 选择"
                } else {
                    "  enter 选择"
                },
                Style::default().fg(MUTED),
            ));
        }
        crate::task_form::FieldKind::Text => {
            let (value, placeholder) = task_field_value(draft, field.key, field.group);
            if !value.is_empty() {
                spans.push(Span::styled(
                    format!("› {value}"),
                    Style::default().fg(TEXT),
                ));
            } else {
                spans.push(Span::styled(
                    format!("› {placeholder}"),
                    Style::default().fg(FAINT),
                ));
            }
            if !extra.is_empty() {
                spans.push(Span::styled(
                    format!("  {extra}"),
                    Style::default().fg(MUTED),
                ));
            }
        }
    }
    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let fitted = fit(&text, width);
    if dw(&text) <= width {
        // 没被截断时保留彩色 span（超宽时退回复刻纯文本，避免整行折行）。
        Line::from(spans)
    } else {
        Line::from(Span::styled(fitted, Style::default().fg(TEXT)))
    }
}

fn extract_track_line(
    draft: &Draft,
    index: usize,
    field: crate::task_form::Field,
    width: usize,
) -> Line<'static> {
    let Some(candidate) = field
        .group
        .and_then(|group| draft.extract_candidates.get(group))
    else {
        return Line::from("");
    };
    let focused = index == draft.field;
    let checked = draft.is_extract_picked(candidate);
    let kind = candidate.stream.kind.unwrap_or(StreamKind::Other);
    let file = candidate
        .input
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let mut details = Vec::new();
    let headline = candidate.stream.headline();
    if !headline.is_empty() {
        details.push(headline);
    }
    let spec = candidate.stream.spec_line();
    if !spec.is_empty() {
        details.push(spec);
    }
    let meta = candidate.stream.meta_line();
    if !meta.is_empty() {
        details.push(meta);
    }
    let detail = details.join(" · ");
    let lead = if focused { "▌ " } else { "  " };
    let check = if checked { "[✔] " } else { "[ ] " };
    let title = format!("{} #{} ", kind.label(), candidate.stream.index);
    let body = format!("{file} · {detail}");
    let plain = format!("{lead}{check}{title}{body}");
    if dw(&plain) <= width {
        Line::from(vec![
            Span::styled(lead, Style::default().fg(ACCENT)),
            Span::styled(check, Style::default().fg(if checked { OK } else { FAINT })),
            Span::styled(
                title,
                Style::default()
                    .fg(if focused { ACCENT } else { TEXT })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                body,
                Style::default().fg(if focused { TEXT } else { MUTED }),
            ),
        ])
    } else {
        Line::from(Span::styled(
            fit(&plain, width),
            Style::default().fg(if focused { ACCENT } else { TEXT }),
        ))
    }
}

fn task_modal_chips(draft: &Draft) -> Line<'static> {
    let mut spans = Vec::new();
    spans.push(Span::raw("  "));
    let items = [
        ("转码", draft.convert),
        ("字幕", draft.add_subtitle),
        ("字体", draft.add_fonts),
        ("提取音频", draft.extract_audio),
        ("提取字幕", draft.extract_subtitle),
    ];
    for (index, (label, on)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" "));
        }
        let style = if *on {
            Style::default()
                .fg(Color::Black)
                .bg(OK)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED).bg(BAR_BG)
        };
        spans.push(Span::styled(format!(" {label} "), style));
    }
    Line::from(spans)
}

fn task_modal_summary(draft: &Draft) -> String {
    let mut parts = Vec::new();
    if draft.convert {
        parts.push("转码");
    }
    if draft.add_subtitle {
        parts.push("字幕");
    }
    if draft.add_fonts {
        parts.push("字体");
    }
    if draft.extract_audio {
        parts.push("提取音频");
    }
    if draft.extract_subtitle {
        parts.push("提取字幕");
    }
    let mut summary = if parts.is_empty() {
        "先勾选要做的事，路径和输出都在这一页".to_string()
    } else {
        let mut summary = format!("这次会做：{}", parts.join("、"));
        if draft.add_subtitle {
            summary.push_str(&format!("，{} 组字幕", draft.groups.len()));
        }
        if draft.extraction_enabled() {
            if !draft.extract_probe_done {
                summary.push_str("；正在探测音频/字幕流");
            } else if draft.extract_probe_error.is_none() {
                let selected = draft
                    .extract_candidates
                    .iter()
                    .filter(|candidate| {
                        draft.extract_candidate_enabled(candidate)
                            && draft.is_extract_picked(candidate)
                    })
                    .count();
                summary.push_str(&format!("，已选 {selected} 条轨道"));
            }
        }
        summary
    };
    if draft.remove_extracted && draft.extraction_enabled() {
        summary.push_str("；并在输出目录额外生成去掉所选轨道的视频，原视频不动");
    }
    summary
}

fn render_new_task(frame: &mut Frame, app: &App) {
    let area = task_modal_area(frame.area());
    frame.render_widget(Clear, area);
    let draft = &app.draft;
    let inner_w = area.width.saturating_sub(2) as usize;
    let rule: String = "─".repeat(inner_w.saturating_sub(4).max(4));
    let mut content: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let head = |title: &str, note: &str| -> Line<'static> {
        Line::from(vec![
            Span::styled(
                format!("  {title}"),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if note.is_empty() {
                    String::new()
                } else {
                    format!("  {note}")
                },
                Style::default().fg(MUTED),
            ),
        ])
    };
    let add_head = |content: &mut Vec<(Option<usize>, Line<'static>)>, title: &str, note: &str| {
        content.push((None, Line::from("")));
        content.push((
            None,
            Line::from(Span::styled(
                format!("  {}", rule),
                Style::default().fg(BORDER),
            )),
        ));
        content.push((None, head(title, note)));
    };

    add_head(&mut content, "操作", "可以同时勾选，一次 ffmpeg 做完");
    for key in [
        FieldKey::OpConvert,
        FieldKey::OpSubtitle,
        FieldKey::OpFonts,
        FieldKey::OpExtractAudio,
        FieldKey::OpExtractSubtitle,
    ] {
        if let Some(idx) = field_index(draft, key, None) {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
    }

    add_head(
        &mut content,
        "源与输出",
        "默认只扫描第一层，勾选递归后扫描全部子目录；输出留空则写到源目录下的 result",
    );
    for key in [
        FieldKey::BatchName,
        FieldKey::InputPath,
        FieldKey::InputFormat,
        FieldKey::Recursive,
        FieldKey::OutputPath,
        FieldKey::OutputFormat,
    ] {
        if let Some(idx) = field_index(draft, key, None) {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
    }

    // 没有勾选转码时不显示转码区（预设和高级参数也不在字段清单里）。
    if draft.convert {
        add_head(
            &mut content,
            "转码",
            "enter 展开预设列表，也可以直接改高级参数",
        );
        for key in [FieldKey::Preset, FieldKey::Advance] {
            let Some(idx) = field_index(draft, key, None) else {
                continue;
            };
            let field = draft.field_list()[idx];
            let line = if key == FieldKey::Preset {
                let labels = draft.preset_labels(&app.presets);
                let selected = labels
                    .get(draft.preset)
                    .cloned()
                    .unwrap_or_else(|| "手动输入".into());
                let hint = if draft.picking {
                    "↑/↓ 选择"
                } else {
                    "enter 选择"
                };
                let text = format!(
                    "{} {}  {}  {}",
                    if idx == draft.field { "▌ " } else { "  " },
                    pad(field.label(), 14),
                    selected,
                    hint
                );
                Line::from(Span::styled(
                    fit(&text, inner_w),
                    Style::default().fg(if idx == draft.field { ACCENT } else { TEXT }),
                ))
            } else {
                task_field_line(draft, idx, field, inner_w)
            };
            content.push((Some(idx), line));
            if key != FieldKey::Preset {
                continue;
            }
            if idx == draft.field && draft.picking {
                let labels = draft.preset_labels(&app.presets);
                const WINDOW: usize = 7;
                let start = draft
                    .preset
                    .saturating_sub(WINDOW / 2)
                    .min(labels.len().saturating_sub(WINDOW));
                let end = (start + WINDOW).min(labels.len());
                for (i, label) in labels.iter().enumerate().take(end).skip(start) {
                    let text = if i == draft.preset {
                        format!("    ▸ {label}")
                    } else {
                        format!("      {label}")
                    };
                    content.push((
                        Some(idx),
                        Line::from(Span::styled(
                            fit(&text, inner_w),
                            Style::default().fg(if i == draft.preset { ACCENT } else { MUTED }),
                        )),
                    ));
                }
            }
            let choice_args = if draft.preset > 0 {
                app.presets
                    .get(draft.preset - 1)
                    .map(batcher_core::preset_args)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if choice_args.trim().is_empty() {
                content.push((
                    Some(idx),
                    Line::from(Span::styled(
                        fit("    当前是手动输入，创建时使用下面的高级参数", inner_w),
                        Style::default().fg(MUTED),
                    )),
                ));
            } else {
                content.push((
                    Some(idx),
                    Line::from(Span::styled("    参数预览", Style::default().fg(MUTED))),
                ));
                for part in choice_args.split_whitespace() {
                    content.push((
                        Some(idx),
                        Line::from(Span::styled(
                            fit(&format!("      {part}"), inner_w),
                            Style::default().fg(CMD),
                        )),
                    ));
                }
            }
        }
    }

    if draft.add_fonts {
        add_head(
            &mut content,
            "字体",
            "留空使用 fonts；目录里的字体都会作为附件写入",
        );
        if let Some(idx) = field_index(draft, FieldKey::FontsPath, None) {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
    }

    if draft.extraction_enabled() {
        add_head(
            &mut content,
            "提取",
            "先探测源文件，再勾选要提取的音频/字幕流；只做流复制，不重编码",
        );
        if draft.extract_audio
            && let Some(idx) = field_index(draft, FieldKey::ExtractAudioFormat, None)
        {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
        if draft.extract_subtitle
            && let Some(idx) = field_index(draft, FieldKey::ExtractSubFormat, None)
        {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
        if let Some(idx) = field_index(draft, FieldKey::RemoveExtracted, None) {
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }

        let info_line = |text: String, color: Color| {
            Line::from(Span::styled(
                format!("  {}", fit(&text, inner_w.saturating_sub(4))),
                Style::default().fg(color),
            ))
        };
        if draft.source.trim().is_empty() {
            content.push((
                None,
                info_line("填写源路径后自动探测音频/字幕流".into(), MUTED),
            ));
        } else if let Some(error) = &draft.extract_probe_error {
            content.push((None, info_line(format!("探测失败：{error}"), ERR)));
        } else if !draft.extract_probe_done || draft.extract_probe_pending {
            content.push((None, info_line("正在探测音频/字幕流…".into(), WARN)));
        }
        if draft.extract_probe_done && draft.extract_probe_error.is_none() {
            for note in &draft.extract_probe_notes {
                content.push((None, info_line(format!("部分文件探测失败：{note}"), WARN)));
            }
            let has_audio = draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Audio));
            let has_subtitle = draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Subtitle));
            let mut missing = Vec::new();
            if draft.extract_audio && !has_audio {
                missing.push("未探测到可提取的音频流");
            }
            if draft.extract_subtitle && !has_subtitle {
                missing.push("未探测到可提取的字幕流");
            }
            if !missing.is_empty() {
                content.push((None, info_line(missing.join("；"), MUTED)));
            }
            let track_fields = draft
                .field_list()
                .into_iter()
                .enumerate()
                .filter(|(_, field)| field.key == FieldKey::ExtractTrack)
                .collect::<Vec<_>>();
            if !track_fields.is_empty() {
                let selected = track_fields
                    .iter()
                    .filter(|(_, field)| {
                        field
                            .group
                            .and_then(|group| draft.extract_candidates.get(group))
                            .is_some_and(|candidate| draft.is_extract_picked(candidate))
                    })
                    .count();
                let color = if selected == 0 { WARN } else { MUTED };
                content.push((
                    None,
                    info_line(
                        format!(
                            "已选择 {}/{} 条 · 空格勾选要提取的轨道",
                            selected,
                            track_fields.len()
                        ),
                        color,
                    ),
                ));
                for (idx, field) in track_fields {
                    content.push((Some(idx), extract_track_line(draft, idx, field, inner_w)));
                }
            }
        }
    }

    if draft.add_subtitle {
        add_head(
            &mut content,
            "字幕",
            "语言用三字母码，例如 chi / eng；最多一条默认字幕",
        );
        if draft.groups.is_empty() {
            content.push((
                None,
                Line::from(Span::styled(
                    "  还没有字幕组，按 ctrl+n 添加",
                    Style::default().fg(MUTED),
                )),
            ));
        }
        for (group_idx, group) in draft.groups.iter().enumerate() {
            let open = draft.focus_group() == Some(group_idx);
            let suffix_idx = field_index(draft, FieldKey::SubSuffix, Some(group_idx));
            if !open {
                let mut text = format!(
                    "  ▸ 字幕 {}  .{}  {}  {}",
                    group_idx + 1,
                    group.resolved_suffix(),
                    group.resolved_lang(),
                    group.resolved_title()
                );
                if group.default_track {
                    text.push_str("  默认");
                }
                content.push((
                    suffix_idx,
                    Line::from(Span::styled(
                        fit(&text, inner_w),
                        Style::default().fg(MUTED),
                    )),
                ));
                continue;
            }
            content.push((
                None,
                Line::from(Span::styled(
                    format!("  ▾ 字幕 {}", group_idx + 1),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                )),
            ));
            for key in [
                FieldKey::SubSuffix,
                FieldKey::SubLang,
                FieldKey::SubTitle,
                FieldKey::SubDefault,
            ] {
                let Some(idx) = field_index(draft, key, Some(group_idx)) else {
                    continue;
                };
                let field = draft.field_list()[idx];
                content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
            }
        }
    }

    let header_lines = vec![
        task_modal_chips(draft),
        Line::from(Span::styled(
            fit(&format!("  {}", task_modal_summary(draft)), inner_w),
            Style::default().fg(MUTED),
        )),
    ];
    let hint = if draft.picking {
        "↑/↓ 选择预设 · enter 确定 · esc 返回"
    } else if draft.extraction_enabled() {
        "↑/↓ 切换 · 空格 勾选操作或提取流 · ctrl+s 预览命令"
    } else {
        "↑/↓ 切换 · enter 下一项 · ctrl+s 预览命令 · ctrl+n / ctrl+d 增删字幕"
    };
    let mut footer_lines = vec![Line::from(Span::styled(
        fit(&format!("  {hint}"), inner_w),
        Style::default().fg(FAINT),
    ))];
    if app.status.starts_with("× ") {
        footer_lines.push(Line::styled(
            fit(&app.status, inner_w),
            Style::default().fg(ERR),
        ));
    }
    let inner_h = area.height.saturating_sub(2) as usize;
    let pinned = header_lines.len() + footer_lines.len();
    let window = inner_h.saturating_sub(pinned).max(1);
    let focus_at = content
        .iter()
        .position(|(field, _)| *field == Some(draft.field))
        .unwrap_or(0);
    let start = if content.len() <= window {
        0
    } else {
        focus_at
            .saturating_sub(window / 2)
            .min(content.len() - window)
    };
    let end = (start + window).min(content.len());
    let title = if app.edit_id.is_some() {
        "编辑任务"
    } else {
        "新建任务"
    };
    let title = format!("{title}  {}-{} / {}", start + 1, end, content.len());
    let mut lines: Vec<Line> = header_lines;
    lines.extend(content[start..end].iter().map(|(_, line)| line.clone()));
    lines.extend(footer_lines);
    frame.render_widget(
        Paragraph::new(Text::from(lines)).block(panel(&title, true)),
        area,
    );
}

fn render_extract(frame: &mut Frame, app: &App) {
    let area = centered_lines(90, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let block = panel("逐轨提取", true);
    let inner = block.inner(area);
    let width = inner.width;
    let form = &app.extract;
    let mut lines: Vec<_> = FIELD_LABELS
        .iter()
        .zip(form.values())
        .enumerate()
        .map(|(index, (label, value))| field_line(index, form.focus, label, &value, width))
        .collect();
    lines.extend(form.tracks.iter().enumerate().map(|(index, track)| {
        let name = track.path.file_name().unwrap_or_default().to_string_lossy();
        let marker = if form.focus == index + FIELD_LABELS.len() {
            "▶"
        } else {
            " "
        };
        let kind = track.stream.kind.unwrap_or(StreamKind::Other);
        Line::from(fit(
            &format!(
                "{marker} [{}] {name} · #{} {} · {} · {}",
                if track.checked { "×" } else { " " },
                track.stream.index,
                kind.label(),
                track.stream.headline(),
                track.stream.meta_line()
            ),
            width as usize,
        ))
    }));
    let layout = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(2),
    ])
    .split(inner);
    let count = form.tracks.iter().filter(|track| track.checked).count();
    let note = if form.probing() {
        "正在探测…"
    } else {
        form.notes
            .last()
            .map_or("在流清单中按空格选择", String::as_str)
    };
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(fit(
            &format!("已勾选 {count}/{} 条 · {note}", form.tracks.len()),
            width as usize,
        )),
        layout[0],
    );
    let scroll = form
        .focus
        .saturating_sub(layout[1].height.saturating_sub(1) as usize);
    frame.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), layout[1]);
    frame.render_widget(
        Paragraph::new(app.status_line()).wrap(Wrap { trim: true }),
        layout[2],
    );
}

fn render_preview(frame: &mut Frame, app: &App) {
    let Some(task) = &app.pending_task else {
        return;
    };
    let area = centered_lines(92, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let title = if app.edit_id.is_some() {
        "确认更新任务"
    } else {
        "确认入队"
    };
    let block = panel(title, true);
    let layout = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(block.inner(area));
    frame.render_widget(block, area);
    let width = layout[0].width as usize;
    let header = format!(
        "{} · {} 条命令 · {} 条提示",
        task.queue,
        task.commands.len(),
        task.logs.len()
    );
    frame.render_widget(Paragraph::new(fit(&header, width)), layout[0]);
    let (list, detail) = split_panes(layout[1], 40);
    let selected = app.preview_row.unwrap_or(0);
    let mut state = ListState::default().with_selected(Some(selected));
    let items: Vec<_> = task
        .subtasks
        .iter()
        .enumerate()
        .map(|(index, task)| ListItem::new(format!("{:>3} {}", index + 1, task.name)))
        .collect();
    frame.render_stateful_widget(
        List::new(items)
            .block(panel("子任务", true))
            .highlight_symbol("▸ ")
            .highlight_style(Style::default().bg(SELECT_BG)),
        list,
        &mut state,
    );
    let mut lines = Vec::new();
    let room = detail.width.saturating_sub(2);
    if let Some(argv) = task.commands.get(selected) {
        for path in batcher_core::command::input_paths(argv) {
            lines.extend(
                wrap_command(&format!("输入：{}", path.display()), room)
                    .into_iter()
                    .map(Line::from),
            );
        }
        lines.extend(
            wrap_command(&format!("输出：{}", task.outputs[selected]), room)
                .into_iter()
                .map(Line::from),
        );
        if app.preview_expanded {
            lines.push(Line::from(""));
            lines.extend(
                wrap_command(&format_command(argv), room)
                    .into_iter()
                    .map(|line| Line::styled(line, Style::default().fg(WARN))),
            );
        }
    }
    for note in &task.logs {
        lines.extend(
            wrap_command(&format!("提示：{}", note.text), room)
                .into_iter()
                .map(Line::from),
        );
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(detail.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("输入、输出与命令", false)),
        detail,
    );
    let hint = if app.edit_id.is_some() {
        "Ctrl+S/y 更新 · Esc 返回"
    } else {
        "Ctrl+S/y 入队 · s 入队并开始 · Esc 返回"
    };
    frame.render_widget(Paragraph::new(hint), layout[2]);
}

fn render_simple_dialog(frame: &mut Frame, title: &str, text: &str) {
    let area = centered_lines(78, 8, frame.area());
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(panel(title, true)),
        area,
    );
}

fn render_probe(frame: &mut Frame, app: &App) {
    let area = centered_lines(85, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let mut lines = Vec::new();
    match &app.probe {
        Some(Ok(info)) => {
            lines.push(kv("容器", info.format.clone(), width));
            lines.push(kv("时长", info.duration_text(), width));
            lines.push(kv("大小", format_size(info.size), width));
            lines.push(kv("码率", format_bitrate(info.bit_rate), width));
            lines.extend(stream_lines(info, width));
        }
        Some(Err(error)) => lines.push(Line::from(error.clone())),
        None => {}
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(area.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("媒体信息", true)),
        area,
    );
}

fn render_theme(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, THEMES.len() as u16 + 3, frame.area());
    frame.render_widget(Clear, area);
    let items: Vec<_> = THEMES.iter().map(|theme| ListItem::new(*theme)).collect();
    let mut state = ListState::default().with_selected(Some(app.theme));
    frame.render_stateful_widget(
        List::new(items)
            .highlight_symbol("▸ ")
            .highlight_style(Style::default().bg(SELECT_BG))
            .block(panel("主题 · ↑/↓ 预览 · Enter 保存", true)),
        area,
        &mut state,
    );
}
fn render_confirm(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, 5, frame.area());
    frame.render_widget(Clear, area);
    let (kind, title) = app.selected_task().map_or(("任务", ""), |task| {
        match app.row.item().and_then(|index| task.subtasks.get(index)) {
            Some(item) => ("子任务", item.name.as_str()),
            None => ("主任务", task.title.as_str()),
        }
    });
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("确认删除{kind} "), Style::default().fg(TEXT)),
            Span::styled(
                format!("「{}」", fit(title, 24)),
                Style::default().fg(ERR).add_modifier(Modifier::BOLD),
            ),
            Span::styled("？", Style::default().fg(TEXT)),
        ]),
        Line::from(Span::styled(
            "已生成的输出文件不会被删除。",
            Style::default().fg(MUTED),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Enter / y 确认 · n / Esc 取消",
            Style::default().fg(FAINT),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(danger_panel(&format!("删除{kind}")))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_help(frame: &mut Frame, app: &App) {
    let area = centered_lines(86, 26, frame.area());
    frame.render_widget(Clear, area);
    let rows = [
        (
            "n / a",
            "新建批处理，默认使用启动目录；提取音频/字幕先探测再勾选具体轨道",
        ),
        ("E", "逐轨提取；Ctrl+R 探测，空格勾选，Ctrl+A 全选或清空"),
        (
            "Ctrl+S",
            "打开入队预览；y 仅入队，s 入队并开始，Esc 返回修改",
        ),
        ("1 / 2 / p", "任务队列 / 转码预设"),
        ("x / c", "开始等待任务 / 取消当前任务；暂停时 x 中止"),
        (
            "r / s / o",
            "失败后重试 / 跳过 / 确认覆盖一次；主任务 r 重试余下项",
        ),
        ("N / e", "重命名 / 编辑主任务"),
        ("d", "删除主任务或子任务"),
        ("Enter / f", "展开主任务与执行记录 / 定位当前子任务"),
        ("y / i", "复制命令 / 查看源文件的媒体信息"),
        ("Tab", "切换命令与日志焦点；↑/↓ 或滚轮滚动，Esc 返回列表"),
        ("鼠标", "左键选中行，右键查看输出；拖选文字可复制"),
        ("t", "切换主题，实时预览并保存"),
        ("q / Ctrl+C", "退出 / 中止并退出"),
    ];
    let width = area.width.saturating_sub(2);
    let mut lines = Vec::new();
    for (key, text) in rows {
        lines.extend(
            wrap_command(&format!("{} {text}", pad(key, 15)), width)
                .into_iter()
                .map(Line::from),
        );
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(area.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("快捷键 · Esc 返回", true)),
        area,
    );
}
/// 固定行数的居中弹窗：高度按内容给，不随终端高度拉伸。
fn centered_lines(percent_x: u16, lines: u16, area: Rect) -> Rect {
    let height = (lines + 2).min(area.height.saturating_sub(2)).max(3);
    let width = ((area.width as u32 * percent_x as u32) / 100) as u16;
    let width = width.max(20).min(area.width);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}
