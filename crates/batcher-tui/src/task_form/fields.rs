use super::Draft;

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

pub fn field_index(fields: &[Field], key: FieldKey, group: Option<usize>) -> Option<usize> {
    fields
        .iter()
        .position(|field| field.key == key && group.is_none_or(|group| field.group == Some(group)))
}

impl Draft {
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
        field_index(&self.field_list(), key, group)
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
        let focus_group = self.focused_group(fields);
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
        self.focused_group(&self.field_list())
    }

    pub(crate) fn focused_group(&self, fields: &[Field]) -> Option<usize> {
        let field = fields.get(self.field.min(fields.len().saturating_sub(1)))?;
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
}
