use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use batcher_core::command::{build_track_job, finish_plan, supports_track};
use batcher_core::media::{self, StreamInfo, StreamKind, scan_inputs_with};
use batcher_core::model::{LogLevel, Status, Subtask, Task};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Mode, log, new_id};
use crate::task_form::{ExtractCandidate, default_batch_name, default_output_dir};

pub const FIELD_LABELS: [&str; 8] = [
    "源文件 / 目录",
    "源后缀",
    "递归目录",
    "输出目录",
    "任务名称",
    "视频后缀",
    "音频后缀",
    "字幕后缀",
];

pub struct Track {
    pub path: PathBuf,
    pub stream: StreamInfo,
    pub checked: bool,
}

#[derive(Default)]
pub struct ExtractForm {
    pub source: String,
    suffix: String,
    recursive: bool,
    output: String,
    output_manual: bool,
    name: String,
    formats: [String; 3],
    pub focus: usize,
    pub tracks: Vec<Track>,
    pub notes: Vec<String>,
    pending: Option<Receiver<Result<(PathBuf, StreamInfo), String>>>,
    reprobe: Option<Instant>,
    probed: bool,
}

impl ExtractForm {
    pub fn values(&self) -> [String; 8] {
        [
            self.source.clone(),
            self.suffix.clone(),
            if self.recursive { "是" } else { "否" }.into(),
            self.output.clone(),
            self.name.clone(),
            self.formats[0].clone(),
            self.formats[1].clone(),
            self.formats[2].clone(),
        ]
    }

    pub fn probing(&self) -> bool {
        self.pending.is_some() || self.reprobe.is_some()
    }

    fn source_changed(&mut self) {
        self.pending = None;
        self.probed = false;
        self.tracks.clear();
        self.notes.clear();
        self.reprobe = Some(Instant::now() + Duration::from_millis(400));
    }

    fn edit(&mut self, change: impl FnOnce(&mut String)) {
        let value = match self.focus {
            0 => &mut self.source,
            1 => &mut self.suffix,
            3 => &mut self.output,
            4 => &mut self.name,
            5..=7 => &mut self.formats[self.focus - 5],
            _ => return,
        };
        change(value);
        if self.focus == 3 {
            self.output_manual = !self.output.trim().is_empty();
        }
        if self.focus <= 1 {
            self.source_changed();
            if self.focus == 0 && !self.output_manual {
                self.output = default_output_dir(&self.source)
                    .to_string_lossy()
                    .into_owned();
            }
        }
    }
}

impl App {
    pub fn open_extract_form(&mut self) {
        self.edit_id = None;
        let source = self.startup_dir.to_string_lossy().into_owned();
        self.extract = ExtractForm {
            output: default_output_dir(&source).to_string_lossy().into_owned(),
            source,
            ..ExtractForm::default()
        };
        self.mode = Mode::Extract;
        self.start_extract_probe();
    }

