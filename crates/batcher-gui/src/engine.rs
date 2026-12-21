//! GUI 与 batcher-core 之间的桥接层。
//!
//! 这里持有真实状态：SQLite（SeaORM）数据库、任务与预设、工作区扫描与探测缓存、
//! 以及正在运行的 ffmpeg 队列。界面层只读这里的数据，并把用户操作转成对这里的调用。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use batcher_core::command::{build_batch_plan, build_extract_command};
use batcher_core::media::{self, MediaInfo, scan_videos};
use batcher_core::model::{
    ExtractOption, LogLevel, LogLine, Preset, Status, Subtask, SubtitleGroup, Task,
    VideoBatchOption,
};
use batcher_core::presets::builtin_presets;
use batcher_core::queue::{self, QueueEvent, QueueJob, RunHandle};
use batcher_core::store::Store;

/// 一次探测请求的结果。
pub struct ProbeResult {
    pub path: PathBuf,
    pub info: Result<MediaInfo, String>,
}

pub struct Engine {
    pub store: Store,
    pub tasks: Vec<Task>,
    pub presets: Vec<Preset>,
    pub workspace_dir: PathBuf,
    /// 工作区里扫描到的视频文件。
    pub files: Vec<PathBuf>,
    /// 已经探测过的文件。命中缓存时界面直接读，不再起 ffprobe。
    pub probes: HashMap<PathBuf, MediaInfo>,
    pub probe_errors: HashMap<PathBuf, String>,
    /// 正在探测中的文件，避免重复起进程。
    probing: Vec<PathBuf>,
    runs: HashMap<String, RunHandle>,
    started_at: HashMap<String, Instant>,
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
            probes: HashMap::new(),
            probe_errors: HashMap::new(),
            probing: Vec::new(),
            runs: HashMap::new(),
            started_at: HashMap::new(),
            events_tx,
            events_rx,
            probe_tx,
            probe_rx,
            status: String::new(),
        };
        engine.reload();
        engine
    }

    #[allow(dead_code)]
    pub fn db_path(&self) -> PathBuf {
        self.store.path().to_path_buf()
    }

    pub fn reload(&mut self) {
        self.tasks = self.store.list_tasks().unwrap_or_default();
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

    pub fn rescan_workspace(&mut self) {
        self.files = scan_videos(&self.workspace_dir).unwrap_or_default();
        self.probes.retain(|path, _| self.files.contains(path));
        self.probe_errors
            .retain(|path, _| self.files.contains(path));
    }

    pub fn set_workspace_dir(&mut self, dir: impl Into<PathBuf>) -> bool {
        let dir = dir.into();
        if !dir.is_dir() {
            self.status = format!("目录不存在: {}", dir.display());
            return false;
        }
        self.workspace_dir = dir;
        let _ = self
            .store
            .set_meta("workspaceDir", &self.workspace_dir.to_string_lossy());
        self.probes.clear();
        self.probe_errors.clear();
        self.rescan_workspace();
        true
    }

    /// 命中缓存直接返回；未命中则在后台线程起 ffprobe，结果经 `drain` 回到界面。
    pub fn request_probe(&mut self, path: &Path) {
        if self.probes.contains_key(path)
            || self.probe_errors.contains_key(path)
            || self.probing.iter().any(|p| p == path)
        {
            return;
        }
        let path = path.to_path_buf();
        self.probing.push(path.clone());
        let tx = self.probe_tx.clone();
        std::thread::spawn(move || {
            let info = media::probe(&path).map_err(|error| error.to_string());
            let _ = tx.send(ProbeResult { path, info });
        });
    }

    pub fn is_probing(&self, path: &Path) -> bool {
        self.probing.iter().any(|p| p == path)
    }

    /// 有任务在跑时界面需要持续重绘。
    pub fn is_active(&self) -> bool {
        !self.runs.is_empty()
            || self
                .tasks
                .iter()
                .any(|task| matches!(task.status, Status::Running | Status::Paused))
    }

    /// 收集后台线程回报的队列事件与探测结果。
    pub fn drain(&mut self) {
        while let Ok(result) = self.probe_rx.try_recv() {
            self.probing.retain(|path| *path != result.path);
            match result.info {
                Ok(info) => {
                    self.probes.insert(result.path, info);
                }
                Err(error) => {
                    self.probe_errors.insert(result.path, error);
                }
            }
        }

        while let Ok(event) = self.events_rx.try_recv() {
            self.apply_event(event);
        }

        // 执行中的任务刷新已用时，界面直接读 elapsed 字段。
        let running: Vec<String> = self
            .tasks
            .iter()
            .filter(|task| task.status == Status::Running)
            .map(|task| task.id.clone())
            .collect();
        for id in running {
            if let Some(started) = self.started_at.get(&id) {
                let elapsed = format_elapsed(started.elapsed());
                if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
                    task.elapsed = elapsed;
                }
            }
        }
    }

    fn apply_event(&mut self, event: QueueEvent) {
        match event {
            QueueEvent::Started { task_id } => {
                if let Some(task) = self.task_mut(&task_id) {
                    task.status = Status::Running;
                }
            }
            QueueEvent::CommandStarted {
                task_id,
                index,
                total,
            } => {
                if let Some(task) = self.task_mut(&task_id) {
                    if let Some(sub) = task.subtasks.get_mut(index) {
                        sub.status = Status::Running;
                        sub.progress = sub.progress.max(0.02);
                    }
                    if let Some(argv) = task.commands.get(index) {
                        task.command = argv.clone();
                    }
                    task.logs.push(LogLine {
                        time: batcher_core::model::now_string(),
                        level: LogLevel::Info,
                        text: format!("开始执行子任务 {}/{}", index + 1, total),
                    });
                }
            }
            QueueEvent::Progress {
                task_id,
                index,
                fraction,
                out_time,
                speed,
            } => {
                if let Some(task) = self.task_mut(&task_id) {
                    if let Some(sub) = task.subtasks.get_mut(index) {
                        sub.status = Status::Running;
                        if let Some(fraction) = fraction {
                            sub.progress = sub.progress.max(fraction);
                        }
                        sub.duration = format_elapsed(Duration::from_secs_f64(out_time.max(0.0)));
                    }
                    if let Some(speed) = speed {
                        task.speed = format!("{speed:.2}x");
                    }
                }
            }
            QueueEvent::CommandFinished { task_id, index, .. } => {
                if let Some(task) = self.task_mut(&task_id) {
                    if let Some(sub) = task.subtasks.get_mut(index) {
                        sub.status = Status::Done;
                        sub.progress = 1.0;
                    }
                }
                self.persist(&task_id);
            }
            QueueEvent::Log { task_id, line } => {
                if let Some(task) = self.task_mut(&task_id) {
                    if task.logs.len() > 500 {
                        let overflow = task.logs.len() - 500;
                        task.logs.drain(..overflow);
                    }
                    task.logs.push(LogLine {
                        time: batcher_core::model::now_string(),
                        level: LogLevel::Info,
                        text: line,
                    });
                }
            }
            QueueEvent::Finished { task_id } => {
                if let Some(task) = self.task_mut(&task_id) {
                    task.finish();
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.runs.remove(&task_id);
                self.started_at.remove(&task_id);
                self.status = format!("任务 {task_id} 已完成");
            }
            QueueEvent::Failed { task_id, message } => {
                if let Some(task) = self.task_mut(&task_id) {
                    task.fail(message.clone());
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.runs.remove(&task_id);
                self.started_at.remove(&task_id);
                self.status = format!("任务 {task_id} 失败: {message}");
            }
            QueueEvent::Cancelled { task_id } => {
                if let Some(task) = self.task_mut(&task_id) {
                    if matches!(task.status, Status::Running | Status::Queued) {
                        task.status = Status::Paused;
                    }
                    for sub in &mut task.subtasks {
                        if sub.status == Status::Running {
                            sub.status = Status::Paused;
                        }
                    }
                    task.speed = "—".into();
                }
                self.persist(&task_id);
                self.runs.remove(&task_id);
                self.started_at.remove(&task_id);
                self.status = format!("任务 {task_id} 已中止");
            }
        }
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

    fn next_id() -> String {
        format!(
            "task-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        )
    }

    /// 用表单内容创建转码任务并落库。返回新任务 id。
    #[allow(clippy::too_many_arguments)]
    pub fn create_task(
        &mut self,
        source: &str,
        output: &str,
        queue_name: &str,
        preset_index: usize,
        groups: Vec<SubtitleGroup>,
        overwrite: bool,
    ) -> Result<String, String> {
        let source = PathBuf::from(source.trim());
        if source.as_os_str().is_empty() {
            return Err("请填写源目录或文件".into());
        }
        let output = PathBuf::from(if output.trim().is_empty() {
            "result"
        } else {
            output.trim()
        });
        // 目录源会跳过输出目录下的产物。
        let inputs = media::scan_inputs(&source, &output).unwrap_or_default();
        if inputs.is_empty() {
            return Err(format!("{} 下没有找到视频文件", source.display()));
        }
        let preset = self
            .presets
            .get(preset_index)
            .cloned()
            .or_else(|| self.presets.first().cloned())
            .ok_or_else(|| "没有可用预设".to_string())?;

        let mut template = VideoBatchOption::new(inputs[0].clone(), output.clone(), preset.clone());
        template.overwrite = overwrite;
        template.subtitles = groups.clone();
        let plan = build_batch_plan(&template, &inputs, &output);
        let commands: Vec<Vec<String>> = plan.iter().map(|job| job.argv.clone()).collect();
        let outputs: Vec<String> = plan
            .iter()
            .map(|job| job.output.to_string_lossy().into_owned())
            .collect();

        let queue_name = if queue_name.trim().is_empty() {
            source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "新任务".into())
        } else {
            queue_name.trim().to_string()
        };
        let id = Self::next_id();
        let mut task = Task::new(
            id.clone(),
            format!("{queue_name} · {}", preset.name),
            queue_name,
        );
        task.summary = format!(
            "{} 个视频 · {} · 字幕 {} 组",
            inputs.len(),
            preset.name,
            groups.len()
        );
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        task.command = commands.first().cloned().unwrap_or_default();
        task.commands = commands;
        task.outputs = outputs;
        task.subtasks = inputs
            .iter()
            .map(|path| Subtask {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned()),
                status: Status::Queued,
                progress: 0.0,
                duration: "—".into(),
            })
            .collect();
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: format!(
                "已创建任务，{} 个输入，{} 组字幕",
                inputs.len(),
                groups.len()
            ),
        });
        self.store
            .save_task(&task)
            .map_err(|error| format!("保存任务失败: {error}"))?;
        self.tasks.push(task);
        self.status = format!("已创建任务 {id}");
        Ok(id)
    }

    /// 创建提取任务（只重新封装，不重新编码）。
    pub fn create_extract_task(
        &mut self,
        source: &str,
        output: &str,
        video: bool,
        audio: bool,
        subtitle: bool,
        overwrite: bool,
    ) -> Result<String, String> {
        let source = PathBuf::from(source.trim());
        if !source.is_file() {
            return Err(format!("源文件不存在: {}", source.display()));
        }
        if !video && !audio && !subtitle {
            return Err("至少选择一种要提取的流".into());
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        let stem = source
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        let output = if output.trim().is_empty() {
            source
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("result")
                .join(format!("{stem}.mkv"))
        } else {
            PathBuf::from(output.trim())
        };

        let mut option = ExtractOption::new(source.clone(), output.clone());
        option.video = video;
        option.audio = audio;
        option.subtitle = subtitle;
        option.overwrite = overwrite;
        let command = build_extract_command(&option);

        let id = Self::next_id();
        let mut task = Task::new(id.clone(), format!("提取 · {name}"), "提取任务");
        task.summary = "提取视频/音频/字幕 · 不重新编码".into();
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        task.command = command.clone();
        task.commands = vec![command];
        task.outputs = vec![output.to_string_lossy().into_owned()];
        task.subtasks = vec![Subtask {
            name,
            status: Status::Queued,
            progress: 0.0,
            duration: "—".into(),
        }];
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: "已创建提取任务，等待执行".into(),
        });
        self.store
            .save_task(&task)
            .map_err(|error| format!("保存提取任务失败: {error}"))?;
        self.tasks.push(task);
        self.status = format!("已创建提取任务 {id}");
        Ok(id)
    }

    /// 启动（或继续）一个任务：按快照里的命令逐条执行。
    pub fn start(&mut self, task_id: &str) -> Result<(), String> {
        if self.runs.contains_key(task_id) {
            return Err("任务已在执行".into());
        }
        let Some(index) = self.tasks.iter().position(|task| task.id == task_id) else {
            return Err("任务不存在".into());
        };
        let task = &mut self.tasks[index];
        if task.commands.is_empty() && task.command.is_empty() {
            return Err("该任务没有可执行命令".into());
        }

        // 重试时跳过已经完成的子任务，从第一个未完成的开始。
        let resume_from = task
            .subtasks
            .iter()
            .position(|sub| sub.status != Status::Done)
            .unwrap_or(0);
        let mut jobs = Vec::new();
        if task.commands.is_empty() {
            let duration = media::probe(&task.source)
                .ok()
                .and_then(|info| info.duration);
            jobs.push(
                QueueJob::with_output(task.command.clone(), PathBuf::from(&task.output), false)
                    .with_duration(duration),
            );
        } else {
            for (i, argv) in task.commands.iter().enumerate().skip(resume_from) {
                let output = task
                    .outputs
                    .get(i)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(&task.output));
                // 提取每个输入的时长，用于把 out_time 换算成百分比。
                let input = argv
                    .windows(2)
                    .find(|pair| pair[0] == "-i")
                    .map(|pair| PathBuf::from(&pair[1]));
                let duration = input
                    .and_then(|path| media::probe(path).ok())
                    .and_then(|info| info.duration);
                let overwrite = argv.iter().any(|arg| arg == "-y");
                jobs.push(
                    QueueJob::with_output(argv.clone(), output, overwrite).with_duration(duration),
                );
            }
        }
        if jobs.is_empty() {
            return Err("没有需要执行的命令".into());
        }

        task.start();
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: format!("已启动 ffmpeg（{} 条命令）", jobs.len()),
        });
        let _ = self.store.save_task(task);

        let handle = queue::spawn_jobs(task_id.to_string(), jobs, self.events_tx.clone());
        self.runs.insert(task_id.to_string(), handle);
        self.started_at.insert(task_id.to_string(), Instant::now());
        self.status = format!("任务 {task_id} 已启动");
        Ok(())
    }

    /// 中止正在执行的任务。
    pub fn stop(&mut self, task_id: &str) {
        if let Some(run) = self.runs.remove(task_id) {
            run.stop();
            run.join();
        }
        self.started_at.remove(task_id);
    }

    pub fn delete(&mut self, task_id: &str) -> Result<(), String> {
        self.stop(task_id);
        self.tasks.retain(|task| task.id != task_id);
        self.store
            .delete_task(task_id)
            .map_err(|error| format!("删除任务失败: {error}"))?;
        self.status = format!("已删除任务 {task_id}");
        Ok(())
    }

    pub fn rename(&mut self, task_id: &str, title: &str) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("任务名称不能为空".into());
        }
        let Some(task) = self.task_mut(task_id) else {
            return Err("任务不存在".into());
        };
        task.title = title.to_string();
        self.persist(task_id);
        self.status = format!("已重命名为「{title}」");
        Ok(())
    }

    pub fn save_presets(&mut self) -> Result<(), String> {
        self.store
            .save_presets(&self.presets)
            .map_err(|error| format!("保存预设失败: {error}"))
    }

    /// 关闭时中止所有仍在跑的进程并释放数据库锁。
    pub fn close(&mut self) {
        for (_, run) in self.runs.drain() {
            run.stop();
            run.join();
        }
        self.started_at.clear();
        let _ = self.store.close();
    }
}

/// 把时长格式化成 `MM:SS` / `HH:MM:SS`。
pub fn format_elapsed(duration: Duration) -> String {
    let total = duration.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
