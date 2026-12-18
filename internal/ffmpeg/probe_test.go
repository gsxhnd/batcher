package ffmpeg

import (
	"testing"
	"time"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// TestParseStreams 解析 ffprobe 的 JSON 输出，只保留音视频与字幕流。
func TestParseStreams(t *testing.T) {
	data := []byte(`{
		"streams": [
			{"codec_type": "video", "codec_name": "h264"},
			{"codec_type": "audio", "codec_name": "AAC"},
			{"codec_type": "audio", "codec_name": "pcm_s16le"},
			{"codec_type": "subtitle", "codec_name": "ass"},
			{"codec_type": "attachment", "codec_name": "ttf"},
			{"codec_type": "data", "codec_name": "bin_data"},
			{"codec_type": "audio", "codec_name": ""}
		]
	}`)
	streams, err := parseStreams(data)
	require.NoError(t, err)
	assert.Equal(t, []Stream{
		{Kind: StreamVideo, Codec: "h264"},
		{Kind: StreamAudio, Codec: "aac"},
		{Kind: StreamAudio, Codec: "pcm_s16le"},
		{Kind: StreamSubtitle, Codec: "ass"},
	}, streams, "附件、数据流和空编码应被跳过，编码统一转小写")
}

// TestParseStreamsEmpty 没有流时返回空列表而不是报错。
func TestParseStreamsEmpty(t *testing.T) {
	streams, err := parseStreams([]byte(`{"streams": []}`))
	require.NoError(t, err)
	assert.Empty(t, streams)
}

// TestParseStreamsRejectsGarbage ffprobe 失败时 stdout 可能留下半截内容，
// 解析不了就当作探测失败，让调用方降级而不是误判成“没有轨道”。
func TestParseStreamsRejectsGarbage(t *testing.T) {
	_, err := parseStreams([]byte("{\n[matroska] EBML header parsing failed\n"))
	require.Error(t, err)
}

// TestParseStreamsMissingField 缺 streams 字段时按没有流处理，不报错。
func TestParseStreamsMissingField(t *testing.T) {
	streams, err := parseStreams([]byte(`{"programs": []}`))
	require.NoError(t, err)
	assert.Empty(t, streams)
}

// TestParseMediaInfo 解析完整探测输出：容器概览与逐条流的细节都要读出来，
// 附件与数据流不能被过滤掉（提取任务靠它们逐条勾选）。
func TestParseMediaInfo(t *testing.T) {
	data := []byte(`{
		"streams": [
			{
				"index": 0, "codec_type": "video", "codec_name": "H264", "profile": "High",
				"width": 1920, "height": 1080, "bit_rate": "800000",
				"r_frame_rate": "30000/1001", "avg_frame_rate": "25/1", "pix_fmt": "yuv420p",
				"bits_per_raw_sample": "8",
				"disposition": {"default": 1, "forced": 0},
				"tags": {"language": "und", "title": "正片"}
			},
			{
				"index": 1, "codec_type": "audio", "codec_name": "AAC", "profile": "LC",
				"channels": 2, "channel_layout": "stereo", "sample_rate": "48000",
				"sample_fmt": "fltp", "bit_rate": "128000",
				"disposition": {"default": 0, "forced": 0},
				"tags": {"language": "chi"}
			},
			{
				"index": 2, "codec_type": "subtitle", "codec_name": "ASS",
				"disposition": {"default": 0, "forced": 1}
			},
			{
				"index": 3, "codec_type": "attachment", "codec_name": "TTF",
				"tags": {"filename": "font.ttf"}
			},
			{"index": 4, "codec_type": "data", "codec_name": "bin_data"}
		],
		"format": {"format_name": "matroska,webm", "duration": "95.5", "size": "1048576", "bit_rate": "1000000"}
	}`)
	info, err := parseMediaInfo(data)
	require.NoError(t, err)

	assert.Equal(t, "matroska,webm", info.Format)
	assert.Equal(t, int64(1048576), info.Size)
	assert.Equal(t, int64(1000000), info.BitRate)
	assert.Equal(t, 95500*time.Millisecond, info.Duration)

	require.Len(t, info.Streams, 5, "附件与数据流都要保留")
	assert.Equal(t, StreamInfo{
		Index: 0, Kind: StreamVideo, Codec: "h264", Profile: "High", Language: "und", Title: "正片",
		Default: true, Width: 1920, Height: 1080, BitRate: 800000,
		FrameRate: 30000.0 / 1001.0, PixelFormat: "yuv420p", BitDepth: 8,
	}, info.Streams[0])
	assert.Equal(t, StreamInfo{
		Index: 1, Kind: StreamAudio, Codec: "aac", Profile: "LC", Language: "chi",
		Channels: 2, ChannelLayout: "stereo", SampleRate: 48000, SampleFormat: "fltp", BitRate: 128000,
	}, info.Streams[1])
	assert.Equal(t, StreamInfo{Index: 2, Kind: StreamSubtitle, Codec: "ass", Forced: true}, info.Streams[2])
	assert.Equal(t, StreamInfo{Index: 3, Kind: StreamAttachment, Codec: "ttf", FileName: "font.ttf"}, info.Streams[3])
	assert.Equal(t, StreamInfo{Index: 4, Kind: StreamKind("data"), Codec: "bin_data"}, info.Streams[4])
}

// TestParseMediaInfoMissingFields 字段缺失或数值写坏时按 0 处理，不报错。
func TestParseMediaInfoMissingFields(t *testing.T) {
	info, err := parseMediaInfo([]byte(`{
		"streams": [{"index": 0, "codec_type": "audio", "sample_rate": "N/A", "bit_rate": "",
			"r_frame_rate": "0/0", "avg_frame_rate": "N/A"}],
		"format": {"duration": "N/A", "size": "N/A"}
	}`))
	require.NoError(t, err)
	assert.Zero(t, info.Duration)
	assert.Zero(t, info.Size)
	require.Len(t, info.Streams, 1)
	assert.Zero(t, info.Streams[0].SampleRate)
	assert.Zero(t, info.Streams[0].BitRate)
	assert.Zero(t, info.Streams[0].FrameRate, "0/0 与 N/A 都读不出帧率")
}

// TestParseFrameRate 帧率优先 r_frame_rate，无效时退回 avg_frame_rate。
func TestParseFrameRate(t *testing.T) {
	assert.InDelta(t, 29.97, parseFrameRate("30000/1001", "25/1"), 0.01)
	assert.InDelta(t, 25.0, parseFrameRate("0/0", "25/1"), 0.001)
	assert.Zero(t, parseFrameRate("", ""))
	assert.InDelta(t, 24.0, parseFrameRate("24", ""), 0.001)
}

// TestParseMediaInfoRejectsGarbage ffprobe 失败时 stdout 可能留下半截内容，解析不了就报错。
func TestParseMediaInfoRejectsGarbage(t *testing.T) {
	_, err := parseMediaInfo([]byte("{\n[matroska] EBML header parsing failed\n"))
	require.Error(t, err)
}