    fn start_extract_probe(&mut self) {
        let form = &mut self.extract;
        form.tracks.clear();
        form.notes.clear();
        form.reprobe = None;
        form.probed = false;
        form.focus = form.focus.min(FIELD_LABELS.len() - 1);
        let source = self.startup_dir.join(form.source.trim());
        let output = self.startup_dir.join(form.output.trim());
        let suffix = form.suffix.clone();
        let recursive = form.recursive;
        let (tx, rx) = mpsc::channel();
        form.pending = Some(rx);
        std::thread::spawn(move || {
            let inputs = if source.is_file() {
                Ok(vec![source])
            } else {
                scan_inputs_with(&source, &output, recursive, &suffix)
            };
            let inputs = match inputs {
                Ok(inputs) if !inputs.is_empty() => inputs,
                Ok(_) => {
                    let _ = tx.send(Err("没有找到可探测的视频".into()));
                    return;
                }
                Err(error) => {
                    let _ = tx.send(Err(format!("读取源路径失败：{error}")));
                    return;
                }
            };
            for path in inputs {
                match media::probe(&path) {
                    Ok(info) => {
                        for stream in info.streams {
                            if stream.kind.is_some_and(supports_track)
                                && tx.send(Ok((path.clone(), stream))).is_err()
                            {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        if tx
                            .send(Err(format!("{}：{error}", path.display())))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        });
    }

    pub fn poll_extract(&mut self) {
        if self.mode != Mode::Extract {
            return;
        }
        if self
            .extract
            .reprobe
            .is_some_and(|when| Instant::now() >= when)
        {
            self.start_extract_probe();
        }
        let form = &mut self.extract;
        let Some(rx) = &form.pending else { return };
        for _ in 0..64 {
            match rx.try_recv() {
                Ok(Ok((path, stream))) => form.tracks.push(Track {
                    path,
                    stream,
                    checked: false,
                }),
                Ok(Err(error)) => form.notes.push(error),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    form.pending = None;
                    form.probed = true;
                    break;
                }
            }
        }
    }

    pub fn handle_extract_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let form = &mut self.extract;
        let max_focus = FIELD_LABELS.len() + form.tracks.len() - 1;
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.extract = ExtractForm::default();
            }
            KeyCode::Char('r') if ctrl => self.start_extract_probe(),
            KeyCode::Char('s') if ctrl => self.preview_extract(),
            KeyCode::Char('u') if ctrl => form.edit(String::clear),
            KeyCode::Char('a') if ctrl => {
                let check = !form.tracks.iter().all(|track| track.checked);
                for track in &mut form.tracks {
                    track.checked = check;
                }
            }
            KeyCode::Tab | KeyCode::Down | KeyCode::Enter => {
                form.focus = (form.focus + 1).min(max_focus)
            }
            KeyCode::BackTab | KeyCode::Up => form.focus = form.focus.saturating_sub(1),
            KeyCode::PageDown => form.focus = (form.focus + 10).min(max_focus),
            KeyCode::PageUp => form.focus = form.focus.saturating_sub(10),
            KeyCode::Char(' ') if form.focus == 2 => {
                form.recursive = !form.recursive;
                form.source_changed();
            }
            KeyCode::Char(' ') if form.focus >= FIELD_LABELS.len() => {
                if let Some(track) = form.tracks.get_mut(form.focus - FIELD_LABELS.len()) {
                    track.checked = !track.checked;
                }
            }
            KeyCode::Backspace => form.edit(|text| {
                text.pop();
            }),
            KeyCode::Char(ch) if !ctrl => form.edit(|text| text.push(ch)),
            _ => {}
        }
    }

    fn preview_extract(&mut self) {
        let form = &self.extract;
        if !form.probed {
            self.status = "请等探测完成后再创建提取任务".into();
            return;
        }
        let mut jobs = Vec::new();
        let output = if form.output.trim().is_empty() {
            default_output_dir(&form.source)
        } else {
            self.startup_dir.join(form.output.trim())
        };
        if output.exists() && !output.is_dir() {
            self.status = "输出路径不是目录".into();
            return;
        }
        for track in form.tracks.iter().filter(|track| track.checked) {
            let suffix = match track.stream.kind {
                Some(StreamKind::Video) => &form.formats[0],
                Some(StreamKind::Audio) => &form.formats[1],
                Some(StreamKind::Subtitle) => &form.formats[2],
                _ => "",
            };
            match build_track_job(&track.path, &track.stream, &output, suffix) {
                Ok(job) => jobs.push(job),
                Err(error) => {
                    self.status = error;
                    return;
                }
            }
        }
        if jobs.is_empty() {
            self.status = "至少需要勾选一条要提取的流".into();
            return;
        }
        if let Err(error) = finish_plan(&mut jobs) {
            self.status = error;
            return;
        }
        let name = if form.name.trim().is_empty() {
            default_batch_name(&form.source)
        } else {
            form.name.trim().into()
        };
        let mut task = Task::new(new_id("task"), format!("提取 · {name}"), name);
        task.summary = format!("按轨提取 · {} 条流", jobs.len());
        task.output = output.to_string_lossy().into_owned();
        task.source = self
            .startup_dir
            .join(form.source.trim())
            .to_string_lossy()
            .into_owned();
        for job in jobs {
            let input = batcher_core::command::input_paths(&job.argv)
                .next()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy();
            task.subtasks.push(Subtask {
                name: format!("{} · {input}", job.label),
                status: Status::Queued,
                progress: 0.0,
                duration: String::new(),
            });
            task.commands.push(job.argv);
            task.outputs.push(job.output.to_string_lossy().into_owned());
        }
        task.command = task.commands[0].clone();
        for note in &form.notes {
            log(&mut task, LogLevel::Warn, note.clone());
        }
        self.preview(task, Mode::Extract);
    }
}

type TrackProbeResult = Result<(Vec<ExtractCandidate>, Vec<String>), String>;

/// 新建任务表单的探测上下文。结果写回 Draft 的临时字段，这里只保留异步接收端和去抖状态。
#[derive(Default)]
pub struct TaskProbe {
    pub key: Option<String>,
    pub rx: Option<Receiver<TrackProbeResult>>,
    pub due: Option<Instant>,
    pub restore_picks: bool,
}

impl App {
    pub fn reset_new_task_probe(&mut self) {
        self.task_probe = TaskProbe::default();
        self.draft.extract_candidates.clear();
        self.draft.extract_probe_pending = false;
        self.draft.extract_probe_done = false;
        self.draft.extract_probe_error = None;
        self.draft.extract_probe_notes.clear();
    }

    pub(crate) fn new_task_probe_params(&self) -> Option<(PathBuf, PathBuf, String, bool)> {
        if !self.draft.extraction_enabled() {
            return None;
        }
        let source_text = self.draft.source.trim();
        if source_text.is_empty() {
            return None;
        }
        let raw_source = self.startup_dir.join(source_text);
        let source = raw_source
            .canonicalize()
            .unwrap_or_else(|_| raw_source.clone());
        let output_text = self.draft.output.trim();
        let raw_output = if output_text.is_empty() {
            default_output_dir(&source.to_string_lossy())
        } else {
            self.startup_dir.join(output_text)
        };
        let output = raw_output.canonicalize().unwrap_or(raw_output);
        Some((
            source,
            output,
            self.draft.resolved_input_format(),
            self.draft.recursive,
        ))
    }

