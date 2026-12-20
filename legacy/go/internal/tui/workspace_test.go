package tui

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/task"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// wsFixture 建一个工作区目录，里面放视频、字幕、字体和一个不该上屏的文件。
func wsFixture(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	for _, name := range []string{"a.mkv", "b.chi.ass", "c.ttf", "d.txt"} {
		require.NoError(t, os.WriteFile(filepath.Join(dir, name), []byte("x"), 0o644))
	}
	require.NoError(t, os.MkdirAll(filepath.Join(dir, "result"), 0o755))
	require.NoError(t, os.WriteFile(filepath.Join(dir, "result", "out.mkv"), []byte("x"), 0o644))
	return dir
}

// applyScan 直接跑一次扫描并收下结果。
func applyScan(t *testing.T, m *model) {
	t.Helper()
	cmd := m.scanWorkspace()
	require.NotNil(t, cmd)
	next, _ := m.Update(cmd().(wsScanMsg))
	*m = next.(model)
}

func TestWorkspacePanelSwitchAndNav(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := wsFixture(t)
	m.setWorkspace(dir)
	applyScan(t, &m)
	require.Len(t, m.wsFiles, 4, "含 result/ 下的产物")

	press(&m, "w")
	assert.Equal(t, panelFiles, m.focus)
	press(&m, "down")
	assert.Equal(t, 1, m.wsCursor)
	press(&m, "end")
	assert.Equal(t, len(m.wsTreeRows())-1, m.wsCursor)
	press(&m, "home")
	assert.Equal(t, 0, m.wsCursor)
	press(&m, "w")
	assert.Equal(t, panelRun, m.focus, "再按 w 回到任务列表")
}

func TestWorkspaceModalValidatesDir(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "W")
	require.NotNil(t, m.modal)
	require.Equal(t, modalWorkspace, m.modal.kind)

	press(&m, "enter")
	assert.Contains(t, m.modal.err, "不能为空")

	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	setWsInput(f, filepath.Join(t.TempDir(), "nope"))
	press(&m, "enter")
	assert.Contains(t, m.modal.err, "目录不存在")
	require.NotNil(t, m.modal, "校验失败弹窗保持打开")

	dir := wsFixture(t)
	setWsInput(f, dir)
	press(&m, "enter")
	assert.Nil(t, m.modal)
	assert.Equal(t, dir, m.wsDir)
}

func TestWorkspaceScanListsFiles(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.wsDir = wsFixture(t)
	applyScan(t, &m)

	require.Len(t, m.wsFiles, 4, "视频/字幕/字体以及 result/ 下的产物")
	kinds := map[string]string{}
	products := map[string]bool{}
	for _, f := range m.wsFiles {
		kinds[f.name] = f.kind
		products[f.name] = f.product
	}
	assert.Equal(t, "视频", kinds["a.mkv"])
	assert.Equal(t, "字幕", kinds["b.chi.ass"])
	assert.Equal(t, "字体", kinds["c.ttf"])
	assert.Equal(t, "视频", kinds["out.mkv"])
	assert.False(t, products["a.mkv"])
	assert.True(t, products["out.mkv"], "result/ 下的文件标记为产物")
	assert.Empty(t, m.wsErr)
}

func TestWorkspaceScanGoneDir(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.wsDir = filepath.Join(t.TempDir(), "nope")
	applyScan(t, &m)
	assert.Empty(t, m.wsFiles)
	assert.Contains(t, m.wsErr, "按 W 重新指定")
}

func TestWorkspaceDropsStaleScan(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.wsDir = wsFixture(t)
	m.wsScanSeq = 5

	next, cmd := m.Update(wsScanMsg{seq: 4, files: []wsFile{{path: "/x/a.mkv"}}})
	m = next.(model)
	assert.Nil(t, cmd)
	assert.Empty(t, m.wsFiles, "过期扫描结果直接丢弃")
}

func TestWorkspaceStatusAggregation(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	dir := wsFixture(t)
	target := filepath.Join(dir, "a.mkv")
	out := filepath.Join(dir, "out", "a.v0.mkv")
	require.NoError(t, os.MkdirAll(filepath.Dir(out), 0o755))
	require.NoError(t, os.WriteFile(out, []byte("x"), 0o644))
	m.wsDir = dir
	m.liveBatches = map[string]*task.Batch{
		"b": {ID: "b", Items: []*task.Item{
			{ID: "001", Input: target, Output: out, Status: task.StatusDone},
			{ID: "002", Input: target, Output: filepath.Join(dir, "out", "none.mkv"), Status: task.StatusFailed},
		}},
	}
	applyScan(t, &m)

	var aRow wsFile
	for _, f := range m.wsFiles {
		if f.name == "a.mkv" {
			aRow = f
		}
	}
	st := m.wsStatusOf(aRow)
	assert.Equal(t, "失败", st.label(), "多条子任务取最严重的状态")
	assert.True(t, st.outExists, "该文件相关任务的输出已存在")

	for _, f := range m.wsFiles {
		if f.name == "b.chi.ass" {
			assert.Empty(t, m.wsStatusOf(f).label(), "没有任务的文件不带状态")
		}
	}
}

