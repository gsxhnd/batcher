mod plan;

use batcher_core::media::scan_inputs_with;
use batcher_core::model::Task;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Mode, Page, TaskRow};
use crate::task_form::{Draft, FieldKey, FieldKind};

impl App {
    pub(super) fn handle_new_task_key(&mut self, key: KeyEvent) {
        self.dispatch_new_task_key(key);
        self.sync_new_task_probe();
    }

    fn dispatch_new_task_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.draft.picking {
            match key.code {
                KeyCode::Esc => {
                    self.draft.picking = false;
                }
                KeyCode::Up | KeyCode::Char('k') => self.step_preset(-1),
                KeyCode::Down | KeyCode::Char('j') => self.step_preset(1),
                KeyCode::Enter | KeyCode::Tab => {
                    self.draft.picking = false;
                    let before = self.draft.field;
                    self.draft.next_focus(1);
                    if self.draft.field == before {
                        self.plan_new_task();
                    }
                }
                KeyCode::BackTab => {
                    self.draft.picking = false;
                    self.draft.next_focus(-1);
                }
                KeyCode::Char('s') if ctrl => {
                    self.draft.picking = false;
                    self.plan_new_task();
                }
                KeyCode::Char('n') if ctrl => {
                    self.draft.picking = false;
                    self.draft.add_subtitle_group();
                }
                KeyCode::Char('d') if ctrl => {
                    self.draft.picking = false;
                    self.remove_subtitle_group();
                }
                _ => {}
            }
            return;
        }
        if ctrl {
            match key.code {
                KeyCode::Char('s') => {
                    self.plan_new_task();
                }
                KeyCode::Char('n') => self.draft.add_subtitle_group(),
                KeyCode::Char('d') => self.remove_subtitle_group(),
                KeyCode::Char('u') => self.draft.clear_focused_text(),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.status = "已取消新建任务".into();
            }
            KeyCode::Tab | KeyCode::Down => self.draft.next_focus(1),
            KeyCode::BackTab | KeyCode::Up => self.draft.next_focus(-1),
            KeyCode::Enter => {
                if self.draft.focus().key == FieldKey::Preset {
                    self.draft.picking = true;
                    return;
                }
                let before = self.draft.field;
                self.draft.next_focus(1);
                if self.draft.field == before {
                    self.plan_new_task();
                }
            }
            KeyCode::Backspace => {
                if self.draft.focus().kind() == FieldKind::Text {
                    self.draft.edit_text(None);
                }
            }
            KeyCode::Char(ch) => match self.draft.focus().kind() {
                FieldKind::Bool => {
                    if ch == ' ' {
                        self.draft.toggle_focus();
                    }
                }
                FieldKind::Choice => {}
                FieldKind::Text => self.draft.edit_text(Some(ch)),
            },
            _ => {}
        }
    }

    fn step_preset(&mut self, delta: i32) {
        let choice = self.draft.preset as i32 + delta;
        let max = self.presets.len() as i32;
        if choice < 0 || choice > max {
            return;
        }
        let presets = self.presets.clone();
        self.draft.set_preset_choice(choice as usize, &presets);
    }

    fn remove_subtitle_group(&mut self) {
        if !self.draft.remove_focus_subtitle_group() {
            self.status = "× 把光标移到字幕上再按 ctrl+d".into();
        }
    }

    fn focus_field_key(&mut self, key: FieldKey) {
        if let Some(index) = self.draft.field_index(key, None) {
            self.draft.field = index;
            self.draft.normalize_focus();
        }
    }

    fn new_task_error(&mut self, message: impl Into<String>, key: Option<FieldKey>) -> bool {
        self.status = format!("× {}", message.into());
        if let Some(key) = key {
            self.focus_field_key(key);
        }
        false
    }

    pub fn open_new_task(&mut self) {
        self.edit_id = None;
        self.draft = Draft::for_source(self.startup_dir.to_string_lossy().into_owned());
        if let Ok(inputs) = scan_inputs_with(&self.startup_dir, &self.draft.output, false, "") {
            let mut suffixes = std::collections::BTreeMap::new();
            for path in inputs {
                if let Some(suffix) = path.extension().and_then(|suffix| suffix.to_str()) {
                    *suffixes.entry(suffix.to_ascii_lowercase()).or_insert(0) += 1;
                }
            }
            if let Some((suffix, _)) = suffixes.into_iter().max_by_key(|(_, count)| *count) {
                self.draft.input_format = suffix;
            }
        }
        self.reset_new_task_probe();
        self.mode = Mode::NewTask;
    }

    pub fn preview(&mut self, task: Task, previous: Mode) {
        self.pending_task = Some(task);
        self.preview_scroll = 0;
        self.preview_row = Some(0);
        self.preview_expanded = true;
        self.preview_return = previous;
        self.mode = Mode::Preview;
        self.status = "请核对本批次的输入与命令".into();
    }

    pub(super) fn confirm_preview(&mut self, start: bool) -> bool {
        let Some(task) = &self.pending_task else {
            return false;
        };
        if self.edit_id.is_some() && self.is_active(&task.id) {
            self.status = "此任务已开始执行，不能更新计划".into();
            return false;
        }
        if let Err(error) = self.store.save_task(task) {
            self.status = format!("保存任务失败：{error}");
            return false;
        }
        let Some(task) = self.pending_task.take() else {
            return false;
        };
        let name = task.queue.clone();
        if let Some(index) = self.tasks.iter().position(|old| old.id == task.id) {
            self.scheduled.retain(|id| *id != task.id);
            self.tasks[index] = task;
            self.selected = index;
            self.status = format!("已更新任务「{name}」");
        } else {
            self.tasks.push(task);
            self.selected = self.tasks.len() - 1;
            self.status = format!("已加入队列「{name}」");
        }
        self.edit_id = None;
        self.row = TaskRow::Batch;
        self.detail_scroll = 0;
        self.detail_focus = false;
        self.page = Page::Queue;
        self.mode = Mode::Normal;
        if start {
            self.start_selected();
        }
        true
    }

    pub(super) fn open_edit_task(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        if self.is_active(&task.id) {
            self.status = "执行中或等待处理失败的任务不能编辑".into();
            return;
        }
        let Some(recipe) = task.task_form.as_ref() else {
            self.status = "此任务未保存创建表单，请新建任务".into();
            return;
        };
        let Ok(mut draft) = serde_json::from_value::<Draft>(recipe["draft"].clone()) else {
            self.status = "无法读取此任务的创建表单".into();
            return;
        };
        draft.queue = task.queue.clone();
        draft.field = 0;
        draft.picking = false;
        draft.preset = recipe["preset"]
            .as_str()
            .and_then(|id| self.presets.iter().position(|preset| preset.id == id))
            .map_or(0, |index| index + 1);
        self.edit_id = Some(task.id.clone());
        self.draft = draft;
        self.reset_new_task_probe();
        self.mode = Mode::NewTask;
        self.task_probe.restore_picks = true;
        self.sync_new_task_probe();
    }
}
