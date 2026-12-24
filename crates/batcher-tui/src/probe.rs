use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use batcher_core::media::{self, StreamKind, scan_inputs_with};

use crate::app::{App, Mode};
use crate::task_form::{Draft, ExtractCandidate};

type TrackProbeResult = Result<(Vec<ExtractCandidate>, Vec<String>), String>;

/// 新建任务表单的探测上下文。结果写回 Draft 的临时字段，这里只保留异步接收端和去抖状态。
#[derive(Default)]
pub struct TaskProbe {
    pub key: Option<ProbeInputs>,
    rx: Option<Receiver<TrackProbeResult>>,
    pub due: Option<Instant>,
    pub restore_picks: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ProbeInputs {
    source: PathBuf,
    output: PathBuf,
    input_format: String,
    recursive: bool,
}

impl Draft {
    fn clear_probe_result(&mut self) {
        self.extract_candidates.clear();
        self.extract_probe_pending = false;
        self.extract_probe_done = false;
        self.extract_probe_error = None;
        self.extract_probe_notes.clear();
    }
}

impl App {
    pub fn reset_new_task_probe(&mut self) {
        self.task_probe = TaskProbe::default();
        self.draft.clear_probe_result();
    }

    pub fn new_task_probe_key(&self) -> Option<ProbeInputs> {
        if !self.draft.extraction_enabled() {
            return None;
        }
        let (source, output) = self.draft.source_and_output(&self.startup_dir)?;
        Some(ProbeInputs {
            source,
            output: output.canonicalize().unwrap_or(output),
            input_format: self.draft.resolved_input_format(),
            recursive: self.draft.recursive,
        })
    }

    /// 源路径、输出目录、输入后缀或递归开关变化后，旧探测结果和勾选全部失效。
    pub fn sync_new_task_probe(&mut self) {
        if self.mode != Mode::NewTask {
            return;
        }
        let key = self.new_task_probe_key();
        if self.task_probe.key == key {
            return;
        }
        let first_probe = self.task_probe.key.is_none();
        self.task_probe.rx = None;
        self.task_probe.due = None;
        self.draft.clear_probe_result();
        let restore = std::mem::take(&mut self.task_probe.restore_picks);
        if !restore {
            self.draft.extract_picks.clear();
        }
        self.task_probe.key = key;
        if self.task_probe.key.is_some() {
            self.draft.extract_probe_pending = true;
            if restore || first_probe {
                self.flush_new_task_probe();
            } else {
                self.task_probe.due = Some(Instant::now() + Duration::from_millis(300));
            }
        }
        if self.draft.field >= self.draft.field_list().len() {
            self.draft.normalize_focus();
        }
    }

    pub(crate) fn flush_new_task_probe(&mut self) {
        if self.task_probe.rx.is_some() {
            return;
        }
        let Some(inputs) = self.task_probe.key.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.task_probe.rx = Some(rx);
        self.task_probe.due = None;
        self.draft.clear_probe_result();
        self.draft.extract_probe_pending = true;
        std::thread::spawn(move || {
            let _ = tx.send(probe_audio_subtitles(inputs));
        });
    }

    pub fn poll_new_task_probe(&mut self) {
        if self.mode != Mode::NewTask {
            return;
        }
        self.sync_new_task_probe();
        if self.task_probe.due.is_some_and(|due| Instant::now() >= due) {
            self.flush_new_task_probe();
        }
        let Some(rx) = self.task_probe.rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((candidates, notes))) => {
                if !self.draft.extract_picks.is_empty() {
                    let available: HashSet<_> =
                        candidates.iter().map(ExtractCandidate::key).collect();
                    self.draft
                        .extract_picks
                        .retain(|pick| available.contains(&pick.key()));
                }
                self.draft.extract_candidates = candidates;
                self.draft.extract_probe_notes = notes;
            }
            Ok(Err(error)) => self.draft.extract_probe_error = Some(error),
            Err(TryRecvError::Empty) => {
                self.task_probe.rx = Some(rx);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.draft.extract_probe_error = Some("探测线程提前结束".into())
            }
        }
        self.draft.extract_probe_pending = false;
        self.draft.extract_probe_done = true;
        self.draft.normalize_focus();
    }
}

/// 探测输入里的音频/字幕流；单个文件 probe 失败只记提示，全部失败才作为错误返回。
fn probe_audio_subtitles(inputs: ProbeInputs) -> TrackProbeResult {
    let files = scan_inputs_with(
        inputs.source,
        inputs.output,
        inputs.recursive,
        &inputs.input_format,
    )
    .map_err(|error| format!("扫描源目录失败：{error}"))?;
    if files.is_empty() {
        return Err("没有找到匹配的视频文件".into());
    }
    let mut candidates = Vec::new();
    let mut notes = Vec::new();
    let mut probed = 0usize;
    for input in files {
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
