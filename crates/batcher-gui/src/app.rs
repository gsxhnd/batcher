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
pub const DELETE_FILE: &str = "delete-file";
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
    pub ws_cursor: Option<usize>,
    pub ws_query: String,
    /// 展开的目录；目录内容只在展开时按需加载。
    pub ws_expanded: HashSet<PathBuf>,
    pub ws_info_width: Option<f32>,
    pub ws_show_info: bool,
    /// 工作区目录输入框的内容。
    pub ws_dir_input: String,
    /// 上一次同步进输入框的工作区目录；目录变化时把输入框回填成新路径。
    pub ws_dir_synced: PathBuf,
    pub selected_preset: usize,
    pub preset_query: String,
    pub delete_preset_target: Option<usize>,
    pub draft: TaskDraft,
    pub extract: ExtractDraft,
    pub rename_text: String,
    pub rename_target: Option<String>,
    pub delete_target: Option<String>,
    /// 正在修改的任务 id；`None` 表示表单处于新建模式。
    pub edit_target: Option<String>,
    /// 工作区里等待确认删除的文件。
    pub ws_delete_target: Option<PathBuf>,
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
            queue_width: 286.0,
            detail_tab: 0,
            files: Vec::new(),
            ws_cursor: None,
            ws_query: String::new(),
            ws_expanded: HashSet::new(),
            ws_info_width: None,
            ws_show_info: true,
            ws_dir_input: String::new(),
            ws_dir_synced: PathBuf::new(),
            selected_preset: 0,
            preset_query: String::new(),
            delete_preset_target: None,
            draft: TaskDraft::new(&workspace, &output),
            extract: ExtractDraft::new(""),
            rename_text: String::new(),
            rename_target: None,
            delete_target: None,
            edit_target: None,
            ws_delete_target: None,
            form_error: String::new(),
        };
        shell.sync_files();
        shell
    }

    /// 用 engine 当前已加载的文件重建列表，保留仍然存在的勾选状态与光标位置。
    pub fn sync_files(&mut self) {
        let output_dir = self.engine.workspace_dir.join("result");
        let cursor_path = self
            .ws_cursor
            .and_then(|index| self.files.get(index))
            .map(|file| file.path.clone());
        let selected: HashSet<_> = self
            .files
            .iter()
            .filter(|file| file.selected && !file.product)
            .map(|file| &file.path)
            .collect();
        self.files = self
            .engine
            .files
            .iter()
            .map(|path| {
                let mut entry = FileEntry::from_path(path, &output_dir);
                entry.selected = !entry.product && selected.contains(path);
                entry
            })
            .collect();
        self.ws_cursor =
            cursor_path.and_then(|path| self.files.iter().position(|file| file.path == path));
    }

    /// 切换工作区目录：成功后重新扫描，失败时保留原目录并提示。
    pub fn apply_workspace_dir(&mut self, ui: &mut Ui<'_>) {
        let input = self.ws_dir_input.trim().to_string();
        if input.is_empty() {
            return;
        }
        // 支持 `~` 开头，与新建任务表单的路径输入保持一致。
        let path = crate::views::sheets::path::expand_home(&input);
        self.apply_workspace_path(ui, path);
    }

    /// 直接按给定路径切换工作区（供面包屑点击跳转使用）。
    pub fn apply_workspace_path(&mut self, ui: &mut Ui<'_>, path: PathBuf) -> bool {
        let lang = self.settings.lang;
        let shown = path.to_string_lossy().into_owned();
        if !self.engine.set_workspace_dir(&path) {
            ui.toast(tf!(
                lang,
                "目录不存在：{shown}",
                "Folder not found: {shown}"
            ))
            .danger();
            return false;
        }
        self.ws_expanded.clear();
        self.sync_files();
        ui.toast(tr(lang, "已切换工作区目录", "Workspace folder switched"))
            .success();
        true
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
        self.ws_expanded.clear();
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
        if self.engine.is_active() || self.engine.background_pending() {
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