func TestWorkspacePrefillCreates(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	dir := wsFixture(t)
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	press(&m, "a")
	require.Equal(t, modalTask, m.modal.kind)
	f, _ := fieldByKey(m.modal.fields, "input_path")
	assert.Equal(t, filepath.Join(dir, "a.mkv"), f.resolved(), "源路径就是光标所在文件本身")
	name, _ := fieldByKey(m.modal.fields, "batch_name")
	assert.Equal(t, "a", name.resolved(), "队列名称用文件名去后缀")
	press(&m, "esc")

	press(&m, "E")
	require.Equal(t, modalExtract, m.modal.kind)
	f, _ = fieldByKey(m.modal.fields, "input_path")
	assert.Equal(t, filepath.Join(dir, "a.mkv"), f.resolved())
	out, _ := fieldByKey(m.modal.fields, "output_path")
	assert.Equal(t, filepath.Join(dir, "result"), out.resolved(), "输出占位从文件所在目录推导，不能拼到文件路径下")
	assert.True(t, m.modal.extract.probing, "带着明确文件打开即自动探测")
	press(&m, "esc")
}

func TestWorkspaceExtractTargetsFocusedVideoOnly(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	dir := wsFixture(t)
	require.NoError(t, os.WriteFile(filepath.Join(dir, "b.mp4"), []byte("x"), 0o644))
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	at := func(name string) {
		t.Helper()
		for i, f := range m.wsFiles {
			if f.name == name {
				m.wsCursor = i
				return
			}
		}
		t.Fatalf("找不到 %s", name)
	}
	// 先勾选两个视频，模拟刚做完批量任务留下勾选。
	at("a.mkv")
	press(&m, "space")
	at("b.mp4")
	press(&m, "space")
	require.Len(t, m.wsSelected, 2)

	// 光标移到 b.mp4：E 只提取光标这一个，不再被残留勾选劫持。
	press(&m, "E")
	require.Equal(t, modalExtract, m.modal.kind)
	assert.Empty(t, m.modal.sourceFiles, "单文件提取不带入之前的勾选")
	in, _ := fieldByKey(m.modal.fields, "input_path")
	assert.Equal(t, filepath.Join(dir, "b.mp4"), in.resolved(), "提取目标只有光标文件")
	opt := m.collectExtractOption()
	assert.Empty(t, opt.Inputs, "单文件走源路径本身，不需要显式清单")
	press(&m, "esc")

	// 光标移到 a.mkv：提取的是 a.mkv，不是勾选里的两个。
	at("a.mkv")
	press(&m, "E")
	require.Equal(t, modalExtract, m.modal.kind)
	in, _ = fieldByKey(m.modal.fields, "input_path")
	assert.Equal(t, filepath.Join(dir, "a.mkv"), in.resolved())
	press(&m, "esc")

	// 目录行、字幕和字体不能提取。
	at("b.chi.ass")
	press(&m, "E")
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "视频")
	m.wsCursor = 0
	for m.wsCursor < len(m.wsTreeRows()) && !m.wsTreeRows()[m.wsCursor].dir {
		m.wsCursor++
	}
	press(&m, "E")
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "视频")
}

func TestWorkspaceNoFileNoPrefill(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "w") // 空面板
	cmd := pressCmd(&m, "a")
	assert.Nil(t, cmd)
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "没有文件")
}

func TestWorkspaceProbeFocusedFile(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := wsFixture(t)
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	press(&m, "i")
	require.NotNil(t, m.modal)
	assert.Equal(t, modalProbe, m.modal.kind)
	assert.Equal(t, filepath.Join(dir, "a.mkv"), m.modal.probePath, "探测光标所在文件")
}

// suggestFixture 建几个带公共前缀的目录和一个点目录、一个普通文件，用来测补全。
func suggestFixture(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	for _, name := range []string{"movie2024", "movies", "music", "docs"} {
		require.NoError(t, os.MkdirAll(filepath.Join(dir, name), 0o755))
	}
	require.NoError(t, os.MkdirAll(filepath.Join(dir, "movies", "2024"), 0o755))
	require.NoError(t, os.MkdirAll(filepath.Join(dir, ".hidden"), 0o755))
	require.NoError(t, os.WriteFile(filepath.Join(dir, "movie.txt"), []byte("x"), 0o644))
	return dir
}

func TestWorkspacePathSuggestions(t *testing.T) {
	dir := suggestFixture(t)

	got := wsPathSuggestions(filepath.Join(dir, "m"))
	assert.Equal(t, []string{
		filepath.Join(dir, "movie2024"), filepath.Join(dir, "movies"), filepath.Join(dir, "music"),
	}, got, "按前缀列目录，普通文件不上候选")

	got = wsPathSuggestions(filepath.Join(dir, "mov"))
	assert.Equal(t, []string{
		filepath.Join(dir, "movie2024"), filepath.Join(dir, "movies"),
	}, got)

	got = wsPathSuggestions(dir + string(filepath.Separator))
	assert.Equal(t, []string{
		filepath.Join(dir, "docs"), filepath.Join(dir, "movie2024"),
		filepath.Join(dir, "movies"), filepath.Join(dir, "music"),
	}, got, "点目录默认不提示")

	assert.Empty(t, wsPathSuggestions(""), "空输入不提示")
	assert.Empty(t, wsPathSuggestions(filepath.Join(dir, "nope", "x")), "目录不存在时不提示")
}

