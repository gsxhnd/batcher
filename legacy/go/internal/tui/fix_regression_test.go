package tui

import (
	"strings"
	"testing"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// 帮助弹窗打开时按 q 不能退出程序：先 esc 关掉弹窗再按 q。
func TestHelpModalSwallowsQuit(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 120, 40
	m.resizePanes()

	press(&m, "?")
	require.NotNil(t, m.modal)
	require.Equal(t, modalHelp, m.modal.kind)

	cmd := pressCmd(&m, "q")
	assert.Nil(t, cmd, "帮助弹窗里按 q 不应触发退出")
	require.NotNil(t, m.modal, "帮助弹窗应保持打开")
	assert.Equal(t, modalHelp, m.modal.kind)

	press(&m, "esc")
	assert.Nil(t, m.modal, "esc 关闭帮助弹窗")
}

// 删除子任务后，日志里的 [名次/总数] 必须按未删除的子任务算，不能出现 [3/2]。
func TestLogOrdinalSkipsRemovedItems(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.running = true
	m.files = []fileItem{
		{input: "a.mkv", cmd: "ffmpeg -i a.mkv"},
		{input: "b.mkv", cmd: "ffmpeg -i b.mkv", removed: true},
		{input: "c.mkv", cmd: "ffmpeg -i c.mkv"},
	}

	m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandDone, Index: 2, Total: 3})
	logs := strings.Join(m.files[2].logs, "\n")
	assert.Contains(t, logs, "[2/2] 完成", "删掉第 2 个子任务后，第 3 个应显示为 [2/2]")
	assert.NotContains(t, logs, "[3/")

	// 被删除的子任务自己收到取消日志时，名次也不能超过总数。
	m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandCanceled, Index: 1, Total: 3})
	canceled := strings.Join(m.files[1].logs, "\n")
	assert.Contains(t, canceled, "[2/2] 已取消")
	assert.NotContains(t, canceled, "[3/")

	// 没有子任务被删除时沿用事件自带的总数。
	plain := newModel()
	plain.running = true
	plain.files = []fileItem{{input: "a.mkv"}, {input: "b.mkv"}}
	plain.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandDone, Index: 0, Total: 2})
	assert.Contains(t, strings.Join(plain.files[0].logs, "\n"), "[1/2] 完成")
}

// 删除主任务和子任务前都要先弹确认，esc 取消后任务必须还在。
func TestDeleteTaskRequiresConfirm(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	testQueue(t, &m)

	batch, err := m.queue.Enqueue(testPlanOut(t, "a.mkv", "b.mkv"), queueSelection())
	require.NoError(t, err)
	m.syncRoster()
	m.fileCursor = 0

	press(&m, "d")
	require.NotNil(t, m.modal, "删除主任务前应弹确认")
	require.Equal(t, modalConfirm, m.modal.kind)
	assert.Contains(t, m.modal.prompt, "无法恢复")

	press(&m, "esc")
	assert.Nil(t, m.modal, "esc 取消删除")
	_, inQueue := m.queue.BatchCopy(batch.ID)
	assert.True(t, inQueue, "取消后任务必须还在队列里")

	press(&m, "d")
	press(&m, "enter")
	_, inQueue = m.queue.BatchCopy(batch.ID)
	assert.False(t, inQueue, "enter 确认后任务被移除")
}

// 停在子任务行按 r/s/x/o 时要有提示，不能静默无反应。
func TestItemRowKeysGiveHint(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	testQueue(t, &m)

	batch, err := m.queue.Enqueue(testPlanOut(t, "a.mkv", "b.mkv"), queueSelection())
	require.NoError(t, err)
	m.expanded = map[string]bool{batch.ID: true}
	m.syncRoster()

	idx := -1
	for i, row := range m.roster {
		if row.itemID != "" {
			idx = i
			break
		}
	}
	require.GreaterOrEqual(t, idx, 0, "展开后应有子任务行")
	m.fileCursor = idx

	for key, want := range map[string]string{
		"r": "主任务行",
		"s": "暂停",
		"x": "主任务行",
		"o": "输出已存在",
	} {
		m.statusMsg = ""
		press(&m, key)
		assert.Contains(t, m.statusMsg, want, "子任务行按 %s 应给出提示", key)
	}
}
