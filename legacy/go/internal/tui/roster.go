package tui

// roster.go 是左侧任务列表的数据层：批次快照合并成行、行构建与状态文本、
// 光标导航与展开折叠。渲染在 views.go，按键在 panels.go。

import (
	"fmt"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/task"
)

// 文件任务的执行状态（左侧列表标记用）。
const (
	filePending  = ""         // 待执行
	fileRunning  = "running"  // 执行中
	filePaused   = "paused"   // 主任务暂停，等待重试/跳过/中止
	fileDone     = "done"     // 完成
	fileFailed   = "failed"   // 失败
	fileCanceled = "canceled" // 已取消
	fileSkipped  = "skipped"  // 已跳过
)

// fileItem 描述任务面板文件列表中的一个源文件任务。
type fileItem struct {
	input       string          // 源文件路径
	output      string          // 输出文件路径
	cmd         string          // 已格式化的完整 ffmpeg 命令
	state       string          // filePending / fileRunning / filePaused / fileDone / fileFailed / fileCanceled / fileSkipped
	logs        []string        // 该任务执行时的 ffmpeg 输出（按行，带样式）
	attempts    []attemptLog    // 按次数分开的输出，左侧列表挂在子任务下面
	progress    ffmpeg.Progress // 当前这次执行的 ffmpeg 进度
	hasProgress bool            // 收到过进度快照；重试开始时清掉，避免沿用上一次
	removed     bool            // 子任务已从队列删除：不再计入日志序号和总数
}

// attemptLog 是子任务的一次执行。
type attemptLog struct {
	n      int
	status string
	lines  []string
}

// rosterRow 是任务面板左侧列表的一行：主任务、子任务，或子任务下的一次执行。
type rosterRow struct {
	batchID string // 所属主任务 ID
	itemID  string // 子任务 ID；空表示主任务行
	attempt int    // 第几次；0 表示不是次数行
	title   string // 展示名
	state   string // filePending 等
	cmd     string // 子任务和次数行带完整命令；主任务行为空
}

// buildFileItems 直接使用计划中的结构化任务，不依赖 ffmpeg 参数的位置。
func buildFileItems(jobs []command.Job) []fileItem {
	items := make([]fileItem, 0, len(jobs))
	for _, job := range jobs {
		items = append(items, fileItem{input: job.Input, output: job.Output, cmd: command.FormatCommand(job.Args)})
	}
	return items
}

// moveFilePane 移动任务面板左侧列表光标并刷新右侧内容；手动切换会停止自动跟随。
// 空闲时为预览文件列表（0 为“全部”），队列视图激活后为批次/子任务行。
func (m *model) moveFilePane(delta int) {
	hi := len(m.files) // 预览列表含“全部”项，可到 len(files)
	if len(m.roster) > 0 {
		hi = len(m.roster) - 1 // 队列列表无“全部”项
	}
	if hi < 0 {
		return
	}
	next := min(hi, max(0, m.fileCursor+delta))
	if next == m.fileCursor {
		return
	}
	m.jumpToRosterRow(next)
}

// jumpToRosterRow 把光标跳到列表第 idx 行并刷新右侧内容；手动跳转会停止自动跟随。
func (m *model) jumpToRosterRow(idx int) {
	m.fileCursor = idx
	if m.running {
		m.fileFollow = false
	}
	m.pinRosterCursor()
	if m.width > 0 && (m.running || len(m.roster) > 0) {
		m.refreshRunHeights()
	}
	m.syncLogPane()
}

// rosterRowAt 把屏幕格子换算成任务列表的行下标。列表内容在宽布局的左栏、
// 窄布局的顶部区块，都从第 2 行开始（第 0 行顶栏，第 1 行边框）。
// 返回 false 表示点击不在任务列表的行上。
func (m model) rosterRowAt(x, y int) (int, bool) {
	if m.modal != nil || len(m.roster) == 0 || m.width == 0 {
		return 0, false
	}
	h := m.bodyH() - 2
	if m.width < narrowWidth {
		if m.narrowFilePaneH() <= 0 {
			return 0, false
		}
		h = m.narrowFilePaneH()
	} else if x < 0 || x >= m.leftW {
		return 0, false // 宽布局只认左栏
	}
	if h <= 0 || y < 2 || y >= 2+h {
		return 0, false
	}
	start, end := windowBounds(len(m.roster), m.fileCursor, h)
	idx := start + (y - 2)
	if idx >= end {
		return 0, false
	}
	return idx, true
}

