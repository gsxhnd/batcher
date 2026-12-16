package tui

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/media"
	"github.com/gsxhnd/batcher/internal/task"
)

// wsVideoExts / wsSubtitleExts 是文件面板要列的视频与字幕后缀；字体走 media.FontExtensions。
var (
	wsVideoExts    = []string{".mkv", ".mp4", ".mov", ".webm", ".avi", ".m4v", ".ts", ".m2ts", ".flv", ".wmv", ".mpg", ".mpeg"}
	wsSubtitleExts = []string{".ass", ".ssa", ".srt", ".vtt", ".sub"}
)

// wsFile 是文件面板里的一行：工作区内的一条视频、字幕或字体文件。
type wsFile struct {
	path string
	name string
	kind string // 视频 / 字幕 / 字体
	size int64
}

// wsStatus 是一个文件的任务状态汇总，按该文件全部子任务的最严重状态取。
type wsStatus struct {
	label     string // 执行中/等待/失败/…；空表示还没有任务
	outExists bool   // 该文件相关任务的输出文件已经存在
}

// wsScanMsg 是一次工作区扫描的结果。
type wsScanMsg struct {
	seq   int
	files []wsFile
	gone  bool // 工作区目录不存在（或不是目录）
	err   error
}

// fsChangedMsg 是文件系统监听的“该重扫了”信号。独立于队列事件链。
type fsChangedMsg struct{}

// workspaceFieldDefs 是指定工作区目录弹窗的字段。
var workspaceFieldDefs = []fieldDef{
	{key: "workspace_dir", label: "工作区目录"},
}

// scanWorkspace 异步扫描工作区，结果按 wsScanSeq 防过期。
func (m *model) scanWorkspace() tea.Cmd {
	m.wsScanSeq++
	seq := m.wsScanSeq
	root := m.wsDir
	if root == "" {
		m.wsFiles = nil
		m.wsErr = ""
		return nil
	}
	ctx := m.ctx
	if ctx == nil {
		ctx = context.Background()
	}
	return func() tea.Msg {
		files, gone, err := scanWorkspaceFiles(ctx, root)
		return wsScanMsg{seq: seq, files: files, gone: gone, err: err}
	}
}

// scanWorkspaceFiles 列出工作区里的视频、字幕与字体文件。
// 应用只读扫描用户指定的既有目录，不创建任何目录。
func scanWorkspaceFiles(ctx context.Context, root string) ([]wsFile, bool, error) {
	info, err := os.Stat(root)
	if err != nil {
		if os.IsNotExist(err) {
			return nil, true, nil
		}
		return nil, false, fmt.Errorf("检查工作区目录: %w", err)
	}
	if !info.IsDir() {
		return nil, true, nil
	}
	// 默认输出目录 result/ 不算源文件，与文件监听的排除规则一致。
	paths, err := media.WalkFiles(ctx, root, filepath.Join(root, "result"), true, func(name string) bool {
		return wsFileKind(name) != ""
	})
	if err != nil {
		return nil, false, fmt.Errorf("扫描工作区: %w", err)
	}
	files := make([]wsFile, 0, len(paths))
	for _, p := range paths {
		f := wsFile{path: p, name: filepath.Base(p), kind: wsFileKind(p)}
		if st, err := os.Stat(p); err == nil {
			f.size = st.Size()
		}
		files = append(files, f)
	}
	return files, false, nil
}

// wsFileKind 按后缀判断文件类别；不是要列的文件时返回空。
func wsFileKind(name string) string {
	ext := strings.ToLower(filepath.Ext(name))
	switch {
	case ext == "":
		return ""
	case slicesContains(wsVideoExts, ext):
		return "视频"
	case slicesContains(wsSubtitleExts, ext):
		return "字幕"
	case slicesContains(media.FontExtensions, ext):
		return "字体"
	}
	return ""
}

func slicesContains(list []string, v string) bool {
	for _, x := range list {
		if x == v {
			return true
		}
	}
	return false
}

// applyWsScan 收下扫描结果；过期结果直接丢弃。
func (m *model) applyWsScan(msg wsScanMsg) tea.Cmd {
	if msg.seq != m.wsScanSeq {
		return nil
	}
	if msg.gone {
		m.wsFiles = nil
		m.wsErr = "工作区目录不存在，按 W 重新指定"
		return nil
	}
	if msg.err != nil {
		m.wsFiles = nil
		m.wsErr = msg.err.Error()
		return nil
	}
	m.wsFiles = msg.files
	m.wsErr = ""
	m.wsCursor = clamp(m.wsCursor, 0, max(len(m.wsFiles)-1, 0))
	m.wsSyncStatus()
	return nil
}

