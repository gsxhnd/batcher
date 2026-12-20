package tui

import (
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// probeRows 是探测结果里的三条示例流：视频、音频、字幕。
func probeRows() []extractRow {
	return []extractRow{
		{input: "/v/a.mkv", stream: ffmpeg.StreamInfo{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Width: 1920, Height: 1080}},
		{input: "/v/a.mkv", stream: ffmpeg.StreamInfo{Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac", Language: "chi", Channels: 2}},
		{input: "/v/a.mkv", stream: ffmpeg.StreamInfo{Index: 2, Kind: ffmpeg.StreamSubtitle, Codec: "ass", Title: "简体中文"}},
	}
}

// applyProbe 把探测结果塞进已打开的提取弹窗，等价于一次成功的 ctrl+r。
func applyProbe(t *testing.T, m *model, rows []extractRow) {
	t.Helper()
	st := m.modal.extract
	seq := st.seq.begin()
	st.srcKey = extractSourceKey(m.modal.fields)
	next, _ := m.Update(extractProbeMsg{seq: seq, rows: rows})
	*m = next.(model)
}

func TestExtractModalOpensFromMainScreen(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()

	press(&m, "E")
	assert.Nil(t, m.modal, "任务列表不提取，提取在工作区里")
	showExtractForm(&m)
	require.NotNil(t, m.modal)
	require.Equal(t, modalExtract, m.modal.kind)
	keys := map[string]bool{}
	for _, f := range m.modal.fields {
		keys[f.def.key] = true
	}
	for _, key := range []string{"batch_name", "input_path", "input_format", "recursive", "output_path", "extract_video_format", "extract_audio_format", "extract_sub_format"} {
		assert.True(t, keys[key], "提取弹窗应包含 %s", key)
	}
	assert.Contains(t, m.modalView(), "还没有探测")

	press(&m, "esc")
	assert.Nil(t, m.modal, "esc 关闭提取弹窗")
}

func TestExtractModalRequiresProbeBeforeSave(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	require.NotNil(t, m.modal)

	cmd := pressCmd(&m, "ctrl+s")
	assert.Nil(t, cmd, "没探测过不能生成任务")
	assert.Contains(t, m.modal.err, "重新探测")
	assert.False(t, m.creating)
}

func TestExtractModalRejectsStaleProbe(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())
	require.True(t, m.modal.extract.probed)

	// 探测之后改了源路径：结果已经对不上，必须重新探测。
	f, _ := fieldByKey(m.modal.fields, "input_path")
	f.input.SetValue("/v/other")
	cmd := pressCmd(&m, "ctrl+s")
	assert.Nil(t, cmd)
	assert.Contains(t, m.modal.err, "重新探测")
}

func TestExtractModalMarksStaleProbeInView(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())
	require.False(t, extractStale(m.modal), "刚探测完不过期")

	// 改了源参数后清单立刻标过期，不用等保存才报错。
	f, _ := fieldByKey(m.modal.fields, "input_path")
	f.input.SetValue("/v/other")
	assert.True(t, extractStale(m.modal))
	assert.Contains(t, m.modalView(), "过期")
}

func TestExtractProbeContinuesInBatches(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	st := m.modal.extract
	seq := st.seq.begin()
	st.probing = true

	// 第一批带着 rest 回来：还没探完，探测链要续上。
	next, cmd := m.Update(extractProbeMsg{seq: seq, rows: probeRows()[:1], rest: []string{"/v/b.mkv"}})
	m = next.(model)
	require.NotNil(t, cmd, "还有没探的文件要接着探")
	assert.True(t, m.modal.extract.probing)
	assert.Len(t, m.modal.extract.rows, 1)
	assert.False(t, m.modal.extract.probed)

	// 最后一批回来才收尾，焦点落到清单。
	next, _ = m.Update(extractProbeMsg{seq: seq, rows: probeRows()[1:]})
	m = next.(model)
	assert.False(t, m.modal.extract.probing)
	assert.True(t, m.modal.extract.probed)
	assert.True(t, m.modal.extract.inList, "探测完焦点直接落到流清单")
	assert.Len(t, m.modal.extract.rows, 3)
}

func TestExtractProbeDropsStaleContinuation(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	showExtractForm(&m)
	st := m.modal.extract
	seq := st.seq.begin()
	st.probing = true
	st.stop()

	// esc 之后旧链的续探结果不再续链。
	next, cmd := m.Update(extractProbeMsg{seq: seq, rows: probeRows()[:1], rest: []string{"/v/b.mkv"}})
	m = next.(model)
	assert.Nil(t, cmd)
	assert.Empty(t, m.modal.extract.rows)
}

func TestExtractModalChecksStreamsAndSaves(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())

	st := m.modal.extract
	require.True(t, st.inList, "探测完焦点直接落到流清单")
	assert.Equal(t, 0, st.checkedCount())

	press(&m, "space")
	press(&m, "down")
	press(&m, "space")
	assert.Equal(t, 2, st.checkedCount(), "space 逐条勾选")

	press(&m, "ctrl+a")
	assert.Equal(t, 3, st.checkedCount(), "ctrl+a 全选")
	press(&m, "ctrl+a")
	assert.Zero(t, st.checkedCount(), "已经全选时再按一次全不选")

	press(&m, "space")
	cmd := pressCmd(&m, "ctrl+s")
	require.NotNil(t, cmd, "勾选后可以生成任务")
	assert.True(t, m.creating)
	assert.True(t, m.createSel.ExtractStreams, "按提取任务入队")
	assert.Empty(t, m.modal.err)
}