// pinRosterCursor 记录光标所在行，供事件重建列表后恢复位置。
func (m *model) pinRosterCursor() {
	if len(m.roster) == 0 {
		return
	}
	idx := clamp(m.fileCursor, 0, len(m.roster)-1)
	m.rosterPinBatch, m.rosterPinItem, m.rosterPinAttempt = m.roster[idx].batchID, m.roster[idx].itemID, m.roster[idx].attempt
	m.fileCursor = clamp(m.fileCursor, 0, max(len(m.roster)-1, 0))
}

// toggleRosterExpand 展开或折叠光标所在的主任务。
func (m *model) toggleRosterExpand() {
	if len(m.roster) == 0 {
		return
	}
	row := m.roster[clamp(m.fileCursor, 0, len(m.roster)-1)]
	if row.itemID != "" {
		return
	}
	if m.expanded == nil {
		m.expanded = make(map[string]bool)
	}
	open := false
	if m.fileCursor+1 < len(m.roster) {
		next := m.roster[m.fileCursor+1]
		open = next.batchID == row.batchID && next.itemID != ""
	}
	m.expanded[row.batchID] = !open
	m.rosterPinAttempt = 0
	m.pinRosterCursor()
	m.syncRoster()
}

// toggleItemAttempts 展开或折叠光标所在子任务下面的每一次。
func (m *model) toggleItemAttempts(row rosterRow) {
	if m.itemExpanded == nil {
		m.itemExpanded = make(map[string]bool)
	}
	open := false
	if m.fileCursor+1 < len(m.roster) {
		next := m.roster[m.fileCursor+1]
		open = next.batchID == row.batchID && next.itemID == row.itemID && next.attempt > 0
	}
	m.itemExpanded[row.batchID+"\n"+row.itemID] = !open
	m.rosterPinAttempt = 0
	m.pinRosterCursor()
	m.syncRoster()
}

// oneAttemptLines 返回左侧选中的这一次的输出。
func (m model) oneAttemptLines(row rosterRow) []string {
	if row.batchID == m.filesBatch {
		if idx := itemIndexOf(row.itemID); idx >= 0 && idx < len(m.files) {
			for _, a := range m.files[idx].attempts {
				if a.n != row.attempt {
					continue
				}
				if len(a.lines) == 0 {
					break
				}
				return a.lines
			}
		}
	}
	if m.queue != nil {
		if snap, ok := m.batchByID(row.batchID); ok {
			for _, it := range snap.Items {
				if it.ID != row.itemID {
					continue
				}
				n := row.attempt
				if n >= 1 && n <= len(it.AttemptLogs) && len(it.AttemptLogs[n-1]) > 0 {
					out := make([]string, len(it.AttemptLogs[n-1]))
					for i, line := range it.AttemptLogs[n-1] {
						style := logLineDefaultStyle
						if i == len(it.AttemptLogs[n-1])-1 && it.Status == task.StatusFailed && n == it.Attempts {
							style = logLineFailedStyle
						}
						out[i] = style.Render(line)
					}
					return out
				}
				if n == it.Attempts && len(it.StderrTail) > 0 {
					out := make([]string, len(it.StderrTail))
					for i, line := range it.StderrTail {
						out[i] = logLineDefaultStyle.Render(line)
					}
					return out
				}
				if n == it.Attempts && it.Error != "" {
					return []string{logLineFailedStyle.Render(it.Error)}
				}
			}
		}
	}
	return []string{descStyle.Render("这次输出未保留")}
}

// attemptListLines 是子任务右侧的次数列表，不含 ffmpeg 输出。
func (m model) attemptListLines(row rosterRow) []string {
	snaps := m.attemptSnapshots(row.batchID, row.itemID)
	if len(snaps) == 0 {
		return []string{descStyle.Render("还没有执行")}
	}
	lines := make([]string, 0, len(snaps))
	for _, a := range snaps {
		lines = append(lines, descStyle.Render(fmt.Sprintf("第 %d 次  %s", a.n, fileStateText(a.status))))
		if a.status != fileFailed {
			continue
		}
		for _, ln := range m.oneAttemptLines(rosterRow{batchID: row.batchID, itemID: row.itemID, attempt: a.n}) {
			if strings.Contains(ln, "这次输出未保留") || strings.Contains(ln, "（无输出）") {
				continue
			}
			lines = append(lines, ln)
		}
	}
	return lines
}