func TestWorkspaceTabCompletesPath(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "W")
	require.Equal(t, modalWorkspace, m.modal.kind)
	dir := suggestFixture(t)
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")

	// 唯一候选：tab 直接补全到底并带上分隔符，接着列这个目录里的子目录。
	setWsInput(f, filepath.Join(dir, "movies"))
	m.wsSuggestIdx = -1
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 1)
	press(&m, "tab")
	assert.Equal(t, filepath.Join(dir, "movies")+string(filepath.Separator), f.Value())
	require.Len(t, m.wsSuggest, 1)
	assert.Equal(t, filepath.Join(dir, "movies", "2024"), m.wsSuggest[0], "补全后接着提示下一级目录")

	// 多个候选：第一次 tab 补到公共前缀，第二次 tab 进入选中项。
	setWsInput(f, filepath.Join(dir, "mov"))
	m.wsSuggestIdx = -1
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 2)
	press(&m, "tab")
	assert.Equal(t, filepath.Join(dir, "movie"), f.Value(), "先补全到公共前缀")
	require.Len(t, m.wsSuggest, 2, "候选仍跟输入走")
	press(&m, "tab")
	assert.Equal(t, filepath.Join(dir, "movie2024")+string(filepath.Separator), f.Value(), "补不动时进入选中项（默认第一个）")
}

func TestWorkspaceSelectFillsInput(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "W")
	dir := suggestFixture(t)
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	setWsInput(f, filepath.Join(dir, "m"))
	m.wsSuggestIdx = -1
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 3)
	assert.Equal(t, -1, m.wsSuggestIdx, "刚输入完还没有选中")

	press(&m, "down")
	assert.Equal(t, 0, m.wsSuggestIdx)
	assert.Equal(t, filepath.Join(dir, "movie2024"), f.Value(), "选中立即填进输入框")
	press(&m, "down")
	assert.Equal(t, 1, m.wsSuggestIdx)
	assert.Equal(t, filepath.Join(dir, "movies"), f.Value())
	press(&m, "up")
	assert.Equal(t, 0, m.wsSuggestIdx)
	press(&m, "up")
	assert.Equal(t, 2, m.wsSuggestIdx, "绕回最后一个")
	assert.Equal(t, filepath.Join(dir, "music"), f.Value())

	// 选中后 enter 直接保存这一条。
	press(&m, "enter")
	assert.Nil(t, m.modal)
	assert.Equal(t, filepath.Join(dir, "music"), m.wsDir)
}

func TestWorkspaceModalShowsSuggestions(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "W")
	dir := suggestFixture(t)
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	setWsInput(f, filepath.Join(dir, "m"))
	m.wsSuggestIdx = -1
	m.refreshWsSuggest()

	view := m.modalView()
	assert.Contains(t, view, "目录补全")
	assert.Contains(t, view, "共 3 个")
	assert.Contains(t, view, "movies/")
	assert.Contains(t, view, "↑/↓ 选中填入")

	press(&m, "down")
	assert.Contains(t, m.modalView(), "1/3", "选中后标题带上名次")

	// 打字（任何输入路径）都要跟着刷新候选。
	setWsInput(f, filepath.Join(dir, "mu"))
	press(&m, "x") // 插到末尾 → "mux"，没有候选
	assert.Equal(t, filepath.Join(dir, "mux"), f.Value())
	assert.Empty(t, m.wsSuggest)

	setWsInput(f, filepath.Join(dir, "m"))
	m.wsSuggestIdx = -1
	press(&m, "u") // → "mu"，候选收窄到 music
	assert.Equal(t, filepath.Join(dir, "mu"), f.Value())
	require.Len(t, m.wsSuggest, 1, "候选跟输入走")
	assert.Equal(t, filepath.Join(dir, "music"), m.wsSuggest[0])
}

func TestExpandHome(t *testing.T) {
	home, err := os.UserHomeDir()
	require.NoError(t, err)
	assert.Equal(t, home, expandHome("~"))
	assert.Equal(t, filepath.Join(home, "movies"), expandHome("~/movies"))
	assert.Equal(t, "/x/y", expandHome("/x/y"), "绝对路径不动")
}

func TestWorkspaceRenderKeepsRowWidths(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.setWorkspace(wsFixture(t))
	applyScan(t, &m)
	press(&m, "w")

	for i, ln := range strings.Split(m.render(), "\n") {
		assert.Equal(t, m.width, lipgloss.Width(ln), "第 %d 行宽度不一致", i+1)
	}
	assert.Contains(t, m.render(), "文件（4）")

	// 未指定工作区时给出提示，行宽同样稳定。
	m.wsDir = ""
	m.wsFiles = nil
	m.wsErr = ""
	for i, ln := range strings.Split(m.render(), "\n") {
		assert.Equal(t, m.width, lipgloss.Width(ln), "空面板第 %d 行宽度不一致", i+1)
	}
	assert.Contains(t, m.render(), "还没有指定工作区目录")
}

func TestTaskListOnlyViewsStatus(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	press(&m, "a")
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "工作区")
	press(&m, "E")
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "提取")
}

