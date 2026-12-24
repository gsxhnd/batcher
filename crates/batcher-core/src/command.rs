use std::path::PathBuf;

use crate::model::{ExtractOption, Preset, VideoBatchOption};

mod args;
mod batch;
mod display;
pub(crate) mod encode;
mod extract;
mod paths;

pub use args::parse_advance;
pub(crate) use batch::main_job;
pub use batch::{BatchTarget, build_batch_plan, plan_batch_target, plan_directory_batch};
pub use display::format_command;

pub use extract::{build_remove_tracks_job, build_track_job, supports_track};
pub(crate) use paths::path_key as scan_path_key;
pub use paths::{check_output, finish_plan, input_paths};

fn base_args(overwrite: bool) -> Vec<String> {
    [
        "ffmpeg",
        "-hide_banner",
        "-nostdin",
        if overwrite { "-y" } else { "-n" },
    ]
    .map(str::to_owned)
    .into()
}

fn append_attachment(args: &mut Vec<String>, font: &std::path::Path, index: usize) {
    args.extend([
        "-attach".into(),
        font.to_string_lossy().into_owned(),
        format!("-metadata:s:t:{index}"),
        "mimetype=application/x-truetype-font".into(),
    ]);
}

pub(crate) fn output_arg_index(argv: &[String]) -> usize {
    argv.iter()
        .take_while(|arg| *arg != "-i")
        .position(|arg| arg.starts_with("-dump_attachment:"))
        .map_or(argv.len().saturating_sub(1), |index| index + 1)
}

/// 把一次批次的选项规划成 ffmpeg 参数列表。
/// 规划规则：
/// - 所有输入（视频、字幕）位于编码选项之前；
/// - 转码、字幕、字体内嵌合并到同一条命令；
/// - 不经过 shell，返回的每一项就是 argv 的一个参数；
/// - 默认禁止覆盖输出，显式 overwrite 才加 -y，否则加 -n。
pub fn build_command(option: &VideoBatchOption) -> Vec<String> {
    build_command_for(option, &option.input, &option.output, 0)
}