// batchItemLines 是主任务下的子任务状态，不含 ffmpeg 输出。
func (m model) batchItemLines(batchID string) []string {
	if m.queue == nil {
		return []string{descStyle.Render("暂无子任务")}
	}
	snap, ok := m.batchByID(batchID)
	if !ok || snap == nil {
		return []string{descStyle.Render("任务已不在队列中")}
	}
	var lines []string
	for _, it := range snap.Items {
		if it.Removed {
			continue
		}
		line := itemStateText(it.Status) + "  " + filepath.Base(it.Input)
		if it.Label != "" {
			line += "  · " + it.Label
		}
		if it.Attempts > 0 {
			line += fmt.Sprintf("  第 %d 次", it.Attempts)
		}
		if label := m.itemProgressLabel(batchID, it.ID, it.Status); label != "" {
			line += "  " + label
		}
		style := descStyle
		switch it.Status {
		case task.StatusFailed:
			style = logLineFailedStyle
		case task.StatusDone:
			style = logLineDoneStyle
		case task.StatusRunning:
			style = subtitleStyle
		}
		lines = append(lines, style.Render(line))
	}
	if len(lines) == 0 {
		lines = append(lines, descStyle.Render("没有子任务"))
	}
	return lines
}

// fileStateText 把界面里的文件状态转成中文。
func fileStateText(state string) string {
	switch state {
	case fileRunning:
		return "执行中"
	case filePaused:
		return "已暂停"
	case fileDone:
		return "已完成"
	case fileFailed:
		return "失败"
	case fileSkipped:
		return "已跳过"
	case fileCanceled:
		return "已取消"
	default:
		return "等待"
	}
}

// itemStateText 返回子任务状态的中文名。
func itemStateText(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return "执行中"
	case task.StatusDone:
		return "已完成"
	case task.StatusFailed:
		return "失败"
	case task.StatusSkipped:
		return "已跳过"
	case task.StatusCanceled:
		return "已取消"
	case task.StatusInterrupted:
		return "已中断"
	default:
		return "等待"
	}
}

// itemState 把子任务状态转成文件列表标记所用的常量。
func itemState(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return fileRunning
	case task.StatusDone:
		return fileDone
	case task.StatusFailed:
		return fileFailed
	case task.StatusCanceled, task.StatusInterrupted:
		return fileCanceled
	case task.StatusSkipped:
		return fileSkipped
	default:
		return filePending
	}
}

// batchState 汇总主任务行使用的状态标记：在子任务标记的基础上，
// 暂停单独标出，跳过不算批次的终态标记。
func batchState(s task.Status) string {
	switch s {
	case task.StatusPaused:
		return filePaused
	case task.StatusSkipped:
		return filePending
	default:
		return itemState(s)
	}
}

// batchStateText 批次行的中文状态词：在子任务状态词的基础上，
// 暂停单独标出，等待与跳过统一显示「等待执行」。
func batchStateText(s task.Status) string {
	switch s {
	case task.StatusPaused:
		return "已暂停"
	case "", task.StatusPending, task.StatusSkipped:
		return "等待执行"
	default:
		return itemStateText(s)
	}
}

// itemAttemptsOpen 表示这个子任务的次数是否展开。正在执行或已经失败时默认展开，方便直接看输出。
func (m *model) itemAttemptsOpen(b *task.Batch, it *task.Item) bool {
	if m.itemExpanded != nil {
		if v, ok := m.itemExpanded[b.ID+"\n"+it.ID]; ok {
			return v
		}
	}
	if it.Status == task.StatusRunning || it.Status == task.StatusFailed {
		return true
	}
	return false
}

// attemptSnap 是左侧次数行需要的序号和状态。
type attemptSnap struct {
	n      int
	status string
}

// attemptSnapshots 返回一个子任务的各次执行。当前批次优先用界面里记下的输出。
func (m model) attemptSnapshots(batchID, itemID string) []attemptSnap {
	if batchID == m.filesBatch {
		if idx := itemIndexOf(itemID); idx >= 0 && idx < len(m.files) && len(m.files[idx].attempts) > 0 {
			out := make([]attemptSnap, len(m.files[idx].attempts))
			for i, a := range m.files[idx].attempts {
				st := a.status
				if st == "" {
					st = filePending
				}
				out[i] = attemptSnap{n: a.n, status: st}
			}
			return out
		}
	}
	if m.queue == nil {
		return nil
	}
	snap, ok := m.batchByID(batchID)
	if !ok {
		return nil
	}
	for _, it := range snap.Items {
		if it.ID != itemID || it.Attempts <= 0 {
			continue
		}
		out := make([]attemptSnap, it.Attempts)
		for i := 1; i <= it.Attempts; i++ {
			st := fileFailed
			if i == it.Attempts {
				st = itemState(it.Status)
			}
			out[i-1] = attemptSnap{n: i, status: st}
		}
		return out
	}
	return nil
}

