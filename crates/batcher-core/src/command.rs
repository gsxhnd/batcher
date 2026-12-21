use std::path::PathBuf;

use crate::model::{ExtractOption, Preset, VideoBatchOption};

mod extract;
mod paths;

pub use extract::{build_remove_tracks_job, build_track_job, supports_track};
pub(crate) use paths::path_key as scan_path_key;
pub use paths::{check_output, finish_plan, input_paths};

pub(crate) fn output_arg_index(argv: &[String]) -> usize {
    argv.iter()
        .take_while(|arg| *arg != "-i")
        .position(|arg| arg.starts_with("-dump_attachment:"))
        .map_or(argv.len().saturating_sub(1), |index| index + 1)
}

/// 把一次批次的选项规划成 ffmpeg 参数列表。
/// 规则与 Go 版一致：
/// - 所有输入（视频、字幕）位于编码选项之前；
/// - 转码、字幕、字体内嵌合并到同一条命令；
/// - 不经过 shell，返回的每一项就是 argv 的一个参数；
/// - 默认禁止覆盖输出，显式 overwrite 才加 -y，否则加 -n。
pub fn build_command(option: &VideoBatchOption) -> Vec<String> {
    build_command_with_attachments(option, 0)
}

fn build_command_with_attachments(
    option: &VideoBatchOption,
    existing_attachments: usize,
) -> Vec<String> {
    let mut args = Vec::new();
    args.push("ffmpeg".to_string());
    args.push("-hide_banner".to_string());
    args.push("-nostdin".to_string());
    args.push(if option.overwrite { "-y" } else { "-n" }.to_string());

    // 输入先于所有编码选项。
    args.push("-i".to_string());
    args.push(option.input.to_string_lossy().into_owned());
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
            if preset.codec.starts_with("libx") || preset.codec == "h264" || preset.codec == "hevc"
            {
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
        args.extend(["-c:s", "copy", "-c:t", "copy", "-c:d", "copy"].map(str::to_owned));
        if preset.faststart {
            args.push("-movflags".to_string());
            args.push("+faststart".to_string());
        }
        if !preset.metadata {
            args.push("-map_metadata".to_string());
            args.push("-1".to_string());
        }
        if !preset.args.trim().is_empty()
            && let Ok(extra) = parse_advance(preset.args.trim())
        {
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
    let mut attach_index = existing_attachments;
    for group in &option.subtitles {
        if group.font.as_os_str().is_empty() {
            continue;
        }
        args.push("-attach".to_string());
        args.push(group.font.to_string_lossy().into_owned());
        args.push(format!("-metadata:s:t:{attach_index}"));
        args.push("mimetype=application/x-truetype-font".to_string());
        attach_index += 1;
    }
    let mut extra_fonts = option.font_files.clone();
    if extra_fonts.is_empty() && !option.fonts_path.as_os_str().is_empty() {
        extra_fonts = crate::media::scan_fonts(&option.fonts_path).unwrap_or_default();
    }
    for font in extra_fonts {
        args.push("-attach".to_string());
        args.push(font.to_string_lossy().into_owned());
        args.push(format!("-metadata:s:t:{attach_index}"));
        args.push("mimetype=application/x-truetype-font".to_string());
        attach_index += 1;
    }

    args.push(option.output.to_string_lossy().into_owned());
    args
}

const FORBIDDEN_ADVANCE_OPTIONS: &[&str] = &[
    "-i",
    "-y",
    "-stdin",
    "-progress",
    "-L",
    "-h",
    "-?",
    "-help",
    "--help",
    "-version",
    "-buildconf",
    "-formats",
    "-muxers",
    "-demuxers",
    "-devices",
    "-codecs",
    "-decoders",
    "-encoders",
    "-bsfs",
    "-protocols",
    "-filters",
    "-pix_fmts",
    "-layouts",
    "-sample_fmts",
    "-dispositions",
    "-colors",
    "-sources",
    "-sinks",
    "-hwaccels",
    "-report",
    "-print_graphs_file",
    "-vstats",
    "-vstats_file",
    "-sdp_file",
];

const FLAG_ONLY_ADVANCE_OPTIONS: &[&str] = &[
    "-an",
    "-vn",
    "-sn",
    "-dn",
    "-shortest",
    "-bitexact",
    "-copyinkf",
    "-autorotate",
    "-autoscale",
    "-stats",
    "-nostats",
    "-qphist",
    "-psnr",
    "-re",
];

/// 解析高级参数文本：支持单/双引号和反斜杠转义，不展开变量，不经 shell。
pub fn parse_advance(raw: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;
    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            has_token = true;
            escaped = false;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            has_token = true;
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => current.push(ch),
            }
            has_token = true;
            continue;
        }
        match ch {
            '\\' => {
                escaped = true;
                has_token = true;
            }
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if escaped {
        return Err("高级参数末尾有未完成的转义".into());
    }
    if in_single || in_double {
        return Err("高级参数引号未闭合".into());
    }
    if has_token {
        args.push(current);
    }
    validate_advance_args(&args)?;
    Ok(args)
}

fn validate_advance_args(args: &[String]) -> Result<(), String> {
    for (index, arg) in args.iter().enumerate() {
        if FORBIDDEN_ADVANCE_OPTIONS.contains(&arg.as_str())
            || arg == "-dump_attachment"
            || arg.starts_with("-dump_attachment:")
        {
            return Err(format!("高级参数不允许使用 {arg}"));
        }
        if arg.starts_with('-') {
            continue;
        }
        let previous_is_option = index > 0 && args[index - 1].starts_with('-');
        let previous_is_flag =
            index > 0 && FLAG_ONLY_ADVANCE_OPTIONS.contains(&args[index - 1].as_str());
        if index == 0 || !previous_is_option || previous_is_flag {
            return Err(format!("高级参数不能包含额外输出文件: {arg}"));
        }
    }
    Ok(())
}

fn scale_filter(resolution: &str) -> Option<&'static str> {
    match resolution {
        "1080p" => Some("scale=1920:-2"),
        "720p" => Some("scale=1280:-2"),
        "portrait" => Some("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"),
        _ => None,
    }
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

/// 为批次里的每个输入文件分别生成命令与输出路径。
/// 多文件时输出按文件名落到输出目录；单文件且输出带扩展名时按指定文件输出。
/// 勾选提取/去轨道时会为同一输入追加独立子任务。
pub fn build_batch_plan(
    template: &VideoBatchOption,
    inputs: &[std::path::PathBuf],
    output_target: &std::path::Path,
) -> Vec<PlannedJob> {
    plan_batch(template, inputs, output_target, false)
        .map(|(jobs, _)| jobs)
        .unwrap_or_default()
}

/// 按目录规划 TUI 批次，保留没有生成子任务的跳过说明。
pub fn plan_directory_batch(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_dir: &std::path::Path,
) -> Result<(Vec<PlannedJob>, Vec<String>), String> {
    plan_batch(template, inputs, output_dir, true)
}

fn plan_batch(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_target: &std::path::Path,
    checked_directory: bool,
) -> Result<(Vec<PlannedJob>, Vec<String>), String> {
    let single_file_output = !checked_directory
        && inputs.len() == 1
        && !output_target.is_dir()
        && output_target.extension().is_some();
    let output_format = clean_format(&template.output_format);
    let mut jobs = Vec::new();
    let mut all_notes = Vec::new();
    let needs_main = template.convert || template.add_subtitle || template.add_fonts;
    for input in inputs {
        let stem = input
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".into());
        let main_output = if single_file_output {
            output_target.to_path_buf()
        } else if !output_format.is_empty() {
            output_target.join(format!("{stem}.{output_format}"))
        } else {
            let name = input
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_else(|| "output".into());
            output_target.join(name)
        };
        let mut notes = Vec::new();
        let mut probed = None;
        if template.extract_audio
            || template.extract_subtitle
            || (checked_directory && template.add_fonts)
        {
            probed = crate::media::probe(input).ok();
        }
        let audio_suffix = clean_format(&template.extract_audio_format);
        let audio_suffix = if audio_suffix.is_empty() {
            "m4a"
        } else {
            &audio_suffix
        };
        let sub_suffix = clean_format(&template.extract_sub_format);
        let sub_suffix = if sub_suffix.is_empty() {
            source_ext(input, &template.input_format)
        } else {
            sub_suffix
        };
        let mut has_audio = template.extract_audio;
        let mut has_sub = template.extract_subtitle;
        if let Some(info) = &probed {
            if checked_directory {
                extract::validate_bulk(
                    input,
                    info,
                    has_audio.then_some(audio_suffix),
                    has_sub.then_some(sub_suffix.as_str()),
                )?;
            }
            if has_audio && info.streams_of(crate::media::StreamKind::Audio).count() == 0 {
                has_audio = false;
                notes.push(format!(
                    "{} 没有音轨，已跳过提取音频",
                    input
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
            }
            if has_sub && info.streams_of(crate::media::StreamKind::Subtitle).count() == 0 {
                has_sub = false;
                notes.push(format!(
                    "{} 没有字幕流，已跳过提取字幕",
                    input
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
            }
        }
        all_notes.extend(notes.iter().cloned());
        if needs_main {
            let mut each = template.clone();
            each.input = input.clone();
            each.output = main_output.clone();
            let existing_attachments = probed.as_ref().map_or(0, |info| {
                info.streams_of(crate::media::StreamKind::Attachment)
                    .count()
            });
            let argv = build_command_with_attachments(&each, existing_attachments);
            jobs.push(PlannedJob {
                output: main_output,
                argv,
                label: String::new(),
                notes,
            });
        }
        if has_audio {
            let output = output_target.join(format!("{stem}.{audio_suffix}"));
            let argv = vec![
                "ffmpeg".into(),
                "-hide_banner".into(),
                "-nostdin".into(),
                if template.overwrite { "-y" } else { "-n" }.into(),
                "-i".into(),
                input.to_string_lossy().into_owned(),
                "-map".into(),
                "0:a".into(),
                "-c".into(),
                "copy".into(),
                output.to_string_lossy().into_owned(),
            ];
            jobs.push(PlannedJob {
                output,
                argv,
                label: "提取音频".into(),
                notes: Vec::new(),
            });
        }
        if has_sub {
            let output = output_target.join(format!("{stem}.{sub_suffix}"));
            let argv = vec![
                "ffmpeg".into(),
                "-hide_banner".into(),
                "-nostdin".into(),
                if template.overwrite { "-y" } else { "-n" }.into(),
                "-i".into(),
                input.to_string_lossy().into_owned(),
                "-map".into(),
                "0:s".into(),
                "-c".into(),
                "copy".into(),
                output.to_string_lossy().into_owned(),
            ];
            jobs.push(PlannedJob {
                output,
                argv,
                label: "提取字幕".into(),
                notes: Vec::new(),
            });
        }
        if template.remove_extracted && (has_audio || has_sub) {
            let suffix = source_ext(input, &template.input_format);
            let output = output_target.join(format!("{stem}.{suffix}"));
            let mut argv = vec![
                "ffmpeg".into(),
                "-hide_banner".into(),
                "-nostdin".into(),
                if template.overwrite { "-y" } else { "-n" }.into(),
                "-i".into(),
                input.to_string_lossy().into_owned(),
                "-map".into(),
                "0".into(),
            ];
            if has_audio {
                argv.push("-map".into());
                argv.push("-0:a".into());
            }
            if has_sub {
                argv.push("-map".into());
                argv.push("-0:s".into());
            }
            argv.push("-c".into());
            argv.push("copy".into());
            argv.push(output.to_string_lossy().into_owned());
            jobs.push(PlannedJob {
                output,
                argv,
                label: "去轨道".into(),
                notes: Vec::new(),
            });
        }
    }
    Ok((jobs, all_notes))
}

/// 提取任务：只重新封装勾选的流，不重新编码视频与音频。
pub fn build_extract_command(option: &ExtractOption) -> Vec<String> {
    let mut args = Vec::new();
    args.push("ffmpeg".to_string());
    args.push("-hide_banner".to_string());
    args.push("-nostdin".to_string());
    args.push(if option.overwrite { "-y" } else { "-n" }.to_string());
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
        args.push("-attach".to_string());
        args.push(font.to_string_lossy().into_owned());
        args.push(format!("-metadata:s:t:{index}"));
        args.push("mimetype=application/x-truetype-font".to_string());
    }

    args.push(option.output.to_string_lossy().into_owned());
    args
}

/// 把 argv 重新排版成一行可读的命令，用于 TUI 展示。
/// 这只做展示，不会被 shell 执行；需要执行时直接使用 build_command 返回的 argv。
pub fn format_command(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn quote_arg(arg: &str) -> String {
    if arg.is_empty()
        || arg
            .chars()
            .any(|ch| !ch.is_alphanumeric() && !"-_./:=+".contains(ch))
    {
        format!("'{}'", arg.replace('\'', "''"))
    } else {
        arg.to_owned()
    }
}

#[cfg(not(windows))]
fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    let needs_quote = arg.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\\'
                    | '\''
                    | '#'
                    | '$'
                    | '`'
                    | ';'
                    | '&'
                    | '|'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '*'
                    | '?'
                    | '!'
                    | '~'
            )
    });
    if !needs_quote {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    for ch in arg.chars() {
        match ch {
            '"' | '\\' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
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
