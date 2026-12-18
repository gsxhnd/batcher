package tui

import (
	"errors"
	"testing"
	"time"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/task"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

func sampleMediaInfo() ffmpeg.MediaInfo {
	return ffmpeg.MediaInfo{
		Path:     "/v/a.mkv",
		Format:   "matroska,webm",
		Duration: 95 * time.Second,
		Size:     1048576,
		BitRate:  1200000,
		Streams: []ffmpeg.StreamInfo{
			{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Width: 1920, Height: 1080},
			{Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac", Language: "chi", Channels: 2, SampleRate: 48000},
			{Index: 2, Kind: ffmpeg.StreamAttachment, Codec: "ttf", FileName: "font.ttf"},
		},
	}
}

func TestProbeModalShowsMediaInfo(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()

	cmd := m.openProbeModal("/v/a.mkv")
	require.NotNil(t, cmd)
	require.Equal(t, modalProbe, m.modal.kind)
	assert.Contains(t, m.probeContent(), "正在用 ffprobe 探测")

	next, _ := m.Update(mediaInfoMsg{seq: int(m.probeSeq), info: sampleMediaInfo()})
	m = next.(model)
	require.NotNil(t, m.modal.media)

	content := m.probeContent()
	assert.Contains(t, content, "流清单（共 3 条）")
	assert.Contains(t, content, "1920x1080")
	assert.Contains(t, content, "2 声道 · 48000 Hz · chi")
	assert.Contains(t, content, "font.ttf")
	assert.Contains(t, content, "1.0 MB")
	assert.Contains(t, content, "1.2 Mb/s")
	assert.Contains(t, m.modalView(), "流清单", "正文写进可滚动的视口")
}

func TestProbeModalReportsError(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.openProbeModal("/v/a.mkv")

	next, _ := m.Update(mediaInfoMsg{seq: int(m.probeSeq), err: errors.New("不是媒体文件")})
	m = next.(model)
	assert.False(t, m.modal.probing)
	assert.Nil(t, m.modal.media)
	assert.Contains(t, m.probeContent(), "不是媒体文件")
}

func TestProbeModalDropsStaleResult(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.openProbeModal("/v/a.mkv")
	seq := int(m.probeSeq)

	next, cmd := m.Update(mediaInfoMsg{seq: seq - 1, info: sampleMediaInfo()})
	m = next.(model)
	assert.Nil(t, cmd)
	assert.True(t, m.modal.probing, "上一次探测的结果不能写进当前弹窗")
	assert.Nil(t, m.modal.media)
}

func TestProbeModalClosesOnEsc(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.openProbeModal("/v/a.mkv")

	press(&m, "esc")
	assert.Nil(t, m.modal)
}

func TestProbeFocusedUsesRowInput(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.liveBatches = map[string]*task.Batch{
		"b": {ID: "b", Items: []*task.Item{{ID: "001", Input: "/v/a.mkv"}, {ID: "002", Input: "/v/b.mkv"}}},
	}

	ok, cmd := m.probeFocused(rosterRow{batchID: "b", itemID: "002"})
	require.True(t, ok)
	require.NotNil(t, cmd)
	require.Equal(t, modalProbe, m.modal.kind)
	assert.Equal(t, "/v/b.mkv", m.modal.probePath, "子任务行探测它自己的源文件")

	press(&m, "esc")
	ok, cmd = m.probeFocused(rosterRow{batchID: "b"})
	require.True(t, ok)
	require.NotNil(t, cmd)
	assert.Equal(t, "/v/a.mkv", m.modal.probePath, "主任务行探测第一条子任务的源文件")
}

func TestProbeFocusedWithoutSource(t *testing.T) {
	isolatePresets(t)
	m := newModel()

	ok, cmd := m.probeFocused(rosterRow{batchID: "missing"})
	assert.True(t, ok)
	assert.Nil(t, cmd)
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "未找到任务")
}
