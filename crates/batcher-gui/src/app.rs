//! 应用外壳：持有 engine（真实数据与执行），并把界面事件转成对 engine 的调用。

mod actions;
mod dialogs;
mod shortcuts;

use std::collections::HashSet;
use std::path::PathBuf;

use cpui::{App, Ui};

use crate::engine::Engine;
use crate::i18n::tr;
use crate::model::{ExtractDraft, FileEntry, Page, SubtitleDraft, TaskDraft};
use crate::settings::Settings;
use crate::tf;
use crate::views::settings::SettingsSection;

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

/// 供视图层复用的字幕流默认值：默认按视频同名 + 后缀匹配。
pub fn empty_subtitle_group() -> SubtitleDraft {
    SubtitleDraft {
        same_name: true,
        suffix: "srt".into(),
        file: String::new(),
        language: 0,
        title: String::new(),
        default: false,
    }
}
