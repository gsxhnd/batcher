use std::path::Path;

use cpui::Ui;

use crate::i18n::tr;
use crate::model::{ExtractDraft, FormSnapshot, TaskDraft};
use crate::tf;
use crate::views::settings::shortcut_list;
use crate::views::sheets::{SheetAction, extract_form, new_task_form};

use super::{
    DELETE_FILE, DELETE_PRESET, DELETE_TASK, EXTRACT_TASK, NEW_TASK, RENAME_TASK, SHORTCUTS, Shell,
};

impl Shell {
    pub fn open_new_task(&mut self, ui: &mut Ui<'_>) {
        let workspace = self.engine.workspace_dir.to_string_lossy().into_owned();
        let output = self
            .engine
            .workspace_dir
            .join("result")
            .to_string_lossy()
            .into_owned();
        self.draft = TaskDraft::new(&workspace, &output);
        if self.page == crate::model::Page::Workspace {
            self.draft.checked_files.extend(
                self.files
                    .iter()
                    .filter(|file| file.selected && !file.product)
                    .map(|file| file.path.clone()),
            );
        }
        self.form_error.clear();
        self.edit_target = None;
        ui.open_dialog(NEW_TASK);
    }

    /// 用工作区里某个文件作为任务源打开新建任务。
    pub fn open_new_task_for(&mut self, ui: &mut Ui<'_>, source: &Path) {
        let output = self
            .engine
            .workspace_dir
            .join("result")
            .to_string_lossy()
            .into_owned();
        self.draft = TaskDraft::new(&source.to_string_lossy(), &output);
        self.form_error.clear();
        self.edit_target = None;
        ui.open_dialog(NEW_TASK);
    }

    pub fn open_extract_task(&mut self, ui: &mut Ui<'_>) {
        let source = (self.page == crate::model::Page::Workspace)
            .then_some(self.ws_cursor)
            .flatten()
            .and_then(|index| self.files.get(index))
            .filter(|file| !file.product)
            .map(|file| file.path.clone())
            .unwrap_or_default();
        self.open_extract_task_for(ui, &source);
    }

    /// 用指定文件作为提取源；路径为空时表单留空等待用户填写。
    pub fn open_extract_task_for(&mut self, ui: &mut Ui<'_>, source: &Path) {
        self.extract = ExtractDraft::new(&source.to_string_lossy());
        self.form_error.clear();
        self.edit_target = None;
        ui.open_dialog(EXTRACT_TASK);
    }

    /// 用任务保存的表单快照重新打开表单；正在执行或没有快照时给出提示。
    pub fn open_edit_task(&mut self, ui: &mut Ui<'_>, task_id: &str) {
        let lang = self.settings.lang;
        if self.engine.is_running(task_id) {
            ui.toast(tr(
                lang,
                "执行中的任务不能修改",
                "A running task cannot be edited",
            ))
            .warning();
            return;
        }
        let Some(snapshot) = self
            .engine
            .task(task_id)
            .and_then(|task| task.task_form.as_ref())
            .and_then(FormSnapshot::from_task_form)
        else {
            ui.toast(tr(
                lang,
                "这个任务没有保存创建表单，无法修改；可以重命名或重新执行",
                "This task has no saved form to edit; rename or run it again instead",
            ))
            .warning();
            return;
        };
        match snapshot {
            FormSnapshot::Task(form) => {
                let preset = self
                    .engine
                    .presets
                    .iter()
                    .position(|preset| preset.id == form.preset)
                    .unwrap_or(0);
                self.draft = form.into_draft(preset);
                ui.open_dialog(NEW_TASK);
            }
            FormSnapshot::Extract(form) => {
                self.extract = form.into_draft();
                ui.open_dialog(EXTRACT_TASK);
            }
        }
        self.edit_target = Some(task_id.to_string());
        self.form_error.clear();
    }

    pub(super) fn overlays(&mut self, ui: &mut Ui<'_>) {
        self.new_task_sheet(ui);
        self.extract_sheet(ui);
        self.rename_dialog(ui);
        self.delete_task_dialog(ui);
        self.delete_preset_dialog(ui);
        self.delete_file_dialog(ui);
        self.shortcuts_dialog(ui);
    }

