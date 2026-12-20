use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "webm", "m4v", "ts", "m2ts", "mpg", "mpeg",
];

/// 流类型。附件与数据流也保留，界面自行决定是否展示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Attachment,
    Data,
    Other,
}

impl StreamKind {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "video" => StreamKind::Video,
            "audio" => StreamKind::Audio,
            "subtitle" => StreamKind::Subtitle,
            "attachment" => StreamKind::Attachment,
            "data" => StreamKind::Data,
            _ => StreamKind::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StreamKind::Video => "视频",
            StreamKind::Audio => "音频",
            StreamKind::Subtitle => "字幕",
            StreamKind::Attachment => "附件",
            StreamKind::Data => "数据",
            StreamKind::Other => "其他",
        }
    }
}

/// 一条流的完整信息。`index` 是 ffprobe 报告的绝对流序号，`-map 0:<index>` 可直接引用。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamInfo {
    pub index: i64,
    pub kind: Option<StreamKind>,
    pub codec: String,
    pub profile: String,
    pub language: String,
    pub title: String,
    pub default_track: bool,
    pub forced: bool,
    // 视频
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<f64>,
    pub pixel_format: String,
    pub bit_depth: Option<u32>,
    // 音频
    pub channels: Option<u32>,
    pub channel_layout: String,
    pub sample_rate: Option<u32>,
    pub sample_format: String,
    // 通用
    pub bit_rate: Option<u64>,
    pub file_name: String,
}

impl StreamInfo {
    /// 形如 `H.264 High` 的编码标题。
    pub fn headline(&self) -> String {
        let codec = self.codec.to_uppercase();
        match (codec.is_empty(), self.profile.is_empty()) {
            (true, _) => self.kind.map(|k| k.label()).unwrap_or("未知").to_string(),
            (false, true) => codec,
            (false, false) => format!("{codec} {}", self.profile),
        }
    }

    /// 规格行：视频给分辨率/帧率/像素格式，音频给采样率/声道。
    pub fn spec_line(&self) -> String {
        match self.kind {
            Some(StreamKind::Video) => {
                let mut parts = Vec::new();
                if let (Some(w), Some(h)) = (self.width, self.height) {
                    parts.push(format!("{w}×{h}"));
                }
                if let Some(fps) = self.frame_rate {
                    parts.push(format!("{fps:.2} fps"));
                }
                if !self.pixel_format.is_empty() {
                    parts.push(self.pixel_format.clone());
                }
                if let Some(depth) = self.bit_depth {
                    parts.push(format!("{depth}-bit"));
                }
                parts.join(" · ")
            }
            Some(StreamKind::Audio) => {
                let mut parts = Vec::new();
                if let Some(rate) = self.sample_rate {
                    parts.push(format!("{} kHz", rate as f64 / 1000.0));
                }
                if !self.channel_layout.is_empty() {
                    parts.push(self.channel_layout.clone());
                } else if let Some(channels) = self.channels {
                    parts.push(format!("{channels} 声道"));
                }
                if !self.sample_format.is_empty() {
                    parts.push(self.sample_format.clone());
                }
                parts.join(" · ")
            }
            _ => String::new(),
        }
    }

