//! 新建任务表单的状态、字段顺序与默认值。
//!
//! 与旧版 TUI 保持一致：所有参数都在同一个弹窗里，操作可以同时勾选，
//! 字体/提取/字幕分区随勾选状态展开；字幕组在失焦时折叠成一行。

use std::path::{Path, PathBuf};

use batcher_core::model::Preset;
use batcher_core::presets::preset_args;

pub const FIXED_FIELD_COUNT: usize = 17;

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
            | FieldKey::SubDefault => FieldKind::Bool,
            FieldKey::Preset => FieldKind::Choice,
            _ => FieldKind::Text,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug)]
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
    /// 当前字段下标（与 field_list 对应）。
    pub field: usize,
    /// 预设列表是否展开。
    pub picking: bool,
    output_manual: bool,
    queue_manual: bool,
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
            field: 0,
            picking: false,
            output_manual: false,
            queue_manual: false,
        }
    }

    pub fn field_list(&self) -> Vec<Field> {
        let mut fields = vec![
            Field {
                key: FieldKey::OpConvert,
                group: None,
            },
            Field {
                key: FieldKey::OpSubtitle,
                group: None,
            },
            Field {
                key: FieldKey::OpFonts,
                group: None,
            },
            Field {
                key: FieldKey::OpExtractAudio,
                group: None,
            },
            Field {
                key: FieldKey::OpExtractSubtitle,
                group: None,
            },
            Field {
                key: FieldKey::BatchName,
                group: None,
            },
            Field {
                key: FieldKey::InputPath,
                group: None,
            },
            Field {
                key: FieldKey::InputFormat,
                group: None,
            },
            Field {
                key: FieldKey::Recursive,
                group: None,
            },
            Field {
                key: FieldKey::OutputPath,
                group: None,
            },
            Field {
                key: FieldKey::OutputFormat,
                group: None,
            },
            Field {
                key: FieldKey::Preset,
                group: None,
            },
            Field {
                key: FieldKey::Advance,
                group: None,
            },
            Field {
                key: FieldKey::FontsPath,
                group: None,
            },
            Field {
                key: FieldKey::ExtractAudioFormat,
                group: None,
            },
            Field {
                key: FieldKey::ExtractSubFormat,
                group: None,
            },
            Field {
                key: FieldKey::RemoveExtracted,
                group: None,
            },
        ];
        for group in 0..self.groups.len() {
            fields.push(Field {
                key: FieldKey::SubSuffix,
                group: Some(group),
            });
            fields.push(Field {
                key: FieldKey::SubLang,
                group: Some(group),
            });
            fields.push(Field {
                key: FieldKey::SubTitle,
                group: Some(group),
            });
            fields.push(Field {
                key: FieldKey::SubDefault,
                group: Some(group),
            });
        }
        fields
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
            FieldKey::RemoveExtracted => self.extract_audio || self.extract_subtitle,
            FieldKey::SubSuffix => self.add_subtitle,
            FieldKey::SubLang | FieldKey::SubTitle | FieldKey::SubDefault => {
                self.add_subtitle && field.group == focus_group
            }
            _ => true,
        }
    }

    pub fn focus_group(&self) -> Option<usize> {
        let fields = self.field_list();
        fields.get(self.field).and_then(|field| field.group)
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
        let key = self.focus().key;
        match key {
            FieldKey::OpConvert => self.convert = !self.convert,
            FieldKey::OpSubtitle => self.add_subtitle = !self.add_subtitle,
            FieldKey::OpFonts => self.add_fonts = !self.add_fonts,
            FieldKey::OpExtractAudio => self.extract_audio = !self.extract_audio,
            FieldKey::OpExtractSubtitle => self.extract_subtitle = !self.extract_subtitle,
            FieldKey::Recursive => self.recursive = !self.recursive,
            FieldKey::RemoveExtracted => self.remove_extracted = !self.remove_extracted,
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
        self.field = FIXED_FIELD_COUNT + (self.groups.len() - 1) * 4;
    }

    pub fn remove_focus_subtitle_group(&mut self) -> bool {
        let Some(group) = self.focus_group() else {
            return false;
        };
        if group >= self.groups.len() {
            return false;
        }
        self.groups.remove(group);
        let fields = self.field_list();
        let start = FIXED_FIELD_COUNT + group * 4;
        self.field = start.min(fields.len().saturating_sub(1));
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
        let field = self.focus();
        match field.key {
            FieldKey::BatchName => {
                if let Some(ch) = ch {
                    self.queue.push(ch);
                } else {
                    self.queue.pop();
                }
                self.queue_manual = !self.queue.is_empty();
            }
            FieldKey::InputPath => {
                if let Some(ch) = ch {
                    self.source.push(ch);
                } else {
                    self.source.pop();
                }
                self.sync_defaults();
            }
            FieldKey::InputFormat => edit_string(&mut self.input_format, ch),
            FieldKey::OutputPath => {
                if let Some(ch) = ch {
                    self.output.push(ch);
                } else {
                    self.output.pop();
                }
                self.output_manual = !self.output.trim().is_empty();
                if !self.output_manual {
                    self.sync_defaults();
                }
            }
            FieldKey::OutputFormat => edit_string(&mut self.output_format, ch),
            FieldKey::Advance => edit_string(&mut self.advance, ch),
            FieldKey::FontsPath => edit_string(&mut self.fonts_path, ch),
            FieldKey::ExtractAudioFormat => edit_string(&mut self.extract_audio_format, ch),
            FieldKey::ExtractSubFormat => edit_string(&mut self.extract_sub_format, ch),
            FieldKey::SubSuffix | FieldKey::SubLang | FieldKey::SubTitle | FieldKey::SubDefault => {
                if let Some(group) = field.group
                    && let Some(item) = self.groups.get_mut(group)
                {
                    match field.key {
                        FieldKey::SubSuffix => edit_string(&mut item.suffix, ch),
                        FieldKey::SubLang => edit_string(&mut item.lang, ch),
                        FieldKey::SubTitle => edit_string(&mut item.title, ch),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn edit_string(target: &mut String, ch: Option<char>) {
    match ch {
        Some(ch) => target.push(ch),
        None => {
            target.pop();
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
