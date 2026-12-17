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