func TestWorkspaceSelectCreateAndClear(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	dir := wsFixture(t)
	require.NoError(t, os.WriteFile(filepath.Join(dir, "b.mp4"), []byte("x"), 0o644))
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	at := func(name string) {
		t.Helper()
		for i, f := range m.wsFiles {
			if f.name == name {
				m.wsCursor = i
				return
			}
		}
		t.Fatalf("找不到 %s", name)
	}

	at("b.chi.ass")
	press(&m, "a")
	assert.Nil(t, m.modal, "光标在字幕上、又没勾选视频时不能创建")
	assert.Contains(t, m.statusMsg, "视频")

	at("a.mkv")
	press(&m, "space")
	at("b.chi.ass")
	press(&m, "space")
	at("b.mp4")
	press(&m, "space")
	assert.Equal(t, 3, len(m.wsSelected))

	press(&m, "a")
	require.Equal(t, modalTask, m.modal.kind)
	var got []string
	for _, p := range m.modal.sourceFiles {
		got = append(got, filepath.Base(p))
	}
	assert.ElementsMatch(t, []string{"a.mkv", "b.mp4"}, got, "只把勾选的视频送进任务，字幕留在工作区")
	view := m.modalView()
	assert.Contains(t, view, "a.mkv")
	assert.Contains(t, view, "b.mp4")
	assert.NotContains(t, view, "b.chi.ass")

	in, _ := fieldByKey(m.modal.fields, "input_path")
	in.input.SetValue(filepath.Join(dir, "elsewhere"))
	m.syncTaskDefaults()
	assert.Empty(t, m.modal.sourceFiles, "改了源路径就不再钉住勾选的文件")
	press(&m, "esc")

	press(&m, "ctrl+a")
	assert.True(t, m.wsAllSelected(), "ctrl+a 全选")
	press(&m, "ctrl+a")
	assert.Empty(t, m.wsSelected, "再按一次清空，回到单选")

	at("b.mp4")
	press(&m, "a")
	require.Equal(t, modalTask, m.modal.kind)
	require.Len(t, m.modal.sourceFiles, 1)
	assert.Equal(t, filepath.Join(dir, "b.mp4"), m.modal.sourceFiles[0])
}

func TestWorkspaceStatusPrefersLiveBatch(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	dir := wsFixture(t)
	target := filepath.Join(dir, "a.mkv")
	m.wsDir = dir
	m.liveBatches = map[string]*task.Batch{
		"b": {ID: "b", Items: []*task.Item{{ID: "001", Input: target, Status: task.StatusDone}}},
	}
	// 库里同一条任务还停在失败。界面必须用队列里的实时状态，不能被旧记录盖回去。
	m.savedList = []*task.Batch{
		{ID: "b", Items: []*task.Item{{ID: "001", Input: target, Status: task.StatusFailed}}},
	}
	applyScan(t, &m)

	var st wsStatus
	for _, f := range m.wsFiles {
		if f.name == "a.mkv" {
			st = m.wsStatusOf(f)
		}
	}
	assert.Equal(t, "已完成", st.label())
}

// TestFSChainStaysAlive 文件监听链常驻：fsChangedMsg 处理后必须重挂监听，否则外部改动再也进不来。
func TestFSChainStaysAlive(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	ch := make(chan struct{}, 1)
	m.wsDir = wsFixture(t)
	m.wsEvCh = ch

	cmd := m.Init()
	require.NotNil(t, cmd)
	msg := cmd()
	require.IsType(t, fsChangedMsg{}, msg, "启动时用 fsChangedMsg 踢起扫描与监听")
	next, c := m.Update(msg)
	m, cmd = next.(model), c
	require.NotNil(t, cmd, "fsChangedMsg 分支必须重挂监听")

	// 重挂的是 tea.Batch（扫描 + listenFS）：把批内命令真正跑起来，
	// listenFS 收到信号后必须交出 fsChangedMsg，且再次 Update 后依旧重挂。
	batch, ok := cmd().(tea.BatchMsg)
	require.True(t, ok, "扫描与监听要一起挂上")
	ch <- struct{}{}
	got := make(chan tea.Msg, len(batch))
	for _, c := range batch {
		if c == nil {
			continue
		}
		go func(c tea.Cmd) {
			if msg := c(); msg != nil {
				got <- msg
			}
		}(c)
	}
	var sawFS bool
	for i := 0; i < 2; i++ {
		select {
		case msg := <-got:
			if _, ok := msg.(fsChangedMsg); ok {
				sawFS = true
				next, c = m.Update(msg)
				m, cmd = next.(model), c
				assert.NotNil(t, cmd, "监听链不能断")
			}
		case <-time.After(3 * time.Second):
			t.Fatal("重挂的监听收不到文件变化信号")
		}
	}
	assert.True(t, sawFS, "listenFS 应把信号换成 fsChangedMsg")
}

// TestFSChainScansOnSignal 外部新增文件后，信号触发的扫描能把新文件列出来。
func TestFSChainScansOnSignal(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	dir := wsFixture(t)
	m.wsDir = dir
	applyScan(t, &m)
	require.Len(t, m.wsFiles, 4)

	require.NoError(t, os.WriteFile(filepath.Join(dir, "new.mkv"), []byte("x"), 0o644))
	next, scan := m.Update(fsChangedMsg{})
	m = next.(model)
	require.NotNil(t, scan)
	next, _ = m.Update(scan().(wsScanMsg))
	m = next.(model)

	names := map[string]bool{}
	for _, f := range m.wsFiles {
		names[f.name] = true
	}
	assert.True(t, names["new.mkv"], "监听信号触发的扫描要能列出新文件")
}