// syncRosterFromStore 重新读取数据库后再建列表。启动、删除和任务移出队列时用它。
func (m *model) syncRosterFromStore() {
	m.reloadSaved()
	m.syncRoster()
}

// syncRoster 从队列快照和已保存的任务重建左侧列表（含展开的子任务行），
// 并尽量把光标恢复到钉住的行。队列里的状态优先于数据库里的副本。
func (m *model) syncRoster() {
	m.syncRosterSnapshot(m.refreshLiveBatches())
}

// syncRosterSnapshot 用调用方已取得的一份队列快照重建列表，避免一次事件重复 Copies。
func (m *model) syncRosterSnapshot(live []*task.Batch) {
	rows := make([]rosterRow, 0, 8)
	for _, b := range m.rosterBatchesSnapshot(live) {
		// 主任务行只放名称；状态、完成数和进度条由 rosterRowView 按当前快照渲染，
		// 避免同一行里重复写两遍状态。
		rows = append(rows, rosterRow{
			batchID: b.ID,
			title:   b.Name,
			state:   batchState(b.Status),
		})
		open, seen := m.expanded[b.ID]
		if !seen {
			open = b.Status == task.StatusRunning || b.Status == task.StatusPaused
		}
		if !open {
			continue
		}
		for _, it := range b.Items {
			if it.Removed {
				continue
			}
			cmd := command.FormatCommand(it.PlanArgs)
			rows = append(rows, rosterRow{
				batchID: b.ID,
				itemID:  it.ID,
				title:   itemTitle(it),
				state:   itemState(it.Status),
				cmd:     cmd,
			})
			if !m.itemAttemptsOpen(b, it) {
				continue
			}
			for _, a := range m.attemptSnapshots(b.ID, it.ID) {
				rows = append(rows, rosterRow{
					batchID: b.ID,
					itemID:  it.ID,
					attempt: a.n,
					title:   fmt.Sprintf("第 %d 次", a.n),
					state:   a.status,
					cmd:     cmd,
				})
			}
		}
	}
	m.roster = rows
	// 恢复光标到钉住的行；找不到时夹取到有效范围。
	exact, fallback := -1, -1
	for i, row := range rows {
		if row.batchID != m.rosterPinBatch || row.itemID != m.rosterPinItem {
			continue
		}
		if row.attempt == 0 {
			fallback = i
		}
		if row.attempt == m.rosterPinAttempt {
			exact = i
			break
		}
	}
	switch {
	case exact >= 0:
		m.fileCursor = exact
	case fallback >= 0:
		m.fileCursor = fallback
	default:
		m.fileCursor = clamp(m.fileCursor, 0, max(len(rows)-1, 0))
	}
	if m.outputFocus {
		rowOK := m.fileCursor >= 0 && m.fileCursor < len(m.roster) && m.roster[m.fileCursor].attempt > 0
		if !rowOK {
			m.outputFocus = false
		}
	}
	if m.cmdFocus && m.pinnedCmdText() == "" {
		m.cmdFocus = false
	}
	if m.width > 0 && (m.running || len(rows) > 0) {
		m.refreshRunHeights()
	}
}

// focusedSnapshot 返回光标所在主任务；没有队列列表时返回当前正在执行的批次。
func (m model) focusedSnapshot() (*task.Batch, bool) {
	id := m.activeBatch
	if row, ok := m.focusedRosterRow(); ok {
		id = row.batchID
	}
	if id == "" {
		return nil, false
	}
	return m.batchByID(id)
}

// batchByID 先取 liveBatches 里的队列副本；快照还没刷新到（刚入队、尚未重建列表）时
// 才回落到逐条加锁深拷贝，最后取数据库里的任务。渲染路径正常只走第一步。
func (m model) batchByID(id string) (*task.Batch, bool) {
	if id == "" {
		return nil, false
	}
	if b, ok := m.liveBatches[id]; ok && b != nil {
		return b, true
	}
	if m.queue != nil {
		if b, ok := m.queue.BatchCopy(id); ok {
			return b, true
		}
	}
	for _, b := range m.savedList {
		if b != nil && b.ID == id {
			return b, true
		}
	}
	return nil, false
}

