use std::path::Path;

use crossterm::event::KeyCode;

use super::{App, Mode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskRow {
    Batch,
    Item(usize),
    Attempt(usize, usize),
}

impl TaskRow {
    pub fn item(self) -> Option<usize> {
        match self {
            Self::Batch => None,
            Self::Item(index) | Self::Attempt(index, _) => Some(index),
        }
    }
}

impl App {
    pub fn task_rows(&self) -> Vec<(usize, TaskRow)> {
        let mut rows = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            rows.push((index, TaskRow::Batch));
            if self.expanded.contains(&task.id) {
                for item in 0..task.subtasks.len() {
                    rows.push((index, TaskRow::Item(item)));
                    if let Some(attempts) = task.attempts.get(item) {
                        rows.extend(
                            (0..attempts.len())
                                .map(|attempt| (index, TaskRow::Attempt(item, attempt))),
                        );
                    }
                }
            }
        }
        rows
    }

    pub fn select_row(&mut self, index: usize, row: TaskRow) {
        self.selected = index;
        self.row = row;
        self.detail_scroll = 0;
    }

    pub fn scroll_detail(&mut self, delta: i16) {
        let delta = if self.detail_tab == 1 { -delta } else { delta };
        self.detail_scroll = self.detail_scroll.saturating_add_signed(delta);
    }

    fn move_row(&mut self, delta: isize) {
        let rows = self.task_rows();
        let here = rows
            .iter()
            .position(|row| *row == (self.selected, self.row))
            .unwrap_or(0);
        let next = here
            .saturating_add_signed(delta)
            .min(rows.len().saturating_sub(1));
        if let Some(&(index, row)) = rows.get(next) {
            self.select_row(index, row);
        }
    }

    pub(super) fn handle_queue_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc if self.detail_focus => self.detail_focus = false,
            KeyCode::Char('c') | KeyCode::Esc => self.cancel_selected(code == KeyCode::Esc),
            KeyCode::Char('x') => self.start_selected(),
            KeyCode::Char('r') => self.retry_selected(),
            KeyCode::Char('s') => self.skip_failed(),
            KeyCode::Char('o') => self.confirm_overwrite(),
            KeyCode::Char('f') => self.follow_running(),
            KeyCode::Char('R')
                if self.active.is_none()
                    && self.scheduled.is_empty()
                    && self.dirty_tasks.is_empty() =>
            {
                self.reload()
            }
            KeyCode::Char('i') => self.open_probe(),
            KeyCode::Char('N') if self.row == TaskRow::Batch && !self.tasks.is_empty() => {
                self.text_input = self.tasks[self.selected].queue.clone();
                self.mode = Mode::Rename;
            }
            KeyCode::Char('e') if self.row == TaskRow::Batch => self.open_edit_task(),
            KeyCode::Char('d') if !self.tasks.is_empty() => self.mode = Mode::ConfirmDelete,
            KeyCode::Char('y') => self.copy_commands(),
            KeyCode::Tab => {
                self.detail_tab = (self.detail_tab + 1) % 2;
                self.detail_focus = true;
                self.detail_scroll = 0;
            }
            KeyCode::Enter => {
                if self.row == TaskRow::Batch
                    && let Some(task) = self.tasks.get(self.selected)
                {
                    let id = task.id.clone();
                    if !self.expanded.remove(&id) {
                        self.expanded.insert(id);
                    }
                } else if self.row != TaskRow::Batch {
                    self.detail_focus = !self.detail_focus;
                }
            }
            KeyCode::Down | KeyCode::Char('j') if self.detail_focus => self.scroll_detail(1),
            KeyCode::Up | KeyCode::Char('k') if self.detail_focus => self.scroll_detail(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_row(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_row(-1),
            KeyCode::PageDown => {
                self.detail_focus = true;
                self.scroll_detail(10);
            }
            KeyCode::PageUp => {
                self.detail_focus = true;
                self.scroll_detail(-10);
            }
            KeyCode::Home if self.detail_focus => {
                self.detail_scroll = if self.detail_tab == 0 { 0 } else { u16::MAX }
            }
            KeyCode::End if self.detail_focus => {
                self.detail_scroll = if self.detail_tab == 0 { u16::MAX } else { 0 }
            }
            _ => {}
        }
    }

    fn open_probe(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let input = self
            .row
            .item()
            .and_then(|index| task.commands.get(index))
            .into_iter()
            .chain(task.commands.first())
            .find_map(|argv| batcher_core::command::input_paths(argv).next())
            .unwrap_or_else(|| Path::new(&task.source));
        self.probe = Some(batcher_core::media::probe(input).map_err(|error| error.to_string()));
        self.preview_scroll = 0;
        self.mode = Mode::Probe;
    }

    fn copy_commands(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let commands = match self.row.item() {
            Some(index) => task.commands.get(index).into_iter().collect::<Vec<_>>(),
            None => task.commands.iter().collect(),
        };
        if !commands.is_empty() {
            self.clipboard = Some(
                commands
                    .iter()
                    .map(|argv| batcher_core::command::format_command(argv))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            self.status = "已发送命令到剪贴板".into();
        }
    }

    pub(super) fn rename_selected(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let name = self.text_input.trim();
        if name.is_empty() {
            self.status = "任务名称不能为空".into();
            return;
        }
        let mut copy = task.clone();
        copy.queue = name.into();
        copy.title = name.into();
        match self.store.save_task(&copy) {
            Ok(()) => {
                self.tasks[self.selected] = copy;
                self.mode = Mode::Normal;
            }
            Err(error) => self.status = format!("保存任务失败：{error}"),
        }
    }
}