    fn new_task_sheet(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let auto_start = self.settings.auto_start;
        let editing = self.edit_target.is_some();
        let workspace_dir = self.engine.workspace_dir.clone();
        let preset_opts: Vec<(usize, String)> = self
            .engine
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| (i, p.name.clone()))
            .collect();
        let mut action = SheetAction::None;
        {
            let draft = &mut self.draft;
            let form_error = &self.form_error;
            ui.sheet(NEW_TASK)
                .title(if editing {
                    tr(lang, "修改任务", "Edit Task")
                } else {
                    tr(lang, "新建任务", "New Task")
                })
                .size(480.0)
                .children(|ui| {
                    action = new_task_form(
                        ui,
                        lang,
                        draft,
                        &workspace_dir,
                        &preset_opts,
                        auto_start && !editing,
                        form_error,
                        editing,
                    );
                });
        }
        if ui.dialog_dismissed(NEW_TASK) {
            self.form_error.clear();
            self.edit_target = None;
        }
        match action {
            SheetAction::Cancel => {
                self.form_error.clear();
                self.edit_target = None;
                ui.close_dialog(NEW_TASK);
            }
            SheetAction::Submit => {
                let result = if editing {
                    self.update_from_draft().map(|()| false)
                } else {
                    self.enqueue_from_draft(ui)
                };
                match result {
                    Ok(started) => {
                        self.form_error.clear();
                        self.edit_target = None;
                        ui.close_dialog(NEW_TASK);
                        if editing {
                            ui.toast(tr(lang, "任务已更新", "Task updated")).success();
                        } else if started || !auto_start {
                            ui.toast(if started {
                                tr(lang, "已加入并开始执行", "Added and started")
                            } else {
                                tr(lang, "已加入队列", "Added to queue")
                            })
                            .success();
                        }
                    }
                    Err(error) => {
                        self.form_error = error;
                        ui.request_repaint();
                    }
                }
            }
            SheetAction::None => {}
        }
    }

    fn extract_sheet(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let auto_start = self.settings.auto_start;
        let editing = self.edit_target.is_some();
        let mut action = SheetAction::None;
        {
            let draft = &mut self.extract;
            let form_error = &self.form_error;
            ui.sheet(EXTRACT_TASK)
                .title(if editing {
                    tr(lang, "修改提取任务", "Edit extract task")
                } else {
                    tr(lang, "提取单个文件", "Extract one file")
                })
                .size(440.0)
                .children(|ui| {
                    action = extract_form(
                        ui,
                        lang,
                        draft,
                        &self.engine.workspace_dir,
                        form_error,
                        auto_start && !editing,
                        editing,
                    );
                });
        }
        if ui.dialog_dismissed(EXTRACT_TASK) {
            self.form_error.clear();
            self.edit_target = None;
        }
        match action {
            SheetAction::Cancel => {
                self.form_error.clear();
                self.edit_target = None;
                ui.close_dialog(EXTRACT_TASK);
            }
            SheetAction::Submit => {
                let result = if editing {
                    self.update_extract().map(|()| false)
                } else {
                    self.enqueue_extract(ui)
                };
                match result {
                    Ok(started) => {
                        self.form_error.clear();
                        self.edit_target = None;
                        ui.close_dialog(EXTRACT_TASK);
                        if editing {
                            ui.toast(tr(lang, "任务已更新", "Task updated")).success();
                        } else if started || !auto_start {
                            ui.toast(if started {
                                tr(lang, "已加入并开始执行", "Added and started")
                            } else {
                                tr(lang, "已加入队列", "Added to queue")
                            })
                            .success();
                        }
                    }
                    Err(error) => {
                        self.form_error = error;
                        ui.request_repaint();
                    }
                }
            }
            SheetAction::None => {}
        }
    }

    fn rename_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.rename_target.is_none() {
            return;
        }
        let lang = self.settings.lang;
        let mut save = false;
        let mut cancel = false;
        {
            let text = &mut self.rename_text;
            let title = tr(lang, "重命名任务", "Rename Task");
            let prompt = tr(lang, "输入新的任务名称", "Enter a new task name");
            let empty_label = tr(lang, "任务名称不能为空", "Task name cannot be empty");
            let cancel_label = tr(lang, "取消", "Cancel");
            let save_label = tr(lang, "保存", "Save");
            ui.dialog(RENAME_TASK).title(title).children(|ui| {
                let t = ui.theme();
                ui.column().w_fill().gap(12).children(|ui| {
                    ui.text(prompt).text_sm().muted();
                    if ui.text_input(text).autofocus().w_fill().submitted() {
                        save = true;
                    }
                    let empty = text.trim().is_empty();
                    if empty {
                        ui.text(empty_label).text_sm().text_color(t.danger);
                    }
                    ui.row().w_fill().justify_end().gap(8).children(|ui| {
                        if ui.button(cancel_label).outline().clicked() {
                            cancel = true;
                        }
                        if ui.button(save_label).primary().disabled(empty).clicked() {
                            save = true;
                        }
                    });
                });
            });
        }
        if cancel {
            ui.close_dialog(RENAME_TASK);
            self.rename_target = None;
        }
        if ui.dialog_dismissed(RENAME_TASK) {
            self.rename_target = None;
        }
        if save {
            if let Some(id) = self.rename_target.clone() {
                let name = self.rename_text.trim().to_string();
                match self.engine.rename(&id, &name) {
                    Ok(()) => {
                        ui.toast(tr(lang, "已重命名任务", "Task renamed")).success();
                    }
                    Err(error) => {
                        ui.toast(error).danger();
                    }
                }
            }
            ui.close_dialog(RENAME_TASK);
            self.rename_target = None;
        }
    }

    fn delete_task_dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(id) = self.delete_target.clone() else {
            return;
        };
        let lang = self.settings.lang;
        let title = self
            .engine
            .task(&id)
            .map(|task| task.title.clone())
            .unwrap_or_else(|| tr(lang, "任务", "Task").to_string());
        let confirmed = ui
            .alert_dialog(
                DELETE_TASK,
                tf!(lang, "删除任务「{title}」？", "Delete task “{title}”?"),
            )
            .description(tr(
                lang,
                "任务记录和子任务进度会从列表与数据库中移除；已经生成的输出文件不会被删除。",
                "The task record and subtask progress are removed from the list and database; generated output files are kept.",
            ))
            .cancel(tr(lang, "取消", "Cancel"))
            .confirm(tr(lang, "删除", "Delete"))
            .danger()
            .confirmed();
        if confirmed {
            self.delete_target = None;
            match self.engine.delete(&id) {
                Ok(()) => {
                    if self.selected_task >= self.engine.tasks.len() {
                        self.selected_task = self.engine.tasks.len().saturating_sub(1);
                    }
                    ui.toast(tr(lang, "任务已删除", "Task deleted")).success();
                }
                Err(error) => {
                    ui.toast(error).danger();
                }
            }
        } else if ui.dialog_dismissed(DELETE_TASK) {
            self.delete_target = None;
        }
    }

    fn delete_preset_dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(index) = self.delete_preset_target else {
            return;
        };
        let lang = self.settings.lang;
        let name = self
            .engine
            .presets
            .get(index)
            .map(|preset| preset.name.clone())
            .unwrap_or_else(|| tr(lang, "预设", "Preset").to_string());
        let confirmed = ui
            .alert_dialog(
                DELETE_PRESET,
                tf!(lang, "删除预设「{name}」？", "Delete preset “{name}”?"),
            )
            .description(tr(
                lang,
                "仅删除这条预设配置；使用该预设的历史任务记录不受影响。",
                "Only this preset is removed; historical task records are unaffected.",
            ))
            .cancel(tr(lang, "取消", "Cancel"))
            .confirm(tr(lang, "删除", "Delete"))
            .danger()
            .confirmed();
        if confirmed {
            self.delete_preset_target = None;
            if index < self.engine.presets.len() {
                self.engine.presets.remove(index);
                if self.selected_preset > index {
                    self.selected_preset -= 1;
                }
                if self.selected_preset >= self.engine.presets.len() {
                    self.selected_preset = self.engine.presets.len().saturating_sub(1);
                }
                if let Err(error) = self.engine.save_presets() {
                    ui.toast(error).danger();
                } else {
                    ui.toast(tr(lang, "预设已删除", "Preset deleted")).success();
                }
            }
        } else if ui.dialog_dismissed(DELETE_PRESET) {
            self.delete_preset_target = None;
        }
    }

    fn delete_file_dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(path) = self.ws_delete_target.clone() else {
            return;
        };
        let lang = self.settings.lang;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let confirmed = ui
            .alert_dialog(
                DELETE_FILE,
                tf!(lang, "删除文件「{name}」？", "Delete file “{name}”?"),
            )
            .description(tr(
                lang,
                "文件会从磁盘上删除，无法恢复。",
                "The file is removed from disk and cannot be recovered.",
            ))
            .cancel(tr(lang, "取消", "Cancel"))
            .confirm(tr(lang, "删除", "Delete"))
            .danger()
            .confirmed();
        if confirmed {
            self.ws_delete_target = None;
            match self.engine.delete_workspace_file(&path) {
                Ok(()) => {
                    self.sync_files();
                    ui.toast(tf!(lang, "已删除「{name}」", "Deleted “{name}”"))
                        .success();
                }
                Err(error) => {
                    ui.toast(error).danger();
                }
            }
        } else if ui.dialog_dismissed(DELETE_FILE) {
            self.ws_delete_target = None;
        }
    }

    fn shortcuts_dialog(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let mut close = false;
        let title = tr(lang, "键盘快捷键", "Keyboard Shortcuts");
        ui.dialog(SHORTCUTS).title(title).children(|ui| {
            ui.column().w(440.0).gap(4).children(|ui| {
                shortcut_list(ui, lang);
                ui.row().w_fill().justify_end().pt(8).children(|ui| {
                    if ui
                        .button(tr(lang, "关闭", "Close"))
                        .primary()
                        .small()
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        });
        if close {
            ui.close_dialog(SHORTCUTS);
        }
    }
}
