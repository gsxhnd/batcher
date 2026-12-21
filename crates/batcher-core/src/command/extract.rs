use std::path::{Path, PathBuf};

use crate::media::{MediaInfo, StreamInfo, StreamKind};

use super::{PlannedJob, clean_format};

fn containers(kind: StreamKind, codec: &str) -> &'static [&'static str] {
    use StreamKind::{Audio, Subtitle, Video};
    match (kind, codec) {
        (Video, "h264" | "hevc" | "prores") => &["mkv", "mp4", "mov"],
        (Video, "vp8") => &["mkv", "webm"],
        (Video, "vp9") => &["mkv", "mp4", "webm"],
        (Video, "mjpeg" | "mpeg2video" | "ffv1") => &["mkv", "mp4", "mov"],
        (Audio, "aac" | "ac3" | "eac3" | "dts") => &["m4a", "mp4", "mkv", "mka", "wav"],
        (Audio, "alac") => &["m4a", "mp4", "mkv", "mka"],
        (Audio, "flac") => &["flac", "mp4", "mkv", "mka", "ogg", "opus", "wav"],
        (Audio, "mp3") => &["mp3", "mp4", "mkv", "mka", "wav"],
        (Audio, "opus") => &["opus", "mp4", "mkv", "mka", "ogg", "webm"],
        (
            Audio,
            "pcm_s16le" | "pcm_s24le" | "pcm_s32le" | "pcm_u8" | "pcm_f32le" | "pcm_f64le"
            | "pcm_s16be" | "pcm_s24be" | "pcm_s32be",
        ) => &["wav", "mp4", "mkv", "mka"],
        (Audio, "truehd" | "wavpack" | "ape" | "amr_nb") => &["mkv", "mka"],
        (Audio, "vorbis") => &["mkv", "mka", "ogg", "webm"],
        (Audio, "wmav2") => &["mkv", "mka", "asf", "wma"],
        (Audio, "aiff") => &["aiff", "mkv", "mka", "aif"],
        (Subtitle, "ass" | "ssa") => &["ass", "mkv", "mka", "ssa"],
        (Subtitle, "subrip" | "srt") => &["srt", "mkv", "mka"],
        (Subtitle, "mov_text") => &["mp4", "m4a"],
        (Subtitle, "webvtt") => &["vtt", "mkv", "mka", "webvtt"],
        (Subtitle, "dvdsub") => &["mkv", "mka", "vob"],
        (
            Subtitle,
            "text" | "microdvd" | "subviewer" | "hdmv_pgs_subtitle" | "dvb_subtitle" | "xsub",
        ) => &["mkv", "mka"],
        _ => &[],
    }
}

fn validate_suffix(
    input: &Path,
    stream: &StreamInfo,
    kind: StreamKind,
    suffix: &str,
) -> Result<(), String> {
    let allowed = containers(kind, &stream.codec);
    if !allowed.is_empty() && !allowed.contains(&suffix) {
        return Err(format!(
            "{} 的{} #{}：编码 {} 不能原样复制进 .{}（可用：{}）",
            input.display(),
            kind.label(),
            stream.index,
            stream.codec,
            suffix,
            allowed.join(" / ")
        ));
    }
    Ok(())
}

pub(super) fn validate_bulk(
    input: &Path,
    info: &MediaInfo,
    audio: Option<&str>,
    subtitle: Option<&str>,
) -> Result<(), String> {
    for (kind, suffix) in [(StreamKind::Audio, audio), (StreamKind::Subtitle, subtitle)] {
        let Some(suffix) = suffix else { continue };
        for stream in info.streams_of(kind) {
            validate_suffix(input, stream, kind, suffix)?;
        }
        if kind == StreamKind::Subtitle
            && matches!(suffix, "srt" | "ass" | "ssa" | "vtt" | "webvtt" | "sub")
            && info.streams_of(kind).count() > 1
        {
            return Err(format!(
                "{} 有多条字幕流，.{suffix} 只能装一条；请改用容器或逐轨提取",
                input.display()
            ));
        }
    }
    Ok(())
}

