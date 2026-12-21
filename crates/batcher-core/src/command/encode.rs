use crate::model::Preset;

pub(crate) fn append_encoding(args: &mut Vec<String>, preset: &Preset) {
    if preset.codec == "copy" {
        args.push("-c:v".to_string());
        args.push("copy".to_string());
    } else {
        args.push("-c:v".to_string());
        args.push(preset.codec.clone());
        if !preset.speed.is_empty() {
            args.push("-preset".to_string());
            args.push(preset.speed.clone());
        }
        if preset_uses_crf(preset) {
            args.push("-crf".to_string());
            args.push(format!("{}", preset.crf.round() as u64));
        }
        if let Some(scale) = scale_filter(&preset.resolution) {
            args.push("-vf".to_string());
            args.push(scale.to_string());
        }
    }
    match preset.audio.as_str() {
        "none" => {
            args.push("-an".to_string());
        }
        "aac192" => {
            args.push("-c:a".to_string());
            args.push("aac".to_string());
            args.push("-b:a".to_string());
            args.push("192k".to_string());
        }
        _ => {
            args.push("-c:a".to_string());
            args.push("copy".to_string());
        }
    }
}

pub(crate) fn append_container_options(args: &mut Vec<String>, preset: &Preset) {
    if preset.faststart {
        args.push("-movflags".to_string());
        args.push("+faststart".to_string());
    }
    if !preset.metadata {
        args.push("-map_metadata".to_string());
        args.push("-1".to_string());
    }
}

/// 与实际命令使用同一条 CRF 规则。
pub fn preset_uses_crf(preset: &Preset) -> bool {
    preset.codec.starts_with("libx") || matches!(preset.codec.as_str(), "h264" | "hevc")
}

fn scale_filter(resolution: &str) -> Option<&'static str> {
    match resolution {
        "1080p" => Some("scale=1920:-2"),
        "720p" => Some("scale=1280:-2"),
        "portrait" => Some("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"),
        _ => None,
    }
}
