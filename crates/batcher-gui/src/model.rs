//! 界面层的数据模型。
//!
//! 任务、预设、状态与日志直接复用 `batcher-core` 的类型（界面不再自己存一份），
//! 这里只补充展示需要的扩展：多语言标签、图标与配色，以及表单草稿。

use std::path::{Path, PathBuf};

use batcher_core::media::{MediaInfo, StreamKind as CoreStreamKind};
use batcher_core::model::{LogLevel as CoreLogLevel, Preset, Task};
use cpui::{Color, IconName, Theme};

use crate::i18n::{Lang, tr};

pub use batcher_core::model::Status;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Queue,
    Workspace,
    Presets,
    Settings,
}

/// 状态在界面上的呈现：标签、图标与配色。
///
/// core 的 `Status::label()` 是不带语言的中文标签，会遮蔽同名方法，
/// 所以这里改名为 `label_for`。
pub trait StatusExt {
    fn label_for(self, lang: Lang) -> &'static str;
    fn icon(self) -> IconName;
    fn color(self, t: &Theme) -> Color;
}

impl StatusExt for Status {
    fn label_for(self, lang: Lang) -> &'static str {
        match self {
            Status::Queued => tr(lang, "等待中", "Queued"),
            Status::Running => tr(lang, "执行中", "Running"),
            Status::Paused => tr(lang, "已暂停", "Paused"),
            Status::Done => tr(lang, "已完成", "Done"),
            Status::Failed => tr(lang, "失败", "Failed"),
            Status::Skipped => tr(lang, "已跳过", "Skipped"),
            Status::Cancelled => tr(lang, "已取消", "Cancelled"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Status::Running => IconName::Loader,
            Status::Queued => IconName::Clock,
            Status::Paused => IconName::Pause,
            Status::Done => IconName::Success,
            Status::Failed => IconName::Error,
            Status::Skipped | Status::Cancelled => IconName::Pause,
        }
    }

    fn color(self, t: &Theme) -> Color {
        match self {
            Status::Running => t.accent,
            Status::Queued => t.muted_foreground,
            Status::Paused => t.warning,
            Status::Done => t.success,
            Status::Failed => t.danger,
            Status::Skipped | Status::Cancelled => t.muted_foreground,
        }
    }
}

/// 日志级别在界面上的呈现。
pub trait LogLevelExt {
    fn tag(self) -> &'static str;
    fn color(self, t: &Theme) -> Color;
}

impl LogLevelExt for CoreLogLevel {
    fn tag(self) -> &'static str {
        match self {
            CoreLogLevel::Info => "INFO",
            CoreLogLevel::Ok => "OK",
            CoreLogLevel::Warn => "WARN",
            CoreLogLevel::Error => "ERR",
            CoreLogLevel::Command => "CMD",
        }
    }

    fn color(self, t: &Theme) -> Color {
        match self {
            CoreLogLevel::Info => t.muted_foreground,
            CoreLogLevel::Ok => t.success,
            CoreLogLevel::Warn => t.warning,
            CoreLogLevel::Error => t.danger,
            CoreLogLevel::Command => t.accent,
        }
    }
}

// ---- 预设：core 用字符串，界面用下拉索引，这里负责双向映射 ----

pub const CODECS: [&str; 6] = [
    "libx264",
    "libx265",
    "h264_videotoolbox",
    "hevc_nvenc",
    "copy",
    "prores_ks",
];

pub const SPEEDS: [&str; 5] = ["ultrafast", "fast", "medium", "slow", "veryslow"];

pub const RESOLUTIONS: [&str; 4] = ["keep", "1080p", "720p", "portrait"];

pub const AUDIOS: [&str; 3] = ["copy", "aac192", "none"];

pub fn codec_index(codec: &str) -> usize {
    CODECS.iter().position(|c| *c == codec).unwrap_or(0)
}

pub fn speed_index(speed: &str) -> usize {
    SPEEDS.iter().position(|s| *s == speed).unwrap_or(2)
}

pub fn resolution_index(resolution: &str) -> usize {
    RESOLUTIONS
        .iter()
        .position(|r| *r == resolution)
        .unwrap_or(0)
}

pub fn audio_index(audio: &str) -> usize {
    AUDIOS.iter().position(|a| *a == audio).unwrap_or(0)
}

pub fn codec_label(lang: Lang, index: usize) -> &'static str {
    match index {
        0 => "H.264 (libx264)",
        1 => "H.265 / HEVC (libx265)",
        2 => "Apple VideoToolbox H.264",
        3 => "NVIDIA NVENC HEVC",
        4 => tr(lang, "无损复制 (-c copy)", "Lossless copy (-c copy)"),
        _ => "ProRes 422 (prores_ks)",
    }
}

