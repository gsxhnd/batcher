use std::collections::HashSet;
use std::path::Path;

use crate::model::Preset;

pub fn load_legacy_presets(path: &Path) -> Result<Vec<Preset>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取旧预设 {}: {error}", path.display())),
    };
    parse_legacy_presets(&text)
}

fn parse_legacy_presets(text: &str) -> Result<Vec<Preset>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("解析旧预设失败: {error}"))?;
    let array = value
        .as_array()
        .ok_or_else(|| "旧预设文件不是 JSON 数组".to_string())?;
    let mut seen = HashSet::new();
    let mut presets = Vec::new();
    for (index, item) in array.iter().enumerate() {
        let (name, args) = match item {
            serde_json::Value::String(args) => (String::new(), args.clone()),
            serde_json::Value::Object(map) => (
                map.get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                map.get("args")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
            ),
            _ => return Err(format!("第 {} 条旧预设格式无效", index + 1)),
        };
        let args = args.trim().to_string();
        if args.is_empty() || !seen.insert(args.clone()) {
            continue;
        }
        let name = name.trim();
        let mut preset = Preset::new(
            format!("legacy-{}", index + 1),
            if name.is_empty() {
                format!("旧预设 {}", index + 1)
            } else {
                name.to_string()
            },
        );
        preset.description = args.clone();
        apply_legacy_args(&mut preset, &args);
        presets.push(preset);
    }
    Ok(presets)
}

fn apply_legacy_args(preset: &mut Preset, args: &str) {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied();
        match token {
            "-c" => {
                if let Some(value) = next {
                    if value == "copy" {
                        preset.codec = "copy".into();
                        preset.audio = "copy".into();
                    }
                    index += 2;
                    continue;
                }
            }
            "-c:v" | "-vcodec" => {
                if let Some(value) = next {
                    preset.codec = value.to_string();
                    index += 2;
                    continue;
                }
            }
            "-preset" => {
                if let Some(value) = next {
                    preset.speed = value.to_string();
                    index += 2;
                    continue;
                }
            }
            "-crf" | "-cq" => {
                if let Some(value) = next {
                    if let Ok(crf) = value.parse() {
                        preset.crf = crf;
                    }
                    index += 2;
                    continue;
                }
            }
            "-c:a" | "-acodec" => {
                if let Some(value) = next {
                    preset.audio = match value {
                        "copy" => "copy".into(),
                        "aac" => "aac192".into(),
                        other => other.to_string(),
                    };
                    index += 2;
                    continue;
                }
            }
            "-an" => preset.audio = "none".into(),
            _ => {}
        }
        index += 1;
    }
}