    /// 码率 / 语言 / 标题 / 默认轨 / 强制轨等元数据行。
    pub fn meta_line(&self) -> String {
        let mut parts = Vec::new();
        if let Some(rate) = self.bit_rate {
            parts.push(format!("{} kbps", rate / 1000));
        }
        if !self.language.is_empty() {
            parts.push(self.language.clone());
        }
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.file_name.is_empty() {
            parts.push(self.file_name.clone());
        }
        if self.default_track {
            parts.push("默认轨".into());
        }
        if self.forced {
            parts.push("强制轨".into());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub subtitle_count: usize,
    pub stream_count: usize,
    pub bit_rate: Option<u64>,
    /// 容器名，例如 `mov,mp4,m4a,3gp,3g2,mj2`。
    pub format: String,
    /// 文件字节数。
    pub size: Option<u64>,
    /// 全部流（含附件与数据流）。
    pub streams: Vec<StreamInfo>,
}

impl MediaInfo {
    pub fn streams_of(&self, kind: StreamKind) -> impl Iterator<Item = &StreamInfo> {
        self.streams
            .iter()
            .filter(move |stream| stream.kind == Some(kind))
    }

    /// `1920×1080` 形式的分辨率，缺失时为 `None`。
    pub fn resolution(&self) -> Option<String> {
        match (self.width, self.height) {
            (Some(w), Some(h)) => Some(format!("{w}×{h}")),
            _ => None,
        }
    }

    /// `01:23:45` / `03:24` 形式的时长。
    pub fn duration_text(&self) -> String {
        format_duration(self.duration)
    }

    /// 一行摘要：分辨率 · 音轨/字幕轨数 · 时长。
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(resolution) = self.resolution() {
            parts.push(resolution);
        }
        let audio = self.streams_of(StreamKind::Audio).count();
        let subtitle = self.streams_of(StreamKind::Subtitle).count();
        parts.push(format!("{audio} 音轨"));
        parts.push(format!("{subtitle} 字幕轨"));
        parts.push(self.duration_text());
        parts.join(" · ")
    }
}

/// 把秒数格式化成 `HH:MM:SS`（不足一小时时为 `MM:SS`）。
pub fn format_duration(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s >= 0.0) else {
        return "—".into();
    };
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// 把字节数格式化成 `1.24 GB` / `642 MB` / `4 KB`。
pub fn format_size(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "—".into();
    };
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// 把码率格式化成 `24.8 Mbps` / `192 kbps`。
pub fn format_bitrate(bits: Option<u64>) -> String {
    let Some(bits) = bits else {
        return "—".into();
    };
    if bits >= 1_000_000 {
        format!("{:.1} Mbps", bits as f64 / 1_000_000.0)
    } else {
        format!("{} kbps", bits / 1000)
    }
}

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

/// 解析一次任务的输入文件。
///
/// 源是目录时递归扫描，并**排除输出目录下的产物**，否则上一批的输出会被当成下一批的输入再转一遍。
/// 源是单个文件时原样返回。输出是相对路径时按源目录解析。
pub fn scan_inputs(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
) -> std::io::Result<Vec<PathBuf>> {
    let source = source.as_ref();
    let output = output.as_ref();
    if !source.is_dir() {
        return Ok(vec![source.to_path_buf()]);
    }
    let output_dir = if output.is_absolute() {
        output.to_path_buf()
    } else {
        source.join(output)
    };
    let files = scan_videos(source)?;
    Ok(files
        .into_iter()
        .filter(|path| !path.starts_with(&output_dir))
        .collect())
}

/// 按表单选项扫描输入：
/// - 源是单个文件时直接返回；
/// - 目录默认只扫描第一层，`recursive` 为真时递归子目录；
/// - `input_format` 非空时只保留该后缀（忽略大小写与前面的点）；
/// - 始终排除输出目录下的产物。
pub fn scan_inputs_with(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
    recursive: bool,
    input_format: &str,
) -> std::io::Result<Vec<PathBuf>> {
    let source = source.as_ref();
    let output = output.as_ref();
    if !source.is_dir() {
        return Ok(vec![source.to_path_buf()]);
    }
    let output_dir = if output.is_absolute() {
        output.to_path_buf()
    } else {
        source.join(output)
    };
    let wanted = input_format
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let mut files = Vec::new();
    if recursive {
        scan_into(source, &mut files)?;
    } else {
        scan_into_depth(source, &mut files, 1)?;
    }
    files.retain(|path| {
        if path.starts_with(&output_dir) {
            return false;
        }
        if wanted.is_empty() {
            return true;
        }
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case(&wanted))
            .unwrap_or(false)
    });
    files.sort();
    Ok(files)
}

fn scan_into_depth(dir: &Path, files: &mut Vec<PathBuf>, depth: usize) -> std::io::Result<()> {
    if depth == 0 {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            scan_into_depth(&path, files, depth - 1)?;
            continue;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if VIDEO_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
            {
                files.push(path);
            }
        }
    }
    Ok(())
}

/// 扫描目录下的字体文件（ttf/otf/ttc），按路径排序。
pub fn scan_fonts(dir: impl AsRef<Path>) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// 递归扫描目录下已知扩展名的视频文件，按路径排序。
pub fn scan_videos(dir: impl AsRef<Path>) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    scan_into(dir.as_ref(), &mut files)?;
    files.sort();
    Ok(files)
}