// wsSyncStatus 把队列与库里任务的执行状态对齐到工作区文件。
// 同一文件可能有多条子任务（多条流、多次重试），按最严重的状态取值。
func (m *model) wsSyncStatus() {
	m.wsStatus = nil
	if len(m.wsFiles) == 0 {
		return
	}
	keys := make(map[string]bool, len(m.wsFiles))
	for _, f := range m.wsFiles {
		if k, err := media.PathKey(f.path); err == nil {
			keys[k] = true
		}
	}
	m.wsStatus = make(map[string]wsStatus)
	for _, b := range m.batchSnapshots() {
		for _, it := range b.Items {
			if it == nil || it.Input == "" {
				continue
			}
			k, err := media.PathKey(it.Input)
			if err != nil || !keys[k] {
				continue
			}
			st := m.wsStatus[k]
			if wsRank(it.Status) > wsRankLabel(st.label) {
				st.label = itemStateText(it.Status)
			}
			if !st.outExists && it.Output != "" {
				if _, err := os.Stat(it.Output); err == nil {
					st.outExists = true
				}
			}
			m.wsStatus[k] = st
		}
	}
}

// batchSnapshots 是界面读任务状态用的批次列表：队列快照 + 库里的历史任务。
func (m *model) batchSnapshots() []*task.Batch {
	out := make([]*task.Batch, 0, len(m.liveBatches)+len(m.savedList))
	for _, b := range m.liveBatches {
		out = append(out, b)
	}
	out = append(out, m.savedList...)
	return out
}

// wsRank 是任务状态的严重程度，越大越优先显示。
func wsRank(s task.Status) int {
	switch s {
	case task.StatusRunning, task.StatusPaused:
		return 5
	case task.StatusPending:
		return 4
	case task.StatusFailed:
		return 3
	case task.StatusCanceled, task.StatusInterrupted:
		return 2
	case task.StatusDone, task.StatusSkipped:
		return 1
	}
	return 0
}

// wsRankLabel 把界面上的状态文字换算回严重程度。
func wsRankLabel(label string) int {
	switch label {
	case "执行中":
		return 5
	case "等待":
		return 4
	case "失败":
		return 3
	case "已取消", "已中断":
		return 2
	case "已完成", "已跳过":
		return 1
	}
	return 0
}

// wsStatusOf 返回某条文件的状态；没有记录时为空状态。
func (m model) wsStatusOf(f wsFile) wsStatus {
	k, err := media.PathKey(f.path)
	if err != nil {
		return wsStatus{}
	}
	return m.wsStatus[k]
}

// ---------- 工作区目录 ----------

// openWorkspaceModal 打开指定工作区目录的弹窗：输入一个已存在的文件夹。
func (m *model) openWorkspaceModal() tea.Cmd {
	fields := make([]field, 0, 1)
	for _, def := range workspaceFieldDefs {
		nf := newField(def)
		nf.input.SetValue(m.wsDir)
		if nf.Value() == "" {
			nf.input.Placeholder = "例如: /Users/me/movies（必须已存在）"
		}
		fields = append(fields, nf)
	}
	anim := m.showModal(&modal{kind: modalWorkspace, title: "指定工作区目录", fields: fields})
	m.wsSuggestIdx = 0
	m.refreshWsSuggest()
	return tea.Batch(focusField(m.modal.fields, 0), anim)
}

// updateWorkspaceModal 处理工作区目录弹窗的按键：
// tab 补全目录，↑/↓ 在补全候选里选择，enter 保存，esc 取消。
func (m *model) updateWorkspaceModal(key tea.KeyPressMsg, msg tea.Msg) tea.Cmd {
	switch key.String() {
	case "esc":
		m.modal = nil
		m.wsSuggest = nil
		return nil
	case "enter", "ctrl+s":
		return m.applyWorkspaceDir()
	case "tab":
		m.completeWsPath()
		return nil
	case "down":
		if len(m.wsSuggest) > 0 {
			m.wsSuggestIdx = (m.wsSuggestIdx + 1) % len(m.wsSuggest)
			return nil
		}
		return m.updateModalInput(msg)
	case "up":
		if len(m.wsSuggest) > 0 {
			m.wsSuggestIdx = (m.wsSuggestIdx - 1 + len(m.wsSuggest)) % len(m.wsSuggest)
			return nil
		}
		return m.updateModalInput(msg)
	default:
		cmd := m.updateModalInput(msg)
		m.wsSuggestIdx = 0
		m.refreshWsSuggest()
		return cmd
	}
}

