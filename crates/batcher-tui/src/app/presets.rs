use batcher_core::command::parse_advance;
use batcher_core::model::Preset;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Mode, new_id};

#[derive(Clone, Debug)]
pub struct PresetDraft {
    pub name: String,
    pub description: String,
    pub args: String,
    pub field: usize,
}

impl PresetDraft {
    fn value_mut(&mut self) -> &mut String {
        match self.field {
            0 => &mut self.name,
            1 => &mut self.description,
            _ => &mut self.args,
        }
    }

    fn from_preset(preset: &Preset) -> Self {
        Self {
            name: preset.name.clone(),
            description: preset.description.clone(),
            args: batcher_core::preset_args(preset),
            field: 0,
        }
    }
}

impl App {
    pub(super) fn move_preset_selection(&mut self, delta: i32) {
        if self.presets.is_empty() {
            self.preset_selected = 0;
            return;
        }
        let len = self.presets.len() as i32;
        let mut next = self.preset_selected as i32 + delta;
        if next < 0 {
            next = len - 1;
        } else if next >= len {
            next = 0;
        }
        self.preset_selected = next as usize;
    }

    pub(super) fn create_preset(&mut self) {
        self.preset_new = Some(Preset::new(new_id("preset"), ""));
        self.preset_draft = PresetDraft {
            name: String::new(),
            description: String::new(),
            args: String::new(),
            field: 0,
        };
        self.mode = Mode::PresetEdit;
    }

    pub(super) fn duplicate_preset(&mut self) {
        let Some(source) = self.presets.get(self.preset_selected).cloned() else {
            return;
        };
        let mut copy = source;
        copy.id = new_id("preset");
        copy.name = format!("{} 副本", copy.name);
        copy.builtin = false;
        self.preset_draft = PresetDraft::from_preset(&copy);
        self.preset_new = Some(copy);
        self.mode = Mode::PresetEdit;
    }

    pub(super) fn open_preset_edit(&mut self) {
        let Some(preset) = self.presets.get(self.preset_selected) else {
            return;
        };
        self.preset_new = None;
        self.preset_draft = PresetDraft::from_preset(preset);
        self.mode = Mode::PresetEdit;
    }

    fn save_preset_edit(&mut self) {
        let args = self.preset_draft.args.trim();
        if args.is_empty() {
            self.status = "FFmpeg 参数不能为空".into();
            self.preset_draft.field = 2;
            return;
        }
        let parsed = match parse_advance(args) {
            Ok(args) => args,
            Err(error) => {
                self.status = error;
                self.preset_draft.field = 2;
                return;
            }
        };
        let mut next = self.presets.clone();
        let mut preset = match &self.preset_new {
            Some(preset) => preset.clone(),
            None => match next.get(self.preset_selected) {
                Some(preset) => preset.clone(),
                None => return,
            },
        };
        if next.iter().any(|other| {
            other.id != preset.id
                && parse_advance(&batcher_core::preset_args(other)).is_ok_and(|args| args == parsed)
        }) {
            self.status = "已存在相同的 FFmpeg 参数".into();
            self.preset_draft.field = 2;
            return;
        }
        if args != batcher_core::preset_args(&preset) {
            preset.command_args = Some(args.into());
        }
        preset.name = self.preset_draft.name.trim().to_owned();
        if preset.name.is_empty() {
            preset.name = args.into();
        }
        preset.description = self.preset_draft.description.trim().to_owned();
        let selected = if self.preset_new.is_some() {
            next.push(preset);
            next.len() - 1
        } else {
            next[self.preset_selected] = preset;
            self.preset_selected
        };
        if self.save_presets(next, selected, "预设已保存") {
            self.preset_new = None;
            self.mode = Mode::Normal;
        }
    }

    pub(super) fn reorder_preset(&mut self, delta: isize) {
        let index = self.preset_selected;
        let target = index
            .saturating_add_signed(delta)
            .min(self.presets.len().saturating_sub(1));
        if target == index {
            return;
        }
        let mut next = self.presets.clone();
        next.swap(index, target);
        self.save_presets(next, target, "顺序已保存");
    }

    fn delete_selected_preset(&mut self) -> bool {
        let mut next = self.presets.clone();
        next.remove(self.preset_selected);
        let selected = self.preset_selected.min(next.len().saturating_sub(1));
        self.save_presets(next, selected, "预设已删除")
    }

    fn save_presets(&mut self, next: Vec<Preset>, selected: usize, message: &str) -> bool {
        match self.store.save_presets(&next) {
            Ok(()) => {
                self.presets = next;
                self.preset_selected = selected;
                self.status = message.into();
                true
            }
            Err(error) => {
                self.status = format!("保存预设失败：{error}");
                false
            }
        }
    }

    pub(super) fn handle_preset_edit_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let draft = &mut self.preset_draft;
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.preset_new = None;
            }
            KeyCode::BackTab | KeyCode::Up => draft.field = draft.field.saturating_sub(1),
            KeyCode::Tab | KeyCode::Down => draft.field = (draft.field + 1) % 3,
            KeyCode::Char('s') if ctrl => self.save_preset_edit(),
            KeyCode::Char('u') if ctrl => draft.value_mut().clear(),
            KeyCode::Enter if draft.field == 2 => self.save_preset_edit(),
            KeyCode::Enter => draft.field += 1,
            KeyCode::Backspace => {
                draft.value_mut().pop();
            }
            KeyCode::Char(ch) if !ctrl => draft.value_mut().push(ch),
            _ => {}
        }
    }

    pub(super) fn handle_confirm_preset_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                if self.delete_selected_preset() {
                    self.mode = Mode::Normal;
                }
            }
            KeyCode::Char('n') | KeyCode::Esc => self.mode = Mode::Normal,
            _ => {}
        }
    }
}
