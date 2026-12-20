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
use batcher_core::model::{LogLevel, Status, Task};

use crate::app::{App, Draft, FieldKey, Mode, Page, relative_name};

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

/// 左侧补空格到指定显示宽度（右对齐）。
fn pad_left(text: &str, width: usize) -> String {
    let used = dw(text);
    if used >= width {
        text.to_string()
    } else {
        format!("{}{text}", " ".repeat(width - used))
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

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, app, chunks[0]);
    match app.page {
        Page::Queue => render_queue(frame, app, chunks[1]),
        Page::Workspace => render_workspace(frame, app, chunks[1]),
        Page::Presets => render_presets(frame, app, chunks[1]),
    }
    render_status(frame, app, chunks[2]);

    if app.mode == Mode::Normal {
        return;
    }
    // 弹窗打开时把主界面压暗，焦点落在弹窗上。
    frame
        .buffer_mut()
        .set_style(area, Style::default().add_modifier(Modifier::DIM));
    match app.mode {
        Mode::NewTask => render_new_task(frame, app),
        Mode::Extract => render_extract(frame, app),
        Mode::PresetEdit => render_preset_edit(frame, app),
        Mode::ConfirmDelete => render_confirm(frame, app),
        Mode::ConfirmDeletePreset => render_confirm_preset(frame, app),
        Mode::Help => render_help(frame),
        Mode::Normal => {}
    }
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
    }
}

fn status_badge(status: Status) -> Span<'static> {
    let (label, color) = match status {
        Status::Queued => ("等待", IDLE),
        Status::Running => ("执行", RUN),
        Status::Paused => ("暂停", WARN),
        Status::Done => ("完成", OK),
        Status::Failed => ("失败", ERR),
    };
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
        ("2", "文件工作区", Page::Workspace),
        ("3", "转码预设", Page::Presets),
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

fn render_queue(frame: &mut Frame, app: &App, area: Rect) {
    let (list_area, detail_area) = split_panes(area, 40);

    // 列表行：状态符 + 标题 + 进度条 + 百分比，标题按剩余宽度截断。
    let inner = list_area.width.saturating_sub(2) as usize;
    let bar_width = if inner >= 34 { 10 } else { 6 };
    let fixed = 2 + bar_width + 5 + 1;
    let title_room = inner.saturating_sub(fixed).max(4);
    let items: Vec<ListItem> = app
        .tasks
        .iter()
        .map(|task| {
            let color = status_color(task.status);
            let mut spans = vec![
                Span::styled(
                    format!("{} ", task.status.marker()),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(fit(&task.title, title_room), Style::default().fg(TEXT)),
                Span::raw(" "),
            ];
            spans.extend(progress_bar(task.progress(), bar_width, color));
            spans.push(Span::styled(
                format!(" {:>3.0}%", task.progress() * 100.0),
                Style::default().fg(MUTED),
            ));
            ListItem::new(Line::from(spans))
        })
        .collect();
    let list = List::new(items)
        .block(panel(&format!("任务列表 · {} 个", app.tasks.len()), false))
        .highlight_style(Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD))
        .highlight_symbol("▎");
    let mut state = ListState::default();
    if !app.tasks.is_empty() {
        state.select(Some(app.selected.min(app.tasks.len() - 1)));
        frame.render_stateful_widget(list, list_area, &mut state);
    } else {
        // 空列表里 List 什么都不画，面板会是一片空白；给一段引导语。
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "  队列是空的",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled("  按 n 新建任务", Style::default().fg(MUTED))),
            Line::from(Span::styled(
                "  按 2 到文件工作区挑视频",
                Style::default().fg(MUTED),
            )),
        ])
        .block(panel("任务列表 · 0 个", false));
        frame.render_widget(empty, list_area);
    }

    let title = match app.detail_tab {
        0 => "命令",
        1 => "运行日志",
        _ => "子任务",
    };
    let detail_inner = detail_area.width.saturating_sub(2);
    let detail = match app.selected_task() {
        Some(task) => task_detail_lines(task, app.detail_tab, detail_inner),
        None => vec![
            Line::from(""),
            Line::from(Span::styled(
                "  还没有任务",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "  按 n 新建任务，或在文件工作区里选择视频后创建。",
                Style::default().fg(MUTED),
            )),
        ],
    };
    frame.render_widget(
        Paragraph::new(detail)
            .block(panel(title, true))
            .wrap(Wrap { trim: false }),
        detail_area,
    );
}