pub fn speed_label(lang: Lang, index: usize) -> &'static str {
    match index {
        0 => tr(lang, "ultrafast · 最快", "ultrafast · Fastest"),
        1 => tr(lang, "fast · 较快", "fast · Fast"),
        2 => tr(lang, "medium · 均衡", "medium · Balanced"),
        3 => tr(lang, "slow · 较慢", "slow · Slow"),
        _ => tr(lang, "veryslow · 最慢", "veryslow · Slowest"),
    }
}

pub fn resolution_label(lang: Lang, index: usize) -> &'static str {
    match index {
        1 => "1920×1080",
        2 => "1280×720",
        3 => tr(lang, "1080×1920 竖屏", "1080×1920 Portrait"),
        _ => tr(lang, "保持原样", "Keep original"),
    }
}

pub fn audio_label(lang: Lang, index: usize) -> &'static str {
    match index {
        1 => "AAC · 192 kbps",
        2 => tr(lang, "移除音频", "Remove audio"),
        _ => tr(lang, "直接复制 (-c:a copy)", "Copy stream (-c:a copy)"),
    }
}

/// 预设的图标按编码器区分。
pub fn preset_icon(preset: &Preset) -> IconName {
    match preset.codec.as_str() {
        "libx264" => IconName::Film,
        "libx265" => IconName::Archive,
        "h264_videotoolbox" => IconName::Cpu,
        "hevc_nvenc" => IconName::Zap,
        "copy" => IconName::Copy,
        "prores_ks" => IconName::Database,
        _ => IconName::Smartphone,
    }
}

pub fn preset_tags(lang: Lang, preset: &Preset) -> String {
    format!(
        "{} · {}",
        codec_label(lang, codec_index(&preset.codec)),
        resolution_label(lang, resolution_index(&preset.resolution))
    )
}

pub use batcher_core::presets::{preset_args as preset_summary, preset_uses_crf};

// ---- 工作区文件 ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Video,
    Product,
}

impl FileKind {
    pub fn icon(self) -> IconName {
        match self {
            FileKind::Video => IconName::FileVideo,
            FileKind::Product => IconName::Package,
        }
    }

    pub fn color(self, t: &Theme) -> Color {
        match self {
            FileKind::Video => t.accent,
            FileKind::Product => t.success,
        }
    }
}

/// 工作区里的一个文件。探测信息不放在这里，由 engine 的缓存按路径提供。
#[derive(Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub kind: FileKind,
    pub selected: bool,
    /// 是否位于输出目录（result/）下：只能查看，不能作为任务源。
    pub product: bool,
}

impl FileEntry {
    pub fn from_path(path: &Path, output_dir: &Path) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let product = path.starts_with(output_dir);
        Self {
            path: path.to_path_buf(),
            name,
            kind: if product {
                FileKind::Product
            } else {
                FileKind::Video
            },
            selected: false,
            product,
        }
    }
}

/// 流类型在界面上的呈现。
pub fn stream_kind_label(lang: Lang, kind: CoreStreamKind) -> &'static str {
    match kind {
        CoreStreamKind::Video => tr(lang, "视频", "Video"),
        CoreStreamKind::Audio => tr(lang, "音频", "Audio"),
        CoreStreamKind::Subtitle => tr(lang, "字幕", "Subtitle"),
        CoreStreamKind::Attachment => tr(lang, "附件", "Attachment"),
        CoreStreamKind::Data => tr(lang, "数据", "Data"),
        CoreStreamKind::Other => tr(lang, "其他", "Other"),
    }
}

pub fn stream_kind_icon(kind: CoreStreamKind) -> IconName {
    match kind {
        CoreStreamKind::Video => IconName::Video,
        CoreStreamKind::Audio => IconName::Music,
        CoreStreamKind::Subtitle => IconName::FileText,
        CoreStreamKind::Attachment => IconName::FileFont,
        _ => IconName::File,
    }
}

pub fn stream_kind_color(kind: CoreStreamKind, t: &Theme) -> Color {
    match kind {
        CoreStreamKind::Video => t.accent,
        CoreStreamKind::Audio => Color::hex(0x0ea5e9),
        CoreStreamKind::Subtitle => t.warning,
        CoreStreamKind::Attachment => t.success,
        _ => t.muted_foreground,
    }
}

/// 流清单标题里的类型统计，例如 `视频 1 · 音频 2 · 字幕 1`。
pub fn stream_kind_counts(lang: Lang, info: &MediaInfo) -> String {
    let mut parts = Vec::new();
    for kind in [
        CoreStreamKind::Video,
        CoreStreamKind::Audio,
        CoreStreamKind::Subtitle,
        CoreStreamKind::Attachment,
    ] {
        let n = info.streams_of(kind).count();
        if n > 0 {
            parts.push(format!("{} {n}", stream_kind_label(lang, kind)));
        }
    }
    if parts.is_empty() {
        tr(lang, "无流信息", "No streams").to_string()
    } else {
        parts.join(" · ")
    }
}

