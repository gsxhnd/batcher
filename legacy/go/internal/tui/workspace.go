package tui

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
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
	path    string
	name    string
	kind    string // 视频 / 字幕 / 字体
	size    int64
	mtime   time.Time // 修改时间，自动探测缓存靠它识别文件变化
	key     string    // 路径身份键（media.PathKey），扫描时算一次；渲染热路径不再逐行解析符号链接
	product bool      // 位于默认输出目录 result/ 下：产物只能查看和探测，不能作为任务源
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
	seq := m.wsScanSeq.begin()
	root := m.wsDir
	if root == "" {
		m.wsFiles = nil
		m.wsStatus = nil
		m.rebuildWsTree()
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

// scanWorkspaceFiles 列出工作区里的视频、字幕与字体文件（含 result/ 下的产物）。
// 应用只读扫描用户指定的既有目录，不创建任何目录。
// result/ 下的文件标记为产物：能在面板里查看与探测，但不参与批量任务源。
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
	paths, err := media.WalkFiles(ctx, root, "", true, func(name string) bool {
		return wsFileKind(name) != ""
	})
	if err != nil {
		return nil, false, fmt.Errorf("扫描工作区: %w", err)
	}
	files := make([]wsFile, 0, len(paths))
	for _, p := range paths {
		f := wsFile{
			path:    p,
			name:    filepath.Base(p),
			kind:    wsFileKind(p),
			product: wsIsProductPath(root, p),
		}
		if st, err := os.Stat(p); err == nil {
			f.size = st.Size()
			f.mtime = st.ModTime()
		}
		// 路径身份键在扫描时算一次：渲染热路径逐行调 media.PathKey 会反复解析符号链接。
		f.key, _ = media.PathKey(p)
		files = append(files, f)
	}
	return files, false, nil
}

// wsIsProductPath 报告 path 是否在工作区默认输出目录 result/ 下。
func wsIsProductPath(root, path string) bool {
	rel, err := filepath.Rel(root, path)
	if err != nil {
		return false
	}
	return strings.HasPrefix(filepath.ToSlash(rel), "result/")
}

// wsFileKind 按后缀判断文件类别；不是要列的文件时返回空。
func wsFileKind(name string) string {
	ext := strings.ToLower(filepath.Ext(name))
	switch {
	case slices.Contains(wsVideoExts, ext):
		return "视频"
	case slices.Contains(wsSubtitleExts, ext):
		return "字幕"
	case slices.Contains(media.FontExtensions, ext):
		return "字体"
	}
	return ""
}

