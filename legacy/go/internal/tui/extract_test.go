package tui

import (
	"testing"

	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/task"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// TestTaskModalHasExtractFields 创建弹窗直接带上提取相关的勾选与配置字段。
func TestTaskModalHasExtractFields(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	showTaskForm(&m)
	require.NotNil(t, m.modal)

	keys := map[string]bool{}
	for _, f := range m.modal.fields {
		keys[f.def.key] = true
	}
	for _, key := range []string{"op_extract_audio", "op_extract_subtitle", "extract_audio_format", "extract_sub_format", "remove_extracted"} {
		assert.True(t, keys[key], "创建弹窗应直接包含 %s", key)
	}
}

// TestExtractSectionHiddenUntilChecked 没勾提取时不显示提取分区，勾选后才出现。
func TestExtractSectionHiddenUntilChecked(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 40
	showTaskForm(&m)
	require.NotNil(t, m.modal)

	plain := taskModalText(&m)
	assert.NotContains(t, plain, "音频输出后缀")
	assert.NotContains(t, plain, "删除已提取轨道")

	_, audioIdx := fieldByKey(m.modal.fields, "op_extract_audio")
	require.GreaterOrEqual(t, audioIdx, 0)
	m.modal.focus = audioIdx
	press(&m, "space")

	shown := taskModalText(&m)
	assert.Contains(t, shown, "音频输出后缀")
	assert.Contains(t, shown, "删除已提取轨道")
	assert.NotContains(t, shown, "字幕输出后缀", "没勾提取字幕时不显示字幕输出后缀")

	_, subIdx := fieldByKey(m.modal.fields, "op_extract_subtitle")
	m.modal.focus = subIdx
	press(&m, "space")
	assert.Contains(t, taskModalText(&m), "字幕输出后缀")
}

// TestExtractFieldsUnreachableUntilChecked 没勾提取时，光标不会停在提取配置字段上。
func TestExtractFieldsUnreachableUntilChecked(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	showTaskForm(&m)
	require.NotNil(t, m.modal)

	for _, key := range []string{"extract_audio_format", "extract_sub_format", "remove_extracted"} {
		_, idx := fieldByKey(m.modal.fields, key)
		require.GreaterOrEqual(t, idx, 0)
		assert.False(t, taskFieldReachable(m.modal.fields, idx, idx), "%s 没勾提取时不可达", key)
	}

	_, audioIdx := fieldByKey(m.modal.fields, "op_extract_audio")
	m.modal.fields[audioIdx].checked = true
	_, fmtIdx := fieldByKey(m.modal.fields, "extract_audio_format")
	assert.True(t, taskFieldReachable(m.modal.fields, fmtIdx, fmtIdx), "勾选提取音频后音频后缀可达")
	_, subFmtIdx := fieldByKey(m.modal.fields, "extract_sub_format")
	assert.False(t, taskFieldReachable(m.modal.fields, subFmtIdx, subFmtIdx), "没勾提取字幕时字幕后缀仍不可达")
}

// TestCollectExtractFormValues 表单读出的提取配置与勾选一致。
func TestCollectExtractFormValues(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	showTaskForm(&m)
	require.NotNil(t, m.modal)

	set := func(key, v string) {
		f, ok := findField(&m.modal.fields, key)
		require.True(t, ok, "字段 %s 应存在", key)
		f.input.SetValue(v)
	}
	check := func(key string, on bool) {
		f, ok := findField(&m.modal.fields, key)
		require.True(t, ok, "字段 %s 应存在", key)
		f.checked = on
	}

	check("op_extract_audio", true)
	check("op_extract_subtitle", true)
	check("remove_extracted", true)
	set("extract_audio_format", "mp3")

	sel, opt, _, _, ok := m.collectTaskForm(m.modal)
	require.True(t, ok)
	assert.True(t, sel.ExtractAudio)
	assert.True(t, sel.ExtractSubtitle)
	assert.Equal(t, "mp3", opt.ExtractAudioFormat)
	assert.True(t, opt.RemoveExtracted)
	// 字幕后缀留空表示跟随源视频后缀，不应被填成占位文字。
	assert.Empty(t, opt.ExtractSubFormat)
}

// TestUncheckedExtractOptionsAreCleared 没勾提取时，提取相关配置不能悄悄写进计划。
func TestUncheckedExtractOptionsAreCleared(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	showTaskForm(&m)
	require.NotNil(t, m.modal)

	set := func(key, v string) {
		f, ok := findField(&m.modal.fields, key)
		require.True(t, ok)
		f.input.SetValue(v)
	}
	set("extract_audio_format", "mp3")
	set("extract_sub_format", "srt")
	remove, ok := findField(&m.modal.fields, "remove_extracted")
	require.True(t, ok)
	remove.checked = true

	convert, ok := findField(&m.modal.fields, "op_convert")
	require.True(t, ok)
	convert.checked = true

	sel, opt, _, _, ok2 := m.collectTaskForm(m.modal)
	require.True(t, ok2)
	assert.False(t, sel.ExtractAudio)
	assert.False(t, sel.ExtractSubtitle)
	assert.Empty(t, opt.ExtractAudioFormat, "没勾提取音频时不应带音频后缀")
	assert.Empty(t, opt.ExtractSubFormat, "没勾提取字幕时不应带字幕后缀")
	assert.False(t, opt.RemoveExtracted, "没勾任何提取时删除开关不应生效")
}

// TestEditTaskPrefillsExtractOptions 编辑任务时提取配置与勾选要恢复。
func TestEditTaskPrefillsExtractOptions(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	opt := command.DefaultOption()
	opt.ExtractAudioFormat = "mp3"
	opt.ExtractSubFormat = "mka"
	opt.RemoveExtracted = true
	batch := &task.Batch{
		ID:        "extract-edit",
		Option:    opt,
		Selection: command.Selection{ExtractAudio: true, ExtractSubtitle: true},
	}
	m.openEditTaskModal(batch)
	require.NotNil(t, m.modal)

	checked := func(key string) bool {
		f, ok := findField(&m.modal.fields, key)
		require.True(t, ok, "字段 %s 应存在", key)
		return f.checked
	}
	value := func(key string) string {
		f, ok := findField(&m.modal.fields, key)
		require.True(t, ok, "字段 %s 应存在", key)
		return f.Value()
	}
	assert.True(t, checked("op_extract_audio"))
	assert.True(t, checked("op_extract_subtitle"))
	assert.True(t, checked("remove_extracted"))
	assert.Equal(t, "mp3", value("extract_audio_format"))
	assert.Equal(t, "mka", value("extract_sub_format"))
}

// TestEditTaskFallsBackToDefaultAudioFormat 旧任务记录没有音频后缀时，
// 编辑表单仍给出内置默认值，不逼用户手填。
func TestEditTaskFallsBackToDefaultAudioFormat(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	opt := command.DefaultOption()
	opt.ExtractAudioFormat = "" // 旧记录没有这个字段
	batch := &task.Batch{ID: "legacy", Option: opt, Selection: command.Selection{ExtractAudio: true}}
	m.openEditTaskModal(batch)

	f, ok := findField(&m.modal.fields, "extract_audio_format")
	require.True(t, ok)
	assert.Equal(t, command.DefaultOption().ExtractAudioFormat, f.resolved())
}

// TestEnqueueConfirmLabelsExtractJobs 入队确认里同一个视频的多条子任务要能区分。
func TestEnqueueConfirmLabelsExtractJobs(t *testing.T) {
	m := newModel()
	m.width, m.height = 100, 40
	plan := &command.BatchPlan{Jobs: []command.Job{
		{Input: "/v/a.mkv", Output: "/out/a.m4a", Label: "提取音频", Args: []string{"-i", "/v/a.mkv"}},
		{Input: "/v/a.mkv", Output: "/out/a.mkv", Label: "去轨道", Args: []string{"-i", "/v/a.mkv"}},
	}}
	m.openEnqueueConfirm(plan, nil)
	shown := m.modalView()
	assert.Contains(t, shown, "提取音频")
	assert.Contains(t, shown, "去轨道")
	assert.Contains(t, shown, "/out/a.m4a", "确认列表里写出产物路径")
	assert.Contains(t, shown, "/out/a.mkv")
}

// TestRosterShowsItemLabel 队列列表里子任务行带上标签，区分同一视频的多条子任务。
func TestRosterShowsItemLabel(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	testQueue(t, &m)
	plan := &command.BatchPlan{Jobs: []command.Job{
		{Input: "/v/a.mkv", Output: "/out/a.m4a", Label: "提取音频", Args: []string{"-i", "/v/a.mkv", "/out/a.m4a"}},
	}}
	batch, err := m.queue.Enqueue(plan, command.Selection{ExtractAudio: true})
	require.NoError(t, err)
	// 等待中的批次默认折叠，这里展开才能看到子任务行。
	m.expanded = map[string]bool{batch.ID: true}
	m.syncRoster()

	var titles []string
	for _, row := range m.roster {
		if row.batchID == batch.ID && row.itemID != "" {
			titles = append(titles, row.title)
		}
	}
	require.NotEmpty(t, titles)
	assert.Contains(t, titles[0], "a.mkv")
	assert.Contains(t, titles[0], "提取音频")
}

// TestEnqueueConfirmShowsExtractNotes 探测后被跳过的提取子任务要在确认弹窗里逐条提示。
func TestEnqueueConfirmShowsExtractNotes(t *testing.T) {
	m := newModel()
	m.width, m.height = 100, 40
	plan := &command.BatchPlan{
		Jobs: []command.Job{
			{Input: "/v/a.mkv", Output: "/out/a.m4a", Label: "提取音频", Args: []string{"-i", "/v/a.mkv"}},
		},
		ExtractNotes: []string{"a.mkv 没有字幕流，已跳过提取字幕"},
	}
	m.openEnqueueConfirm(plan, nil)
	shown := m.modalView()
	assert.Contains(t, shown, "已跳过")
	assert.Contains(t, shown, "a.mkv 没有字幕流，已跳过提取字幕")
	assert.Contains(t, shown, "提取音频", "实际入队的子任务仍然列出")
}

// TestEnqueueConfirmWithoutExtractNotes 没有跳过提示时不占额外行。
func TestEnqueueConfirmWithoutExtractNotes(t *testing.T) {
	m := newModel()
	m.width, m.height = 100, 40
	plan := &command.BatchPlan{Jobs: []command.Job{
		{Input: "/v/a.mkv", Output: "/out/a.m4a", Label: "提取音频", Args: []string{"-i", "/v/a.mkv"}},
	}}
	m.openEnqueueConfirm(plan, nil)
	assert.NotContains(t, m.modalView(), "已跳过")
}
