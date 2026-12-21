use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Mode, Page};
use crate::execution::ActiveBatch;

impl App {
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.mode {
            Mode::Normal => self.handle_normal_key(key),
            Mode::NewTask => self.handle_new_task_key(key),
            Mode::Extract => self.handle_extract_key(key),
            Mode::PresetEdit => self.handle_preset_edit_key(key),
            Mode::ConfirmDeletePreset => self.handle_confirm_preset_key(key),
            _ => self.handle_dialog_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        if self.page == Page::Presets {
            match key.code {
                KeyCode::Esc => {
                    self.page = Page::Queue;
                    return;
                }
                KeyCode::Down | KeyCode::Char('j') => return self.move_preset_selection(1),
                KeyCode::Up | KeyCode::Char('k') => return self.move_preset_selection(-1),
                KeyCode::Char('J') => return self.reorder_preset(1),
                KeyCode::Char('K') => return self.reorder_preset(-1),
                KeyCode::Char('a') => return self.create_preset(),
                KeyCode::Char('c') => return self.duplicate_preset(),
                KeyCode::Char('e') | KeyCode::Enter => return self.open_preset_edit(),
                KeyCode::Char('d') if !self.presets.is_empty() => {
                    self.mode = Mode::ConfirmDeletePreset;
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Char('q') if self.active.as_ref().is_some_and(ActiveBatch::is_running) => {
                self.mode = Mode::ConfirmQuit
            }
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('1') => self.page = Page::Queue,
            KeyCode::Char('2' | '3' | 'p') => self.page = Page::Presets,
            KeyCode::Char('?') => {
                self.preview_scroll = 0;
                self.mode = Mode::Help;
            }
            KeyCode::Char('n' | 'a') => self.open_new_task(),
            KeyCode::Char('E') => self.open_extract_form(),
            KeyCode::Char('t') => {
                self.theme_before = self.theme;
                self.mode = Mode::Theme;
            }
            _ if self.page == Page::Queue => self.handle_queue_key(key.code),
            _ => {}
        }
    }
}