fn scan_into(dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            scan_into(&path, files)?;
            continue;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if VIDEO_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
            {
                files.push(path);
            }
        }
    }
    Ok(())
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
    let mut info = MediaInfo::default();
    info.stream_count = parsed.streams.len();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-core-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_videos_finds_known_extensions_recursively() {
        let dir = temp_dir("scan");
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        std::fs::write(dir.join("a.mp4"), b"").unwrap();
        std::fs::write(dir.join("nested").join("b.MKV"), b"").unwrap();
        std::fs::write(dir.join("note.txt"), b"").unwrap();
        let files = scan_videos(&dir).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files[0].ends_with("a.mp4"));
        assert!(files[1].ends_with("b.MKV"));
    }

    #[test]
    fn probe_degrades_when_ffprobe_is_missing() {
        let result = probe("/definitely/not/a/file.mp4");
        match result {
            Err(ProbeError::Spawn(_)) | Err(ProbeError::Exit(_)) | Err(ProbeError::Parse(_)) => {}
            Ok(_) => panic!("unexpected probe success for a missing file"),
        }
    }

    #[test]
    fn frame_rate_prefers_r_frame_rate_and_falls_back_to_avg() {
        assert_eq!(
            parse_frame_rate(Some("30000/1001"), Some("25/1")),
            Some(30000.0 / 1001.0)
        );
        assert_eq!(parse_frame_rate(Some("0/0"), Some("25/1")), Some(25.0));
        assert_eq!(parse_frame_rate(Some(""), None), None);
        assert_eq!(parse_frame_rate(Some("24"), None), Some(24.0));
    }

    #[test]
    fn duration_size_and_bitrate_are_formatted_for_display() {
        assert_eq!(format_duration(Some(75.0)), "01:15");
        assert_eq!(format_duration(Some(3725.0)), "01:02:05");
        assert_eq!(format_duration(None), "—");
        assert_eq!(format_size(Some(4 * 1024)), "4.00 KB");
        assert_eq!(format_size(Some(1_333_000_000)), "1.24 GB");
        assert_eq!(format_bitrate(Some(24_800_000)), "24.8 Mbps");
        assert_eq!(format_bitrate(Some(192_000)), "192 kbps");
        assert_eq!(format_bitrate(None), "—");
    }

    #[test]
    fn stream_lines_describe_video_and_audio_details() {
        let video = StreamInfo {
            index: 0,
            kind: Some(StreamKind::Video),
            codec: "h264".into(),
            profile: "High".into(),
            width: Some(1920),
            height: Some(1080),
            frame_rate: Some(23.976),
            pixel_format: "yuv420p".into(),
            bit_depth: Some(8),
            bit_rate: Some(5_400_000),
            language: "zho".into(),
            default_track: true,
            ..StreamInfo::default()
        };
        assert_eq!(video.headline(), "H264 High");
        assert_eq!(video.spec_line(), "1920×1080 · 23.98 fps · yuv420p · 8-bit");
        assert_eq!(video.meta_line(), "5400 kbps · zho · 默认轨");

        let audio = StreamInfo {
            index: 1,
            kind: Some(StreamKind::Audio),
            codec: "aac".into(),
            sample_rate: Some(48_000),
            channel_layout: "stereo".into(),
            sample_format: "fltp".into(),
            ..StreamInfo::default()
        };
        assert_eq!(audio.headline(), "AAC");
        assert_eq!(audio.spec_line(), "48 kHz · stereo · fltp");
        assert_eq!(audio.meta_line(), "");
    }

    #[test]
    fn summary_reports_resolution_track_counts_and_duration() {
        let info = MediaInfo {
            duration: Some(42.0),
            width: Some(3840),
            height: Some(2160),
            streams: vec![
                StreamInfo {
                    kind: Some(StreamKind::Video),
                    ..StreamInfo::default()
                },
                StreamInfo {
                    kind: Some(StreamKind::Audio),
                    ..StreamInfo::default()
                },
                StreamInfo {
                    kind: Some(StreamKind::Subtitle),
                    ..StreamInfo::default()
                },
            ],
            ..MediaInfo::default()
        };
        assert_eq!(info.resolution().as_deref(), Some("3840×2160"));
        assert_eq!(info.summary(), "3840×2160 · 1 音轨 · 1 字幕轨 · 00:42");
        assert_eq!(info.streams_of(StreamKind::Audio).count(), 1);
    }
}

#[cfg(test)]
mod scan_input_tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    #[test]
    fn directory_inputs_skip_the_output_folder() {
        let dir = std::env::temp_dir().join(format!("batcher-scan-inputs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        touch(&dir.join("a.mp4"));
        touch(&dir.join("nested/b.mkv"));
        touch(&dir.join("result/a.mp4"));

        let inputs = scan_inputs(&dir, "result").unwrap();
        let names: Vec<String> = inputs
            .iter()
            .map(|path| {
                path.strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["a.mp4".to_string(), "nested/b.mkv".to_string()]);

        let absolute = scan_inputs(&dir, dir.join("result")).unwrap();
        assert_eq!(absolute.len(), 2);

        let single = scan_inputs(dir.join("a.mp4"), "result").unwrap();
        assert_eq!(single, vec![dir.join("a.mp4")]);
    }
}