// applyWsScan 收下扫描结果；过期结果直接丢弃。成功后接着踢一脚自动探测。
func (m *model) applyWsScan(msg wsScanMsg) tea.Cmd {
	if m.wsScanSeq.stale(msg.seq) {
		return nil
	}
	if msg.gone {
		m.wsFiles = nil
		m.wsStatus = nil
		m.wsProbes = nil
		m.rebuildWsTree()
		m.wsErr = "工作区目录不存在，按 W 重新指定"
		return nil
	}
	if msg.err != nil {
		m.wsFiles = nil
		m.wsStatus = nil
		m.wsProbes = nil
		m.rebuildWsTree()
		m.wsErr = msg.err.Error()
		return nil
	}
	m.wsFiles = msg.files
	m.wsErr = ""
	m.rebuildWsTree()
	m.wsCursor = clamp(m.wsCursor, 0, max(len(m.wsTreeRows())-1, 0))
	m.pruneWsSelection()
	m.wsSyncStatus()
	m.pruneWsProbes()
	// 新一轮扫描作废上一条探测链，由本轮重新接上。
	seq := m.wsProbeSeq.begin()
	return m.probeWsBatch(seq)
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
		if k, ok := wsFileKey(f); ok {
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
	k, ok := wsFileKey(f)
	if !ok {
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
		start, end := windowAround(m.wsSuggestIdx, total, wsSuggestCount, wsSuggestCount-2)
		if start > 0 {
			b.WriteString("  " + descStyle.Render("  …") + "\n")
		}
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
	m.rebuildWsTree()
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

// focusedWsRow 返回光标所在的树行；光标越界时返回 false。
func (m model) focusedWsRow() (wsTreeRow, bool) {
	rows := m.wsTreeRows()
	if m.wsCursor < 0 || m.wsCursor >= len(rows) {
		return wsTreeRow{}, false
	}
	return rows[m.wsCursor], true
}

// focusedWsFile 返回光标所在的工作区文件；光标停在目录行上时返回 false。
func (m model) focusedWsFile() (wsFile, bool) {
	r, ok := m.focusedWsRow()
	if !ok || r.dir {
		return wsFile{}, false
	}
	return r.file, true
}

// wsRowAt 把屏幕格子换算成文件面板的行下标，几何与 rosterRowAt 一致：
// 宽布局只认左栏，窄布局只认顶部区块，行都从第 2 行开始。返回 false 表示点击不在文件行上。
func (m model) wsRowAt(x, y int) (int, bool) {
	if m.modal != nil || len(m.wsFiles) == 0 || m.width == 0 {
		return 0, false
	}
	h := m.bodyH() - 2
	if m.width < narrowWidth {
		if m.narrowFilePaneH() <= 0 {
			return 0, false
		}
		h = m.narrowFilePaneH()
	} else if x < 0 || x >= m.leftW {
		return 0, false
	}
	if h <= 0 || y < 2 || y >= 2+h {
		return 0, false
	}
	start, end := windowBounds(len(m.wsTreeRows()), m.wsCursor, h)
	idx := start + (y - 2)
	if idx >= end {
		return 0, false
	}
	return idx, true
}

// workspaceKeys 处理文件面板的按键：移动光标、展开折叠、勾选、探测。
// 创建和提取在 handleKey 里，这里只处理文件面板自己的键。
func (m *model) workspaceKeys(key string) tea.Cmd {
	rows := len(m.wsTreeRows())
	switch key {
	case "up", "k":
		m.wsCursor = clamp(m.wsCursor-1, 0, max(rows-1, 0))
	case "down", "j":
		m.wsCursor = clamp(m.wsCursor+1, 0, max(rows-1, 0))
	case "pgup":
		m.wsCursor = clamp(m.wsCursor-10, 0, max(rows-1, 0))
	case "pgdown", "pgdn":
		m.wsCursor = clamp(m.wsCursor+10, 0, max(rows-1, 0))
	case "home":
		m.wsCursor = 0
	case "end":
		m.wsCursor = max(rows-1, 0)
	case "enter":
		m.wsToggleDir()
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

// wsToggleDir 展开或折叠光标所在的目录；光标不在目录行上时不动。
func (m *model) wsToggleDir() {
	rows := m.wsTreeRows()
	if m.wsCursor < 0 || m.wsCursor >= len(rows) {
		return
	}
	r := rows[m.wsCursor]
	if !r.dir {
		return
	}
	if m.wsOpen == nil {
		m.wsOpen = make(map[string]bool)
	}
	m.wsOpen[r.key] = !m.wsOpen[r.key]
	m.rebuildWsTree()
}

// wsFileKey 是勾选表的键，和任务状态表用同一套路径身份。
// 扫描结果自带缓存键（f.key）；直接构造的条目退回现算。
func wsFileKey(f wsFile) (string, bool) {
	if f.key != "" {
		return f.key, true
	}
	k, err := media.PathKey(f.path)
	if err != nil || k == "" {
		return "", false
	}
	return k, true
}

// wsFileSelected 报告这个文件是否被勾上。
func (m model) wsFileSelected(f wsFile) bool {
	k, ok := wsFileKey(f)
	return ok && m.wsSelected[k]
}

// wsSelectable 报告这个文件能否作为任务源：result/ 下的产物只能查看和探测。
func wsSelectable(f wsFile) bool { return !f.product }

// wsToggleSelect 勾选或取消光标所在的文件。没勾任何文件时，创建用光标那一个（单选）。
func (m *model) wsToggleSelect() {
	f, ok := m.focusedWsFile()
	if !ok {
		m.setStatus("× 目录不参与勾选；按 enter 展开后勾选里面的文件")
		return
	}
	if !wsSelectable(f) {
		m.setStatus("× 产物只能查看，不能作为任务源")
		return
	}
	k, ok := wsFileKey(f)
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

// wsToggleSelectAll 全选；已经全选时再按一次清空，回到单选。产物不参与勾选。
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
		if !wsSelectable(f) {
			continue
		}
		if k, ok := wsFileKey(f); ok {
			m.wsSelected[k] = true
		}
	}
}

// wsAllSelected 表示当前列出的可勾选文件都已勾上。
func (m model) wsAllSelected() bool {
	total := 0
	for _, f := range m.wsFiles {
		if !wsSelectable(f) {
			continue
		}
		total++
		if !m.wsFileSelected(f) {
			return false
		}
	}
	return total > 0
}

// pruneWsSelection 丢掉扫描之后已经不在列表里的勾选。
func (m *model) pruneWsSelection() {
	if len(m.wsSelected) == 0 {
		return
	}
	keep := make(map[string]bool, len(m.wsSelected))
	for _, f := range m.wsFiles {
		if k, ok := wsFileKey(f); ok && m.wsSelected[k] {
			keep[k] = true
		}
	}
	m.wsSelected = keep
}

// wsVideosForTask 是这次创建要用的视频。
// 一个都没勾时用光标所在文件（单选）；勾了就只用勾中的，并丢掉字幕、字体与产物。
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
		if f.kind == "视频" && wsSelectable(f) {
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
	rows := m.wsTreeRows()
	cur := clamp(m.wsCursor, 0, max(len(rows)-1, 0))
	lines := make([]string, 0, len(rows))
	for i, r := range rows {
		if r.dir {
			lines = append(lines, m.wsDirRowLine(r, i == cur))
			continue
		}
		lines = append(lines, m.wsRowLine(r, i == cur))
	}
	return windowRows(lines, cur, max(h, 1))
}

// wsTreeRow 是文件面板里的一行：目录行或文件行。光标在两种行上都能停。
type wsTreeRow struct {
	dir    bool   // 目录行：enter 展开/折叠子树，不参与勾选
	prefix string // 树形连接线，含缩进（与任务列表同款 ├ └ │）
	name   string // 目录行是目录名（带 /），文件行显示用文件名
	key    string // 目录行的绝对路径，展开状态的键
	file   wsFile // 文件行的内容
}

// wsTreeNode 构建目录树用的节点：目录节点有 children，文件节点是叶子。
type wsTreeNode struct {
	name     string
	abs      string // 目录节点的绝对路径
	children []*wsTreeNode
	file     *wsFile
}

// wsTreeRows 把扁平的文件列表还原成目录树，再按展开状态拍平成带连接线的行。
// 目录默认折叠，只显示目录行；展开后递归显示其下全部文件。
// 保持扫描顺序（DFS 字典序），光标（行下标）沿树一条条走。
// 结果按 (wsFiles, wsOpen) 缓存：按键与渲染每帧都要读它，反复重建目录树是纯浪费。
func (m *model) wsTreeRows() []wsTreeRow {
	if m.wsTree != nil {
		return m.wsTree
	}
	root := &wsTreeNode{}
	for i := range m.wsFiles {
		f := &m.wsFiles[i]
		rel, err := filepath.Rel(m.wsDir, f.path)
		if err != nil {
			rel = f.name
		}
		parts := strings.Split(filepath.ToSlash(rel), "/")
		node := root
		dirAbs := m.wsDir
		for _, dir := range parts[:len(parts)-1] {
			dirAbs = filepath.Join(dirAbs, dir)
			node = node.childDir(dir, dirAbs)
		}
		node.children = append(node.children, &wsTreeNode{name: f.name, file: f})
	}
	rows := make([]wsTreeRow, 0, len(m.wsFiles))
	flattenWsRows(root, "", m.wsOpen, &rows)
	m.wsTree = rows
	return rows
}

// rebuildWsTree 在 wsFiles 或 wsOpen 变化后重建目录树缓存。
// 渲染走值接收者拿的是拷贝，写不回缓存，所以要在 Update 的指针路径上预热。
func (m *model) rebuildWsTree() {
	m.wsTree = nil
	m.wsTreeRows()
}

// childDir 找到或建出这个目录下的子目录节点，保持遇到的先后顺序。
func (n *wsTreeNode) childDir(name, abs string) *wsTreeNode {
	for _, c := range n.children {
		if c.file == nil && c.name == name {
			return c
		}
	}
	c := &wsTreeNode{name: name, abs: abs}
	n.children = append(n.children, c)
	return c
}

// flattenWsRows 深度优先拍平目录树，给每行带上树形连接线。
// 目录默认折叠（不在 open 里即折叠）：折叠的目录只留一行，子树不进结果。
func flattenWsRows(node *wsTreeNode, prefix string, open map[string]bool, rows *[]wsTreeRow) {
	for i, child := range node.children {
		connector, cont := "├ ", "│ "
		if i == len(node.children)-1 {
			connector, cont = "└ ", "  "
		}
		if child.file != nil {
			*rows = append(*rows, wsTreeRow{
				prefix: prefix + connector,
				name:   child.name,
				file:   *child.file,
			})
			continue
		}
		*rows = append(*rows, wsTreeRow{dir: true, prefix: prefix + connector, name: child.name + "/", key: child.abs})
		if open[child.abs] {
			flattenWsRows(child, prefix+cont, open, rows)
		}
	}
}

// wsDirRowLine 画目录行：展开/折叠标记 + 目录名；光标行加高亮标记。
// 目录名单行截断（labelStyle 的 Width 会折行，这里不能用），树线太深时从左侧省略。
func (m model) wsDirRowLine(r wsTreeRow, focused bool) string {
	lead := "  "
	if focused {
		lead = titleMarkStyle.Render("▌") + " "
	}
	mark := "▸"
	if m.wsOpen[r.key] {
		mark = "▾"
	}
	prefix := fitTreePrefix(r.prefix, max(m.wsBoxW()-10, 4))
	name := truncateText(r.name, max(m.wsBoxW()-lipgloss.Width(prefix)-4, 4))
	return lead + treeStyle.Render(prefix) + descStyle.Render(mark+" ") + labelTrimStyle.Render(name)
}

// fitTreePrefix 把树形连接线压进预算宽度：太深时从左侧省略成「…└」，
// 保住行尾的文件名与大小列，不让整行溢出。
func fitTreePrefix(prefix string, budget int) string {
	if w := lipgloss.Width(prefix); w <= budget {
		return prefix
	}
	if budget <= 1 {
		return truncateText(prefix, budget)
	}
	// prefix 由全角宽 1 的树线字符（│ ├ └ 与空格）组成，按字符截尾即可。
	runes := []rune(prefix)
	return "…" + string(runes[len(runes)-(budget-1):])
}

// wsRowLine 画文件面板的一行：树形连接线 + 状态点 + 类别 + 文件名 + 摘要 + 大小 + 输出已存在标记。
// 宽度不够时先压树线、再缩短摘要，文件名至少保 8 格，大小列始终可见。
func (m model) wsRowLine(r wsTreeRow, focused bool) string {
	f := r.file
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
	kindText := f.kind
	if f.product {
		kindText = "产物"
	}
	// 固定开销：缩进 2 + 复选框 3 + 空格与状态点 3 + 类别 4 + 空格 1；
	// 有「输出已存在」标记时再预留它的宽度，标记才不会被截断。
	outW := 0
	if st.outExists {
		outW = 13
	}
	avail := boxW - sizeW - outW - 13
	// 树线先压进预算（深嵌套从左侧省略成「…└」），给文件名与摘要留空间。
	prefix := fitTreePrefix(r.prefix, max(avail-8-1, 4))
	prefixW := lipgloss.Width(prefix)
	remain := max(avail-prefixW, 8)
	// 摘要优先保分辨率与轨道数量，宽度不够时截断，不挤掉文件名与大小列。
	sumText, sumW := "", 0
	if s := m.wsProbes[f.path].summary; s != "" {
		if room := remain - 8; room > 1 {
			sumText = truncateText(s, room-1)
			if sumText != "" {
				sumW = lipgloss.Width(sumText) + 1
			}
		}
	}
	nameW := max(remain-sumW, 8)
	name := fitCells(truncateText(f.name, nameW), nameW)
	text := lead + treeStyle.Render(prefix) + box + " " + markStyle.Render(mark) + " " +
		descStyle.Render(kindText) + " " + name
	if sumText != "" {
		text += " " + descStyle.Render(sumText)
	}
	if pad := boxW - sizeW - outW - lipgloss.Width(text); pad > 0 {
		text += strings.Repeat(" ", pad)
	}
	text += lipgloss.NewStyle().Width(sizeW).Align(lipgloss.Right).Render(humanSize(f.size))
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

// openTaskFromWorkspace 用勾选或光标所在的视频打开新建任务表单。
// 勾选的视频优先；一个都没勾时，光标所在的视频是单选，光标在目录行上则该目录整批创建（目录扫描模式）。
// 字幕、字体和 result/ 下的产物不会变成输入。
func (m *model) openTaskFromWorkspace() tea.Cmd {
	if len(m.wsSelected) == 0 {
		if r, ok := m.focusedWsRow(); ok && r.dir {
			return m.openTaskFromDir(r.key)
		}
		if f, ok := m.focusedWsFile(); ok && !wsSelectable(f) {
			m.setStatus("× 产物只能查看，不能作为任务源")
			return nil
		}
	}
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

// openTaskFromDir 在目录行上按 a：以整个目录为输入（目录扫描模式）批量创建任务。
// 源后缀取目录下视频里最常见的后缀；目录下没有直接子级视频时给出提示。
func (m *model) openTaskFromDir(dir string) tea.Cmd {
	videos := m.wsDirVideos(dir)
	if len(videos) == 0 {
		m.setStatus("× 该目录下没有视频")
		return nil
	}
	opt := command.DefaultOption()
	opt.InputPath = dir
	opt.InputFormat = dominantVideoExt(videos)
	opt.OutputPath = defaultOutputDir(dir)
	return m.openTaskForm(opt, command.Selection{}, "", "")
}

// wsDirVideos 返回目录直接子级里的源视频（不含 result/ 产物）。
func (m model) wsDirVideos(dir string) []wsFile {
	clean := filepath.Clean(dir)
	var out []wsFile
	for _, f := range m.wsFiles {
		if !wsSelectable(f) || f.kind != "视频" {
			continue
		}
		if filepath.Clean(filepath.Dir(f.path)) == clean {
			out = append(out, f)
		}
	}
	return out
}

// dominantVideoExt 返回这批视频里出现最多的后缀；数量相同时取最先出现的。
func dominantVideoExt(files []wsFile) string {
	counts := map[string]int{}
	var order []string
	for _, f := range files {
		ext := media.Ext(f.name)
		if ext == "" {
			continue
		}
		if counts[ext] == 0 {
			order = append(order, ext)
		}
		counts[ext]++
	}
	best := ""
	for _, ext := range order {
		if counts[ext] > counts[best] {
			best = ext
		}
	}
	if best == "" {
		return "mp4"
	}
	return best
}

// commonVideoExt 是这批视频的源后缀预填值：取第一个文件自己的后缀，取不到退回 mp4。
// 一次勾选多种后缀时也用它填表单；规划按每个文件自己的路径处理，不被这个值带偏。
func commonVideoExt(files []wsFile) string {
	if len(files) > 0 {
		if e := media.Ext(files[0].name); e != "" {
			return e
		}
	}
	return "mp4"
}

// openExtractModalForFile 提取光标所在的视频：只处理这一个文件，不看勾选，避免之前的批量勾选劫持单文件提取。
func (m *model) openExtractModalForFile() tea.Cmd {
	f, ok := m.focusedWsFile()
	if !ok {
		m.setStatus("× 把光标移到要提取的视频上再按 E")
		return nil
	}
	if !wsSelectable(f) {
		m.setStatus("× 产物只能查看，不能作为提取源")
		return nil
	}
	if f.kind != "视频" {
		m.setStatus("× 提取任务需要视频，把光标移到视频上再按 E")
		return nil
	}
	return m.openExtractForm([]string{f.path})
}

// wsInfoMaxFiles 是右栏一次最多展开几个文件的探测数据，超出的只报个数。
const wsInfoMaxFiles = 3

// wsFileInfo 是右栏「文件信息」的内容：勾选的文件逐个展开 probe 数据，
// 一个都没勾时显示光标所在的那一个。光标停在目录行上且没勾选时给提示。
func (m model) wsFileInfo() string {
	targets := m.wsInfoTargets()
	if len(targets) == 0 {
		var b strings.Builder
		b.WriteString("  " + descStyle.Render("把光标移到工作区文件上") + "\n")
		b.WriteString("  " + descStyle.Render("这里显示它的 ffprobe 探测数据") + "\n")
		return b.String()
	}
	var b strings.Builder
	for i, f := range targets {
		if i > 0 {
			b.WriteString("  " + dividerStyle.Render(strings.Repeat("─", 24)) + "\n")
		}
		b.WriteString(m.wsFileInfoBlock(f))
	}
	if selected := m.wsSelectedCount(); selected > len(targets) {
		b.WriteString("  " + descStyle.Render(fmt.Sprintf("…另有 %d 个勾选文件未展开", selected-len(targets))) + "\n")
	}
	return b.String()
}

// wsSelectedCount 是勾选文件的总数。
func (m model) wsSelectedCount() int {
	n := 0
	for _, f := range m.wsFiles {
		if m.wsFileSelected(f) {
			n++
		}
	}
	return n
}

// wsInfoTargets 是右栏要展开的文件：勾选的清单优先，其次光标所在的文件。
func (m model) wsInfoTargets() []wsFile {
	var out []wsFile
	for _, f := range m.wsFiles {
		if m.wsFileSelected(f) {
			out = append(out, f)
		}
		if len(out) >= wsInfoMaxFiles {
			return out
		}
	}
	if len(out) > 0 {
		return out
	}
	if f, ok := m.focusedWsFile(); ok {
		return []wsFile{f}
	}
	return nil
}

// wsFileInfoBlock 是一个文件的探测数据块：文件名、基本属性与逐条流。
func (m model) wsFileInfoBlock(f wsFile) string {
	var b strings.Builder
	b.WriteString("  " + titleMarkStyle.Render("◈") + " " + normalStyle.Render(f.name) + "\n")
	meta := f.kind + " · " + humanSize(f.size)
	if f.product {
		meta = "产物 · " + meta
	}
	if !f.mtime.IsZero() {
		meta += " · " + f.mtime.Format("2006-01-02 15:04")
	}
	b.WriteString("  " + descStyle.Render(meta) + "\n")
	if f.kind == "字体" {
		b.WriteString("  " + descStyle.Render("字体文件不做 ffprobe 探测") + "\n")
		return b.String()
	}
	e, cached := m.wsProbes[f.path]
	if !cached || e.size != f.size || !e.mtime.Equal(f.mtime) {
		b.WriteString("  " + descStyle.Render("正在自动探测，稍候会填上") + "\n")
		b.WriteString("  " + helpKeyStyle.Render("i") + " " + helpDescStyle.Render("立即打开媒体信息") + "\n")
		return b.String()
	}
	if e.info == nil {
		b.WriteString("  " + errorStyle.Render("× ffprobe 读不出媒体信息") + "\n")
		return b.String()
	}
	for _, ln := range mediaInfoLines(*e.info) {
		b.WriteString(ln + "\n")
	}
	return b.String()
}

// ---------- 自动探测 ----------

// wsProbeEntry 是一条文件的自动探测缓存；记下 size/mtime，文件变了才重新探测。
// info 是完整探测结果，供右栏文件信息面板展示；读不出媒体信息时为 nil。
type wsProbeEntry struct {
	summary string
	info    *ffmpeg.MediaInfo
	size    int64
	mtime   time.Time
}

// wsProbeResult 是一个文件的探测结果。探测失败也记（info/summary 为空），
// 否则坏文件会在每次扫描后被反复重探。
type wsProbeResult struct {
	key     string
	size    int64
	mtime   time.Time
	summary string
	info    *ffmpeg.MediaInfo
}

// wsProbeMsg 是后台自动探测送回来的一批摘要。
type wsProbeMsg struct {
	seq     int
	results []wsProbeResult
}

// wsProbeFn 是自动探测用的实现，测试里替换成假探测。
var wsProbeFn = ffmpeg.Probe

// wsProbeBatch 是后台一轮探测的文件数：串行链每轮干一小批，逐行点亮摘要，
// 又不至于为几百个文件一次起几百个 ffprobe 进程。
const wsProbeBatch = 3

// pruneWsProbes 丢掉已经不在列表里的文件的探测缓存，避免缓存无限增长。
func (m *model) pruneWsProbes() {
	if len(m.wsProbes) == 0 {
		return
	}
	keep := make(map[string]wsProbeEntry, len(m.wsFiles))
	for _, f := range m.wsFiles {
		if e, ok := m.wsProbes[f.path]; ok {
			keep[f.path] = e
		}
	}
	m.wsProbes = keep
}

// probeWsBatch 探测一批还没有有效摘要的视频/字幕文件，结果回来由 wsProbeMsg 续链。
// 字体不做 ffprobe 探测。全部就绪或没有可探测文件时返回 nil，探测链自然结束。
func (m *model) probeWsBatch(seq int) tea.Cmd {
	var targets []wsFile
	for _, f := range m.wsFiles {
		if f.kind == "字体" {
			continue
		}
		if e, ok := m.wsProbes[f.path]; ok && e.size == f.size && e.mtime.Equal(f.mtime) {
			continue
		}
		targets = append(targets, f)
		if len(targets) >= wsProbeBatch {
			break
		}
	}
	if len(targets) == 0 {
		return nil
	}
	ctx := m.ctx
	if ctx == nil {
		ctx = context.Background()
	}
	return func() tea.Msg {
		results := make([]wsProbeResult, 0, len(targets))
		for _, f := range targets {
			if ctx.Err() != nil {
				break
			}
			info, summary := wsProbeFile(ctx, f.path)
			results = append(results, wsProbeResult{
				key:     f.path,
				size:    f.size,
				mtime:   f.mtime,
				summary: summary,
				info:    info,
			})
		}
		return wsProbeMsg{seq: seq, results: results}
	}
}

// wsProbeFile 探测一个文件，返回完整探测结果与行内摘要（分辨率 · 音/字幕轨数 · 时长）。
// 探测失败或读不出信息时两者都为空，行内不显示任何东西。
func wsProbeFile(ctx context.Context, path string) (*ffmpeg.MediaInfo, string) {
	info, err := wsProbeFn(ctx, path)
	if err != nil {
		return nil, ""
	}
	var parts []string
	videos, audios, subtitles, attachments := 0, 0, 0, 0
	for _, s := range info.Streams {
		switch s.Kind {
		case ffmpeg.StreamVideo:
			videos++
			if videos == 1 && s.Width > 0 && s.Height > 0 {
				parts = append(parts, fmt.Sprintf("%dx%d", s.Width, s.Height))
			}
		case ffmpeg.StreamAudio:
			audios++
		case ffmpeg.StreamSubtitle:
			subtitles++
		case ffmpeg.StreamAttachment:
			attachments++
		}
	}
	if videos > 0 {
		tracks := fmt.Sprintf("音%d 字%d", audios, subtitles)
		if attachments > 0 {
			tracks += fmt.Sprintf(" 附%d", attachments)
		}
		parts = append(parts, tracks)
	}
	if info.Duration > 0 {
		parts = append(parts, formatClock(info.Duration, false))
	}
	return &info, strings.Join(parts, " · ")
}