// ---------- 路径补全 ----------

// wsSuggestCount 是补全列表一次最多显示的候选数。
const wsSuggestCount = 5

// refreshWsSuggest 按输入框当前内容重算目录补全候选。
func (m *model) refreshWsSuggest() {
	md := m.modal
	if md == nil || md.kind != modalWorkspace {
		m.wsSuggest = nil
		return
	}
	f, _ := fieldByKey(md.fields, "workspace_dir")
	if f == nil {
		m.wsSuggest = nil
		return
	}
	m.wsSuggest = wsPathSuggestions(f.Value())
}

// wsPathSuggestions 列出与输入匹配的目录：输入所在目录必须已存在，
// 只提示目录（工作区必须是文件夹），点目录不提示。
func wsPathSuggestions(input string) []string {
	input = expandHome(strings.TrimSpace(input))
	if input == "" {
		return nil
	}
	dirPart, base := filepath.Split(input)
	if dirPart == "" {
		dirPart = "."
	}
	entries, err := os.ReadDir(dirPart)
	if err != nil {
		return nil
	}
	var out []string
	for _, e := range entries {
		name := e.Name()
		if !e.IsDir() {
			continue
		}
		if strings.HasPrefix(name, ".") && !strings.HasPrefix(base, ".") {
			continue
		}
		if !strings.HasPrefix(name, base) {
			continue
		}
		out = append(out, filepath.Join(dirPart, name))
		if len(out) >= 20 {
			break
		}
	}
	slices.Sort(out)
	return out
}

// completeWsPath 用补全候选补全输入框：单个候选补全整个目录并带上分隔符，
// 多个候选补全到公共前缀，然后按新内容接着列候选。
func (m *model) completeWsPath() {
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	if f == nil {
		return
	}
	switch len(m.wsSuggest) {
	case 0:
		return
	case 1:
		f.input.SetValue(m.wsSuggest[0] + string(filepath.Separator))
	default:
		prefix := m.wsSuggest[0]
		for _, s := range m.wsSuggest[1:] {
			prefix = commonPrefix(prefix, s)
		}
		f.input.SetValue(prefix)
	}
	m.wsSuggestIdx = 0
	m.refreshWsSuggest()
}

// commonPrefix 返回两个字符串的公共前缀。
func commonPrefix(a, b string) string {
	n := min(len(a), len(b))
	i := 0
	for i < n && a[i] == b[i] {
		i++
	}
	return a[:i]
}

// expandHome 把开头的 ~ / ~/ 展开成用户主目录。
func expandHome(p string) string {
	if p == "~" || strings.HasPrefix(p, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			return filepath.Join(home, strings.TrimPrefix(p, "~"))
		}
	}
	return p
}

// workspaceModalView 渲染工作区目录弹窗：输入框 + 目录补全候选。
func (m model) workspaceModalView() string {
	md := m.modal
	w := min(64, max(m.width-4, 12))
	var b strings.Builder
	for i := range md.fields {
		f := &md.fields[i]
		lbl := labelStyle.Render(f.def.label)
		if i == md.focus {
			lbl = labelFocusedStyle.Render(f.def.label)
		}
		f.useWidth(inputWidth(w))
		b.WriteString("  " + lbl + " " + f.input.View() + "\n")
		if f.err != "" {
			b.WriteString("  " + errorStyle.Render("× "+f.err) + "\n")
		}
	}
	if len(m.wsSuggest) > 0 {
		b.WriteString("  " + sectionTitleStyle.Render("目录补全") + "\n")
		for i, s := range m.wsSuggest {
			if i >= wsSuggestCount {
				b.WriteString("  " + descStyle.Render(fmt.Sprintf("…另有 %d 个候选", len(m.wsSuggest)-wsSuggestCount)) + "\n")
				break
			}
			text := truncateText(s, max(w-8, 8))
			if i == m.wsSuggestIdx {
				b.WriteString("  " + titleMarkStyle.Render("▌") + " " + normalStyle.Render(text) + "\n")
				continue
			}
			b.WriteString("  " + descStyle.Render("· "+text) + "\n")
		}
	}
	if md.err != "" {
		b.WriteString("  " + errorStyle.Render("× "+md.err) + "\n")
	}
	b.WriteString("  " + descStyle.Render("enter 保存 · tab 补全 · ↑/↓ 选择候选 · esc 取消") + "\n")
	return m.drawModalBox(w, md.title, b.String(), -1)
}

