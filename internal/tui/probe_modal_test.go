package tui

import (
	"errors"
	"strings"
	"testing"
	"time"

	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"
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
			{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Profile: "High", Width: 1920, Height: 1080,
				FrameRate: 23.976, PixelFormat: "yuv420p", BitDepth: 8, BitRate: 800000},
			{Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac", Profile: "LC", Language: "chi", Channels: 2,
				ChannelLayout: "stereo", SampleRate: 48000, SampleFormat: "fltp"},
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
	assert.Contains(t, content, "概览", "先给容器概览")
	assert.Contains(t, content, "容器", "概览按键值对齐排版")
	assert.Contains(t, content, "流清单（共 3 条）")
	assert.Contains(t, content, "1 视频 · 1 音频 · 1 附件", "流清单标题带类型统计")
	assert.Contains(t, content, "1920x1080")
	assert.Contains(t, content, "23.976 fps", "视频帧率")
	assert.Contains(t, content, "yuv420p", "像素格式")
	assert.Contains(t, content, "8 bit", "位深")
	assert.Contains(t, content, "2 声道 stereo", "声道布局")
	assert.Contains(t, content, "48000 Hz")
	assert.Contains(t, content, "fltp", "采样格式")
	assert.Contains(t, content, "chi", "音频语言")
	assert.Contains(t, content, "font.ttf")
	assert.Contains(t, content, "1.0 MB")
	assert.Contains(t, content, "1.2 Mb/s")
	assert.Contains(t, content, "├", "逐条流用树形连接线")
	assert.Contains(t, content, "└", "最后一条流收尾")
	assert.Contains(t, m.modalView(), "流清单", "正文写进可滚动的视口")
}

// TestMediaInfoLinesLayout 概览按键值对齐、流清单用树形连接线，
// 每行都不超出弹窗内宽。
func TestMediaInfoLinesLayout(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.openProbeModal("/v/a.mkv")
	next, _ := m.Update(mediaInfoMsg{seq: int(m.probeSeq), info: sampleMediaInfo()})
	m = next.(model)

	_, inner := m.helpModalSize()
	for _, ln := range mediaInfoLines(*m.modal.media) {
		assert.LessOrEqual(t, lipgloss.Width(ln), inner, "行宽不能超过弹窗内宽: %q", ansi.Strip(ln))
	}
	// 概览键值列对齐：所有键等宽。
	lines := mediaInfoLines(*m.modal.media)
	var keyWidths []int
	for _, ln := range lines {
		if s := ansi.Strip(ln); strings.HasPrefix(s, "  容器") || strings.HasPrefix(s, "  时长") ||
			strings.HasPrefix(s, "  大小") || strings.HasPrefix(s, "  码率") {
			idx := strings.Index(s[2:], "  ")
			if idx > 0 {
				keyWidths = append(keyWidths, idx)
			}
		}
	}
	require.Len(t, keyWidths, 4, "概览应有 4 个键值行")
	for _, w := range keyWidths {
		assert.Equal(t, keyWidths[0], w, "概览键列宽度一致")
	}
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