fn build_command_for(
    option: &VideoBatchOption,
    input: &std::path::Path,
    output: &std::path::Path,
    existing_attachments: usize,
) -> Vec<String> {
    let mut args = base_args(option.overwrite);

    // 输入先于所有编码选项。
    args.push("-i".to_string());
    args.push(input.to_string_lossy().into_owned());
    for group in &option.subtitles {
        args.push("-i".to_string());
        args.push(group.subtitle.to_string_lossy().into_owned());
    }

    // 新字幕放在原字幕前，元数据序号无需依赖原始字幕的数量。
    for (index, _) in option.subtitles.iter().enumerate() {
        let input_index = index + 1;
        args.push("-map".to_string());
        args.push(format!("{input_index}:s?"));
    }
    args.extend(["-map".into(), "0".into()]);

    let advance = if option.convert {
        let raw = if option.advance.trim().is_empty() {
            option.preset.command_args.as_deref().unwrap_or_default()
        } else {
            &option.advance
        };
        parse_advance(raw).unwrap_or_default()
    } else {
        Vec::new()
    };

    // 视频/音频编码选项。
    let preset: &Preset = &option.preset;
    if !option.convert {
        args.push("-c".to_string());
        args.push("copy".to_string());
    } else if !advance.is_empty() {
        args.extend(["-c:s", "copy", "-c:t", "copy", "-c:d", "copy"].map(str::to_owned));
        args.extend(advance);
    } else {
        encode::append_encoding(&mut args, preset);
        args.extend(["-c:s", "copy", "-c:t", "copy", "-c:d", "copy"].map(str::to_owned));
        encode::append_container_options(&mut args, preset);
        if let Ok(extra) = parse_advance(&preset.args) {
            args.extend(extra);
        }
    }

    // 字幕元数据与字体附件。
    for (index, group) in option.subtitles.iter().enumerate() {
        let stream = format!("s:{index}");
        if !group.language.is_empty() {
            args.push(format!("-metadata:s:{stream}"));
            args.push(format!("language={}", group.language));
        }
        if !group.title.is_empty() {
            args.push(format!("-metadata:s:{stream}"));
            args.push(format!("title={}", group.title));
        }
        args.push(format!("-disposition:{stream}"));
        args.push(if group.default_track { "default" } else { "0" }.to_string());
    }
    let extra_fonts = if option.font_files.is_empty() && !option.fonts_path.as_os_str().is_empty() {
        crate::media::scan_fonts(&option.fonts_path).unwrap_or_default()
    } else {
        Vec::new()
    };
    let subtitle_fonts = option
        .subtitles
        .iter()
        .map(|group| &group.font)
        .filter(|path| !path.as_os_str().is_empty());
    for (index, font) in subtitle_fonts
        .chain(option.font_files.iter())
        .chain(extra_fonts.iter())
        .enumerate()
    {
        append_attachment(&mut args, font, existing_attachments + index);
    }

    args.push(output.to_string_lossy().into_owned());
    args
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedJob {
    pub output: PathBuf,
    pub argv: Vec<String>,
    /// 同一视频拆成多条子任务时的标签（提取音频/提取字幕/去轨道）；常规主任务为空。
    pub label: String,
    /// 规划阶段跳过/缺失的说明，用于任务日志和提示。
    pub notes: Vec<String>,
}

fn clean_format(raw: &str) -> String {
    raw.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn source_ext(input: &std::path::Path, fallback: &str) -> String {
    input
        .extension()
        .and_then(|ext| ext.to_str())
        .map(clean_format)
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| clean_format(fallback))
}

/// 提取任务：只重新封装勾选的流，不重新编码视频与音频。
pub fn build_extract_command(option: &ExtractOption) -> Vec<String> {
    let mut args = base_args(option.overwrite);
    args.push("-i".to_string());
    args.push(option.input.to_string_lossy().into_owned());

    if option.video {
        args.push("-map".to_string());
        args.push("0:v?".to_string());
    }
    if option.audio {
        args.push("-map".to_string());
        args.push("0:a?".to_string());
    }
    if option.subtitle {
        args.push("-map".to_string());
        args.push("0:s?".to_string());
    }
    args.push("-c".to_string());
    args.push("copy".to_string());

    for (index, font) in option.fonts.iter().enumerate() {
        append_attachment(&mut args, font, index);
    }

    args.push(option.output.to_string_lossy().into_owned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Preset, SubtitleGroup, VideoBatchOption};
    use std::path::PathBuf;

    fn option() -> VideoBatchOption {
        let mut preset = Preset::new("p1", "H.264");
        preset.codec = "libx264".into();
        preset.speed = "medium".into();
        preset.crf = 20.0;
        preset.audio = "copy".into();
        let mut option = VideoBatchOption::new(
            PathBuf::from("/videos/clip one.mp4"),
            PathBuf::from("/out/clip one.mp4"),
            preset,
        );
        option.subtitles.push(SubtitleGroup {
            subtitle: PathBuf::from("/subs/中文.srt"),
            font: PathBuf::from("/fonts/SourceHan.otf"),
            language: "zho".into(),
            default_track: true,
            title: "简体中文".into(),
        });
        option
    }

    #[test]
    fn inputs_come_before_encoder_options() {
        let args = build_command(&option());
        assert_eq!(args[0], "ffmpeg");
        assert!(args.contains(&"-nostdin".to_string()));
        let first_input = args.iter().position(|a| a == "-i").unwrap();
        let first_encoder = args
            .iter()
            .position(|a| a.starts_with("-c:") || a == "-vf")
            .unwrap();
        assert!(
            first_input < first_encoder,
            "inputs must precede encoder options"
        );
        assert_eq!(args.last().unwrap(), "/out/clip one.mp4");
    }

    #[test]
    fn overwrite_is_denied_by_default() {
        let args = build_command(&option());
        assert!(args.contains(&"-n".to_string()));
        assert!(!args.contains(&"-y".to_string()));
        let mut option = option();
        option.overwrite = true;
        let args = build_command(&option);
        assert!(args.contains(&"-y".to_string()));
    }

    #[test]
    fn subtitle_and_font_share_the_same_command() {
        let args = build_command(&option());
        assert!(args.windows(2).any(|w| w[0] == "-attach"));
        let maps: Vec<_> = args
            .windows(2)
            .filter(|w| w[0] == "-map")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(maps, ["1:s?", "0"]);
        assert!(args.iter().any(|arg| arg == "-disposition:s:0"));
        assert!(args.iter().any(|a| a == "-c:s"));
        assert!(
            args.iter()
                .any(|a| a == "mimetype=application/x-truetype-font")
        );
    }

    #[test]
    fn preset_custom_args_are_appended() {
        let mut option = option();
        option.preset.args = "-pix_fmt yuv420p10le -x265-params log-level=error".into();
        let args = build_command(&option);
        let idx = args
            .iter()
            .position(|arg| arg == "-pix_fmt")
            .expect("应包含预设自定义参数");
        assert_eq!(args[idx + 1], "yuv420p10le");
        assert!(args.iter().any(|arg| arg == "-x265-params"));
        assert!(
            crate::presets::preset_args(&option.preset).contains("-pix_fmt yuv420p10le"),
            "TUI 预设参数预览也应包含自定义参数"
        );
    }

    #[test]
    #[cfg(not(windows))]
    fn format_command_quotes_for_display_only() {
        let command = format_command(&build_command(&option()));
        assert!(command.contains("\"/videos/clip one.mp4\""));
        assert!(command.contains("/subs/中文.srt"));
    }
}

#[cfg(test)]
mod extract_tests {
    use super::*;
    use crate::model::ExtractOption;
    use std::path::PathBuf;

    #[test]
    fn extract_maps_selected_streams_and_keeps_codec() {
        let mut option = ExtractOption::new(
            PathBuf::from("/videos/clip.mp4"),
            PathBuf::from("/out/clip.mkv"),
        );
        option.audio = false;
        option.fonts.push(PathBuf::from("/fonts/SourceHan.otf"));
        let args = build_extract_command(&option);
        assert_eq!(args[0], "ffmpeg");
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v?"));
        assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:a?"));
        assert!(args.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        assert!(args.iter().any(|a| a == "/fonts/SourceHan.otf"));
        assert_eq!(args.last().unwrap(), "/out/clip.mkv");
    }

    #[test]
    fn extract_is_read_only_by_default() {
        let option = ExtractOption::new("/videos/clip.mp4", "/out/clip.mkv");
        let args = build_extract_command(&option);
        assert!(args.contains(&"-n".to_string()));
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use crate::model::{Preset, VideoBatchOption};
    use std::path::PathBuf;

    #[test]
    fn batch_plan_builds_one_command_per_input_with_distinct_outputs() {
        let preset = Preset::new("p", "H.264");
        let template = VideoBatchOption::new("/videos/a.mp4", "result", preset);
        let inputs = vec![
            PathBuf::from("/videos/a.mp4"),
            PathBuf::from("/videos/b.mp4"),
        ];
        let plan = build_batch_plan(&template, &inputs, &PathBuf::from("result"));
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].output, PathBuf::from("result/a.mp4"));
        assert_eq!(plan[1].output, PathBuf::from("result/b.mp4"));
        assert!(
            plan[0]
                .argv
                .windows(2)
                .any(|w| w[0] == "-i" && w[1] == "/videos/a.mp4")
        );
        assert!(
            plan[1]
                .argv
                .windows(2)
                .any(|w| w[0] == "-i" && w[1] == "/videos/b.mp4")
        );
        assert_ne!(plan[0].argv, plan[1].argv);
        assert_eq!(plan[0].argv.last().unwrap(), "result/a.mp4");
        assert_eq!(plan[1].argv.last().unwrap(), "result/b.mp4");
    }
}