// applyWorkspaceDir 校验并切换工作区目录：必须是已存在的目录，应用不代建。
func (m *model) applyWorkspaceDir() tea.Cmd {
	md := m.modal
	f, _ := fieldByKey(md.fields, "workspace_dir")
	if f == nil {
		m.modal = nil
		return nil
	}
	dir := expandHome(strings.TrimSpace(f.Value()))
	if dir == "" {
		md.err = "工作区目录不能为空"
		return nil
	}
	info, err := os.Stat(dir)
	if err != nil || !info.IsDir() {
		md.err = "目录不存在或不是目录: " + dir
		return nil
	}
	if abs, err := filepath.Abs(dir); err == nil {
		dir = abs
	}
	if m.db != nil {
		if err := m.db.SetWorkspaceDir(dir); err != nil {
			md.err = err.Error()
			return nil
		}
	}
	m.modal = nil
	m.wsSuggest = nil
	cmd := m.setWorkspace(dir)
	m.setStatus("已切换工作区: " + dir)
	return cmd
}

// setWorkspace 切换工作区目录：重建文件监听并重扫。旧监听随 ctx 取消退出。
func (m *model) setWorkspace(dir string) tea.Cmd {
	m.wsDir = dir
	m.wsCursor = 0
	m.wsFiles = nil
	m.wsErr = ""
	m.wsStatus = nil
	if m.wsWatch != nil {
		_ = m.wsWatch.Close()
		m.wsWatch = nil
	}
	if dir == "" {
		return nil
	}
	// 排除默认输出目录：转码在里面的临时文件会造成事件风暴。
	w, err := media.NewWatcher(dir, filepath.Join(dir, "result"))
	ctx := m.ctx
	if ctx == nil {
		ctx = context.Background()
	}
	var watchCmd tea.Cmd
	if err != nil {
		m.setStatus("× 文件监听启动失败，改动需手动按 w 刷新: " + err.Error())
	} else {
		m.wsWatch = w
		watchCmd = listenFS(ctx, w.Start(ctx))
	}
	return tea.Batch(m.scanWorkspace(), watchCmd)
}

// listenFS 把文件监听信号送进 Update 循环。
// 不变量：只有 Init 与 fsChangedMsg 分支挂它，其他消息一律不得挂。
func listenFS(ctx context.Context, ch <-chan struct{}) tea.Cmd {
	return func() tea.Msg {
		select {
		case <-ctx.Done():
			return nil
		case _, ok := <-ch:
			if !ok {
				return nil
			}
			return fsChangedMsg{}
		}
	}
}

// ---------- 文件面板 ----------

// focusedWsFile 返回光标所在的工作区文件。
func (m model) focusedWsFile() (wsFile, bool) {
	if m.wsCursor < 0 || m.wsCursor >= len(m.wsFiles) {
		return wsFile{}, false
	}
	return m.wsFiles[m.wsCursor], true
}

// workspaceKeys 处理文件面板的按键：移动光标、探测。
func (m *model) workspaceKeys(key string) tea.Cmd {
	switch key {
	case "up", "k":
		m.wsCursor = clamp(m.wsCursor-1, 0, max(len(m.wsFiles)-1, 0))
	case "down", "j":
		m.wsCursor = clamp(m.wsCursor+1, 0, max(len(m.wsFiles)-1, 0))
	case "pgup":
		m.wsCursor = clamp(m.wsCursor-10, 0, max(len(m.wsFiles)-1, 0))
	case "pgdown", "pgdn":
		m.wsCursor = clamp(m.wsCursor+10, 0, max(len(m.wsFiles)-1, 0))
	case "home":
		m.wsCursor = 0
	case "end":
		m.wsCursor = max(len(m.wsFiles)-1, 0)
	case "i":
		if f, ok := m.focusedWsFile(); ok {
			return m.openProbeModal(f.path)
		}
		m.setStatus("× 光标处没有可探测的文件")
	}
	return nil
}

