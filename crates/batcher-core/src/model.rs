use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Skipped,
    Cancelled,
}

impl Default for Status {
    fn default() -> Self {
        Status::Queued
    }
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "等待中",
            Status::Running => "执行中",
            Status::Paused => "已暂停",
            Status::Done => "已完成",
            Status::Failed => "失败",
            Status::Skipped => "已跳过",
            Status::Cancelled => "已取消",
        }
    }

    pub fn marker(self) -> char {
        match self {
            Status::Queued => '○',
            Status::Running => '▶',
            Status::Paused => '‖',
            Status::Done => '✓',
            Status::Failed => '✗',
            Status::Skipped => '−',
            Status::Cancelled => '×',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subtask {
    pub name: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub duration: String,
}

impl Subtask {
    pub fn fraction(&self) -> f32 {
        match self.status {
            Status::Done | Status::Skipped => 1.0,
            Status::Queued => 0.0,
            _ => self.progress.clamp(0.0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Ok,
    Warn,
    Error,
    Command,
}

impl Default for LogLevel {
    fn default() -> Self {
        LogLevel::Info
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    pub time: String,
    #[serde(default)]
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub status: Status,
    pub duration: String,
    pub logs: Vec<LogLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub queue: String,
    pub summary: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub elapsed: String,
    #[serde(default)]
    pub speed: String,
    pub output: String,
    pub source: String,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub commands: Vec<Vec<String>>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub logs: Vec<LogLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Vec<Attempt>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_form: Option<serde_json::Value>,
}

impl Task {
    pub fn new(id: impl Into<String>, title: impl Into<String>, queue: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            title: title.into(),
            queue: queue.into(),
            summary: String::new(),
            status: Status::Queued,
            elapsed: "—".into(),
            speed: "—".into(),
            output: String::new(),
            source: String::new(),
            subtasks: Vec::new(),
            command: Vec::new(),
            commands: Vec::new(),
            outputs: Vec::new(),
            logs: Vec::new(),
            attempts: Vec::new(),
            task_form: None,
            id,
        }
    }

    pub fn total(&self) -> usize {
        self.subtasks.len()
    }

    pub fn done(&self) -> usize {
        self.subtasks
            .iter()
            .filter(|s| s.status == Status::Done)
            .count()
    }

    pub fn failed(&self) -> usize {
        self.subtasks
            .iter()
            .filter(|s| s.status == Status::Failed)
            .count()
    }

    pub fn progress(&self) -> f32 {
        if self.subtasks.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.subtasks.iter().map(Subtask::fraction).sum();
        (sum / self.subtasks.len() as f32).clamp(0.0, 1.0)
    }

    pub fn current(&self) -> Option<&Subtask> {
        self.subtasks
            .iter()
            .find(|s| matches!(s.status, Status::Running | Status::Failed))
            .or_else(|| self.subtasks.first())
    }

    pub fn start(&mut self) {
        self.status = Status::Running;
        if let Some(sub) = self
            .subtasks
            .iter_mut()
            .find(|s| matches!(s.status, Status::Queued | Status::Failed | Status::Paused))
        {
            sub.status = Status::Running;
            sub.progress = sub.progress.clamp(0.0, 1.0).max(0.05);
        }
    }

    pub fn pause(&mut self) {
        if self.status == Status::Running {
            self.status = Status::Paused;
            if let Some(sub) = self
                .subtasks
                .iter_mut()
                .find(|s| s.status == Status::Running)
            {
                sub.status = Status::Paused;
            }
        }
    }

    pub fn finish(&mut self) {
        self.status = Status::Done;
        for sub in &mut self.subtasks {
            if !matches!(
                sub.status,
                Status::Failed | Status::Skipped | Status::Cancelled
            ) {
                sub.status = Status::Done;
                sub.progress = 1.0;
            }
        }
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        self.status = Status::Failed;
        self.logs.push(LogLine {
            time: now_string(),
            level: LogLevel::Error,
            text: message.into(),
        });
    }
}

pub fn now_string() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hour = (secs / 3600) % 24;
    let minute = (secs / 60) % 60;
    let second = secs % 60;
    format!("{hour:02}:{minute:02}:{second:02}")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    pub codec: String,
    #[serde(default)]
    pub crf: f64,
    pub speed: String,
    pub resolution: String,
    pub audio: String,
    #[serde(default = "default_true")]
    pub faststart: bool,
    #[serde(default = "default_true")]
    pub metadata: bool,
    /// 预设的自定义 ffmpeg 输出参数，追加在结构化选项之后。
    #[serde(default)]
    pub args: String,
    /// 只有显式编辑完整参数时才覆盖结构化预设。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_args: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Preset {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            builtin: false,
            codec: "libx264".into(),
            crf: 20.0,
            speed: "medium".into(),
            resolution: "keep".into(),
            audio: "copy".into(),
            faststart: true,
            metadata: true,
            args: String::new(),
            command_args: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetList {
    pub list: Vec<Preset>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetaRecord {
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtitleGroup {
    pub subtitle: PathBuf,
    pub font: PathBuf,
    pub language: String,
    #[serde(default)]
    pub default_track: bool,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoBatchOption {
    pub input: PathBuf,
    pub output: PathBuf,
    #[serde(default)]
    pub overwrite: bool,
    pub preset: Preset,
    #[serde(default)]
    pub subtitles: Vec<SubtitleGroup>,
    /// 是否启用「视频转码」操作。旧记录缺省为 true，保持原有行为。
    #[serde(default = "default_true")]
    pub convert: bool,
    /// 「添加字幕」操作开关。
    #[serde(default)]
    pub add_subtitle: bool,
    /// 「添加字体」操作开关。
    #[serde(default)]
    pub add_fonts: bool,
    /// 「提取音频」操作开关。
    #[serde(default)]
    pub extract_audio: bool,
    /// 「提取字幕」操作开关。
    #[serde(default)]
    pub extract_subtitle: bool,
    /// 是否递归扫描输入目录的子目录。
    #[serde(default)]
    pub recursive: bool,
    /// 输入视频后缀；留空表示使用已知视频后缀集合。
    #[serde(default)]
    pub input_format: String,
    /// 主视频输出后缀；留空表示沿用源文件名。
    #[serde(default)]
    pub output_format: String,
    /// 手写的高级编码参数（输出侧），覆盖预设里的编码选项。
    #[serde(default)]
    pub advance: String,
    /// 字体文件夹，勾选「添加字体」时使用。
    #[serde(default)]
    pub fonts_path: PathBuf,
    /// 规划阶段解析出的字体文件列表。
    #[serde(default)]
    pub font_files: Vec<PathBuf>,
    /// 提取音频的输出后缀，默认 m4a。
    #[serde(default)]
    pub extract_audio_format: String,
    /// 提取字幕的输出后缀；留空跟随源视频后缀。
    #[serde(default)]
    pub extract_sub_format: String,
    /// 提取后在输出目录额外生成一份去掉已提取轨道的视频。
    #[serde(default)]
    pub remove_extracted: bool,
}

impl VideoBatchOption {
    pub fn new(input: impl Into<PathBuf>, output: impl Into<PathBuf>, preset: Preset) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            overwrite: false,
            preset,
            subtitles: Vec::new(),
            convert: true,
            add_subtitle: false,
            add_fonts: false,
            extract_audio: false,
            extract_subtitle: false,
            recursive: false,
            input_format: String::new(),
            output_format: String::new(),
            advance: String::new(),
            fonts_path: PathBuf::new(),
            font_files: Vec::new(),
            extract_audio_format: String::new(),
            extract_sub_format: String::new(),
            remove_extracted: false,
        }
    }
}

/// 提取任务的选项：只重新封装勾选的流，不重新编码。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractOption {
    pub input: PathBuf,
    pub output: PathBuf,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default = "default_true")]
    pub video: bool,
    #[serde(default = "default_true")]
    pub audio: bool,
    #[serde(default = "default_true")]
    pub subtitle: bool,
    #[serde(default)]
    pub fonts: Vec<PathBuf>,
}

impl ExtractOption {
    pub fn new(input: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            overwrite: false,
            video: true,
            audio: true,
            subtitle: true,
            fonts: Vec::new(),
        }
    }
}
