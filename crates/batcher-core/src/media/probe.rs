use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use super::{MediaInfo, StreamInfo, StreamKind};

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("无法启动 ffprobe: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("ffprobe 退出失败: {0}")]
    Exit(String),
    #[error("ffprobe 输出无法解析: {0}")]
    Parse(#[from] serde_json::Error),
}

#[derive(Debug, Deserialize)]
struct ProbeOutput {
    #[serde(default)]
    format: Option<ProbeFormat>,
    #[serde(default)]
    streams: Vec<ProbeStream>,
}

#[derive(Debug, Deserialize)]
struct ProbeFormat {
    format_name: Option<String>,
    duration: Option<String>,
    bit_rate: Option<String>,
    size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProbeStream {
    index: Option<i64>,
    codec_type: Option<String>,
    codec_name: Option<String>,
    profile: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    pix_fmt: Option<String>,
    bits_per_raw_sample: Option<String>,
    channels: Option<u32>,
    channel_layout: Option<String>,
    sample_rate: Option<String>,
    sample_fmt: Option<String>,
    bit_rate: Option<String>,
    #[serde(default)]
    disposition: Option<ProbeDisposition>,
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
}

#[derive(Debug, Deserialize)]
struct ProbeDisposition {
    #[serde(default)]
    default: Option<i64>,
    #[serde(default)]
    forced: Option<i64>,
}

/// 解析 `30000/1001` 这类有理数帧率；直接给数值时按浮点读。无效时返回 `None`。
pub fn parse_frame_rate(raw: Option<&str>, fallback: Option<&str>) -> Option<f64> {
    parse_rational(raw).or_else(|| parse_rational(fallback))
}

fn parse_rational(raw: Option<&str>) -> Option<f64> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((num, den)) = raw.split_once('/') {
        let num: f64 = num.trim().parse().ok()?;
        let den: f64 = den.trim().parse().ok()?;
        if num <= 0.0 || den <= 0.0 {
            return None;
        }
        return Some(num / den);
    }
    raw.parse::<f64>().ok().filter(|v| *v > 0.0)
}

fn parse_u64(raw: Option<&str>) -> Option<u64> {
    raw?.trim().parse::<u64>().ok()
}

fn parse_u32(raw: Option<&str>) -> Option<u32> {
    raw?.trim().parse::<u32>().ok()
}

fn parse_f64(raw: Option<&str>) -> Option<f64> {
    raw?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// 调用 ffprobe 读取媒体信息。ffprobe 缺失或失败时返回错误，调用方可以降级显示。
pub fn probe(path: impl AsRef<Path>) -> Result<MediaInfo, ProbeError> {
    let path = path.as_ref();
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(ProbeError::Exit(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let parsed: ProbeOutput = serde_json::from_slice(&output.stdout)?;
    let mut info = MediaInfo {
        stream_count: parsed.streams.len(),
        ..MediaInfo::default()
    };
    if let Some(format) = parsed.format {
        info.duration = parse_f64(format.duration.as_deref());
        info.bit_rate = parse_u64(format.bit_rate.as_deref());
        info.format = format.format_name.unwrap_or_default();
        info.size = parse_u64(format.size.as_deref());
    }
    if info.size.is_none() {
        info.size = std::fs::metadata(path).ok().map(|meta| meta.len());
    }
    for stream in parsed.streams {
        let kind = stream.codec_type.as_deref().map(StreamKind::parse);
        let tags = stream.tags.unwrap_or_default();
        let disposition = stream.disposition;
        let detail = StreamInfo {
            index: stream.index.unwrap_or_default(),
            kind,
            codec: stream.codec_name.clone().unwrap_or_default().to_lowercase(),
            profile: stream.profile.unwrap_or_default().trim().to_string(),
            language: tags.get("language").cloned().unwrap_or_default(),
            title: tags.get("title").cloned().unwrap_or_default(),
            default_track: disposition
                .as_ref()
                .and_then(|d| d.default)
                .unwrap_or_default()
                != 0,
            forced: disposition
                .as_ref()
                .and_then(|d| d.forced)
                .unwrap_or_default()
                != 0,
            width: stream.width,
            height: stream.height,
            frame_rate: parse_frame_rate(
                stream.r_frame_rate.as_deref(),
                stream.avg_frame_rate.as_deref(),
            ),
            pixel_format: stream.pix_fmt.unwrap_or_default().trim().to_string(),
            bit_depth: parse_u32(stream.bits_per_raw_sample.as_deref()),
            channels: stream.channels,
            channel_layout: stream.channel_layout.unwrap_or_default().trim().to_string(),
            sample_rate: parse_u32(stream.sample_rate.as_deref()),
            sample_format: stream.sample_fmt.unwrap_or_default().trim().to_string(),
            bit_rate: parse_u64(stream.bit_rate.as_deref()),
            file_name: tags.get("filename").cloned().unwrap_or_default(),
        };
        match kind {
            Some(StreamKind::Video) => {
                if info.video_codec.is_none() {
                    info.video_codec = Some(detail.codec.clone());
                    info.width = detail.width;
                    info.height = detail.height;
                }
            }
            Some(StreamKind::Audio) => {
                if info.audio_codec.is_none() {
                    info.audio_codec = Some(detail.codec.clone());
                }
            }
            Some(StreamKind::Subtitle) => info.subtitle_count += 1,
            _ => {}
        }
        info.streams.push(detail);
    }
    Ok(info)
}
