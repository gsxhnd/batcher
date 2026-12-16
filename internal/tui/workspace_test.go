package tui

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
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
	require.Len(t, m.wsFiles, 3)

	press(&m, "w")
	assert.Equal(t, panelFiles, m.focus)
	press(&m, "down")
	assert.Equal(t, 1, m.wsCursor)
	press(&m, "end")
	assert.Equal(t, 2, m.wsCursor)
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
	f.input.SetValue(filepath.Join(t.TempDir(), "nope"))
	press(&m, "enter")
	assert.Contains(t, m.modal.err, "目录不存在")
	require.NotNil(t, m.modal, "校验失败弹窗保持打开")

	dir := wsFixture(t)
	f.input.SetValue(dir)
	press(&m, "enter")
	assert.Nil(t, m.modal)
	assert.Equal(t, dir, m.wsDir)
}

func TestWorkspaceScanListsFiles(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.wsDir = wsFixture(t)
	applyScan(t, &m)

	require.Len(t, m.wsFiles, 3, "只列视频/字幕/字体，result/ 里的输出不算")
	kinds := map[string]string{}
	for _, f := range m.wsFiles {
		kinds[f.name] = f.kind
	}
	assert.Equal(t, "视频", kinds["a.mkv"])
	assert.Equal(t, "字幕", kinds["b.chi.ass"])
	assert.Equal(t, "字体", kinds["c.ttf"])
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
	assert.Equal(t, "失败", st.label, "多条子任务取最严重的状态")
	assert.True(t, st.outExists, "该文件相关任务的输出已存在")

	for _, f := range m.wsFiles {
		if f.name == "b.chi.ass" {
			assert.Empty(t, m.wsStatusOf(f).label, "没有任务的文件不带状态")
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
	press(&m, "esc")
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

// suggestFixture 建几个同前缀的目录和一个点目录、一个普通文件，用来测补全。
func suggestFixture(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	for _, name := range []string{"movies", "music", "docs"} {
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
		filepath.Join(dir, "movies"), filepath.Join(dir, "music"),
	}, got, "按前缀列目录，普通文件不上候选")

	got = wsPathSuggestions(filepath.Join(dir, "mov"))
	assert.Equal(t, []string{filepath.Join(dir, "movies")}, got)

	got = wsPathSuggestions(dir + string(filepath.Separator))
	assert.Equal(t, []string{
		filepath.Join(dir, "docs"), filepath.Join(dir, "movies"), filepath.Join(dir, "music"),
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

	// 唯一候选：补全到底并带上分隔符，接着列这个目录里的子目录。
	f.input.SetValue(filepath.Join(dir, "mov"))
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 1)
	press(&m, "tab")
	assert.Equal(t, filepath.Join(dir, "movies")+string(filepath.Separator), f.Value())
	require.Len(t, m.wsSuggest, 1)
	assert.Equal(t, filepath.Join(dir, "movies", "2024"), m.wsSuggest[0], "补全后接着提示下一级目录")

	// 多个候选：补全到公共前缀，↑/↓ 只换选中不改输入。
	f.input.SetValue(filepath.Join(dir, "m"))
	m.wsSuggestIdx = 0
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 2)
	press(&m, "tab")
	assert.Equal(t, filepath.Join(dir, "m"), f.Value(), "公共前缀到此为止")
	press(&m, "down")
	assert.Equal(t, 1, m.wsSuggestIdx)
	press(&m, "up")
	assert.Equal(t, 0, m.wsSuggestIdx)
	assert.Equal(t, filepath.Join(dir, "m"), f.Value())
}

func TestWorkspaceModalShowsSuggestions(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	press(&m, "W")
	dir := suggestFixture(t)
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	f.input.SetValue(filepath.Join(dir, "m"))
	m.wsSuggestIdx = 0
	m.refreshWsSuggest()
	// 直接跑一次按键，确认补全候选跟输入走。
	press(&m, "tab")
	m.refreshWsSuggest()
	require.Len(t, m.wsSuggest, 2, "按键后候选仍然跟随输入")

	view := m.modalView()
	assert.Contains(t, view, "目录补全")
	assert.Contains(t, view, "tab 补全")
	assert.NotContains(t, view, "另有", "候选数少于上限时不该出现省略行")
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
	assert.Contains(t, m.render(), "文件（3）")

	// 未指定工作区时给出提示，行宽同样稳定。
	m.wsDir = ""
	m.wsFiles = nil
	m.wsErr = ""
	for i, ln := range strings.Split(m.render(), "\n") {
		assert.Equal(t, m.width, lipgloss.Width(ln), "空面板第 %d 行宽度不一致", i+1)
	}
	assert.Contains(t, m.render(), "还没有指定工作区目录")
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
	require.Len(t, m.wsFiles, 3)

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
