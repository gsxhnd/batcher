package ffmpeg

import (
	"testing"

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
