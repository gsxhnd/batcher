use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Mode, THEMES};

impl App {
    pub(super) fn handle_dialog_key(&mut self, key: KeyEvent) {
        let code = key.code;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let confirmed = matches!(code, KeyCode::Enter | KeyCode::Char('y'));
        match (self.mode, code) {
            (Mode::Preview, KeyCode::Esc | KeyCode::Char('n')) => {
                self.pending_task = None;
                self.mode = self.preview_return;
            }
            (Mode::Preview, KeyCode::Char('y')) | (Mode::Preview, KeyCode::Char('s'))
                if ctrl || code == KeyCode::Char('y') =>
            {
                self.confirm_preview(false);
            }
            (Mode::Preview, KeyCode::Char('s')) if self.edit_id.is_none() => {
                self.confirm_preview(true);
            }
            (Mode::Preview, KeyCode::Up | KeyCode::Char('k')) => self.move_preview(-1),
            (Mode::Preview, KeyCode::Down | KeyCode::Char('j')) => self.move_preview(1),
            (Mode::Preview, KeyCode::Enter) => self.preview_expanded = !self.preview_expanded,
            (Mode::ConfirmDelete, _) if confirmed => {
                self.delete_selected();
                self.mode = Mode::Normal;
            }
            (Mode::ConfirmOverwrite, _) if confirmed => {
                self.mode = Mode::Normal;
                self.retry_failed(true);
            }
            (Mode::ConfirmQuit, _) if confirmed => self.should_quit = true,
            (Mode::Rename, KeyCode::Enter) | (Mode::Rename, KeyCode::Char('s'))
                if ctrl || code == KeyCode::Enter =>
            {
                self.rename_selected()
            }
            (Mode::Rename, KeyCode::Backspace) => {
                self.text_input.pop();
            }
            (Mode::Rename, KeyCode::Char('u')) if ctrl => self.text_input.clear(),
            (Mode::Rename, KeyCode::Char(ch)) if !ctrl => self.text_input.push(ch),
            (Mode::Theme, KeyCode::Up | KeyCode::Char('k')) => {
                self.theme = (self.theme + THEMES.len() - 1) % THEMES.len()
            }
            (Mode::Theme, KeyCode::Down | KeyCode::Char('j')) => {
                self.theme = (self.theme + 1) % THEMES.len()
            }
            (Mode::Theme, KeyCode::Enter) => {
                match self.store.set_meta("tuiTheme", &self.theme.to_string()) {
                    Ok(()) => self.mode = Mode::Normal,
                    Err(error) => self.status = format!("保存主题失败：{error}"),
                }
            }
            (Mode::Theme, KeyCode::Esc) => {
                self.theme = self.theme_before;
                self.mode = Mode::Normal;
            }
            (Mode::Help | Mode::Probe, KeyCode::Up | KeyCode::Char('k')) => {
                self.preview_scroll = self.preview_scroll.saturating_sub(1)
            }
            (Mode::Help | Mode::Probe, KeyCode::Down | KeyCode::Char('j')) => {
                self.preview_scroll = self.preview_scroll.saturating_add(1)
            }
            (Mode::Help | Mode::Probe | Mode::Preview, KeyCode::PageUp) => {
                self.preview_scroll = self.preview_scroll.saturating_sub(10)
            }
            (Mode::Help | Mode::Probe | Mode::Preview, KeyCode::PageDown) => {
                self.preview_scroll = self.preview_scroll.saturating_add(10)
            }
            (Mode::Help | Mode::Probe, KeyCode::Enter | KeyCode::Char('?')) => {
                self.mode = Mode::Normal
            }
            (_, KeyCode::Esc)
            | (
                Mode::ConfirmDelete | Mode::ConfirmOverwrite | Mode::ConfirmQuit,
                KeyCode::Char('n'),
            ) => self.mode = Mode::Normal,
            _ => {}
        }
    }

    fn move_preview(&mut self, delta: isize) {
        if let Some(task) = &self.pending_task {
            self.preview_row = Some(
                self.preview_row
                    .unwrap_or(0)
                    .saturating_add_signed(delta)
                    .min(task.commands.len().saturating_sub(1)),
            );
            self.preview_scroll = 0;
        }
    }
}
