//! 新建任务表单的状态、字段顺序与默认值。
//!
//! 与旧版 TUI 保持一致：所有参数都在同一个弹窗里，操作可以同时勾选，
//! 字体/提取/字幕分区随勾选状态展开；字幕组在失焦时折叠成一行。

use std::path::{Path, PathBuf};

use batcher_core::media::{StreamInfo, StreamKind};
use batcher_core::model::Preset;
use batcher_core::presets::preset_args;

mod fields;

pub use fields::{Field, FieldKey, FieldKind, field_index};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SubtitleDraft {
    pub suffix: String,
    pub lang: String,
    pub title: String,
    pub default_track: bool,
}

impl SubtitleDraft {
    pub fn default_group() -> Self {
        Self {
            suffix: "ass".into(),
            lang: "chi".into(),
            title: "简体中文".into(),
            default_track: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.suffix.trim().is_empty()
            && self.lang.trim().is_empty()
            && self.title.trim().is_empty()
            && !self.default_track
    }

    pub fn resolved_suffix(&self) -> String {
        let value = self.suffix.trim().trim_start_matches('.');
        if value.is_empty() {
            "ass".into()
        } else {
            value.to_ascii_lowercase()
        }
    }

    pub fn resolved_lang(&self) -> String {
        let value = self.lang.trim();
        if value.is_empty() {
            "chi".into()
        } else {
            value.to_string()
        }
    }

    pub fn resolved_title(&self) -> String {
        let value = self.title.trim();
        if value.is_empty() {
            "简体中文".into()
        } else {
            value.to_string()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtractCandidate {
    pub input: PathBuf,
    pub stream: StreamInfo,
}

impl ExtractCandidate {
    pub fn matches(&self, pick: &ExtractPick) -> bool {
        self.input == pick.input && self.stream.index == pick.stream.index
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExtractPick {
    pub input: PathBuf,
    pub stream: StreamInfo,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub convert: bool,
    pub add_subtitle: bool,
    pub add_fonts: bool,
    pub extract_audio: bool,
    pub extract_subtitle: bool,
    pub queue: String,
    pub source: String,
    pub input_format: String,
    pub recursive: bool,
    pub output: String,
    pub output_format: String,
    /// 0 = 手动输入，1.. = presets 列表下标 + 1。
    pub preset: usize,
    pub advance: String,
    pub fonts_path: String,
    pub extract_audio_format: String,
    pub extract_sub_format: String,
    pub remove_extracted: bool,
    pub groups: Vec<SubtitleDraft>,
    /// 用户勾选、确认要逐轨提取的流；随创建表单一起持久化。
    #[serde(default)]
    pub extract_picks: Vec<ExtractPick>,
    /// 最近一次探测到的音频/字幕流，仅用于当前表单，不落盘。
    #[serde(skip)]
    pub extract_candidates: Vec<ExtractCandidate>,
    #[serde(skip)]
    pub extract_probe_pending: bool,
    #[serde(skip)]
    pub extract_probe_done: bool,
    #[serde(skip)]
    pub extract_probe_error: Option<String>,
    #[serde(skip)]
    pub extract_probe_notes: Vec<String>,
    /// 当前字段下标（与 field_list 对应）。
    pub field: usize,
    /// 预设列表是否展开。
    pub picking: bool,
    output_manual: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self::for_source(
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| ".".into()),
        )
    }
}

impl Draft {
    pub fn for_source(source: impl Into<String>) -> Self {
        let source = source.into();
        let output = default_output_dir(&source).to_string_lossy().into_owned();
        Self {
            convert: false,
            add_subtitle: false,
            add_fonts: false,
            extract_audio: false,
            extract_subtitle: false,
            queue: String::new(),
            source,
            input_format: "mp4".into(),
            recursive: false,
            output,
            output_format: "mkv".into(),
            preset: 0,
            advance: String::new(),
            fonts_path: String::new(),
            extract_audio_format: "m4a".into(),
            extract_sub_format: String::new(),
            remove_extracted: false,
            groups: vec![SubtitleDraft::default_group()],
            extract_picks: Vec::new(),
            extract_candidates: Vec::new(),
            extract_probe_pending: false,
            extract_probe_done: false,
            extract_probe_error: None,
            extract_probe_notes: Vec::new(),
            field: 0,
            picking: false,
            output_manual: false,
        }
    }

    pub(crate) fn source_and_output(&self, startup_dir: &Path) -> Option<(PathBuf, PathBuf)> {
        let source = self.source.trim();
        if source.is_empty() {
            return None;
        }
        let source = startup_dir.join(source);
        let output = if self.output.trim().is_empty() {
            default_output_dir(&source.to_string_lossy())
        } else {
            startup_dir.join(self.output.trim())
        };
        Some((source.canonicalize().unwrap_or(source), output))
    }

    pub fn has_main_job(&self) -> bool {
        self.convert || self.add_subtitle || self.add_fonts
    }

    pub fn extraction_enabled(&self) -> bool {
        self.extract_audio || self.extract_subtitle
    }

    pub fn extract_candidate_enabled(&self, candidate: &ExtractCandidate) -> bool {
        match candidate.stream.kind {
            Some(StreamKind::Audio) => self.extract_audio,
            Some(StreamKind::Subtitle) => self.extract_subtitle,
            _ => false,
        }
    }

    pub fn is_extract_picked(&self, candidate: &ExtractCandidate) -> bool {
        self.extract_picks
            .iter()
            .any(|pick| candidate.matches(pick))
    }

    pub fn toggle_extract_candidate(&mut self, index: usize) {
        let Some(candidate) = self.extract_candidates.get(index).cloned() else {
            return;
        };
        if !self.extract_candidate_enabled(&candidate) {
            return;
        }
        if let Some(position) = self
            .extract_picks
            .iter()
            .position(|pick| candidate.matches(pick))
        {
            self.extract_picks.remove(position);
        } else {
            self.extract_picks.push(ExtractPick {
                input: candidate.input,
                stream: candidate.stream,
            });
        }
    }

    pub fn toggle_focus(&mut self) {
        let field = self.focus();
        match field.key {
            FieldKey::OpConvert => self.convert = !self.convert,
            FieldKey::OpSubtitle => self.add_subtitle = !self.add_subtitle,
            FieldKey::OpFonts => self.add_fonts = !self.add_fonts,
            FieldKey::OpExtractAudio => {
                self.extract_audio = !self.extract_audio;
                if !self.extract_audio {
                    self.extract_picks
                        .retain(|pick| pick.stream.kind != Some(StreamKind::Audio));
                }
            }
            FieldKey::OpExtractSubtitle => {
                self.extract_subtitle = !self.extract_subtitle;
                if !self.extract_subtitle {
                    self.extract_picks
                        .retain(|pick| pick.stream.kind != Some(StreamKind::Subtitle));
                }
            }
            FieldKey::Recursive => self.recursive = !self.recursive,
            FieldKey::RemoveExtracted => self.remove_extracted = !self.remove_extracted,
            FieldKey::ExtractTrack => {
                if let Some(index) = field.group {
                    self.toggle_extract_candidate(index);
                }
            }
            FieldKey::SubDefault => {
                if let Some(group) = self.focus_group()
                    && let Some(item) = self.groups.get_mut(group)
                {
                    item.default_track = !item.default_track;
                }
            }
            _ => {}
        }
        self.normalize_focus();
    }

    pub fn add_subtitle_group(&mut self) {
        self.add_subtitle = true;
        self.groups.push(SubtitleDraft::default_group());
        let group = self.groups.len() - 1;
        self.field = self
            .field_index(FieldKey::SubSuffix, Some(group))
            .unwrap_or(0);
        self.normalize_focus();
    }

    pub fn remove_focus_subtitle_group(&mut self) -> bool {
        let Some(group) = self.focus_group() else {
            return false;
        };
        if group >= self.groups.len() {
            return false;
        }
        self.groups.remove(group);
        self.normalize_focus();
        true
    }

    pub fn resolved_input_format(&self) -> String {
        let value = self
            .input_format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if value.is_empty() {
            "mp4".into()
        } else {
            value
        }
    }

    pub fn resolved_output_format(&self) -> String {
        let value = self
            .output_format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if value.is_empty() {
            "mkv".into()
        } else {
            value
        }
    }

    pub fn resolved_fonts_path(&self) -> String {
        let value = self.fonts_path.trim();
        if value.is_empty() {
            "fonts".into()
        } else {
            value.to_string()
        }
    }

    pub fn resolved_extract_audio_format(&self) -> String {
        let value = self
            .extract_audio_format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if value.is_empty() {
            "m4a".into()
        } else {
            value
        }
    }

    pub fn resolved_extract_sub_format(&self) -> String {
        self.extract_sub_format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
    }

    pub fn resolved_queue_name(&self) -> String {
        let explicit = self.queue.trim();
        if !explicit.is_empty() {
            return explicit.to_string();
        }
        default_batch_name(&self.source)
    }

    pub fn any_operation(&self) -> bool {
        self.convert
            || self.add_subtitle
            || self.add_fonts
            || self.extract_audio
            || self.extract_subtitle
    }

    pub fn preset_labels(&self, presets: &[Preset]) -> Vec<String> {
        let mut labels = vec!["手动输入".to_string()];
        for preset in presets {
            let label = if preset.name.trim().is_empty() {
                preset_args(preset)
            } else {
                preset.name.clone()
            };
            labels.push(label);
        }
        labels
    }

    pub fn set_preset_choice(&mut self, choice: usize, presets: &[Preset]) {
        let max = presets.len();
        let choice = choice.min(max);
        self.preset = choice;
        if choice > 0
            && let Some(preset) = presets.get(choice - 1)
        {
            let args = preset_args(preset);
            if !args.trim().is_empty() {
                self.advance = args;
            }
        }
    }

    pub fn sync_defaults(&mut self) {
        if !self.output_manual {
            self.output = default_output_dir(&self.source)
                .to_string_lossy()
                .into_owned();
        }
    }

    pub fn edit_text(&mut self, ch: Option<char>) {
        self.update_text(|text| {
            if let Some(ch) = ch {
                text.push(ch);
            } else {
                text.pop();
            }
        });
    }

    pub fn clear_focused_text(&mut self) {
        self.update_text(String::clear);
    }

    fn update_text(&mut self, change: impl FnOnce(&mut String)) {
        let field = self.focus();
        let value = match field.key {
            FieldKey::BatchName => &mut self.queue,
            FieldKey::InputPath => &mut self.source,
            FieldKey::InputFormat => &mut self.input_format,
            FieldKey::OutputPath => &mut self.output,
            FieldKey::OutputFormat => &mut self.output_format,
            FieldKey::Advance => &mut self.advance,
            FieldKey::FontsPath => &mut self.fonts_path,
            FieldKey::ExtractAudioFormat => &mut self.extract_audio_format,
            FieldKey::ExtractSubFormat => &mut self.extract_sub_format,
            FieldKey::SubSuffix | FieldKey::SubLang | FieldKey::SubTitle => {
                let Some(group) = field.group.and_then(|index| self.groups.get_mut(index)) else {
                    return;
                };
                match field.key {
                    FieldKey::SubSuffix => &mut group.suffix,
                    FieldKey::SubLang => &mut group.lang,
                    _ => &mut group.title,
                }
            }
            _ => return,
        };
        change(value);
        match field.key {
            FieldKey::InputPath => self.sync_defaults(),
            FieldKey::OutputPath => self.output_manual = !self.output.trim().is_empty(),
            _ => {}
        }
    }
}
pub fn is_iso639_code(value: &str) -> bool {
    value.len() == 3 && value.chars().all(|ch| ch.is_ascii_lowercase())
}

pub fn default_output_dir(input: &str) -> PathBuf {
    let trimmed = input.trim();
    let path = if trimmed.is_empty() {
        Path::new(".")
    } else {
        Path::new(trimmed)
    };
    if let Ok(meta) = std::fs::metadata(path)
        && !meta.is_dir()
        && let Some(parent) = path.parent()
    {
        return parent.join("result");
    }
    path.join("result")
}

pub fn default_batch_name(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let path = Path::new(trimmed);
    if let Ok(meta) = std::fs::metadata(path)
        && !meta.is_dir()
    {
        return path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty() && name != "." && name != "/")
        .unwrap_or_default()
}
