use serde::{Deserialize, Serialize};

use super::default_true;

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