// TestWorkspaceClickMovesCursorOnly 点文件面板的行只移动文件面板光标，
// 不牵动背后的任务列表；右键在文件面板不进入任务详情。
func TestWorkspaceClickMovesCursorOnly(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := wsFixture(t)
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	// 行从 y=2 开始：点 y=3 就是第 2 个文件。
	next, _ := m.Update(tea.MouseClickMsg{X: 2, Y: 3, Button: tea.MouseLeft})
	m = next.(model)
	next, _ = m.Update(tea.MouseReleaseMsg{X: 2, Y: 3, Button: tea.MouseLeft})
	m = next.(model)
	assert.Equal(t, 1, m.wsCursor)
	assert.Equal(t, 0, m.fileCursor, "文件面板的点击不应牵动任务列表光标")

	next, _ = m.Update(tea.MouseClickMsg{X: 2, Y: 3, Button: tea.MouseRight})
	m = next.(model)
	assert.False(t, m.outputFocus, "文件面板右键不进入任务详情")
	assert.Equal(t, 1, m.wsCursor)
}

// TestCommonVideoExt 源后缀预填取第一个文件的后缀，取不到退回 mp4。
func TestCommonVideoExt(t *testing.T) {
	assert.Equal(t, "mkv", commonVideoExt([]wsFile{{name: "a.mkv"}, {name: "b.mp4"}}),
		"混合后缀取第一个文件的后缀")
	assert.Equal(t, "mkv", commonVideoExt([]wsFile{{name: "A.MKV"}}))
	assert.Equal(t, "mp4", commonVideoExt(nil), "取不到后缀时退回 mp4")
}

// TestWorkspaceSuggestKeepsSelection 按 ↑/↓ 选中候选后，按键抬起事件（kitty 键盘协议）
// 或光标移动都不能把选中冲掉；再按一次 ↓ 要能继续选到下一个候选。
func TestWorkspaceSuggestKeepsSelection(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	press(&m, "W")
	dir := t.TempDir()
	require.NoError(t, os.MkdirAll(filepath.Join(dir, "testdata", "1"), 0o755))
	require.NoError(t, os.MkdirAll(filepath.Join(dir, "testdata", "2"), 0o755))
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	for _, r := range filepath.Join(dir, "testdata") + string(filepath.Separator) {
		press(&m, string(r))
	}
	require.Len(t, m.wsSuggest, 2)

	next, _ := m.Update(tea.KeyPressMsg{Code: tea.KeyDown})
	m = next.(model)
	assert.Equal(t, 0, m.wsSuggestIdx)
	require.Equal(t, filepath.Join(dir, "testdata", "1"), f.Value())

	next, _ = m.Update(tea.KeyReleaseMsg{Code: tea.KeyDown})
	m = next.(model)
	assert.Len(t, m.wsSuggest, 2, "按键抬起不能重算候选")
	assert.Equal(t, 0, m.wsSuggestIdx, "按键抬起不能清掉选中")

	press(&m, "left")
	assert.Equal(t, 0, m.wsSuggestIdx, "移动光标不动文字，选中保留")

	press(&m, "down")
	assert.Equal(t, 1, m.wsSuggestIdx, "继续往下选到 2")
	assert.Equal(t, filepath.Join(dir, "testdata", "2"), f.Value())

	// 真的改了输入才重算并清掉选中。
	next, _ = m.Update(tea.KeyPressMsg{Code: tea.KeyBackspace})
	m = next.(model)
	assert.Equal(t, -1, m.wsSuggestIdx, "输入变化后选中清掉，从头挑")
}

// TestWorkspaceAutoProbeSummary 扫描后自动探测视频，行内显示分辨率、音/字幕轨数与时长；
// 结果按 size/mtime 缓存：没变的文件不重探，变了才重探，坏文件也只探一次。
func TestWorkspaceAutoProbeSummary(t *testing.T) {
	isolatePresets(t)
	defer func(old func(context.Context, string) (ffmpeg.MediaInfo, error)) { wsProbeFn = old }(wsProbeFn)
	calls := map[string]int{}
	wsProbeFn = func(_ context.Context, path string) (ffmpeg.MediaInfo, error) {
		calls[path]++
		if strings.HasSuffix(path, "bad.mp4") {
			return ffmpeg.MediaInfo{}, errors.New("不是媒体")
		}
		return ffmpeg.MediaInfo{
			Duration: 83 * time.Second,
			Streams: []ffmpeg.StreamInfo{
				{Kind: ffmpeg.StreamVideo, Width: 1920, Height: 1080},
				{Kind: ffmpeg.StreamAudio},
				{Kind: ffmpeg.StreamAudio},
				{Kind: ffmpeg.StreamSubtitle},
			},
		}, nil
	}
	m := newModel()
	m.width, m.height = 140, 30
	m.setFocus(panelFiles)
	m.resizePanes()
	dir := wsFixture(t)
	require.NoError(t, os.WriteFile(filepath.Join(dir, "bad.mp4"), []byte("x"), 0o644))
	m.setWorkspace(dir)

	// 跑完扫描触发的探测链。
	scan := m.scanWorkspace()
	next, probe := m.Update(scan().(wsScanMsg))
	m = next.(model)
	for i := 0; probe != nil && i < 10; i++ {
		next, probe = m.Update(probe().(tea.Msg))
		m = next.(model)
	}
	pane := m.workspacePane(20)
	assert.Contains(t, pane, "1920x1080", "视频行内显示分辨率")
	assert.Contains(t, pane, "音2 字1", "视频行内显示音轨/字幕轨数量")
	assert.Contains(t, pane, "01:23", "视频行内显示时长")
	assert.Equal(t, 1, calls[filepath.Join(dir, "a.mkv")])
	assert.Equal(t, 1, calls[filepath.Join(dir, "bad.mp4")], "坏文件只探一次，不反复重试")
	assert.Equal(t, 1, calls[filepath.Join(dir, "b.chi.ass")], "字幕也探测，右栏文件信息要用")
	assert.NotContains(t, calls, filepath.Join(dir, "c.ttf"), "字体不探测")

	// 文件没变：重新扫描不再起探测。
	next, probe = m.Update(m.scanWorkspace()().(wsScanMsg))
	m = next.(model)
	assert.Nil(t, probe, "缓存命中时探测链直接结束")
	assert.Equal(t, 1, calls[filepath.Join(dir, "a.mkv")])

	// 文件变了（追加内容）：重新扫描后重探。
	require.NoError(t, os.WriteFile(filepath.Join(dir, "a.mkv"), []byte("xxxx"), 0o644))
	next, probe = m.Update(m.scanWorkspace()().(wsScanMsg))
	m = next.(model)
	require.NotNil(t, probe, "文件变化后要重新探测")
	next, probe = m.Update(probe().(tea.Msg))
	m = next.(model)
	assert.Equal(t, 2, calls[filepath.Join(dir, "a.mkv")])
}

