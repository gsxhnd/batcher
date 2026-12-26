use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Preset, default_true};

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
