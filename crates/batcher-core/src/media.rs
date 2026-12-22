mod format;
mod probe;
mod scan;

use serde::{Deserialize, Serialize};

pub use format::{format_bitrate, format_duration, format_elapsed, format_size};
pub use probe::{ProbeError, parse_frame_rate, probe};
pub use scan::{DirListing, scan_dir, scan_fonts, scan_inputs, scan_inputs_with, scan_videos};

/// 流类型。附件与数据流也保留，界面自行决定是否展示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::temp_dir;

    #[test]
    fn scan_videos_finds_known_extensions_recursively() {
        let dir = temp_dir("scan");
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(dir.join("a.mp4"), b"").unwrap();
        std::fs::write(dir.join("nested").join("b.MKV"), b"").unwrap();
        std::fs::write(dir.join("nested").join("types.d.ts"), b"").unwrap();
        std::fs::write(dir.join("nested").join("stream.ts"), b"").unwrap();
        std::fs::write(dir.join("node_modules/pkg/index.ts"), b"").unwrap();
        std::fs::write(dir.join("target/debug/out.mp4"), b"").unwrap();
        std::fs::write(dir.join("note.txt"), b"").unwrap();
        let files = scan_videos(&dir).unwrap();
        assert_eq!(files.len(), 3);
        assert!(files[0].ends_with("a.mp4"));
        assert!(files[1].ends_with("b.MKV"));
        assert!(files[2].ends_with("stream.ts"));
    }

    #[test]
    fn scan_dir_reads_one_level_without_recursing() {
        let dir = temp_dir("scan-dir");
        std::fs::create_dir_all(dir.join("clips/nested")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("a.mp4"), b"").unwrap();
        std::fs::write(dir.join("types.d.ts"), b"").unwrap();
        std::fs::write(dir.join("note.txt"), b"").unwrap();
        std::fs::write(dir.join("clips/b.mkv"), b"").unwrap();
        std::fs::write(dir.join("clips/nested/c.mkv"), b"").unwrap();
        let listing = scan_dir(&dir).unwrap();
        let dir_names: Vec<String> = listing
            .dirs
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(dir_names, vec!["clips"]);
        assert_eq!(listing.files, vec![dir.join("a.mp4")]);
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