    fn key_from_params(params: &(PathBuf, PathBuf, String, bool)) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            params.0.display(),
            params.1.display(),
            params.2,
            params.3
        )
    }

    pub fn new_task_probe_key(&self) -> Option<String> {
        self.new_task_probe_params()
            .map(|params| Self::key_from_params(&params))
    }

    /// 源路径、输出目录、输入后缀或递归开关变化后，旧探测结果和勾选全部失效。
    pub fn sync_new_task_probe(&mut self) {
        if self.mode != Mode::NewTask {
            return;
        }
        let params = self.new_task_probe_params();
        let key = self.new_task_probe_key();
        if self.task_probe.key == key {
            return;
        }
        let old_key = self.task_probe.key.take();
        self.task_probe.rx = None;
        self.task_probe.due = None;
        self.draft.extract_candidates.clear();
        self.draft.extract_probe_pending = false;
        self.draft.extract_probe_done = false;
        self.draft.extract_probe_error = None;
        self.draft.extract_probe_notes.clear();
        let restore = std::mem::take(&mut self.task_probe.restore_picks);
        if !restore {
            self.draft.extract_picks.clear();
        }
        self.task_probe.key = key;
        if let Some(params) = params {
            let immediate = restore || old_key.is_none();
            self.draft.extract_probe_pending = true;
            if immediate {
                self.start_new_task_probe(params);
            } else {
                self.task_probe.due = Some(Instant::now() + Duration::from_millis(300));
            }
        } else {
            self.draft.extract_probe_pending = false;
        }
        if self.draft.field >= self.draft.field_list().len() {
            self.draft.normalize_focus();
        }
    }

    pub(crate) fn start_new_task_probe(&mut self, params: (PathBuf, PathBuf, String, bool)) {
        let (source, output, input_format, recursive) = params;
        let (tx, rx) = mpsc::channel();
        self.task_probe.rx = Some(rx);
        self.task_probe.due = None;
        self.draft.extract_candidates.clear();
        self.draft.extract_probe_pending = true;
        self.draft.extract_probe_done = false;
        self.draft.extract_probe_error = None;
        self.draft.extract_probe_notes.clear();
        std::thread::spawn(move || {
            let _ = tx.send(probe_audio_subtitles(
                &source,
                &output,
                &input_format,
                recursive,
            ));
        });
    }

    pub fn poll_new_task_probe(&mut self) {
        if self.mode != Mode::NewTask {
            return;
        }
        self.sync_new_task_probe();
        if self.task_probe.rx.is_none()
            && let Some(due) = self.task_probe.due
            && Instant::now() >= due
            && let Some(params) = self.new_task_probe_params()
        {
            self.start_new_task_probe(params);
        }
        let Some(rx) = self.task_probe.rx.take() else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(Ok((candidates, notes))) => {
                    self.draft.extract_candidates = candidates;
                    self.draft.extract_probe_notes = notes;
                    self.draft.extract_probe_error = None;
                    let candidates = self.draft.extract_candidates.clone();
                    self.draft
                        .extract_picks
                        .retain(|pick| candidates.iter().any(|candidate| candidate.matches(pick)));
                }
                Ok(Err(error)) => {
                    self.draft.extract_candidates.clear();
                    self.draft.extract_probe_notes.clear();
                    self.draft.extract_probe_error = Some(error);
                }
                Err(TryRecvError::Empty) => {
                    self.task_probe.rx = Some(rx);
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.draft.extract_probe_pending = false;
                    self.draft.extract_probe_done = true;
                    self.task_probe.due = None;
                    self.draft.normalize_focus();
                    return;
                }
            }
        }
    }
}

/// 探测输入里的音频/字幕流；单个文件 probe 失败只记提示，全部失败才作为错误返回。
pub fn probe_audio_subtitles(
    source: &Path,
    output: &Path,
    input_format: &str,
    recursive: bool,
) -> Result<(Vec<ExtractCandidate>, Vec<String>), String> {
    let inputs = if source.is_file() {
        vec![source.to_path_buf()]
    } else {
        scan_inputs_with(source, output, recursive, input_format)
            .map_err(|error| format!("扫描源目录失败：{error}"))?
    };
    if inputs.is_empty() {
        return Err("没有找到匹配的视频文件".into());
    }
    let mut candidates = Vec::new();
    let mut notes = Vec::new();
    let mut probed = 0usize;
    for input in inputs {
        match media::probe(&input) {
            Ok(info) => {
                probed += 1;
                for stream in info.streams {
                    if matches!(stream.kind, Some(StreamKind::Audio | StreamKind::Subtitle)) {
                        candidates.push(ExtractCandidate {
                            input: input.clone(),
                            stream,
                        });
                    }
                }
            }
            Err(error) => notes.push(format!("{}：{error}", input.display())),
        }
    }
    if probed == 0 && !notes.is_empty() {
        return Err(notes.join("；"));
    }
    Ok((candidates, notes))
}
