use crate::model::Preset;

/// 首次启动时使用的内置预设。
pub fn builtin_presets() -> Vec<Preset> {
    vec![
        make(
            "h264-1080p",
            "H.264 · 1080p 通用",
            "兼容性优先的日常转码配置，适合分享与上传",
            "libx264",
            20.0,
            "medium",
            "1080p",
        ),
        make(
            "h265-archive",
            "H.265 · 高压缩归档",
            "体积更小，适合长期保存到归档盘",
            "libx265",
            24.0,
            "medium",
            "keep",
        ),
        make(
            "videotoolbox-h264",
            "Apple VideoToolbox H.264",
            "利用 Apple 芯片硬件加速，速度优先",
            "h264_videotoolbox",
            21.0,
            "medium",
            "keep",
        ),
        make(
            "nvenc-hevc",
            "NVIDIA NVENC HEVC",
            "NVIDIA 硬件编码，适合大批量快速输出",
            "hevc_nvenc",
            23.0,
            "fast",
            "keep",
        ),
        make(
            "lossless-copy",
            "无损封装 (-c copy)",
            "不重新编码，只调整封装与字幕轨道",
            "copy",
            0.0,
            "",
            "keep",
        ),
        make(
            "prores-422",
            "归档 · ProRes 422",
            "后期剪辑用中间格式，画质优先",
            "prores_ks",
            0.0,
            "",
            "keep",
        ),
        make(
            "shorts-portrait",
            "短视频 · 竖屏 1080×1920",
            "自动适配竖屏发布尺寸，输出 MP4",
            "libx264",
            22.0,
            "fast",
            "portrait",
        ),
    ]
}

pub use crate::command::encode::preset_uses_crf;

/// 将预设转换成与执行参数一致的文本，供界面展示或编辑。
pub fn preset_args(preset: &Preset) -> String {
    if let Some(args) = &preset.command_args
        && crate::command::parse_advance(args).is_ok_and(|parsed| !parsed.is_empty())
    {
        return args.clone();
    }
    let mut args = Vec::new();
    crate::command::encode::append_encoding(&mut args, preset);
    crate::command::encode::append_container_options(&mut args, preset);
    if !preset.args.trim().is_empty() && crate::command::parse_advance(&preset.args).is_ok() {
        args.push(preset.args.trim().to_owned());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{build_command, parse_advance};
    use crate::model::VideoBatchOption;

    #[test]
    fn displayed_encoding_args_match_executed_args_for_every_builtin_preset() {
        for mut preset in builtin_presets() {
            preset.args = "-metadata 'comment=with spaces'".into();
            assert_args_match(&preset);
            preset.command_args = Some("-c:v copy -an".into());
            assert_args_match(&preset);
            preset.command_args = Some(" ".into());
            assert_args_match(&preset);
        }
    }

    fn assert_args_match(preset: &Preset) {
        let cmd = build_command(&VideoBatchOption::new("in.mkv", "out.mkv", preset.clone()));
        let mut actual = cmd[8..cmd.len() - 1].to_vec();
        let copy = actual.iter().position(|arg| arg == "-c:s").unwrap();
        actual.drain(copy..copy + 6);
        assert_eq!(
            parse_advance(&preset_args(preset)).unwrap(),
            actual,
            "{}",
            preset.id
        );
    }
}
