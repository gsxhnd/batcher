use std::path::{Path, PathBuf};

use crate::media::{MediaInfo, StreamKind};
use crate::model::VideoBatchOption;

use super::{PlannedJob, base_args, build_command_for, clean_format, extract, source_ext};

/// 单文件允许指定完整输出名；按目录规划时，即使目录名带点也保留目录语义。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BatchTarget {
    Auto,
    Directory,
}

impl BatchTarget {
    pub(crate) fn is_single_file(self, inputs: &[PathBuf], output: &Path) -> bool {
        self == Self::Auto && inputs.len() == 1 && !output.is_dir() && output.extension().is_some()
    }
}

pub(crate) fn main_job(
    template: &VideoBatchOption,
    input: &Path,
    target: &Path,
    single_file: bool,
    info: Option<&MediaInfo>,
) -> PlannedJob {
    let format = clean_format(&template.output_format);
    let output = if single_file {
        target.to_path_buf()
    } else if format.is_empty() {
        target.join(input.file_name().unwrap_or_else(|| "output".as_ref()))
    } else {
        let stem = input
            .file_stem()
            .map_or_else(|| "output".into(), |s| s.to_string_lossy());
        target.join(format!("{stem}.{format}"))
    };
    let attachments = info.map_or(0, |media| media.streams_of(StreamKind::Attachment).count());
    PlannedJob {
        argv: build_command_for(template, input, &output, attachments),
        output,
        label: String::new(),
        notes: Vec::new(),
    }
}

/// 为批次里的每个输入文件分别生成命令与输出路径。
/// 多文件时输出按文件名落到输出目录；单文件且输出带扩展名时按指定文件输出。
/// 勾选提取/去轨道时会为同一输入追加独立子任务。
pub fn build_batch_plan(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_target: &Path,
) -> Vec<PlannedJob> {
    plan_batch_target(template, inputs, output_target)
        .map(|(jobs, _)| jobs)
        .unwrap_or_default()
}

/// 按指定文件或目录规划批次，并保留错误与跳过说明。
pub fn plan_batch_target(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_target: &Path,
) -> Result<(Vec<PlannedJob>, Vec<String>), String> {
    plan_batch(template, inputs, output_target, BatchTarget::Auto)
}

/// 按目录规划批次，保留没有生成子任务的跳过说明。
pub fn plan_directory_batch(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_dir: &Path,
) -> Result<(Vec<PlannedJob>, Vec<String>), String> {
    plan_batch(template, inputs, output_dir, BatchTarget::Directory)
}

fn plan_batch(
    template: &VideoBatchOption,
    inputs: &[PathBuf],
    output_target: &Path,
    target: BatchTarget,
) -> Result<(Vec<PlannedJob>, Vec<String>), String> {
    let single_file = target.is_single_file(inputs, output_target);
    let checked_directory = target == BatchTarget::Directory;
    let mut jobs = Vec::new();
    let mut all_notes = Vec::new();
    let needs_main = template.convert || template.add_subtitle || template.add_fonts;
    for input in inputs {
        let stem = input
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".into());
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
            if has_audio && info.streams_of(StreamKind::Audio).count() == 0 {
                has_audio = false;
                notes.push(format!(
                    "{} 没有音轨，已跳过提取音频",
                    input
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
            }
            if has_sub && info.streams_of(StreamKind::Subtitle).count() == 0 {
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
            let mut job = main_job(template, input, output_target, single_file, probed.as_ref());
            job.notes = notes;
            jobs.push(job);
        }
        for (enabled, suffix, map, label) in [
            (has_audio, audio_suffix, "0:a", "提取音频"),
            (has_sub, sub_suffix.as_str(), "0:s", "提取字幕"),
        ] {
            if !enabled {
                continue;
            }
            let output = output_target.join(format!("{stem}.{suffix}"));
            let mut argv = base_args(template.overwrite);
            argv.extend([
                "-i".into(),
                input.to_string_lossy().into_owned(),
                "-map".into(),
                map.into(),
                "-c".into(),
                "copy".into(),
                output.to_string_lossy().into_owned(),
            ]);
            jobs.push(PlannedJob {
                output,
                argv,
                label: label.into(),
                notes: Vec::new(),
            });
        }
        if template.remove_extracted && (has_audio || has_sub) {
            let suffix = source_ext(input, &template.input_format);
            let output = output_target.join(format!("{stem}.{suffix}"));
            let mut argv = base_args(template.overwrite);
            argv.extend([
                "-i".into(),
                input.to_string_lossy().into_owned(),
                "-map".into(),
                "0".into(),
            ]);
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
