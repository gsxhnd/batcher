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

/// CRF 只对 x264/x265 与硬件编码器生效。
pub fn preset_uses_crf(preset: &Preset) -> bool {
    !matches!(preset.codec.as_str(), "copy" | "prores_ks")
}

/// 与 core 的 build_command 保持一致的命令行摘要，用于在预设页预览。
pub fn preset_summary(preset: &Preset) -> String {
    if let Some(args) = &preset.command_args {
        return args.clone();
    }
    let video = match preset.codec.as_str() {
        "copy" => "-c:v copy".to_string(),
        "prores_ks" => "-c:v prores_ks -profile:v 2".to_string(),
        "h264_videotoolbox" => format!(
            "-c:v h264_videotoolbox -q:v {:.0}",
            (51.0 - preset.crf).max(1.0)
        ),
        "hevc_nvenc" => format!("-c:v hevc_nvenc -cq {:.0}", preset.crf),
        codec => format!(
            "-c:v {codec} -preset {} -crf {:.0}",
            if preset.speed.is_empty() {
                "medium"
            } else {
                &preset.speed
            },
            preset.crf
        ),
    };
    let scale = match preset.resolution.as_str() {
        "1080p" => " -vf scale=1920:-2",
        "720p" => " -vf scale=1280:-2",
        "portrait" => " -vf scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920",
        _ => "",
    };
    let audio = match preset.audio.as_str() {
        "aac192" => "-c:a aac -b:a 192k",
        "none" => "-an",
        _ => "-c:a copy",
    };
    let fast = if preset.faststart {
        " -movflags +faststart"
    } else {
        ""
    };
    let extra = preset.args.trim();
    if extra.is_empty() {
        format!("{video}{scale} {audio}{fast}")
    } else {
        format!("{video}{scale} {audio}{fast} {extra}")
    }
}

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

pub struct SubtitleDraft {
    pub subtitle: String,
    pub font: String,
    pub language: usize,
    pub default: bool,
}

pub const LANGUAGES: [&str; 4] = ["zho", "eng", "jpn", ""];

pub fn language_label(lang: Lang, index: usize) -> &'static str {
    match index {
        0 => tr(lang, "简体中文", "Simplified Chinese"),
        1 => "English",
        2 => "日本語",
        _ => tr(lang, "跟随原字幕", "Follow source subtitles"),
    }
}

pub struct TaskDraft {
    pub source: String,
    pub output: String,
    pub queue_name: String,
    pub preset: usize,
    pub burn_subtitles: bool,
    pub groups: Vec<SubtitleDraft>,
    pub overwrite: bool,
}

impl TaskDraft {
    pub fn new(source: &str, output: &str) -> Self {
        Self {
            source: source.to_string(),
            output: output.to_string(),
            queue_name: String::new(),
            preset: 0,
            burn_subtitles: true,
            groups: Vec::new(),
            overwrite: false,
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