fn task_detail_lines(task: &Task, detail_tab: usize, width: u16) -> Vec<Line<'static>> {
    let color = status_color(task.status);
    let title_room = (width as usize).saturating_sub(KEY_W + 6);
    let mut lines = vec![
        Line::from(vec![
            key_span("任务"),
            Span::styled(
                fit(&task.title, title_room),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            status_badge(task.status),
        ]),
        Line::from(vec![
            key_span("进度"),
            Span::styled(
                format!("{:.0}%  ", task.progress() * 100.0),
                Style::default().fg(color),
            ),
            Span::styled(format!("耗时 {}", task.elapsed), Style::default().fg(MUTED)),
        ]),
        Line::from({
            let mut spans = vec![key_span("")];
            spans.extend(progress_bar(task.progress(), 24, color));
            spans
        }),
        kv("队列", task.queue.clone(), width),
        kv("输出", task.output.clone(), width),
        kv("速度", task.speed.clone(), width),
        kv(
            "子任务",
            format!("{} / {} 完成", task.done(), task.total()),
            width,
        ),
        Line::from(""),
    ];
    match detail_tab {
        0 => {
            lines.push(Line::from(Span::styled(
                "当前命令",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )));
            if task.command.is_empty() {
                lines.push(Line::from(Span::styled(
                    "这个任务没有命令",
                    Style::default().fg(MUTED),
                )));
            } else {
                for chunk in wrap_command(&format_command(&task.command), width.saturating_sub(1)) {
                    lines.push(Line::from(Span::styled(chunk, Style::default().fg(WARN))));
                }
            }
        }
        1 => {
            if task.logs.is_empty() {
                lines.push(Line::from(Span::styled(
                    "暂无日志",
                    Style::default().fg(MUTED),
                )));
            }
            let text_room = (width as usize).saturating_sub(14);
            for log in &task.logs {
                lines.push(Line::from(vec![
                    Span::styled(format!("{} ", log.time), Style::default().fg(FAINT)),
                    Span::styled(
                        format!("{:<5}", level_label(log.level)),
                        Style::default()
                            .fg(level_color(log.level))
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(fit(&log.text, text_room), Style::default().fg(TEXT)),
                ]));
            }
        }
        _ => {
            if task.subtasks.is_empty() {
                lines.push(Line::from(Span::styled(
                    "这个任务没有子任务",
                    Style::default().fg(MUTED),
                )));
            }
            let name_room = (width as usize).saturating_sub(2 + 12 + 5 + 10).max(6);
            for sub in &task.subtasks {
                let color = status_color(sub.status);
                let mut spans = vec![
                    Span::styled(
                        format!("{} ", sub.status.marker()),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(fit(&sub.name, name_room), Style::default().fg(TEXT)),
                    Span::raw(" "),
                ];
                spans.extend(progress_bar(sub.fraction(), 12, color));
                spans.push(Span::styled(
                    format!(" {:>3.0}%", sub.fraction() * 100.0),
                    Style::default().fg(MUTED),
                ));
                if sub.duration != "—" && !sub.duration.is_empty() {
                    spans.push(Span::styled(
                        format!("  {}", sub.duration),
                        Style::default().fg(FAINT),
                    ));
                }
                lines.push(Line::from(spans));
            }
        }
    }
    lines
}

/// 把长命令按显示宽度折行，优先在空格处断开。
fn wrap_command(command: &str, width: u16) -> Vec<String> {
    let width = width.max(20) as usize;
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
}

fn render_workspace(frame: &mut Frame, app: &App, area: Rect) {
    let (list_area, info_area) = split_panes(area, 55);

    // 列表行：类别符 + 文件名 + 右对齐大小 + 产物标记。
    let inner = list_area.width.saturating_sub(2) as usize;
    let show_size = inner >= 34;
    let size_w = if show_size { 10 } else { 0 };
    let name_room = inner.saturating_sub(2 + size_w + 6).max(6);
    let items: Vec<ListItem> = app
        .workspace_files
        .iter()
        .map(|path| {
            let product = app.is_product(path);
            let mut spans = vec![
                Span::styled(
                    if product { "◆ " } else { "▶ " },
                    Style::default().fg(if product { WARN } else { FAINT }),
                ),
                Span::styled(
                    fit(&relative_name(path), name_room),
                    Style::default().fg(if product { MUTED } else { TEXT }),
                ),
            ];
            if show_size {
                let size = app
                    .file_size(path)
                    .map(|bytes| format_size(Some(bytes)))
                    .unwrap_or_else(|| "—".into());
                spans.push(Span::styled(
                    pad_left(&size, size_w),
                    Style::default().fg(FAINT),
                ));
            }
            spans.push(Span::styled(
                if product { " 产物" } else { "" },
                Style::default().fg(WARN),
            ));
            ListItem::new(Line::from(spans))
        })
        .collect();
    let list = List::new(items)
        .block(panel(
            &format!(
                "工作区 · {} · {} 个文件",
                fit(
                    &app.workspace_root_display(),
                    (inner as usize).saturating_sub(18).max(8)
                ),
                app.workspace_files.len()
            ),
            false,
        ))
        .highlight_style(Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD))
        .highlight_symbol("▎");
    let mut state = ListState::default();
    if !app.workspace_files.is_empty() {
        state.select(Some(
            app.workspace_selected.min(app.workspace_files.len() - 1),
        ));
        frame.render_stateful_widget(list, list_area, &mut state);
    } else {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  这个目录里没有视频",
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled("  按 r 重新扫描", Style::default().fg(MUTED))),
            ])
            .block(panel(
                &format!("工作区 · {}", app.workspace_root_display()),
                false,
            )),
            list_area,
        );
    }

    let width = info_area.width.saturating_sub(2);
    let mut lines = vec![];
    if let Some(path) = app.workspace_files.get(app.workspace_selected) {
        let product = app.is_product(path);
        lines.push(Line::from(vec![
            Span::styled(
                if product { "◆ " } else { "▶ " },
                Style::default().fg(if product { WARN } else { ACCENT }),
            ),
            Span::styled(
                fit(&relative_name(path), (width as usize).saturating_sub(4)),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            fit(&path.to_string_lossy(), (width as usize).saturating_sub(2)),
            Style::default().fg(FAINT),
        )));
        if product {
            lines.push(Line::from(Span::styled(
                "产物：只能查看，不能作为任务源",
                Style::default().fg(WARN),
            )));
        }
        lines.push(Line::from(""));
        match (&app.workspace_info, &app.workspace_probe_error) {
            (Some(info), _) => {
                lines.push(kv("时长", info.duration_text(), width));
                lines.push(kv(
                    "分辨率",
                    info.resolution().unwrap_or_else(|| "未知".into()),
                    width,
                ));
                lines.push(kv(
                    "视频编码",
                    info.video_codec
                        .clone()
                        .unwrap_or_else(|| "无视频流".into()),
                    width,
                ));
                lines.push(kv(
                    "音频编码",
                    info.audio_codec
                        .clone()
                        .unwrap_or_else(|| "无音频流".into()),
                    width,
                ));
                lines.push(kv("字幕流", format!("{} 条", info.subtitle_count), width));
                lines.push(kv("总码率", format_bitrate(info.bit_rate), width));
                lines.push(kv("大小", format_size(info.size), width));
                lines.extend(stream_lines(info, width));
            }
            (None, Some(error)) => {
                lines.push(Line::from(Span::styled(
                    fit(&format!("探测失败: {error}"), width as usize),
                    Style::default().fg(ERR),
                )));
            }
            (None, None) => {
                lines.push(Line::from(Span::styled(
                    "按 Enter 探测媒体信息",
                    Style::default().fg(MUTED),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "e 创建提取任务 · n 新建转码任务",
            Style::default().fg(FAINT),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "工作区没有发现视频文件。",
            Style::default().fg(MUTED),
        )));
        lines.push(Line::from(Span::styled(
            "按 r 重新扫描。",
            Style::default().fg(MUTED),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("文件信息", true))
            .wrap(Wrap { trim: true }),
        info_area,
    );
}

/// 流清单：树形连接线 + 编码标题 + 规格行 + 元数据行。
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
        lines.push(kv("编码器", preset.codec.clone(), width));
        lines.push(kv("CRF", format!("{:.0}", preset.crf), width));
        lines.push(kv("速度", preset.speed.clone(), width));
        lines.push(kv("分辨率", preset.resolution.clone(), width));
        lines.push(kv("音频", preset.audio.clone(), width));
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
            "a 新建  c 复制  e 编辑  d 删除自定义",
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
    let area = centered_lines(64, 5, frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let fields = [
        ("预设名称", app.preset_draft.name.as_str()),
        ("说明", app.preset_draft.description.as_str()),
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
        "Tab 切换字段 · Enter 保存 · Esc 取消",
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
        fit(&app.status_line(), room),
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

fn field_index(draft: &Draft, key: FieldKey) -> usize {
    draft
        .field_list()
        .iter()
        .position(|field| field.key == key)
        .unwrap_or(0)
}

fn subtitle_field_index(group: usize, offset: usize) -> usize {
    crate::task_form::FIXED_FIELD_COUNT + group * 4 + offset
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
        FieldKey::OpConvert => "重新编码，可选用预设或手写参数",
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
        "先勾选要做的事，路径、预设和字幕都在这一页".to_string()
    } else {
        let mut summary = format!("这次会做：{}", parts.join("、"));
        if draft.add_subtitle {
            summary.push_str(&format!("，{} 组字幕", draft.groups.len()));
        }
        summary
    };
    if draft.remove_extracted && (draft.extract_audio || draft.extract_subtitle) {
        summary.push_str("；并在输出目录额外生成去掉该轨道的视频，原视频不动");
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
        let idx = field_index(draft, key);
        let field = draft.field_list()[idx];
        content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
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
        let idx = field_index(draft, key);
        let field = draft.field_list()[idx];
        content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
    }

    let transcode_note = if draft.convert {
        "enter 展开预设列表，也可以直接改高级参数"
    } else {
        "未勾选转码时，这里的参数不会写入命令"
    };
    add_head(&mut content, "转码", transcode_note);
    for key in [FieldKey::Preset, FieldKey::Advance] {
        let idx = field_index(draft, key);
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
        if key == FieldKey::Preset {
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
        let idx = field_index(draft, FieldKey::FontsPath);
        let field = draft.field_list()[idx];
        content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
    }

    if draft.extract_audio || draft.extract_subtitle {
        add_head(
            &mut content,
            "提取",
            "只做流复制，不重编码；后缀要能装下原编码，否则该子任务会失败",
        );
        if draft.extract_audio {
            let idx = field_index(draft, FieldKey::ExtractAudioFormat);
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
        if draft.extract_subtitle {
            let idx = field_index(draft, FieldKey::ExtractSubFormat);
            let field = draft.field_list()[idx];
            content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
        }
        let idx = field_index(draft, FieldKey::RemoveExtracted);
        let field = draft.field_list()[idx];
        content.push((Some(idx), task_field_line(draft, idx, field, inner_w)));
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
            let suffix_idx = subtitle_field_index(group_idx, 0);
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
                    Some(suffix_idx),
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
            for offset in 0..4 {
                let idx = subtitle_field_index(group_idx, offset);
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
    } else {
        "↑/↓ 切换 · enter 下一项 · ctrl+s 确认创建 · ctrl+n / ctrl+d 增删字幕"
    };
    let footer_lines = vec![Line::from(Span::styled(
        fit(&format!("  {hint}"), inner_w),
        Style::default().fg(FAINT),
    ))];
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
    let title = if content.len() > window {
        format!("新建任务  {}-{} / {}", start + 1, end, content.len())
    } else {
        "新建任务".to_string()
    };
    let mut lines: Vec<Line> = header_lines;
    lines.extend(content[start..end].iter().map(|(_, line)| line.clone()));
    lines.extend(footer_lines);
    frame.render_widget(
        Paragraph::new(Text::from(lines)).block(panel(&title, true)),
        area,
    );
}

fn render_extract(frame: &mut Frame, app: &App) {
    let area = centered_lines(68, 6, frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let fields = [
        ("源文件", app.extract.source.as_str()),
        ("输出文件", app.extract.output.as_str()),
    ];
    let mut lines = vec![Line::from(Span::styled(
        "只重新封装视频/音频/字幕流，不重新编码。",
        Style::default().fg(MUTED),
    ))];
    lines.push(Line::from(""));
    for (index, (label, value)) in fields.iter().enumerate() {
        lines.push(field_line(index, app.extract.field, label, value, width));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab 切换字段 · Enter 创建 · Esc 取消",
        Style::default().fg(FAINT),
    )));
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("提取任务", true))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_confirm(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, 5, frame.area());
    frame.render_widget(Clear, area);
    let title = app
        .selected_task()
        .map(|task| task.title.clone())
        .unwrap_or_else(|| "任务".into());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("确认删除任务 ", Style::default().fg(TEXT)),
            Span::styled(
                format!("「{}」", fit(&title, 24)),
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
            .block(danger_panel("删除任务"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_help(frame: &mut Frame) {
    let area = centered_lines(64, 23, frame.area());
    frame.render_widget(Clear, area);
    let section = |title: &str| {
        Line::from(Span::styled(
            title.to_string(),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ))
    };
    let row = |key: &str, desc: &str| {
        Line::from(vec![
            Span::styled(format!("  {}", pad(key, 12)), Style::default().fg(WARN)),
            Span::styled(desc.to_string(), Style::default().fg(TEXT)),
        ])
    };
    let lines = vec![
        section("通用"),
        row("1 / 2 / 3", "切换页面"),
        row("n", "新建任务"),
        row("e", "提取任务（工作区）"),
        row("Ctrl+S", "新建任务时确认创建"),
        row("Ctrl+N / Ctrl+D", "新建任务时增删字幕组"),
        row("r", "从数据库重新加载"),
        row("q / Ctrl+C", "退出"),
        Line::from(""),
        section("任务队列"),
        row("j / k", "上下选择任务"),
        row("x", "开始选中任务"),
        row("p", "暂停选中任务"),
        row("d", "删除选中任务"),
        row("Tab", "切换命令 / 日志 / 子任务"),
        Line::from(""),
        section("预设"),
        row("a", "新建预设"),
        row("c", "复制当前预设"),
        row("e", "编辑预设"),
        row("d", "删除自定义预设"),
        Line::from(""),
        Line::from(Span::styled(
            "  Esc / Enter 关闭",
            Style::default().fg(FAINT),
        )),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("快捷键", true))
            .wrap(Wrap { trim: true }),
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
