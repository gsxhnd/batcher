mod dialogs;
mod keys;
mod presets;
mod queue;
mod task;
#[cfg(test)]
mod tests;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use batcher_core::model::{Preset, Task};
use batcher_core::presets::builtin_presets;
use batcher_core::queue::QueueEvent;
use batcher_core::store::Store;

use crate::execution::ActiveBatch;
use crate::extract::ExtractForm;
use crate::probe::TaskProbe;
use crate::task_form::Draft;
use presets::PresetDraft;
pub use queue::TaskRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Queue,
    Presets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    NewTask,
    Extract,
    PresetEdit,
    ConfirmDelete,
    Preview,
    ConfirmOverwrite,
    ConfirmQuit,
    Rename,
    Theme,
    Probe,
    ConfirmDeletePreset,
    Help,
}

pub struct App {
    pub store: Store,
    pub tasks: Vec<Task>,
    pub presets: Vec<Preset>,
    pub preset_selected: usize,
    pub preset_draft: PresetDraft,
    pub selected: usize,
    pub page: Page,
    pub mode: Mode,
    pub draft: Draft,
    pub extract: ExtractForm,
    pub detail_tab: usize,
    pub startup_dir: PathBuf,
    pub pending_task: Option<Task>,
    pub preview_return: Mode,
    pub edit_id: Option<String>,
    pub preview_scroll: u16,
    pub preview_row: Option<usize>,
    pub preview_expanded: bool,
    pub detail_scroll: u16,
    pub detail_focus: bool,
    pub expanded: HashSet<String>,
    pub row: TaskRow,
    pub text_input: String,
    pub theme: usize,
    pub theme_before: usize,
    pub probe: Option<Result<batcher_core::media::MediaInfo, String>>,
    pub clipboard: Option<String>,
    pub preset_new: Option<Preset>,
    pub status: String,
    pub should_quit: bool,
    pub events: mpsc::Receiver<QueueEvent>,
    pub event_tx: mpsc::Sender<QueueEvent>,
    pub active: Option<ActiveBatch>,
    pub scheduled: VecDeque<String>,
    pub dirty_tasks: HashSet<String>,
    pub task_probe: TaskProbe,
}

impl App {
    pub fn new(store: Store) -> Self {
        let (event_tx, events) = mpsc::channel();
        let mut app = Self {
            store,
            tasks: Vec::new(),
            presets: Vec::new(),
            preset_selected: 0,
            preset_draft: PresetDraft {
                name: String::new(),
                description: String::new(),
                args: String::new(),
                field: 0,
            },
            selected: 0,
            page: Page::Queue,
            mode: Mode::Normal,
            draft: Draft::default(),
            extract: ExtractForm::default(),
            detail_tab: 0,
            startup_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            pending_task: None,
            preview_return: Mode::NewTask,
            edit_id: None,
            preview_scroll: 0,
            preview_row: None,
            preview_expanded: true,
            detail_scroll: 0,
            detail_focus: false,
            expanded: HashSet::new(),
            row: TaskRow::Batch,
            text_input: String::new(),
            theme: 0,
            theme_before: 0,
            probe: None,
            clipboard: None,
            preset_new: None,

            status: "就绪".into(),
            should_quit: false,
            events,
            event_tx,
            active: None,
            scheduled: VecDeque::new(),
            dirty_tasks: HashSet::new(),
            task_probe: TaskProbe::default(),
        };
        app.reload();
        app
    }

    pub fn reload(&mut self) {
        match self.store.list_tasks() {
            Ok(mut tasks) => {
                for task in &mut tasks {
                    task.restore();
                }
                self.tasks = tasks;
            }
            Err(error) => self.status = format!("读取任务失败：{error}"),
        }
        let data_dir = self
            .store
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        self.presets = match self.store.initialize_presets(&data_dir) {
            Ok(list) => list,
            Err(error) => {
                self.status = format!("初始化预设失败: {error}");
                builtin_presets()
            }
        };
        if let Some(first) = self.store.warnings().into_iter().next() {
            self.status = first;
        }
        self.theme = self
            .store
            .get_meta("tuiTheme")
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok())
            .filter(|index| *index < THEMES.len())
            .unwrap_or(0);
        self.selected = self.selected.min(self.tasks.len().saturating_sub(1));
        self.row = TaskRow::Batch;
    }

    pub fn selected_task(&self) -> Option<&Task> {
        self.tasks.get(self.selected)
    }

    pub fn status_line(&self) -> &'static str {
        match self.mode {
            Mode::Normal if self.page == Page::Presets => {
                "1 队列  a 新建  e 编辑  c 复制  d 删除  J/K 排序  ? 帮助"
            }
            Mode::Normal => "n 新建  E 提取  x 开始  r 重试  d 删除  t 主题  ? 帮助  q 退出",
            Mode::NewTask => "↑/↓ 切换  Enter 下一项  Ctrl+S 预览  Ctrl+N/D 增删字幕组",
            Mode::Extract => "Ctrl+R 探测  空格 勾选流  Ctrl+A 全选/清空  Ctrl+S 预览",
            Mode::PresetEdit => "Tab 切换字段  Ctrl+S 保存  Esc 取消",
            Mode::Preview => "↑/↓ 选择  Enter 展开/收起  Ctrl+S 或 y 入队  Esc 返回",
            Mode::Rename => "Enter 保存  Esc 取消",
            Mode::Theme => "↑/↓ 预览  Enter 保存  Esc 还原",
            Mode::Help | Mode::Probe => "↑/↓ 滚动  Esc 返回",
            _ => "Enter/y 确认  Esc 取消",
        }
    }
}

pub const THEMES: &[&str] = &["深海", "极光", "星云", "浅色", "余烬", "石墨"];

pub fn new_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{nanos:020}-{}", std::process::id())
}
