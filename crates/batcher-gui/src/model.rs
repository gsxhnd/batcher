//! 界面层的数据模型。
//!
//! 任务、预设、状态与日志直接复用 `batcher-core` 的类型（界面不再自己存一份），
//! 这里只补充展示需要的扩展：多语言标签、图标与配色，以及表单草稿。

use std::path::{Path, PathBuf};

use batcher_core::media::StreamKind as CoreStreamKind;
use batcher_core::model::{LogLevel as CoreLogLevel, Preset};
use cpui::{Color, IconName, Theme};
use serde::{Deserialize, Serialize};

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
pub fn preset_tags(lang: Lang, preset: &Preset) -> String {
    format!(
        "{} · {}",
        codec_label(lang, codec_index(&preset.codec)),
        resolution_label(lang, resolution_index(&preset.resolution))
    )
}

pub use batcher_core::presets::{preset_args as preset_summary, preset_uses_crf};

// ---- 工作区文件 ----

/// 工作区里的一个文件。探测信息不放在这里，由 engine 的缓存按路径提供。
#[derive(Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: Option<u64>,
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
            size: path.metadata().ok().map(|metadata| metadata.len()),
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    pub checked_files: Vec<PathBuf>,
    pub show_checked_files: bool,
    pub source_count: crate::engine::SourceCount,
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
            checked_files: Vec::new(),
            show_checked_files: true,
            source_count: crate::engine::SourceCount::default(),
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

// ---- 表单快照：随任务落库，供“修改任务”重新打开表单 ----

/// GUI 创建的转码任务表单快照。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskFormSnapshot {
    pub checked_files: Vec<PathBuf>,
    pub source: String,
    pub output: String,
    pub queue_name: String,
    /// 预设 id：预设顺序变化后仍能找回同一条预设。
    pub preset: String,
    pub add_subtitle: bool,
    pub groups: Vec<SubtitleDraft>,
    pub add_fonts: bool,
    pub fonts_dir: String,
    pub overwrite: bool,
}

/// GUI 创建的提取任务表单快照。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractFormSnapshot {
    pub source: String,
    pub video: bool,
    pub audio: bool,
    pub subtitle: bool,
    pub overwrite: bool,
}

/// 写进 `Task.task_form` 的 GUI 快照；与 TUI 的 `{"draft": …}` 快照互不干扰。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormSnapshot {
    Task(TaskFormSnapshot),
    Extract(ExtractFormSnapshot),
}

impl FormSnapshot {
    /// 按当前草稿与实际使用的预设 id 生成快照。
    pub fn from_task_draft(draft: &TaskDraft, preset_id: &str) -> Self {
        Self::Task(TaskFormSnapshot {
            checked_files: draft.checked_files.clone(),
            source: draft.source.clone(),
            output: draft.output.clone(),
            queue_name: draft.queue_name.clone(),
            preset: preset_id.to_string(),
            add_subtitle: draft.add_subtitle,
            groups: draft.groups.clone(),
            add_fonts: draft.add_fonts,
            fonts_dir: draft.fonts_dir.clone(),
            overwrite: draft.overwrite,
        })
    }

    pub fn from_extract_draft(draft: &ExtractDraft) -> Self {
        Self::Extract(ExtractFormSnapshot {
            source: draft.source.clone(),
            video: draft.video,
            audio: draft.audio,
            subtitle: draft.subtitle,
            overwrite: draft.overwrite,
        })
    }

    /// 从 `Task.task_form` 读出 GUI 快照；不是 GUI 快照或已损坏时返回 `None`。
    pub fn from_task_form(form: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(form.get("gui")?.clone()).ok()
    }

    /// 包装成写进 `Task.task_form` 的 JSON。
    pub fn to_task_form(&self) -> serde_json::Value {
        let mut form = serde_json::Map::new();
        if let Ok(gui) = serde_json::to_value(self) {
            form.insert("gui".into(), gui);
        }
        serde_json::Value::Object(form)
    }
}

impl TaskFormSnapshot {
    /// 还原成可继续编辑的草稿；`preset` 是该预设在当前列表里的下标。
    pub fn into_draft(self, preset: usize) -> TaskDraft {
        let mut draft = TaskDraft::new(&self.source, &self.output);
        draft.checked_files = self.checked_files;
        draft.queue_name = self.queue_name;
        draft.preset = preset;
        draft.add_subtitle = self.add_subtitle;
        draft.groups = self.groups;
        draft.add_fonts = self.add_fonts;
        draft.fonts_dir = self.fonts_dir;
        draft.overwrite = self.overwrite;
        draft
    }
}

impl ExtractFormSnapshot {
    /// 还原成可继续编辑的提取草稿。
    pub fn into_draft(self) -> ExtractDraft {
        ExtractDraft {
            source: self.source,
            video: self.video,
            audio: self.audio,
            subtitle: self.subtitle,
            overwrite: self.overwrite,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_form_snapshot_round_trips_through_task_form() {
        let mut draft = TaskDraft::new("/videos", "/videos/result");
        draft.queue_name = "剧集".into();
        draft.preset = 2;
        draft.add_subtitle = true;
        draft.groups.push(SubtitleDraft {
            same_name: true,
            suffix: "zh.srt".into(),
            file: String::new(),
            language: 0,
            title: "简体中文".into(),
            default: true,
        });
        draft.add_fonts = true;
        draft.fonts_dir = "/fonts".into();
        draft.overwrite = true;
        draft.checked_files.push(PathBuf::from("/videos/a.mkv"));

        let form = FormSnapshot::from_task_draft(&draft, "preset-id").to_task_form();
        let Some(FormSnapshot::Task(restored)) = FormSnapshot::from_task_form(&form) else {
            panic!("应当读回转码任务快照");
        };
        let restored = restored.into_draft(3);
        assert_eq!(restored.source, draft.source);
        assert_eq!(restored.output, draft.output);
        assert_eq!(restored.queue_name, draft.queue_name);
        assert_eq!(restored.preset, 3);
        assert!(restored.add_subtitle && restored.add_fonts && restored.overwrite);
        assert_eq!(restored.fonts_dir, draft.fonts_dir);
        assert_eq!(restored.checked_files, draft.checked_files);
        assert_eq!(restored.groups, draft.groups);
    }

    #[test]
    fn extract_form_snapshot_round_trips_and_ignores_tui_snapshots() {
        let mut draft = ExtractDraft::new("/videos/a.mkv");
        draft.audio = false;
        draft.overwrite = true;
        let form = FormSnapshot::from_extract_draft(&draft).to_task_form();
        let Some(FormSnapshot::Extract(restored)) = FormSnapshot::from_task_form(&form) else {
            panic!("应当读回提取任务快照");
        };
        let restored = restored.into_draft();
        assert_eq!(restored.source, draft.source);
        assert!(restored.video && !restored.audio && restored.subtitle && restored.overwrite);

        // TUI 写下的快照不是 GUI 快照，修改任务不能误读。
        let tui = serde_json::json!({ "draft": { "source": "/videos" }, "preset": "x264" });
        assert!(FormSnapshot::from_task_form(&tui).is_none());
        assert!(FormSnapshot::from_task_form(&serde_json::json!({ "gui": 1 })).is_none());
    }
}
