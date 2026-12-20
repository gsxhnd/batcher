mod app;
mod task_form;
mod ui;

use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};

use app::App;
use batcher_core::store::Store;

/// 启动 ratatui + crossterm TUI。
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open_dir(batcher_core::store::default_data_dir())?;
    let mut app = App::new(store);
    ratatui::run(|terminal| run_loop(terminal, &mut app))?;
    app.close();
    Ok(())
}

fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        app.tick();
        terminal.draw(|frame| ui::render(frame, app))?;
        app.drain_events();
        if app.should_quit {
            break;
        }
        if event::poll(Duration::from_millis(120))? {
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                app.handle_key(key);
            }
        }
    }
    Ok(())
}