// wsPaneTitle 是文件面板的标题，带上文件数量。
func (m model) wsPaneTitle() string {
	if m.wsDir == "" {
		return "文件面板"
	}
	return fmt.Sprintf("文件（%d）", len(m.wsFiles))
}

// workspacePane 渲染文件面板：状态标记 + 类别 + 文件名 + 大小。
func (m model) workspacePane(h int) string {
	lines := m.wsPaneLines(max(h, 1))
	for len(lines) < h {
		lines = append(lines, "")
	}
	if h > 0 && len(lines) > h {
		lines = lines[:h]
	}
	return strings.Join(lines, "\n")
}

func (m model) wsPaneLines(h int) []string {
	if m.wsDir == "" {
		return []string{
			"  " + descStyle.Render("还没有指定工作区目录"),
			"",
			"  " + helpKeyStyle.Render("W") + " " + helpDescStyle.Render("指定一个已存在的文件夹"),
		}
	}
	if m.wsErr != "" {
		return []string{"  " + errorStyle.Render("× "+m.wsErr), "", "  " + helpKeyStyle.Render("W") + " " + helpDescStyle.Render("重新指定")}
	}
	if len(m.wsFiles) == 0 {
		return []string{
			"  " + descStyle.Render("工作区内没有视频/字幕/字体文件"),
			"",
			"  " + descStyle.Render(m.wsDir),
		}
	}
	rows := make([]string, 0, len(m.wsFiles))
	for i, f := range m.wsFiles {
		rows = append(rows, m.wsRowLine(f, i == m.wsCursor))
	}
	return windowRows(rows, m.wsCursor, max(h, 1))
}

// wsRowLine 画文件面板的一行：状态点 + 类别 + 文件名 + 大小 + 输出已存在标记。
func (m model) wsRowLine(f wsFile, focused bool) string {
	st := m.wsStatusOf(f)
	mark, markStyle := wsMark(st.label)
	lead := "  "
	if focused {
		lead = titleMarkStyle.Render("▌") + " "
	}
	boxW := m.wsBoxW()
	sizeW := 9
	nameW := max(boxW-sizeW-18, 8)
	text := lead + markStyle.Render(mark) + " " +
		descStyle.Render(f.kind) + " " +
		truncateText(f.name, nameW) +
		lipgloss.NewStyle().Width(sizeW).Align(lipgloss.Right).Render(humanSize(f.size))
	if st.outExists {
		text += " " + statusStyle.Render("输出已存在")
	}
	return text
}

// wsBoxW 是文件面板的内框宽度，供截断对齐。
func (m model) wsBoxW() int {
	if m.width < 90 {
		return max(m.width-4, 20)
	}
	return max(m.leftW-2, 20)
}

// wsMark 是状态点：无任务一个点，失败一个叉，完成一个勾。
func wsMark(label string) (string, lipgloss.Style) {
	switch label {
	case "执行中":
		return "◐", statusStyle
	case "等待":
		return "○", statusStyle
	case "已完成", "已跳过":
		return "✔", checkedStyle
	case "失败":
		return "✘", errorStyle
	case "已取消", "已中断":
		return "–", descStyle
	}
	return "·", descStyle
}

// ---------- 从文件面板创建任务 ----------

// openTaskModalForFile 用光标所在文件预填新建任务表单：
// 源路径就是这个文件本身（WalkFiles 支持单文件根），只会命中它。
func (m *model) openTaskModalForFile() tea.Cmd {
	f, ok := m.focusedWsFile()
	if !ok {
		m.setStatus("× 光标处没有文件")
		return nil
	}
	opt := command.DefaultOption()
	opt.InputPath = f.path
	opt.InputFormat = strings.TrimPrefix(strings.ToLower(filepath.Ext(f.name)), ".")
	opt.OutputPath = defaultOutputDir(filepath.Dir(f.path))
	cmd := m.openTaskForm(opt, command.Selection{}, media.Stem(f.name), "")
	if nf, _ := fieldByKey(m.modal.fields, "batch_name"); nf != nil {
		nf.useDefault(media.Stem(f.name))
	}
	return cmd
}

// openExtractModalForFile 用光标所在文件预填提取任务弹窗。
func (m *model) openExtractModalForFile() tea.Cmd {
	f, ok := m.focusedWsFile()
	if !ok {
		m.setStatus("× 光标处没有文件")
		return nil
	}
	return m.openExtractForm(f.path)
}
