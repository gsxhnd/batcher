//! 新建任务表单的状态、字段顺序与默认值。
//!
//! 与旧版 TUI 保持一致：所有参数都在同一个弹窗里，操作可以同时勾选，
//! 字体/提取/字幕分区随勾选状态展开；字幕组在失焦时折叠成一行。

use std::path::{Path, PathBuf};

use batcher_core::media::{StreamInfo, StreamKind};
use batcher_core::model::Preset;
use batcher_core::presets::preset_args;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKey {
    OpConvert,
    OpSubtitle,
    OpFonts,
    OpExtractAudio,
    OpExtractSubtitle,
    BatchName,
    InputPath,
    InputFormat,
    Recursive,
    OutputPath,
    OutputFormat,
    Preset,
    Advance,
    FontsPath,
    ExtractAudioFormat,
    ExtractSubFormat,
    RemoveExtracted,
    SubSuffix,
    SubLang,
    SubTitle,
    SubDefault,
    ExtractTrack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Bool,
    Text,
    Choice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: FieldKey,
    pub group: Option<usize>,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self.key {
            FieldKey::OpConvert => "视频转码",
            FieldKey::OpSubtitle => "添加字幕",
            FieldKey::OpFonts => "添加字体",
            FieldKey::OpExtractAudio => "提取音频",
            FieldKey::OpExtractSubtitle => "提取字幕",
            FieldKey::BatchName => "队列名称",
            FieldKey::InputPath => "源视频路径",
            FieldKey::InputFormat => "源视频后缀",
            FieldKey::Recursive => "递归扫描子目录",
            FieldKey::OutputPath => "输出目录",
            FieldKey::OutputFormat => "输出后缀",
            FieldKey::Preset => "转码预设",
            FieldKey::Advance => "高级参数",
            FieldKey::FontsPath => "字体文件夹",
            FieldKey::ExtractAudioFormat => "音频输出后缀",
            FieldKey::ExtractSubFormat => "字幕输出后缀",
            FieldKey::RemoveExtracted => "删除已提取轨道",
            FieldKey::SubSuffix => "字幕后缀",
            FieldKey::SubLang => "语言缩写",
            FieldKey::SubTitle => "轨道标题",
            FieldKey::SubDefault => "默认字幕流",
            FieldKey::ExtractTrack => "提取轨道",
        }
    }

    pub fn kind(self) -> FieldKind {
        match self.key {
            FieldKey::OpConvert
            | FieldKey::OpSubtitle
            | FieldKey::OpFonts
            | FieldKey::OpExtractAudio
            | FieldKey::OpExtractSubtitle
            | FieldKey::Recursive
            | FieldKey::RemoveExtracted
            | FieldKey::SubDefault
            | FieldKey::ExtractTrack => FieldKind::Bool,
            FieldKey::Preset => FieldKind::Choice,
            _ => FieldKind::Text,
        }
    }
}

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

    pub fn field_list(&self) -> Vec<Field> {
        let mut fields: Vec<Field> = [
            FieldKey::OpConvert,
            FieldKey::OpSubtitle,
            FieldKey::OpFonts,
            FieldKey::OpExtractAudio,
            FieldKey::OpExtractSubtitle,
            FieldKey::BatchName,
            FieldKey::InputPath,
            FieldKey::InputFormat,
            FieldKey::Recursive,
            FieldKey::OutputPath,
        ]
        .into_iter()
        .map(|key| Field { key, group: None })
        .collect();
        // 没有主视频任务（只提取）时输出后缀不起作用；不勾选转码时不显示预设和高级参数。
        if self.has_main_job() {
            fields.push(Field {
                key: FieldKey::OutputFormat,
                group: None,
            });
        }
        if self.convert {
            fields.extend(
                [FieldKey::Preset, FieldKey::Advance].map(|key| Field { key, group: None }),
            );
        }
        if self.add_fonts {
            fields.push(Field {
                key: FieldKey::FontsPath,
                group: None,
            });
        }
        if self.extract_audio {
            fields.push(Field {
                key: FieldKey::ExtractAudioFormat,
                group: None,
            });
        }
        if self.extract_subtitle {
            fields.push(Field {
                key: FieldKey::ExtractSubFormat,
                group: None,
            });
        }
        if self.extraction_enabled() {
            fields.push(Field {
                key: FieldKey::RemoveExtracted,
                group: None,
            });
            for (index, candidate) in self.extract_candidates.iter().enumerate() {
                if self.extract_candidate_enabled(candidate) {
                    fields.push(Field {
                        key: FieldKey::ExtractTrack,
                        group: Some(index),
                    });
                }
            }
        }
        if self.add_subtitle {
            for group in 0..self.groups.len() {
                for key in [
                    FieldKey::SubSuffix,
                    FieldKey::SubLang,
                    FieldKey::SubTitle,
                    FieldKey::SubDefault,
                ] {
                    fields.push(Field {
                        key,
                        group: Some(group),
                    });
                }
            }
        }
        fields
    }

    pub fn field_index(&self, key: FieldKey, group: Option<usize>) -> Option<usize> {
        self.field_list().iter().position(|field| {
            field.key == key && group.is_none_or(|group| field.group == Some(group))
        })
    }

    pub fn focus(&self) -> Field {
        let fields = self.field_list();
        let index = self.field.min(fields.len().saturating_sub(1));
        fields[index]
    }

    pub fn normalize_focus(&mut self) {
        let fields = self.field_list();
        if fields.is_empty() {
            self.field = 0;
            return;
        }
        if self.field >= fields.len() {
            self.field = fields.len() - 1;
        }
        if self.is_reachable(&fields, self.field) {
            return;
        }
        let start = self.field;
        for i in start..fields.len() {
            if self.is_reachable(&fields, i) {
                self.field = i;
                return;
            }
        }
        for i in (0..start).rev() {
            if self.is_reachable(&fields, i) {
                self.field = i;
                return;
            }
        }
        self.field = 0;
    }

    fn is_reachable(&self, fields: &[Field], index: usize) -> bool {
        let Some(field) = fields.get(index).copied() else {
            return false;
        };
        let focus_group = self.focus_group();
        match field.key {
            FieldKey::FontsPath => self.add_fonts,
            FieldKey::ExtractAudioFormat => self.extract_audio,
            FieldKey::ExtractSubFormat => self.extract_subtitle,
            FieldKey::RemoveExtracted => self.extraction_enabled(),
            FieldKey::SubSuffix => self.add_subtitle,
            FieldKey::SubLang | FieldKey::SubTitle | FieldKey::SubDefault => {
                self.add_subtitle && field.group == focus_group
            }
            FieldKey::ExtractTrack => field
                .group
                .and_then(|group| self.extract_candidates.get(group))
                .is_some_and(|candidate| self.extract_candidate_enabled(candidate)),
            _ => true,
        }
    }

    pub fn focus_group(&self) -> Option<usize> {
        let field = self.focus();
        if matches!(
            field.key,
            FieldKey::SubSuffix | FieldKey::SubLang | FieldKey::SubTitle | FieldKey::SubDefault
        ) {
            field.group
        } else {
            None
        }
    }

    pub fn next_focus(&mut self, delta: i32) {
        let fields = self.field_list();
        if fields.is_empty() {
            return;
        }
        let mut index = self.field.min(fields.len() - 1) as i32;
        loop {
            let next = index + delta;
            if next < 0 || next as usize >= fields.len() {
                return;
            }
            index = next;
            if self.is_reachable(&fields, index as usize) {
                self.field = index as usize;
                return;
            }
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
