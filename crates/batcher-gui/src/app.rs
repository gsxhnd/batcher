//! 应用外壳：持有 engine（真实数据与执行），并把界面事件转成对 engine 的调用。

use std::collections::HashSet;
use std::path::PathBuf;

use batcher_core::model::{Preset, Status, SubtitleGroup};
use cpui::{App, Shortcut, Ui};

use crate::engine::Engine;
use crate::i18n::tr;
use crate::model::{ExtractDraft, FileEntry, LANGUAGES, Page, SubtitleDraft, TaskDraft};
use crate::settings::{Settings, ThemeMode};
use crate::tf;
use crate::views::settings::{SettingsSection, shortcut_list};
use crate::views::sheets::{SheetAction, extract_form, new_task_form};

pub const NEW_TASK: &str = "new-task";
pub const EXTRACT_TASK: &str = "extract-task";
pub const RENAME_TASK: &str = "rename-task";
pub const DELETE_TASK: &str = "delete-task";
pub const DELETE_PRESET: &str = "delete-preset";
pub const SHORTCUTS: &str = "shortcuts";

pub struct Shell {
    pub engine: Engine,
    pub page: Page,
    pub settings: Settings,
    pub(crate) settings_section: SettingsSection,
    pub(crate) previous_page: Page,
    pub settings_dirty: bool,
    pub selected_task: usize,
    pub queue_filter: usize,
    pub queue_query: String,
    pub queue_width: f32,
    pub detail_tab: usize,
    /// 工作区文件（由 engine.files 与勾选状态合成）。
    pub files: Vec<FileEntry>,
    pub ws_cursor: usize,
    pub ws_query: String,
    pub ws_collapsed: HashSet<PathBuf>,
    pub ws_info_width: f32,
    /// 工作区目录输入框的内容。
    pub ws_dir_input: String,
    pub selected_preset: usize,
    pub delete_preset_target: Option<usize>,
    pub draft: TaskDraft,
    pub extract: ExtractDraft,
    pub rename_text: String,
    pub rename_target: Option<String>,
    pub delete_target: Option<String>,
    /// 上一次操作的错误信息，弹窗内展示。
    pub form_error: String,
}

impl Shell {
    pub fn new(engine: Engine) -> Self {
        let workspace = engine.workspace_dir.to_string_lossy().into_owned();
        let output = engine.workspace_dir.join("result");
        let output = output.to_string_lossy().into_owned();
        let mut shell = Self {
            engine,
            page: Page::Queue,
            settings: Settings::load(),
            settings_section: SettingsSection::default(),
            previous_page: Page::Queue,
            settings_dirty: false,
            selected_task: 0,
            queue_filter: 0,
            queue_query: String::new(),
            queue_width: 316.0,
            detail_tab: 0,
            files: Vec::new(),
            ws_cursor: 0,
            ws_query: String::new(),
            ws_collapsed: HashSet::new(),
            ws_info_width: 284.0,
            ws_dir_input: String::new(),
            selected_preset: 0,
            delete_preset_target: None,
            draft: TaskDraft::new(&workspace, &output),
            extract: ExtractDraft::new(""),
            rename_text: String::new(),
            rename_target: None,
            delete_target: None,
            form_error: String::new(),
        };
        shell.sync_files();
        shell
    }

    /// 用 engine 的扫描结果重建文件列表，保留仍然存在的勾选状态。
    pub fn sync_files(&mut self) {
        let output_dir = self.engine.workspace_dir.join("result");
        let previous: Vec<(PathBuf, bool)> = self
            .files
            .iter()
            .map(|file| (file.path.clone(), file.selected))
            .collect();
        self.files = self
            .engine
            .files
            .iter()
            .map(|path| {
                let mut entry = FileEntry::from_path(path, &output_dir);
                if let Some((_, selected)) = previous.iter().find(|(p, _)| p == path) {
                    entry.selected = *selected;
                }
                entry
            })
            .collect();
        if self.ws_cursor >= self.files.len() {
            self.ws_cursor = self.files.len().saturating_sub(1);
        }
    }

    /// 切换工作区目录：成功后重新扫描，失败时保留原目录并提示。
    pub fn apply_workspace_dir(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let input = self.ws_dir_input.trim().to_string();
        if input.is_empty() {
            return;
        }
        if !self.engine.set_workspace_dir(&input) {
            ui.toast(tf!(
                lang,
                "目录不存在：{input}",
                "Folder not found: {input}"
            ))
            .danger();
            return;
        }
        self.ws_dir_input.clear();
        self.sync_files();
        ui.toast(tr(lang, "已切换工作区目录", "Workspace folder switched"))
            .success();
    }

