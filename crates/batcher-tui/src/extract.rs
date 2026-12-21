use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use batcher_core::command::{build_track_job, supports_track};
use batcher_core::media::{self, StreamInfo, StreamKind, scan_inputs_with};
use batcher_core::model::Task;
use batcher_core::plan::TaskPlan;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Mode, new_id};
use crate::task_form::{default_batch_name, default_output_dir};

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
            let inputs = scan_inputs_with(&source, &output, recursive, &suffix);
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
        let job_count = jobs.len();
        let plan = match TaskPlan::new(jobs, form.notes.clone()) {
            Ok(plan) => plan,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        let name = if form.name.trim().is_empty() {
            default_batch_name(&form.source)
        } else {
            form.name.trim().into()
        };
        let mut task = Task::new(new_id("task"), format!("提取 · {name}"), name);
        task.summary = format!("按轨提取 · {job_count} 条流");
        task.output = output.to_string_lossy().into_owned();
        task.source = self
            .startup_dir
            .join(form.source.trim())
            .to_string_lossy()
            .into_owned();
        self.preview(plan.into_task(task, ""), Mode::Extract);
    }
}
