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
	status    task.Status // 最严重的子任务状态
	known     bool        // 至少有一条子任务；零值状态和“还没有任务”要分开
	outExists bool        // 该文件相关任务的输出文件已经存在
}

// wsScanMsg 是一次工作区扫描的结果。
type wsScanMsg struct {
	seq   int
	files []wsFile
	gone  bool // 工作区目录不存在（或不是目录）
	err   error
}

// fsChangedMsg 是文件系统监听的“该重扫了”信号。独立于队列事件链。
// gen 是发出信号时的工作区代次，切换目录后旧信号直接丢掉，避免把监听挂到新通道上两次。
type fsChangedMsg struct {
	gen int
}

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
	case slices.Contains(wsVideoExts, ext):
		return "视频"
	case slices.Contains(wsSubtitleExts, ext):
		return "字幕"
	case slices.Contains(media.FontExtensions, ext):
		return "字体"
	}
	return ""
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
	m.pruneWsSelection()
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
			if !st.known || wsRank(it.Status) > wsRank(st.status) {
				st.status = it.Status
				st.known = true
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

// batchSnapshots 是界面读任务状态用的批次列表。
// 与任务列表同一份合并规则：队列里的实时副本优先，库里同一条旧记录不再算第二次。
func (m *model) batchSnapshots() []*task.Batch {
	live := make([]*task.Batch, 0, len(m.liveBatches))
	for _, b := range m.liveBatches {
		if b != nil {
			live = append(live, b)
		}
	}
	return m.rosterBatchesSnapshot(live)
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

// label 是文件面板用的状态词。还没有任务时为空，不把零值说成“等待”。
func (st wsStatus) label() string {
	if !st.known {
		return ""
	}
	if st.status == task.StatusPaused {
		return "已暂停"
	}
	return itemStateText(st.status)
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
		setWsInput(&nf, m.wsDir)
		if nf.Value() == "" {
			nf.input.Placeholder = "例如: /Users/me/movies（必须已存在）"
		}
		fields = append(fields, nf)
	}
	anim := m.showModal(&modal{kind: modalWorkspace, title: "指定工作区目录", fields: fields})
	m.wsSuggestIdx = -1
	m.refreshWsSuggest()
	return tea.Batch(focusField(m.modal.fields, 0), anim)
}

// updateWorkspaceModal 处理工作区目录弹窗的按键：
// ↑/↓ 选中候选并立即填进输入框，tab 补全/进入下一级，enter 保存，esc 取消。
func (m *model) updateWorkspaceModal(key tea.KeyPressMsg, msg tea.Msg) tea.Cmd {
	switch key.String() {
	case "esc":
		m.modal = nil
		m.wsSuggest = nil
		m.wsSuggestIdx = -1
		return nil
	case "enter", "ctrl+s":
		return m.applyWorkspaceDir()
	case "tab":
		m.completeWsPath()
		return nil
	case "down":
		if n := len(m.wsSuggest); n > 0 {
			if m.wsSuggestIdx < 0 {
				m.wsSuggestIdx = 0
			} else {
				m.wsSuggestIdx = (m.wsSuggestIdx + 1) % n
			}
			m.applyWsSuggest()
			return nil
		}
		return m.updateModalInput(msg)
	case "up":
		if n := len(m.wsSuggest); n > 0 {
			if m.wsSuggestIdx < 0 {
				m.wsSuggestIdx = n - 1
			} else {
				m.wsSuggestIdx = (m.wsSuggestIdx - 1 + n) % n
			}
			m.applyWsSuggest()
			return nil
		}
		return m.updateModalInput(msg)
	default:
		return m.updateModalInput(msg)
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
	if len(m.wsSuggest) == 0 {
		m.wsSuggestIdx = -1
		return
	}
	m.wsSuggestIdx = clamp(m.wsSuggestIdx, -1, len(m.wsSuggest)-1)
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

// setWsInput 写入输入框并把光标放到末尾：SetValue 不动光标的话，
// 补全之后接着打字会插到字符串中间，非常不跟手。
func setWsInput(f *field, value string) {
	f.input.SetValue(value)
	f.input.CursorEnd()
}

// applyWsSuggest 把选中的候选立即填进输入框（兄弟列表不动），接着 ↑/↓ 继续挑。
func (m *model) applyWsSuggest() {
	if m.wsSuggestIdx < 0 || m.wsSuggestIdx >= len(m.wsSuggest) {
		return
	}
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	if f == nil {
		return
	}
	setWsInput(f, m.wsSuggest[m.wsSuggestIdx])
}

// completeWsPath 处理 tab：先补全到候选们的公共前缀；补不动了就接受选中项
// （还没选就取第一个）并带上分隔符进入下一级目录。
func (m *model) completeWsPath() {
	f, _ := fieldByKey(m.modal.fields, "workspace_dir")
	if f == nil || len(m.wsSuggest) == 0 {
		return
	}
	input := strings.TrimSuffix(expandHome(strings.TrimSpace(f.Value())), string(filepath.Separator))
	if len(m.wsSuggest) > 1 {
		prefix := m.wsSuggest[0]
		for _, s := range m.wsSuggest[1:] {
			prefix = commonPrefix(prefix, s)
		}
		if len(prefix) > len(input) && strings.HasPrefix(prefix, input) {
			setWsInput(f, prefix)
			m.wsSuggestIdx = -1
			m.refreshWsSuggest()
			return
		}
	}
	sel := m.wsSuggestIdx
	if sel < 0 || sel >= len(m.wsSuggest) {
		sel = 0
	}
	setWsInput(f, m.wsSuggest[sel]+string(filepath.Separator))
	m.wsSuggestIdx = -1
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
		total := len(m.wsSuggest)
		tag := fmt.Sprintf("共 %d 个", total)
		if m.wsSuggestIdx >= 0 {
			tag = fmt.Sprintf("%d/%d", m.wsSuggestIdx+1, total)
		}
		dirHint := truncateText(filepath.Dir(m.wsSuggest[0]), max(w-18, 8))
		b.WriteString("  " + sectionTitleStyle.Render("目录补全") + " " +
			descStyle.Render(tag+" · "+dirHint) + "\n")
		start := 0
		if total > wsSuggestCount {
			start = clamp(m.wsSuggestIdx-wsSuggestCount+2, 0, total-wsSuggestCount)
		}
		if start > 0 {
			b.WriteString("  " + descStyle.Render("  …") + "\n")
		}
		end := min(start+wsSuggestCount, total)
		for i := start; i < end; i++ {
			name := filepath.Base(m.wsSuggest[i]) + "/"
			if i == m.wsSuggestIdx {
				b.WriteString("  " + titleMarkStyle.Render("▌") + " " + normalStyle.Render(name) + "\n")
				continue
			}
			b.WriteString("  " + descStyle.Render("  "+name) + "\n")
		}
		if end < total {
			b.WriteString("  " + descStyle.Render("  …") + "\n")
		}
	}
	if md.err != "" {
		b.WriteString("  " + errorStyle.Render("× "+md.err) + "\n")
	}
	b.WriteString("  " + descStyle.Render("↑/↓ 选中填入 · tab 补全/进入 · enter 保存 · esc 取消") + "\n")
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
		if len(m.wsSuggest) > 0 {
			md.err += "（tab 或 ↑/↓ 从候选里选一个）"
		}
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

// setWorkspace 切换工作区目录：换掉文件监听，并踢一脚让 fsChangedMsg 分支重扫、接上新通道。
// 监听本身不在这里挂。旧监听随 Close 退出，它迟到的信号带的是旧代次，会被丢掉。
func (m *model) setWorkspace(dir string) tea.Cmd {
	m.wsDir = dir
	m.wsCursor = 0
	m.wsFiles = nil
	m.wsErr = ""
	m.wsStatus = nil
	m.wsSelected = nil
	m.wsWatchGen++
	gen := m.wsWatchGen
	m.wsEvCh = nil
	if m.wsWatch != nil {
		_ = m.wsWatch.Close()
		m.wsWatch = nil
	}
	if dir == "" {
		return nil
	}
	// 排除默认输出目录：转码在里面的临时文件会造成事件风暴。
	w, err := media.NewWatcher(dir, filepath.Join(dir, "result"))
	if err != nil {
		m.setStatus("× 文件监听启动失败，改动需手动按 w 刷新: " + err.Error())
	} else {
		m.wsWatch = w
	}
	return func() tea.Msg { return fsChangedMsg{gen: gen} }
}

// listenFS 把文件监听信号送进 Update 循环。
// 不变量：只有 Init 与 fsChangedMsg 分支挂它，其他消息一律不得挂。
func listenFS(ctx context.Context, ch <-chan struct{}, gen int) tea.Cmd {
	if ch == nil {
		return nil
	}
	return func() tea.Msg {
		select {
		case <-ctx.Done():
			return nil
		case _, ok := <-ch:
			if !ok {
				return nil
			}
			return fsChangedMsg{gen: gen}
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

// workspaceKeys 处理文件面板的按键：移动光标、勾选、探测。
// 创建和提取在 handleKey 里，这里只处理文件面板自己的键。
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
	case " ", "space":
		m.wsToggleSelect()
	case "ctrl+a":
		m.wsToggleSelectAll()
	case "i":
		if f, ok := m.focusedWsFile(); ok {
			return m.openProbeModal(f.path)
		}
		m.setStatus("× 光标处没有可探测的文件")
	}
	return nil
}

// wsFileKey 是勾选表的键，和任务状态表用同一套路径身份。
func wsFileKey(path string) (string, bool) {
	k, err := media.PathKey(path)
	if err != nil || k == "" {
		return "", false
	}
	return k, true
}

// wsFileSelected 报告这个文件是否被勾上。
func (m model) wsFileSelected(f wsFile) bool {
	k, ok := wsFileKey(f.path)
	return ok && m.wsSelected[k]
}

// wsToggleSelect 勾选或取消光标所在的文件。没勾任何文件时，创建用光标那一个（单选）。
func (m *model) wsToggleSelect() {
	f, ok := m.focusedWsFile()
	if !ok {
		return
	}
	k, ok := wsFileKey(f.path)
	if !ok {
		m.setStatus("× 这个文件的路径无法识别")
		return
	}
	if m.wsSelected[k] {
		delete(m.wsSelected, k)
		return
	}
	if m.wsSelected == nil {
		m.wsSelected = make(map[string]bool)
	}
	m.wsSelected[k] = true
}

// wsToggleSelectAll 全选；已经全选时再按一次清空，回到单选。
func (m *model) wsToggleSelectAll() {
	if len(m.wsFiles) == 0 {
		return
	}
	if m.wsAllSelected() {
		m.wsSelected = nil
		return
	}
	m.wsSelected = make(map[string]bool, len(m.wsFiles))
	for _, f := range m.wsFiles {
		if k, ok := wsFileKey(f.path); ok {
			m.wsSelected[k] = true
		}
	}
}

// wsAllSelected 表示当前列出的文件都已勾上。
func (m model) wsAllSelected() bool {
	if len(m.wsFiles) == 0 || len(m.wsSelected) < len(m.wsFiles) {
		return false
	}
	for _, f := range m.wsFiles {
		if !m.wsFileSelected(f) {
			return false
		}
	}
	return true
}

// pruneWsSelection 丢掉扫描之后已经不在列表里的勾选。
func (m *model) pruneWsSelection() {
	if len(m.wsSelected) == 0 {
		return
	}
	keep := make(map[string]bool, len(m.wsSelected))
	for _, f := range m.wsFiles {
		if k, ok := wsFileKey(f.path); ok && m.wsSelected[k] {
			keep[k] = true
		}
	}
	m.wsSelected = keep
}

// wsVideosForTask 是这次创建要用的视频。
// 一个都没勾时用光标所在文件（单选）；勾了就只用勾中的，并丢掉字幕和字体。
// ok 为假表示光标处没有文件。
func (m model) wsVideosForTask() (videos []wsFile, ok bool) {
	var picked []wsFile
	if len(m.wsSelected) == 0 {
		f, exists := m.focusedWsFile()
		if !exists {
			return nil, false
		}
		picked = []wsFile{f}
	} else {
		for _, f := range m.wsFiles {
			if m.wsFileSelected(f) {
				picked = append(picked, f)
			}
		}
	}
	videos = make([]wsFile, 0, len(picked))
	for _, f := range picked {
		if f.kind == "视频" {
			videos = append(videos, f)
		}
	}
	return videos, true
}

// wsPaneTitle 是文件面板的标题，带上文件数量。
func (m model) wsPaneTitle() string {
	if m.wsDir == "" {
		return "文件面板"
	}
	if n := len(m.wsSelected); n > 0 {
		return fmt.Sprintf("文件（%d，已选 %d）", len(m.wsFiles), n)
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
	mark, markStyle := wsMark(st)
	lead := "  "
	if focused {
		lead = titleMarkStyle.Render("▌") + " "
	}
	box := uncheckedStyle.Render("[ ]")
	if m.wsFileSelected(f) {
		box = checkedStyle.Render("[✔]")
	}
	boxW := m.wsBoxW()
	sizeW := 9
	nameW := max(boxW-sizeW-24, 8)
	text := lead + box + " " + markStyle.Render(mark) + " " +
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
func wsMark(st wsStatus) (string, lipgloss.Style) {
	if !st.known {
		return "·", descStyle
	}
	switch st.status {
	case task.StatusRunning, task.StatusPaused:
		return "◐", statusStyle
	case task.StatusPending:
		return "○", statusStyle
	case task.StatusDone, task.StatusSkipped:
		return "✔", checkedStyle
	case task.StatusFailed:
		return "✘", errorStyle
	case task.StatusCanceled, task.StatusInterrupted:
		return "–", descStyle
	}
	return "·", descStyle
}

// ---------- 从文件面板创建任务 ----------

// openTaskFromWorkspace 用勾选的视频打开新建任务表单。
// 一个都没勾时，光标所在的那一个视频就是单选。字幕和字体不会变成输入。
func (m *model) openTaskFromWorkspace() tea.Cmd {
	videos, ok := m.wsVideosForTask()
	if !ok {
		m.setStatus("× 光标处没有文件")
		return nil
	}
	if len(videos) == 0 {
		m.setStatus("× 请勾选视频。空格勾选，ctrl+a 全选；字幕和字体不能单独创建任务")
		return nil
	}
	opt := command.DefaultOption()
	opt.Inputs = make([]string, len(videos))
	for i, f := range videos {
		opt.Inputs[i] = f.path
	}
	opt.InputFormat = commonVideoExt(videos)
	if len(videos) == 1 {
		opt.InputPath = videos[0].path
	} else if m.wsDir != "" {
		opt.InputPath = m.wsDir
	} else {
		opt.InputPath = filepath.Dir(videos[0].path)
	}
	opt.OutputPath = defaultOutputDir(opt.InputPath)
	return m.openTaskForm(opt, command.Selection{}, "", "")
}

// commonVideoExt 是这些视频共同的后缀；混在一起时用第一个，规划仍按每个文件自己的路径处理。
func commonVideoExt(files []wsFile) string {
	ext := ""
	for _, f := range files {
		e := strings.TrimPrefix(strings.ToLower(filepath.Ext(f.name)), ".")
		if e == "" {
			continue
		}
		if ext == "" {
			ext = e
			continue
		}
		if e != ext {
			return strings.TrimPrefix(strings.ToLower(filepath.Ext(files[0].name)), ".")
		}
	}
	if ext == "" {
		return "mp4"
	}
	return ext
}

// openExtractModalForFile 用光标所在视频预填提取任务弹窗。提取一次只看一个文件。
func (m *model) openExtractModalForFile() tea.Cmd {
	f, ok := m.focusedWsFile()
	if !ok {
		m.setStatus("× 光标处没有文件")
		return nil
	}
	if f.kind != "视频" {
		m.setStatus("× 提取任务需要视频，把光标移到视频上")
		return nil
	}
	return m.openExtractForm(f.path)
}
