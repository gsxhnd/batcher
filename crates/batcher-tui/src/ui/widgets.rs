use crate::ui::theme::{
    ACCENT, BAR_BG, BORDER, BORDER_FOCUS, CMD, ERR, FAINT, IDLE, MUTED, OK, RUN, TEXT, WARN,
};
use batcher_core::media::{MediaInfo, StreamKind};
use batcher_core::model::{LogLevel, Status};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// 键值行的键列宽度（显示列）。
const KEY_W: usize = 10;
/// 窄于这个宽度时双栏改成上下堆叠。
const STACK_BELOW: u16 = 90;

/// 显示宽度：中文、全角符号占两列。
pub(in crate::ui) fn dw(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// 右侧补空格到指定显示宽度。
pub(in crate::ui) fn pad(text: &str, width: usize) -> String {
    let used = dw(text);
    if used >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - used))
    }
}

/// 截断到指定显示宽度，超出部分用 `…` 收尾。
pub(in crate::ui) fn fit(text: &str, max: usize) -> String {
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

/// 圆角面板边框。`focused` 时用强调色描边。
pub(in crate::ui) fn panel(title: &str, focused: bool) -> Block<'static> {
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
pub(in crate::ui) fn danger_panel(title: &str) -> Block<'static> {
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
pub(in crate::ui) fn split_panes(area: Rect, list_percent: u16) -> (Rect, Rect) {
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
pub(in crate::ui) fn progress_bar(fraction: f32, width: usize, color: Color) -> Vec<Span<'static>> {
    let fraction = fraction.clamp(0.0, 1.0);
    let filled = ((fraction * width as f32).round() as usize).min(width);
    let empty = width.saturating_sub(filled);
    vec![
        Span::styled("█".repeat(filled), Style::default().fg(color)),
        Span::styled("░".repeat(empty), Style::default().fg(BAR_BG)),
    ]
}

pub(in crate::ui) fn status_color(status: Status) -> Color {
    match status {
        Status::Queued => IDLE,
        Status::Running => RUN,
        Status::Paused => WARN,
        Status::Done => OK,
        Status::Failed => ERR,
        Status::Skipped | Status::Cancelled => MUTED,
    }
}

pub(in crate::ui) fn status_badge(status: Status) -> Span<'static> {
    let label = status.label();
    let color = status_color(status);
    Span::styled(
        format!(" {label} "),
        Style::default().fg(Color::Black).bg(color),
    )
}

pub(in crate::ui) fn level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Info => "INFO",
        LogLevel::Ok => "OK",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERR",
        LogLevel::Command => "CMD",
    }
}

pub(in crate::ui) fn level_color(level: LogLevel) -> Color {
    match level {
        LogLevel::Info => MUTED,
        LogLevel::Ok => OK,
        LogLevel::Warn => WARN,
        LogLevel::Error => ERR,
        LogLevel::Command => CMD,
    }
}

/// 键标签（暗色定宽）。
pub(in crate::ui) fn key_span(key: &str) -> Span<'static> {
    Span::styled(pad(key, KEY_W), Style::default().fg(MUTED))
}

/// 键值行：键名定宽对齐，值按可用宽度截断。
pub(in crate::ui) fn kv(key: &str, value: impl Into<String>, avail: u16) -> Line<'static> {
    let value = value.into();
    let room = (avail as usize).saturating_sub(KEY_W);
    Line::from(vec![
        key_span(key),
        Span::styled(fit(&value, room), Style::default().fg(TEXT)),
    ])
}

/// 把长命令按显示宽度折行，优先在空格处断开。
pub(in crate::ui) fn wrap_command(command: &str, width: u16) -> Vec<String> {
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

pub(in crate::ui) fn stream_lines(info: &MediaInfo, width: u16) -> Vec<Line<'static>> {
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

/// 表单字段行：当前字段带 ▶ 标记和强调色，并显示光标。
pub(in crate::ui) fn field_line(
    index: usize,
    current: usize,
    label: &str,
    value: &str,
    width: u16,
) -> Line<'static> {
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

/// 固定行数的居中弹窗：高度按内容给，不随终端高度拉伸。
pub(in crate::ui) fn centered_lines(percent_x: u16, lines: u16, area: Rect) -> Rect {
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
