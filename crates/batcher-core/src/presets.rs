use crate::model::Preset;

/// 与 Go 版 internal/presets 对齐的内置预设。
pub fn builtin_presets() -> Vec<Preset> {
    let mut presets = Vec::new();
    presets.push(make(
        "h264-1080p",
        "H.264 · 1080p 通用",
        "兼容性优先的日常转码配置，适合分享与上传",
        "libx264",
        20.0,
        "medium",
        "1080p",
    ));
    presets.push(make(
        "h265-archive",
        "H.265 · 高压缩归档",
        "体积更小，适合长期保存到归档盘",
        "libx265",
        24.0,
        "medium",
        "keep",
    ));
    presets.push(make(
        "videotoolbox-h264",
        "Apple VideoToolbox H.264",
        "利用 Apple 芯片硬件加速，速度优先",
        "h264_videotoolbox",
        21.0,
        "medium",
        "keep",
    ));
    presets.push(make(
        "nvenc-hevc",
        "NVIDIA NVENC HEVC",
        "NVIDIA 硬件编码，适合大批量快速输出",
        "hevc_nvenc",
        23.0,
        "fast",
        "keep",
    ));
    presets.push(make(
        "lossless-copy",
        "无损封装 (-c copy)",
        "不重新编码，只调整封装与字幕轨道",
        "copy",
        0.0,
        "",
        "keep",
    ));
    presets.push(make(
        "prores-422",
        "归档 · ProRes 422",
        "后期剪辑用中间格式，画质优先",
        "prores_ks",
        0.0,
        "",
        "keep",
    ));
    presets.push(make(
        "shorts-portrait",
        "短视频 · 竖屏 1080×1920",
        "自动适配竖屏发布尺寸，输出 MP4",
        "libx264",
        22.0,
        "fast",
        "portrait",
    ));
    presets
}

/// 把结构化预设转换成 ffmpeg 高级参数文本，供 TUI 的「高级参数」字段预览/编辑。
pub fn preset_args(preset: &Preset) -> String {
    if let Some(args) = &preset.command_args {
        return args.clone();
    }
    let mut args: Vec<String> = Vec::new();
    if preset.codec == "copy" {
        args.push("-c:v".into());
        args.push("copy".into());
    } else {
        args.push("-c:v".into());
        args.push(preset.codec.clone());
        if !preset.speed.is_empty() {
            args.push("-preset".into());
            args.push(preset.speed.clone());
        }
        if preset.codec.starts_with("libx")
            || preset.codec == "h264"
            || preset.codec == "hevc"
            || preset.codec.ends_with("_nvenc")
        {
            args.push("-crf".into());
            args.push(format!("{}", preset.crf.round() as i64));
        }
        let scale = match preset.resolution.as_str() {
            "1080p" => Some("scale=1920:-2"),
            "720p" => Some("scale=1280:-2"),
            "portrait" => {
                Some("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920")
            }
            _ => None,
        };
        if let Some(scale) = scale {
            args.push("-vf".into());
            args.push(scale.into());
        }
    }
    match preset.audio.as_str() {
        "none" => args.push("-an".into()),
        "aac192" => {
            args.push("-c:a".into());
            args.push("aac".into());
            args.push("-b:a".into());
            args.push("192k".into());
        }
        _ => {
            args.push("-c:a".into());
            args.push("copy".into());
        }
    }
    if preset.faststart {
        args.push("-movflags".into());
        args.push("+faststart".into());
    }
    if !preset.metadata {
        args.push("-map_metadata".into());
        args.push("-1".into());
    }
    if !preset.args.trim().is_empty() {
        args.push(preset.args.trim().to_string());
    }
    args.join(" ")
}

fn make(
    id: &str,
    name: &str,
    description: &str,
    codec: &str,
    crf: f64,
    speed: &str,
    resolution: &str,
) -> Preset {
    let mut preset = Preset::new(id, name);
    preset.description = description.to_string();
    preset.builtin = true;
    preset.codec = codec.to_string();
    preset.crf = crf;
    preset.speed = speed.to_string();
    preset.resolution = resolution.to_string();
    preset
}
