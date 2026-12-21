//! TUI 渲染层。
//!
//! 视觉约定：
//! - 一套统一的调色板（[`theme`]），状态色、边框、选中行、键位提示都从这里取；
//! - 所有面板用圆角边框，标题居左并带强调色；
//! - 任务与子任务都带进度条，状态用徽标而不是裸符号；
//! - 底栏固定显示键位提示，键名用反色胶囊；
//! - 所有对齐都按**显示宽度**算（中文占两列），否则键值列会错位；
//! - 宽度小于 90 列时双栏改为上下堆叠，弹窗打开时主界面整体压暗。

mod dialogs;
mod presets;
mod queue;
mod task;
mod theme;
mod widgets;

pub use queue::queue_hit;

use crate::app::{App, Mode, Page};
use batcher_core::model::Status;
use dialogs::{
    render_confirm, render_help, render_preview, render_probe, render_simple_dialog, render_theme,
};
use presets::{render_confirm_preset, render_preset_edit, render_presets};
use queue::render_queue;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use task::{render_extract, render_new_task};
use theme::{
    ACCENT, ACCENT_DIM, BORDER, FAINT, MUTED, RUN, SELECT_BG, STATUS_BG, TEXT, apply_palette,
};
use widgets::{dw, fit};

fn frame_areas(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(area)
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