func TestExtractModalSaveWithoutChecks(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())

	cmd := pressCmd(&m, "ctrl+s")
	assert.Nil(t, cmd)
	assert.Contains(t, m.modal.err, "至少勾选一条")
}

func TestExtractModalFocusMovesBetweenFieldsAndList(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())
	st := m.modal.extract
	require.True(t, st.inList)

	press(&m, "up")
	assert.False(t, st.inList, "清单第一行再往上回到表单")
	assert.Equal(t, len(m.modal.fields)-1, m.modal.focus)

	press(&m, "down")
	assert.True(t, st.inList, "表单最后一项再往下回到清单")
	press(&m, "down")
	press(&m, "down")
	assert.Equal(t, len(st.rows)-1, st.cursor, "到清单末尾停住，不绕回表单")
}

func TestExtractModalEscStopsProbe(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	st := m.modal.extract
	st.probing = true
	seq := int(st.seq)

	press(&m, "esc")
	assert.Nil(t, m.modal)
	assert.Greater(t, int(st.seq), seq, "关闭时让还在路上的探测结果作废")
	assert.False(t, st.probing)
}

func TestExtractModalDropsStaleProbeResult(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	st := m.modal.extract
	st.seq = 5

	next, cmd := m.Update(extractProbeMsg{seq: 4, rows: probeRows()})
	m = next.(model)
	assert.Nil(t, cmd)
	assert.False(t, m.modal.extract.probed, "过期的探测结果直接丢弃")
	assert.Empty(t, m.modal.extract.rows)
}

func TestExtractModalViewKeepsRowWidths(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())
	m.modal.extract.notes = []string{"b.mkv 探测失败：不是媒体文件"}

	view := m.modalView()
	assert.Contains(t, view, "流清单")
	assert.Contains(t, view, "1920x1080")
	assert.Contains(t, view, "探测失败")
	for _, line := range strings.Split(view, "\n") {
		assert.LessOrEqual(t, lipgloss.Width(line), m.extractModalSize(), "弹窗行宽不能超过盒子宽度")
	}

	// 探测中换成旋转指示，行宽同样不能变。
	m.modal.extract.probing = true
	for _, line := range strings.Split(m.modalView(), "\n") {
		assert.LessOrEqual(t, lipgloss.Width(line), m.extractModalSize(), "探测中的行宽不能超过盒子宽度")
	}
}

// TestExtractModalAutoReprobesOnSourceEdit 改源参数后延迟自动重探；过期序号的重探信号不生效。
func TestExtractModalAutoReprobesOnSourceEdit(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	showExtractForm(&m)
	applyProbe(t, &m, probeRows())
	st := m.modal.extract
	require.True(t, st.probed)

	// 先从流清单回到表单字段，再改源路径。
	st.inList = false
	idx := -1
	for i, f := range m.modal.fields {
		if f.def.key == "input_path" {
			idx = i
			break
		}
	}
	require.GreaterOrEqual(t, idx, 0)
	m.modal.focus = idx
	focusField(m.modal.fields, idx)
	next, cmd := m.Update(tea.KeyPressMsg{Text: "x", Code: 'x'})
	m = next.(model)
	assert.NotNil(t, cmd, "改源参数后安排延迟重探")
	assert.True(t, extractStale(m.modal))
	seq := int(st.debounce)

	next, old := m.Update(extractReprobeMsg{seq: seq - 1})
	m = next.(model)
	assert.Nil(t, old)
	assert.False(t, st.probing, "过期序号的重探信号被忽略")

	next, probeCmd := m.Update(extractReprobeMsg{seq: seq})
	m = next.(model)
	assert.NotNil(t, probeCmd)
	assert.True(t, st.probing, "到点自动开始重新探测")
	press(&m, "esc")
}