// TestWorkspaceInfoPaneShowsProbeData 文件面板聚焦时右栏显示光标文件的探测数据：
// 探测好的文件直接给流清单，没探测的给提示，字体不探测。
func TestWorkspaceInfoPaneShowsProbeData(t *testing.T) {
	isolatePresets(t)
	defer func(old func(context.Context, string) (ffmpeg.MediaInfo, error)) { wsProbeFn = old }(wsProbeFn)
	wsProbeFn = func(_ context.Context, path string) (ffmpeg.MediaInfo, error) {
		return ffmpeg.MediaInfo{
			Format:   "matroska",
			Duration: 83 * time.Second,
			Streams: []ffmpeg.StreamInfo{
				{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Width: 1920, Height: 1080},
				{Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac", Channels: 2, Language: "chi"},
			},
		}, nil
	}
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := wsFixture(t)
	m.setWorkspace(dir)
	press(&m, "w")
	next, probe := m.Update(m.scanWorkspace()().(wsScanMsg))
	m = next.(model)
	for i := 0; probe != nil && i < 10; i++ {
		next, probe = m.Update(probe().(tea.Msg))
		m = next.(model)
	}

	// 光标在 a.mkv 上：右栏给出完整流清单。
	_, body := m.rightPane()
	assert.Contains(t, body, "a.mkv")
	assert.Contains(t, body, "流清单")
	assert.Contains(t, body, "h264")
	assert.Contains(t, body, "1920x1080")

	// 光标移到字体上：右栏说明字体不探测。
	for i, f := range m.wsFiles {
		if f.name == "c.ttf" {
			m.wsCursor = i
		}
	}
	_, body = m.rightPane()
	assert.Contains(t, body, "c.ttf")
	assert.Contains(t, body, "字体文件不做 ffprobe 探测")

	// 光标停在目录行上、又没勾选时，右栏给出提示而不是残留旧内容。
	m.wsCursor = 0
	for m.wsCursor < len(m.wsTreeRows()) && !m.wsTreeRows()[m.wsCursor].dir {
		m.wsCursor++
	}
	_, body = m.rightPane()
	assert.Contains(t, body, "把光标移到工作区文件上")

	// 勾选多个文件时，右栏逐个展开它们的探测数据。
	m.wsSelected = map[string]bool{}
	for _, f := range m.wsFiles {
		if f.name == "a.mkv" || f.name == "b.chi.ass" {
			k, _ := wsFileKey(f)
			m.wsSelected[k] = true
		}
	}
	_, body = m.rightPane()
	assert.Contains(t, body, "a.mkv")
	assert.Contains(t, body, "b.chi.ass")
	assert.GreaterOrEqual(t, strings.Count(body, "流清单"), 2, "每个勾选文件各一份流清单")
}

// TestWorkspaceInfoPaneAfterProbe 文件信息面板在探测完成后自动填上，
// 不需要用户再按一次什么键。
func TestWorkspaceInfoPaneAfterProbe(t *testing.T) {
	isolatePresets(t)
	defer func(old func(context.Context, string) (ffmpeg.MediaInfo, error)) { wsProbeFn = old }(wsProbeFn)
	wsProbeFn = func(_ context.Context, path string) (ffmpeg.MediaInfo, error) {
		return ffmpeg.MediaInfo{
			Format:   "matroska",
			Duration: 83 * time.Second,
			Streams:  []ffmpeg.StreamInfo{{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Width: 1920, Height: 1080}},
		}, nil
	}
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.focus = panelFiles
	dir := wsFixture(t)
	m.setWorkspace(dir)

	// 扫描结果刚回来、探测链还没跑完：右栏先提示稍候。
	next, probe := m.Update(m.scanWorkspace()().(wsScanMsg))
	m = next.(model)
	_, body := m.rightPane()
	assert.Contains(t, body, "稍候")

	// 跑完探测链后右栏直接填上流清单。
	for i := 0; probe != nil && i < 10; i++ {
		next, probe = m.Update(probe().(tea.Msg))
		m = next.(model)
	}
	_, body = m.rightPane()
	assert.Contains(t, body, "流清单")
	assert.NotContains(t, body, "稍候")
}

// TestWorkspaceTreeDisplay 文件面板按目录树显示递归的全部文件：
// 目录默认折叠，enter 展开/折叠；目录行分组、树形连接线标出层级。
func TestWorkspaceTreeDisplay(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := t.TempDir()
	require.NoError(t, os.MkdirAll(filepath.Join(dir, "1", "sub"), 0o755))
	for _, name := range []string{"1/a.mkv", "1/sub/b.mkv", "z.mkv"} {
		require.NoError(t, os.WriteFile(filepath.Join(dir, filepath.FromSlash(name)), []byte("x"), 0o644))
	}
	m.setWorkspace(dir)
	applyScan(t, &m)
	require.Len(t, m.wsFiles, 3)
	press(&m, "w")

	// 默认折叠：只见目录行和根下的文件。
	pane := m.workspacePane(20)
	assert.Contains(t, pane, "1/")
	assert.Contains(t, pane, "z.mkv")
	assert.NotContains(t, pane, "a.mkv", "默认折叠不显示子目录内容")
	assert.NotContains(t, pane, "b.mkv")

	// 光标停在目录行上，enter 展开第一层。
	_, ok := m.focusedWsFile()
	assert.False(t, ok, "光标在目录行上没有对应文件")
	press(&m, "enter")
	pane = m.workspacePane(20)
	assert.Contains(t, pane, "a.mkv")
	assert.Contains(t, pane, "sub/")
	assert.NotContains(t, pane, "b.mkv", "嵌套目录同样默认折叠")

	// 走到 sub/ 行再展开，b.mkv 出现且行序正确。
	press(&m, "down") // a.mkv
	press(&m, "down") // sub/
	rows := m.wsTreeRows()
	require.Equal(t, "sub/", rows[m.wsCursor].name)
	press(&m, "enter")
	pane = m.workspacePane(20)
	lines := strings.Split(pane, "\n")
	idx1 := indexLine(lines, "1/")
	idxA := indexLine(lines, "a.mkv")
	idxSub := indexLine(lines, "sub/")
	idxB := indexLine(lines, "b.mkv")
	idxZ := indexLine(lines, "z.mkv")
	require.True(t, idx1 >= 0 && idxA > idx1 && idxSub > idxA && idxB > idxSub && idxZ > idxB,
		"行序应为 1/ → a.mkv → sub/ → b.mkv → z.mkv")

	// 回到 1/ 折叠，整个子树收起，根下的文件不受影响。
	press(&m, "home")
	rows = m.wsTreeRows()
	require.Equal(t, "1/", rows[m.wsCursor].name)
	press(&m, "enter")
	pane = m.workspacePane(20)
	assert.NotContains(t, pane, "a.mkv")
	assert.NotContains(t, pane, "b.mkv")
	assert.Contains(t, pane, "z.mkv")

	// 重新展开后文件行仍可导航。
	press(&m, "enter")
	press(&m, "down")
	f, ok := m.focusedWsFile()
	require.True(t, ok)
	assert.Equal(t, "a.mkv", f.name)
}

// TestWorkspaceDeepNestFitsInBox 深层嵌套的目录树不能把行撑出盒子：
// 每个逻辑行只占一行（不折行），树线过深时从左侧省略，文件名与大小列都保住。
func TestWorkspaceDeepNestFitsInBox(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	dir := t.TempDir()
	p := dir
	for i := 0; i < 8; i++ {
		p = filepath.Join(p, fmt.Sprintf("level-%d-directory", i))
		require.NoError(t, os.MkdirAll(p, 0o755))
	}
	require.NoError(t, os.WriteFile(filepath.Join(p, "deep-video-file.mkv"), []byte("x"), 0o644))
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")
	m.wsOpen = map[string]bool{}
	for i := 0; i < 8; i++ {
		q := dir
		for j := 0; j <= i; j++ {
			q = filepath.Join(q, fmt.Sprintf("level-%d-directory", j))
		}
		m.wsOpen[q] = true
	}
	m.rebuildWsTree()

	inner := m.wsBoxW()
	for i, ln := range m.wsPaneLines(20) {
		assert.NotContains(t, ln, "\n", "第 %d 行折行了：一个逻辑行只能占一行", i)
		assert.LessOrEqual(t, lipgloss.Width(ln), inner, "第 %d 行超宽", i)
	}
	// 深层文件行仍要看得见文件名与大小。
	pane := m.workspacePane(20)
	assert.Contains(t, pane, "deep-vi", "文件名保住")
	assert.Contains(t, pane, "1 B", "大小列保住")
	assert.Contains(t, pane, "…", "树线过深时从左侧省略")
}

func indexLine(lines []string, want string) int {
	for i, ln := range lines {
		if strings.Contains(ansi.Strip(ln), want) {
			return i
		}
	}
	return -1
}

// TestWorkspaceProductFilesNotSelectable result/ 下的产物能在面板里查看和探测，但不能勾选或作为任务源。
func TestWorkspaceProductFilesNotSelectable(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 120, 30
	dir := wsFixture(t)
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	at := func(name string) {
		t.Helper()
		for i, r := range m.wsTreeRows() {
			if !r.dir && r.file.name == name {
				m.wsCursor = i
				return
			}
		}
		t.Fatalf("找不到 %s", name)
	}
	findDir := func(name string) int {
		t.Helper()
		for i, r := range m.wsTreeRows() {
			if r.dir && r.name == name {
				return i
			}
		}
		t.Fatalf("找不到目录 %s", name)
		return -1
	}
	m.wsCursor = findDir("result/")
	press(&m, "enter")
	at("out.mkv")

	press(&m, "space")
	assert.Empty(t, m.wsSelected, "产物不能勾选")
	assert.Contains(t, m.statusMsg, "产物")

	press(&m, "ctrl+a")
	assert.True(t, m.wsAllSelected())
	for _, f := range m.wsFiles {
		assert.Equal(t, !f.product, m.wsFileSelected(f), "%s 是否勾选", f.name)
	}
	press(&m, "ctrl+a")

	at("out.mkv")
	press(&m, "a")
	assert.Nil(t, m.modal, "产物不能作为批量任务源")
	assert.Contains(t, m.statusMsg, "产物")

	_, body := m.rightPane()
	assert.Contains(t, body, "产物", "右栏文件信息标出产物")
}

// TestWorkspaceDirRowCreatesBatch 光标停在目录行上按 a：以整个目录为输入批量创建任务。
func TestWorkspaceDirRowCreatesBatch(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 120, 30
	m.resizePanes()
	dir := t.TempDir()
	one := filepath.Join(dir, "1")
	two := filepath.Join(dir, "2")
	require.NoError(t, os.MkdirAll(one, 0o755))
	require.NoError(t, os.MkdirAll(two, 0o755))
	for _, name := range []string{"1/a.mkv", "1/b.mkv", "1/c.mp4", "2/x.srt", "z.mkv"} {
		require.NoError(t, os.WriteFile(filepath.Join(dir, filepath.FromSlash(name)), []byte("x"), 0o644))
	}
	m.setWorkspace(dir)
	applyScan(t, &m)
	press(&m, "w")

	findDir := func(name string) {
		t.Helper()
		for i, r := range m.wsTreeRows() {
			if r.dir && r.name == name {
				m.wsCursor = i
				return
			}
		}
		t.Fatalf("找不到目录 %s", name)
	}
	findDir("1/")
	press(&m, "a")
	require.NotNil(t, m.modal)
	require.Equal(t, modalTask, m.modal.kind)
	in, _ := fieldByKey(m.modal.fields, "input_path")
	assert.Equal(t, one, in.resolved(), "目录行创建以该目录为输入")
	fmtField, _ := fieldByKey(m.modal.fields, "input_format")
	assert.Equal(t, "mkv", fmtField.resolved(), "源后缀取目录下最常见的视频后缀")
	out, _ := fieldByKey(m.modal.fields, "output_path")
	assert.Equal(t, filepath.Join(one, "result"), out.resolved())
	name, _ := fieldByKey(m.modal.fields, "batch_name")
	assert.Equal(t, "1", name.resolved())
	assert.Empty(t, m.modal.sourceFiles, "按目录扫描，不钉住勾选清单")
	press(&m, "esc")

	// 只有字幕、没有视频的目录不能创建。
	findDir("2/")
	press(&m, "a")
	assert.Nil(t, m.modal)
	assert.Contains(t, m.statusMsg, "没有视频")
}

// TestWorkspaceExtractReusesProbeCache 提取弹窗复用工作区自动探测缓存，不重复起 ffprobe。
func TestWorkspaceExtractReusesProbeCache(t *testing.T) {
	isolatePresets(t)
	defer func(old func(context.Context, string) (ffmpeg.MediaInfo, error)) { wsProbeFn = old }(wsProbeFn)
	calls := 0
	wsProbeFn = func(context.Context, string) (ffmpeg.MediaInfo, error) {
		calls++
		return ffmpeg.MediaInfo{}, errors.New("不应重新探测")
	}
	m := newModel()
	m.width, m.height = 140, 30
	m.setFocus(panelFiles)
	dir := wsFixture(t)
	target := filepath.Join(dir, "a.mkv")
	info := &ffmpeg.MediaInfo{Streams: []ffmpeg.StreamInfo{
		{Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264", Width: 1920, Height: 1080},
		{Index: 1, Kind: ffmpeg.StreamSubtitle, Codec: "ass", Language: "chi"},
	}}
	m.wsProbes = map[string]wsProbeEntry{target: {info: info}}
	m.wsDir = dir
	applyScan(t, &m)
	assert.Equal(t, 0, calls, "扫描触发的自动探测命令未执行")

	press(&m, "home")
	press(&m, "E")
	require.NotNil(t, m.modal)
	require.Equal(t, modalExtract, m.modal.kind)
	st := m.modal.extract
	assert.True(t, st.probing)
	require.Len(t, st.cache, 1, "提取探测拿到工作区缓存")

	msg := probeExtractBatch(context.Background(), int(st.seq), []string{target}, st.cache)
	require.NoError(t, msg.err)
	require.Len(t, msg.rows, 2, "缓存里的流直接进清单")
	assert.Equal(t, 0, calls, "缓存命中时不调用 ffprobe")

	// 没命中的文件才走 ffprobe。
	wsProbeFn = func(context.Context, string) (ffmpeg.MediaInfo, error) {
		calls++
		return ffmpeg.MediaInfo{Streams: []ffmpeg.StreamInfo{{Index: 0, Kind: ffmpeg.StreamAudio, Codec: "aac"}}}, nil
	}
	miss := probeExtractBatch(context.Background(), int(st.seq), []string{"/other.mkv"}, nil)
	require.NoError(t, miss.err)
	require.Len(t, miss.rows, 1)
	assert.Equal(t, 1, calls)
	press(&m, "esc")
}