// refreshLiveBatches 从队列取一份深拷贝快照，刷新 liveBatches 并按队列顺序返回。
func (m *model) refreshLiveBatches() []*task.Batch {
	m.liveBatches = nil
	if m.queue == nil {
		return nil
	}
	copies := m.queue.Copies()
	live := make(map[string]*task.Batch, len(copies))
	ordered := make([]*task.Batch, 0, len(copies))
	for _, b := range copies {
		if b != nil {
			live[b.ID] = b
			ordered = append(ordered, b)
		}
	}
	m.liveBatches = live
	return ordered
}

// rosterBatches 返回列表要显示的主任务：队列里的实时副本在前，库里没出现在队列中的历史任务在后。
// 队列副本与 liveBatches 取自同一份快照，界面读取和这次建列表看到的内容一致。
func (m *model) rosterBatches() []*task.Batch {
	return m.rosterBatchesSnapshot(m.refreshLiveBatches())
}

// rosterBatchesSnapshot 合并已经刷进 liveBatches 的队列快照与历史任务。
func (m *model) rosterBatchesSnapshot(live []*task.Batch) []*task.Batch {
	out := make([]*task.Batch, 0, len(live)+len(m.savedList))
	out = append(out, live...)
	for _, b := range m.savedList {
		if b == nil {
			continue
		}
		if _, inQueue := m.liveBatches[b.ID]; inQueue {
			continue
		}
		out = append(out, b)
	}
	return out
}

// reloadSaved 从数据库重新读取任务列表。未打开数据库时保持原样。
func (m *model) reloadSaved() {
	if m.db == nil {
		return
	}
	list, err := m.db.ListTasks()
	if err != nil {
		m.setStatus("× 读取任务失败: " + err.Error())
		return
	}
	m.savedList = list
}

// focusedBatchRow 返回光标所在的主任务行。
func (m model) focusedBatchRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.itemID != "" {
		return rosterRow{}, false
	}
	return row, true
}

// focusedItemRow 返回光标所在的子任务行（不是某一次）。
func (m model) focusedItemRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.itemID == "" || row.attempt > 0 {
		return rosterRow{}, false
	}
	return row, true
}

// focusedAttemptRow 返回光标所在的一次执行。
func (m model) focusedAttemptRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.attempt <= 0 {
		return rosterRow{}, false
	}
	return row, true
}

func (m model) focusedRosterRow() (rosterRow, bool) {
	if len(m.roster) == 0 || m.fileCursor < 0 || m.fileCursor >= len(m.roster) {
		return rosterRow{}, false
	}
	return m.roster[m.fileCursor], true
}

// itemIndexOf 把子任务 ID（"001" 形式）转换成文件列表下标。
func itemIndexOf(itemID string) int {
	n, err := strconv.Atoi(strings.TrimSpace(itemID))
	if err != nil {
		return -1
	}
	return n - 1
}

// itemTitle 是子任务在列表里的展示名：源文件名加上它在做什么。
// 同一个视频可能产出多条子任务（提取音频、提取字幕、去轨道），靠标签区分。
func itemTitle(it *task.Item) string {
	title := filepath.Base(it.Input)
	if it.Label != "" {
		title += " · " + it.Label
	}
	return title
}

// buildQueueItems 把队列批次快照转换成任务面板的文件列表。
func buildQueueItems(items []*task.Item) []fileItem {
	fs := make([]fileItem, 0, len(items))
	for _, it := range items {
		fs = append(fs, fileItem{
			input:   it.Input,
			output:  it.Output,
			cmd:     command.FormatCommand(it.PlanArgs),
			state:   itemState(it.Status),
			removed: it.Removed,
		})
	}
	return fs
}

// syncFilesRemoved 让执行面板跟上子任务删除：被删掉的子任务不再计入日志序号和总数。
func (m *model) syncFilesRemoved() {
	if len(m.files) == 0 || m.filesBatch == "" {
		return
	}
	snap, ok := m.batchByID(m.filesBatch)
	if !ok {
		return
	}
	total := 0
	for i, it := range snap.Items {
		if i >= len(m.files) || it == nil {
			break
		}
		m.files[i].removed = it.Removed
		if !it.Removed {
			total++
		}
	}
	// 只有正在执行的这个批次才改顶部计数，避免动到别的批次的统计。
	if m.running && m.filesBatch == m.activeBatch && total > 0 {
		m.total = total
	}
}
