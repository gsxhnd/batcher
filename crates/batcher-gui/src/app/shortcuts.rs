use cpui::{Shortcut, Ui};

use crate::model::Page;

use crate::i18n::tr;
use crate::settings::ThemeMode;

use super::{
    DELETE_FILE, DELETE_PRESET, DELETE_TASK, EXTRACT_TASK, NEW_TASK, RENAME_TASK, SHORTCUTS, Shell,
};

impl Shell {
    pub(super) fn shortcuts(&mut self, ui: &mut Ui<'_>) {
        let modal = ui.is_dialog_open(NEW_TASK)
            || ui.is_dialog_open(EXTRACT_TASK)
            || ui.is_dialog_open(RENAME_TASK)
            || ui.is_dialog_open(DELETE_TASK)
            || ui.is_dialog_open(DELETE_PRESET)
            || ui.is_dialog_open(DELETE_FILE)
            || ui.is_dialog_open(SHORTCUTS);
        if modal {
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('1')) {
            self.page = Page::Queue;
        }
        if ui.shortcut_pressed(Shortcut::command('2')) {
            self.page = Page::Workspace;
        }
        if ui.shortcut_pressed(Shortcut::command('3')) {
            self.page = Page::Presets;
        }
        if ui.shortcut_pressed(Shortcut::command('4')) {
            self.open_settings();
        }
        if ui.shortcut_pressed(Shortcut::command('n')) {
            self.open_new_task(ui);
        }
        if ui.shortcut_pressed(Shortcut::command('e')) {
            self.open_extract_task(ui);
        }
        if ui.shortcut_pressed(Shortcut::command('r')) {
            self.refresh();
            ui.toast(tr(self.settings.lang, "已刷新", "Refreshed"))
                .success();
        }
        if ui.shortcut_pressed(Shortcut::command(',')) {
            self.open_settings();
        }
        if ui.shortcut_pressed(Shortcut::command('/')) {
            ui.open_dialog(SHORTCUTS);
        }
        if ui.shortcut_pressed(Shortcut::command('l').shift()) {
            let dark = ui.theme().is_dark();
            self.settings.theme_mode = if dark {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            };
            self.settings_dirty = true;
            ui.request_repaint();
        }
        if ui.shortcut_pressed(Shortcut::command('q')) {
            ui.quit();
        }
    }
}