    pub fn open_new_task(&mut self, ui: &mut Ui<'_>) {
        let workspace = self.engine.workspace_dir.to_string_lossy().into_owned();
        let output = self
            .engine
            .workspace_dir
            .join("result")
            .to_string_lossy()
            .into_owned();
        // 有勾选文件时以勾选文件所在目录为源。
        let source = self
            .files
            .iter()
            .find(|file| file.selected && !file.product)
            .and_then(|file| file.path.parent())
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or(workspace);
        self.draft = TaskDraft::new(&source, &output);
        self.form_error.clear();
        ui.open_dialog(NEW_TASK);
    }

    pub fn open_extract_task(&mut self, ui: &mut Ui<'_>) {
        let source = self
            .files
            .get(self.ws_cursor)
            .filter(|file| !file.product)
            .map(|file| file.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.extract = ExtractDraft::new(&source);
        self.form_error.clear();
        ui.open_dialog(EXTRACT_TASK);
    }

    fn apply_settings_if_needed(&mut self, ui: &mut Ui<'_>) {
        if !self.settings_dirty {
            return;
        }
        let (light, dark) = crate::settings::themes(&self.settings);
        ui.set_themes(light, dark);
        ui.set_appearance(self.settings.theme_mode.appearance());
        ui.set_locale(self.settings.lang.locale());
        self.settings_dirty = false;
        self.settings.save();
        ui.request_repaint();
    }

    fn shortcuts(&mut self, ui: &mut Ui<'_>) {
        let modal = ui.is_dialog_open(NEW_TASK)
            || ui.is_dialog_open(EXTRACT_TASK)
            || ui.is_dialog_open(RENAME_TASK)
            || ui.is_dialog_open(DELETE_TASK)
            || ui.is_dialog_open(DELETE_PRESET)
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

    /// 从数据库重新加载任务、预设与工作区。
    pub fn refresh(&mut self) {
        self.engine.reload();
        self.sync_files();
        if self.selected_task >= self.engine.tasks.len() {
            self.selected_task = self.engine.tasks.len().saturating_sub(1);
        }
        if self.selected_preset >= self.engine.presets.len() {
            self.selected_preset = self.engine.presets.len().saturating_sub(1);
        }
    }

    fn overlays(&mut self, ui: &mut Ui<'_>) {
        self.new_task_sheet(ui);
        self.extract_sheet(ui);
        self.rename_dialog(ui);
        self.delete_task_dialog(ui);
        self.delete_preset_dialog(ui);
        self.shortcuts_dialog(ui);
    }

    fn new_task_sheet(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let auto_start = self.settings.auto_start;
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
                .title(tr(lang, "新建任务", "New Task"))
                .description(tr(
                    lang,
                    "配置转码、字幕与字体选项，确认后加入任务队列",
                    "Configure transcode, subtitle and font options, then add to the queue",
                ))
                .size(520.0)
                .children(|ui| {
                    action = new_task_form(
                        ui,
                        lang,
                        draft,
                        &workspace_dir,
                        &preset_opts,
                        auto_start,
                        form_error,
                    );
                });
        }
        if ui.dialog_dismissed(NEW_TASK) {
            self.form_error.clear();
        }
        match action {
            SheetAction::Cancel => {
                self.form_error.clear();
                ui.close_dialog(NEW_TASK);
            }
            SheetAction::Submit => match self.enqueue_from_draft() {
                Ok(started) => {
                    self.form_error.clear();
                    ui.close_dialog(NEW_TASK);
                    ui.toast(if started {
                        tr(lang, "已加入并开始执行", "Added and started")
                    } else {
                        tr(lang, "已加入队列", "Added to queue")
                    })
                    .success();
                }
                Err(error) => {
                    self.form_error = error;
                    ui.request_repaint();
                }
            },
            SheetAction::None => {}
        }
    }

    fn extract_sheet(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let mut action = SheetAction::None;
        {
            let draft = &mut self.extract;
            let form_error = &self.form_error;
            ui.sheet(EXTRACT_TASK)
                .title(tr(lang, "提取任务", "Extract Task"))
                .description(tr(
                    lang,
                    "只提取当前视频，忽略文件面板中的勾选状态",
                    "Extracts only this video and ignores checked files",
                ))
                .size(440.0)
                .children(|ui| {
                    action = extract_form(ui, lang, draft, form_error);
                });
        }
        match action {
            SheetAction::Cancel => {
                self.form_error.clear();
                ui.close_dialog(EXTRACT_TASK);
            }
            SheetAction::Submit => match self.enqueue_extract() {
                Ok(()) => {
                    self.form_error.clear();
                    ui.close_dialog(EXTRACT_TASK);
                    ui.toast(tr(lang, "已创建提取任务", "Extraction task created"))
                        .success();
                }
                Err(error) => {
                    self.form_error = error;
                    ui.request_repaint();
                }
            },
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

    /// 把表单内容交给 engine 建任务；按设置决定是否立即开始。
    fn enqueue_from_draft(&mut self) -> Result<bool, String> {
        let groups: Vec<SubtitleGroup> = self
            .draft
            .groups
            .iter()
            .filter(|group| !group.subtitle.trim().is_empty())
            .map(|group| SubtitleGroup {
                subtitle: group.subtitle.trim().into(),
                font: group.font.trim().into(),
                language: LANGUAGES
                    .get(group.language)
                    .copied()
                    .unwrap_or("zho")
                    .to_string(),
                default_track: group.default,
                title: String::new(),
            })
            .collect();
        let id = self.engine.create_task(
            &self.draft.source,
            &self.draft.output,
            &self.draft.queue_name,
            self.draft.preset,
            groups,
            self.draft.overwrite,
        )?;
        self.selected_task = self.engine.tasks.len().saturating_sub(1);
        self.queue_filter = 0;
        self.queue_query.clear();
        self.detail_tab = 0;
        self.page = Page::Queue;
        if self.settings.auto_start {
            self.engine.start(&id)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn enqueue_extract(&mut self) -> Result<(), String> {
        let id = self.engine.create_extract_task(
            &self.extract.source,
            "",
            self.extract.video,
            self.extract.audio,
            self.extract.subtitle,
            self.extract.overwrite,
        )?;
        self.selected_task = self.engine.tasks.len().saturating_sub(1);
        self.detail_tab = 0;
        self.page = Page::Queue;
        if self.settings.auto_start {
            self.engine.start(&id)?;
        }
        Ok(())
    }

    /// 预设页：新建一条自定义预设。
    pub fn create_preset(&mut self) {
        let id = format!("custom-{}", self.engine.presets.len() + 1);
        let mut preset = Preset::new(id, "自定义预设");
        preset.description = "自定义转码配置".into();
        self.engine.presets.push(preset);
        self.selected_preset = self.engine.presets.len().saturating_sub(1);
        let _ = self.engine.save_presets();
    }

    /// 预设页：复制当前选中的预设。
    pub fn duplicate_selected_preset(&mut self) {
        let Some(source) = self.engine.presets.get(self.selected_preset).cloned() else {
            return;
        };
        let mut copy = source;
        copy.id = format!("{}-copy-{}", copy.id, self.engine.presets.len());
        copy.name = format!("{} 副本", copy.name);
        copy.builtin = false;
        self.engine.presets.push(copy);
        self.selected_preset = self.engine.presets.len().saturating_sub(1);
        let _ = self.engine.save_presets();
    }

    /// 预设页：把选中的内置预设恢复为默认值。
    pub fn reset_selected_preset(&mut self) {
        let Some(preset) = self.engine.presets.get(self.selected_preset) else {
            return;
        };
        let Some(original) = batcher_core::presets::builtin_presets()
            .into_iter()
            .find(|p| p.id == preset.id)
        else {
            return;
        };
        self.engine.presets[self.selected_preset] = original;
        let _ = self.engine.save_presets();
    }

    /// 任务详情里的主操作按钮。
    pub fn task_primary_action(&mut self, task_id: &str) {
        let status = self.engine.task(task_id).map(|task| task.status);
        match status {
            Some(Status::Running) => self.engine.stop(task_id),
            Some(_) => {
                if let Err(error) = self.engine.start(task_id) {
                    self.form_error = error;
                }
            }
            None => {}
        }
    }
}

impl App for Shell {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // 后台线程回报的队列事件与探测结果在这里汇入界面状态。
        self.engine.drain();
        if self.engine.is_active() {
            ui.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.apply_settings_if_needed(ui);
        self.shortcuts(ui);
        self.render_window(ui);
        self.overlays(ui);
    }

    fn close_requested(&mut self, _window: cpui::Window) -> bool {
        // 退出前中止仍在跑的 ffmpeg 并释放数据库锁。
        self.engine.close();
        true
    }
}

/// 供视图层复用的字幕组默认值。
pub fn empty_subtitle_group() -> SubtitleDraft {
    SubtitleDraft {
        subtitle: String::new(),
        font: String::new(),
        language: 0,
        default: false,
    }
}
