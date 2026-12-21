mod app;
mod execution;
mod extract;
mod probe;
mod task_form;
mod ui;

use std::io::{self, Write};
use std::time::Duration;

use base64::Engine;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
    },
    execute,
};
use ratatui::{buffer::Buffer, layout::Position};

use app::{App, Mode, Page};
use batcher_core::store::Store;

/// 启动 ratatui + crossterm TUI。
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open_dir(batcher_core::store::default_data_dir())?;
    let mut app = App::new(store);
    let result = ratatui::run(|terminal| {
        let result = execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)
            .map_err(Box::<dyn std::error::Error>::from)
            .and_then(|()| run_loop(terminal, &mut app));
        let disabled = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
        result?;
        disabled?;
        Ok::<(), Box<dyn std::error::Error>>(())
    });
    let closed = app.close();
    result?;
    closed?;
    Ok(())
}

fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut drag = None;
    loop {
        app.drain_events();
        app.tick();
        if app.should_quit {
            break;
        }
        let frame = terminal.draw(|frame| ui::render(frame, app))?;
        if !event::poll(Duration::from_millis(120))? {
            continue;
        }
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => app.handle_key(key),
            Event::Paste(text)
                if matches!(
                    app.mode,
                    Mode::NewTask | Mode::Extract | Mode::PresetEdit | Mode::Rename
                ) =>
            {
                for ch in text.chars().filter(|ch| !ch.is_control()) {
                    app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
                }
            }
            Event::Mouse(mouse) => {
                let position = Position::new(mouse.column, mouse.row);
                match mouse.kind {
                    MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                        let up = mouse.kind == MouseEventKind::ScrollUp;
                        if app.mode == Mode::Normal && app.page == Page::Queue {
                            app.detail_focus = true;
                            app.scroll_detail(if up { -3 } else { 3 });
                        } else if matches!(
                            app.mode,
                            Mode::Preview | Mode::Probe | Mode::Help | Mode::Extract
                        ) {
                            app.handle_key(KeyEvent::new(
                                if up {
                                    KeyCode::PageUp
                                } else {
                                    KeyCode::PageDown
                                },
                                KeyModifiers::NONE,
                            ));
                        }
                    }
                    MouseEventKind::Down(MouseButton::Left) => drag = Some(position),
                    MouseEventKind::Up(MouseButton::Left) => {
                        if let Some(start) = drag.take() {
                            if start != position && app.mode == Mode::Normal {
                                let text = selected_text(frame.buffer, start, position);
                                if !text.is_empty() {
                                    app.clipboard = Some(text);
                                }
                            } else if app.mode == Mode::Normal && app.page == Page::Queue {
                                let (row, detail) =
                                    ui::queue_hit(frame.area, app, position.x, position.y);
                                if let Some((index, row)) = row {
                                    app.select_row(index, row);
                                    app.detail_focus = false;
                                } else if detail {
                                    app.detail_focus = false;
                                }
                            }
                        }
                    }
                    MouseEventKind::Down(MouseButton::Right)
                        if app.mode == Mode::Normal && app.page == Page::Queue =>
                    {
                        if let (Some((index, row)), _) =
                            ui::queue_hit(frame.area, app, position.x, position.y)
                        {
                            app.select_row(index, row);
                            app.detail_tab = 1;
                            app.detail_focus = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if let Some(text) = app.clipboard.take() {
            let encoded = base64::engine::general_purpose::STANDARD.encode(text);
            let mut stdout = io::stdout().lock();
            write!(stdout, "\x1b]52;c;{encoded}\x07")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn selected_text(buffer: &Buffer, first: Position, last: Position) -> String {
    let area = buffer.area;
    if !area.contains(first) || !area.contains(last) {
        return String::new();
    }
    let (first, last) = if (first.y, first.x) <= (last.y, last.x) {
        (first, last)
    } else {
        (last, first)
    };
    let mut text = String::new();
    for y in first.y..=last.y {
        let from = if y == first.y { first.x } else { area.x };
        let to = if y == last.y {
            last.x
        } else {
            area.right() - 1
        };
        let mut line = String::new();
        let mut x = from;
        while x <= to {
            let symbol = buffer[(x, y)].symbol();
            line.push_str(symbol);
            x += unicode_width::UnicodeWidthStr::width(symbol).max(1) as u16;
        }
        if y != first.y {
            text.push('\n');
        }
        text.push_str(line.trim_end());
    }
    text
}
