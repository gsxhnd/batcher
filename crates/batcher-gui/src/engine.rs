//! GUI 与 batcher-core 之间的桥接层。
//!
//! 这里持有真实状态：SQLite（SeaORM）数据库、任务与预设、工作区扫描与探测缓存、
//! 以及正在运行的 ffmpeg 队列。界面层只读这里的数据，并把用户操作转成对这里的调用。

mod execution;
mod preview;
mod task;
mod workspace;

pub(crate) use task::extract_output;
pub use task::{SourceCount, SubtitleSpec, TaskSource};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use batcher_core::media::{DirListing, MediaInfo};
use batcher_core::model::{Preset, Task};
use batcher_core::presets::builtin_presets;
use batcher_core::queue::QueueEvent;
use batcher_core::store::Store;
use execution::ActiveRun;

/// 一次探测请求的结果。
pub struct ProbeResult {
    pub path: PathBuf,
    pub info: Result<MediaInfo, String>,
    generation: u64,
}

pub struct Engine {
    pub store: Store,
    pub tasks: Vec<Task>,
    pub presets: Vec<Preset>,
    pub workspace_dir: PathBuf,
    /// 已加载目录里的视频文件（随目录展开逐步增加）。
    pub files: Vec<PathBuf>,
    /// 已加载的目录内容；目录只在展开时读取一层，不做递归扫描。
    pub workspace_dirs: HashMap<PathBuf, DirListing>,
    /// 已经探测过的文件。命中缓存时界面直接读，不再起 ffprobe。
    pub probes: HashMap<PathBuf, MediaInfo>,
    pub probe_errors: HashMap<PathBuf, String>,
    /// 正在探测中的文件，避免重复起进程。
    probing: Vec<PathBuf>,
    probe_generation: u64,
    frame_preview: preview::FramePreview,
    runs: HashMap<String, ActiveRun>,
    events_tx: mpsc::Sender<QueueEvent>,
    events_rx: mpsc::Receiver<QueueEvent>,
    probe_tx: mpsc::Sender<ProbeResult>,
    probe_rx: mpsc::Receiver<ProbeResult>,
    /// 最近一次操作的结果说明，界面在状态区展示。
    pub status: String,
}

impl Engine {
    pub fn new(store: Store) -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        let (probe_tx, probe_rx) = mpsc::channel();
        let mut engine = Self {
            store,
            tasks: Vec::new(),
            presets: Vec::new(),
            workspace_dir: PathBuf::from("."),
            files: Vec::new(),
            workspace_dirs: HashMap::new(),
            probes: HashMap::new(),
            probe_errors: HashMap::new(),
            probing: Vec::new(),
            probe_generation: 0,
            frame_preview: preview::FramePreview::default(),
            runs: HashMap::new(),
            events_tx,
            events_rx,
            probe_tx,
            probe_rx,
            status: String::new(),
        };
        engine.reload();
        engine
    }

    pub fn reload(&mut self) {
        match self.store.list_tasks() {
            Ok(mut tasks) => {
                for task in &mut tasks {
                    if let Some(active) = self
                        .tasks
                        .iter()
                        .find(|active| active.id == task.id && self.runs.contains_key(&active.id))
                    {
                        *task = active.clone();
                    } else {
                        task.restore();
                    }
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
        if let Some(warning) = self.store.warnings().into_iter().next() {
            self.status = warning;
        }
        self.workspace_dir = self
            .store
            .get_meta("workspaceDir")
            .ok()
            .flatten()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        self.rescan_workspace();
    }

    pub fn background_pending(&self) -> bool {
        !self.probing.is_empty() || self.frame_preview.is_pending()
    }

    /// 把指定任务写回数据库。先结束对任务的可变借用，再访问 store。
    fn persist(&self, task_id: &str) {
        if let Some(task) = self.tasks.iter().find(|task| task.id == task_id) {
            let _ = self.store.save_task(task);
        }
    }

    fn task_mut(&mut self, task_id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == task_id)
    }

    pub fn task(&self, task_id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == task_id)
    }

    pub fn save_presets(&mut self) -> Result<(), String> {
        self.store
            .save_presets(&self.presets)
            .map_err(|error| format!("保存预设失败: {error}"))
    }
}

#[cfg(test)]
mod tests;