// ---- 表单草稿 ----

/// 内置字幕语言：ISO 639-2 代码与默认轨道名称。
pub struct LanguageOption {
    pub code: &'static str,
    /// 轨道名称（title）的默认值，用户可以覆盖。
    pub title: &'static str,
    zh: &'static str,
    en: &'static str,
}

/// 简体中文用 `zho`、繁体中文用 `chi`（ISO 639-2 的两个中文代码），
/// 轨道名称再区分简繁，播放器里能直接分辨。
pub const LANGUAGES: [LanguageOption; 5] = [
    LanguageOption {
        code: "zho",
        title: "简体中文",
        zh: "简体中文",
        en: "Simplified Chinese",
    },
    LanguageOption {
        code: "chi",
        title: "繁体中文",
        zh: "繁体中文",
        en: "Traditional Chinese",
    },
    LanguageOption {
        code: "eng",
        title: "English",
        zh: "English",
        en: "English",
    },
    LanguageOption {
        code: "jpn",
        title: "日本語",
        zh: "日本語",
        en: "Japanese",
    },
    LanguageOption {
        code: "",
        title: "",
        zh: "跟随原字幕",
        en: "Follow source subtitles",
    },
];

pub fn language_label(lang: Lang, index: usize) -> &'static str {
    LANGUAGES
        .get(index)
        .map(|option| tr(lang, option.zh, option.en))
        .unwrap_or_else(|| tr(lang, "跟随原字幕", "Follow source subtitles"))
}

pub fn language_code(index: usize) -> &'static str {
    LANGUAGES.get(index).map(|option| option.code).unwrap_or("")
}

pub fn language_title(index: usize) -> &'static str {
    LANGUAGES
        .get(index)
        .map(|option| option.title)
        .unwrap_or("")
}

/// 一条字幕流的表单状态。
pub struct SubtitleDraft {
    /// 勾选后按「视频同名 + 后缀」在视频所在目录匹配字幕文件。
    pub same_name: bool,
    /// 同名匹配用的后缀，例如 `srt`、`zh.srt`。
    pub suffix: String,
    /// 不勾选同名时直接指定的字幕文件。
    pub file: String,
    pub language: usize,
    /// 轨道名称；留空时使用所选语言的默认名称。
    pub title: String,
    pub default: bool,
}

pub struct TaskDraft {
    pub source: String,
    pub output: String,
    pub queue_name: String,
    pub preset: usize,
    /// 「添加字幕」操作开关。
    pub add_subtitle: bool,
    /// 字幕流列表，可添加多条。
    pub groups: Vec<SubtitleDraft>,
    /// 「内嵌字体」操作开关。
    pub add_fonts: bool,
    pub fonts_dir: String,
    /// 上一次扫描过的字体目录，避免每帧重复读盘。
    pub fonts_scanned: String,
    /// 会打包进视频容器的字体文件。
    pub font_files: Vec<PathBuf>,
    /// 扫描字体目录时的错误说明。
    pub fonts_error: String,
    pub overwrite: bool,
}

impl TaskDraft {
    pub fn new(source: &str, output: &str) -> Self {
        Self {
            source: source.to_string(),
            output: output.to_string(),
            queue_name: String::new(),
            preset: 0,
            add_subtitle: false,
            groups: Vec::new(),
            add_fonts: false,
            fonts_dir: String::new(),
            fonts_scanned: String::new(),
            font_files: Vec::new(),
            fonts_error: String::new(),
            overwrite: false,
        }
    }

    /// 字体目录变化时重新扫描，列出将被打包进视频容器的字体文件。
    pub fn sync_fonts(&mut self, dir: &Path) {
        let dir = dir.to_string_lossy().into_owned();
        if dir == self.fonts_scanned {
            return;
        }
        self.fonts_scanned = dir.clone();
        self.font_files.clear();
        self.fonts_error.clear();
        if self.fonts_dir.trim().is_empty() {
            return;
        }
        match batcher_core::media::scan_fonts(&dir) {
            Ok(files) => self.font_files = files,
            Err(error) => self.fonts_error = error.to_string(),
        }
    }
}

pub struct ExtractDraft {
    pub source: String,
    pub video: bool,
    pub audio: bool,
    pub subtitle: bool,
    pub overwrite: bool,
}

impl ExtractDraft {
    pub fn new(source: &str) -> Self {
        Self {
            source: source.to_string(),
            video: true,
            audio: true,
            subtitle: true,
            overwrite: false,
        }
    }
}

/// 任务是否属于「进行中」筛选。
pub fn is_active(task: &Task) -> bool {
    matches!(
        task.status,
        Status::Running | Status::Paused | Status::Queued
    )
}

/// 任务是否已经结束。
pub fn is_finished(task: &Task) -> bool {
    matches!(
        task.status,
        Status::Done | Status::Failed | Status::Skipped | Status::Cancelled
    )
}