pub fn supports_track(kind: StreamKind) -> bool {
    matches!(
        kind,
        StreamKind::Video | StreamKind::Audio | StreamKind::Subtitle | StreamKind::Attachment
    )
}

pub fn build_track_job(
    input: &Path,
    stream: &StreamInfo,
    output_dir: &Path,
    requested: &str,
) -> Result<PlannedJob, String> {
    let kind = stream.kind.unwrap_or(StreamKind::Other);
    let letter = match kind {
        StreamKind::Video => 'v',
        StreamKind::Audio => 'a',
        StreamKind::Subtitle => 's',
        StreamKind::Attachment => 't',
        _ => return Err("该流类型不支持提取".into()),
    };
    let requested = clean_format(requested);
    let original = super::source_ext(input, "mkv");
    let allowed = containers(kind, &stream.codec);
    let suffix = if kind == StreamKind::Attachment {
        let suffix = super::source_ext(Path::new(&stream.file_name), "bin");
        if suffix.len() <= 16 && suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
            suffix
        } else {
            "bin".into()
        }
    } else if !requested.is_empty() {
        if !requested.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("无效的输出后缀：{requested}"));
        }
        validate_suffix(input, stream, kind, &requested)?;
        requested
    } else if allowed.is_empty() || allowed.contains(&original.as_str()) {
        original
    } else {
        allowed[0].into()
    };
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let index = stream.index;
    let output: PathBuf = output_dir.join(format!("{stem}.{letter}{index}.{suffix}"));
    let mut argv = ["ffmpeg", "-hide_banner", "-nostdin", "-n"]
        .map(str::to_owned)
        .to_vec();
    if kind == StreamKind::Attachment {
        argv.extend([
            format!("-dump_attachment:{index}"),
            output.to_string_lossy().into_owned(),
            "-i".into(),
            input.to_string_lossy().into_owned(),
            "-f".into(),
            "null".into(),
            "-".into(),
        ]);
    } else {
        argv.extend([
            "-i".into(),
            input.to_string_lossy().into_owned(),
            "-map".into(),
            format!("0:{index}"),
            "-c".into(),
            "copy".into(),
            output.to_string_lossy().into_owned(),
        ]);
    }
    Ok(PlannedJob {
        output,
        argv,
        label: format!("提取{} #{index}", kind.label()),
        notes: Vec::new(),
    })
}

/// 生成一条去掉已勾选流、其余流原样复制的视频子任务，原视频文件不会被改写。
pub fn build_remove_tracks_job(
    input: &Path,
    streams: &[StreamInfo],
    output_dir: &Path,
    input_format: &str,
) -> Result<PlannedJob, String> {
    let mut indices: Vec<i64> = streams
        .iter()
        .filter(|stream| matches!(stream.kind, Some(StreamKind::Audio | StreamKind::Subtitle)))
        .map(|stream| stream.index)
        .filter(|index| *index >= 0)
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();
    if indices.is_empty() {
        return Err("没有可移除的音频或字幕轨道".into());
    }
    indices.sort_unstable();
    let suffix = super::source_ext(input, input_format);
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let output = output_dir.join(format!("{stem}.{suffix}"));
    let input_text = input.to_string_lossy().into_owned();
    let mut argv = vec![
        "ffmpeg".into(),
        "-hide_banner".into(),
        "-nostdin".into(),
        "-n".into(),
        "-i".into(),
        input_text,
        "-map".into(),
        "0".into(),
    ];
    for index in indices {
        argv.push("-map".into());
        argv.push(format!("-0:{index}"));
    }
    argv.extend([
        "-c".into(),
        "copy".into(),
        output.to_string_lossy().into_owned(),
    ]);
    Ok(PlannedJob {
        output,
        argv,
        label: "去轨道".into(),
        notes: Vec::new(),
    })
}
