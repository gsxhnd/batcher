package tui

import (
	"context"
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/task"
)

// ---------- View ----------

// View 实现 tea.Model，将整页内容放入备用屏幕缓冲（全屏模式）。
// 弹窗打开时通过图层叠加覆盖在主界面上。
// 开启鼠标：滚轮滚动日志，按住左键拖选文字（松手复制到剪贴板）。
func (m model) View() tea.View {
	v := tea.NewView(m.render())
	v.AltScreen = true
	v.MouseMode = tea.MouseModeCellMotion
	return v
}

// dimScreen 去掉主界面原有颜色，铺成一层灰底，让弹窗成为唯一的焦点。
func (m model) dimScreen(s string) string {
	style := dimStyle
	lines := strings.Split(s, "\n")
	for i, line := range lines {
		lines[i] = fitWidth(style.Render(ansi.Strip(line)), m.width, style)
	}
	return strings.Join(lines, "\n")
}

// narrowWidth 低于该宽度时左右两栏改成上下叠成一列。
const narrowWidth = 90

func (m model) render() string {
	return m.paintSelection(m.compose())
}

// compose 画出主界面、弹窗和错误卡片，不含鼠标选区高亮。
func (m model) compose() string {
	if m.width == 0 {
		return "加载中..."
	}
	var content string
	if m.width < narrowWidth {
		content = m.narrowLayout()
	} else {
		content = m.wideLayout()
	}
	assembled := lipgloss.JoinVertical(lipgloss.Left, m.header(), content, m.footer())
	toast := m.errorToast()
	if m.modal != nil {
		// 弹窗打开时主界面只作底，压暗并且不再接收按键和滚轮。
		assembled = m.dimScreen(assembled)
		modalBox := m.modalView()
		x := max((m.width-lipgloss.Width(modalBox))/2, 0)
		y := max((m.height-lipgloss.Height(modalBox))/2, 0)
		layers := []*lipgloss.Layer{
			lipgloss.NewLayer(assembled),
			lipgloss.NewLayer(modalBox).X(x).Y(y),
		}
		// 生成任务失败等提示依旧浮在右上角，盖在弹窗之上。
		if toast != "" {
			layers = append(layers, lipgloss.NewLayer(toast).
				X(max(m.width-lipgloss.Width(toast)-1, 0)).Y(1))
		}
		return lipgloss.NewCompositor(layers...).Render()
	}
	if toast == "" {
		return assembled
	}
	// 右边留一列，避免卡片贴死屏幕边缘。
	x := max(m.width-lipgloss.Width(toast)-1, 0)
	return placeBlock(assembled, toast, x, 1, m.width)
}

// placeBlock 把一块内容贴到画面的 (x, y)，并保持每一行仍是 width 列。
func placeBlock(screen, block string, x, y, width int) string {
	if block == "" || width <= 0 || x >= width {
		return screen
	}
	if x < 0 {
		x = 0
	}
	lines := strings.Split(screen, "\n")
	blockLines := strings.Split(strings.TrimSuffix(block, "\n"), "\n")
	tw := 0
	for _, ln := range blockLines {
		tw = max(tw, lipgloss.Width(ln))
	}
	if tw == 0 {
		return screen
	}
	if room := width - x; tw > room {
		tw = room
	}
	for i, tl := range blockLines {
		row := y + i
		if row < 0 || row >= len(lines) {
			break
		}
		left := ansi.Truncate(lines[row], x, "")
		if gap := x - lipgloss.Width(left); gap > 0 {
			left += strings.Repeat(" ", gap)
		}
		lines[row] = fitCells(left+fitCells(tl, tw), width)
	}
	return strings.Join(lines, "\n")
}

// fitCells 把一行补齐或截断到 width 列。截断不加省略号，避免贴层时把旁边的格子挤掉。
func fitCells(line string, width int) string {
	if width <= 0 {
		return ""
	}
	switch gap := width - lipgloss.Width(line); {
	case gap == 0:
		return line
	case gap > 0:
		return line + strings.Repeat(" ", gap)
	default:
		return ansi.Truncate(line, width, "")
	}
}

// wideLayout 左侧任务列表 + 右侧任务详情。
func (m model) wideLayout() string {
	bodyH := m.bodyH() - 2
	title, body := m.leftPane(bodyH)
	left := drawBox(m.leftW, title, true, true, body, bodyH)
	rTitle, rBody := m.rightPane()
	right := drawBox(m.rightW, rTitle, true, true, rBody, bodyH)
	gutter := gutterColumn(max(lipgloss.Height(left), lipgloss.Height(right)))
	return lipgloss.JoinHorizontal(lipgloss.Top, left, gutter, right)
}

// rightPane 是右栏标题与主体：文件面板聚焦时显示光标所在文件的探测数据，
// 其余情况显示任务详情。
func (m model) rightPane() (title, body string) {
	if m.focus == panelFiles {
		return "文件信息", m.wsFileInfo()
	}
	return "任务详情", m.taskDetail()
}

// leftPane 是左栏内容：默认任务列表，w 切到工作区文件面板。
func (m model) leftPane(bodyH int) (title, body string) {
	if m.focus == panelFiles {
		return m.wsPaneTitle(), m.workspacePane(bodyH)
	}
	return m.taskListTitle(), m.filePane(bodyH)
}

// gutterColumn 在左右面板之间留出一列间隔，避免两边框贴在一起。
func gutterColumn(h int) string {
	if h <= 0 {
		return ""
	}
	line := gutterStyle.Render(" ")
	lines := make([]string, h)
	for i := range lines {
		lines[i] = line
	}
	return strings.Join(lines, "\n")
}

// narrowLayout 窄终端：任务列表在上，详情在下，合成一列。
func (m model) narrowLayout() string {
	title, body := m.taskListTitle(), m.taskDetail()
	if h := m.narrowFilePaneH(); h > 0 {
		if m.focus == panelFiles {
			_, detail := m.rightPane()
			title, body = m.wsPaneTitle(), m.workspacePane(h)+"\n"+detail
		} else {
			body = m.filePane(h) + "\n" + body
		}
	}
	return drawBox(m.width, title, true, true, body, m.bodyH()-2)
}

// rosterBatchCount 统计列表里的主任务行数（不含子任务行和次数行）。
func (m model) rosterBatchCount() int {
	n := 0
	for _, row := range m.roster {
		if row.itemID == "" && row.attempt == 0 {
			n++
		}
	}
	return n
}

// taskListTitle 左侧列表标题，带上主任务数量。
func (m model) taskListTitle() string {
	n := m.rosterBatchCount()
	if n == 0 {
		return "任务"
	}
	return fmt.Sprintf("任务（%d）", n)
}

// taskDetail 右侧主体：有任务时显示光标所在任务，否则提示如何创建。
func (m model) taskDetail() string {
	if len(m.roster) > 0 || m.running {
		return m.runBody()
	}
	var b strings.Builder
	// 空状态首屏用渐变标题，进入程序的第一眼就有品牌色。
	b.WriteString("  " + gradientText("还没有任务", "", brandStops()...) + "\n\n")
	b.WriteString("  " + titleMarkStyle.Render("◈") + "  " +
		descStyle.Render("一次编排，批量转码、封装字幕与字体内嵌") + "\n\n")
	b.WriteString("  " +
		helpKeyStyle.Render("w") + " " + helpDescStyle.Render("工作区") + "   " +
		helpKeyStyle.Render("space") + " " + helpDescStyle.Render("勾选") + "   " +
		helpKeyStyle.Render("a") + " " + helpDescStyle.Render("创建") + "   " +
		helpKeyStyle.Render("p") + " " + helpDescStyle.Render("转码预设") + "   " +
		helpKeyStyle.Render("?") + " " + helpDescStyle.Render("快捷键") + "\n")
	if m.statusMsg != "" && !isErrorNotice(m.statusMsg) {
		b.WriteString("\n  " + statusStyle.Render(m.statusMsg) + "\n")
	}
	return b.String()
}

// ---------- 顶栏与底栏 ----------

// header 顶部标题栏：左侧应用徽标，中间队列概览，右侧当前操作组合或执行状态。
func (m model) header() string {
	left := brandMark()
	right := m.headerStatus()
	mid := m.headerOverview()
	// 宽度不够时先让出概览，再截断右侧状态。
	if mid != "" && lipgloss.Width(left)+lipgloss.Width(mid)+lipgloss.Width(right)+1 > m.width {
		mid = ""
	}
	gap := m.width - lipgloss.Width(left) - lipgloss.Width(mid) - lipgloss.Width(right)
	if gap < 1 {
		right = ansi.Truncate(right, max(m.width-lipgloss.Width(left)-lipgloss.Width(mid)-1, 1), "…")
		gap = max(m.width-lipgloss.Width(left)-lipgloss.Width(mid)-lipgloss.Width(right), 0)
	}
	return fitWidth(left+mid+headerBarStyle.Render(strings.Repeat(" ", gap))+right, m.width, headerBarStyle)
}

// headerOverview 顶栏中间的队列概览：任务数、排队数、文件完成进度。
// 没有任务时返回空串，把整条留给右侧状态。
func (m model) headerOverview() string {
	n := m.rosterBatchCount()
	if n == 0 {
		return ""
	}
	var queued, total, settled int
	count := func(b *task.Batch) {
		if b == nil {
			return
		}
		c := b.Counts()
		total += c.Total
		settled += c.Done + c.Skipped + c.Canceled
		if b.Status == task.StatusPending {
			queued++
		}
	}
	// 队列里的实时副本与库里的历史任务都要算；只统计，不重建列表。
	// 历史任务用 rosterBatchesSnapshot(nil) 取已去重的列表，与左侧列表同一口径。
	for _, b := range m.liveBatches {
		count(b)
	}
	for _, b := range m.rosterBatchesSnapshot(nil) {
		count(b)
	}
	sep := overviewStyle.Render("  ·  ")
	parts := []string{
		overviewStyle.Render("任务 ") + overviewNumStyle.Render(strconv.Itoa(n)),
	}
	if queued > 0 {
		parts = append(parts, overviewStyle.Render("排队 ")+overviewNumStyle.Render(strconv.Itoa(queued)))
	}
	parts = append(parts, overviewStyle.Render("文件 ")+overviewNumStyle.Render(fmt.Sprintf("%d/%d", settled, total)))
	return overviewStyle.Render("  ") + strings.Join(parts, sep)
}

// headerStatus 右侧状态胶囊，文案与原先一致，只改颜色和底色。
func (m model) headerStatus() string {
	var text string
	style := stepTodoStyle
	switch {
	case m.running:
		// 省略号换成旋转指示：既表达"进行中"，又与整屏动画共用同一帧。
		text = "执行中 " + spinnerFrame(m.frame)
		style = stepActiveStyle
		if m.pulseOn() {
			style = stepActivePulseStyle
		}
	case errors.Is(m.runErr, context.Canceled):
		text = "上次执行已取消，按 r 重试"
	case m.runErr != nil:
		text = "上次执行失败，按 r 重试"
		style = stepErrStyle
	case m.total > 0 && m.failed > 0:
		text = fmt.Sprintf("上次执行 %d/%d 成功，按 r 重试", m.done, m.total)
		style = stepErrStyle
	case m.total > 0:
		text = fmt.Sprintf("上次执行 %d/%d 成功", m.done, m.total)
		style = stepOkStyle
		if m.flashOn() {
			style = stepOkFlashStyle
		}
	default:
		if n := m.rosterBatchCount(); n == 0 {
			text = "按 w 到工作区创建"
		} else {
			text = fmt.Sprintf("%d 个任务", n)
			style = stepOkStyle
		}
	}
	return style.Padding(0, 1).Render(text)
}

// windowBounds 返回让第 cur 项可见的半开区间，规则与 windowRows 相同。
func windowBounds(n, cur, h int) (start, end int) {
	if n == 0 || h <= 0 {
		return 0, 0
	}
	if endPos := cur + 1; endPos > h {
		start = endPos - h
	}
	if cur < start {
		start = cur
	}
	if start < 0 {
		start = 0
	}
	end = min(start+h, n)
	return start, end
}

// windowAround 在 total 行里开一个 size 行的滚动窗口，让 cursor 停在距窗口顶部
// bias 行处；光标贴近头尾时窗口夹住不越界。返回 [start, end)。
func windowAround(cursor, total, size, bias int) (start, end int) {
	if total == 0 || size <= 0 {
		return 0, 0
	}
	start = clamp(cursor-bias, 0, max(total-size, 0))
	return start, min(start+size, total)
}

// windowRows 在固定行数 h 中返回一个让 rows[cur] 始终可见的滚动窗口。
// rows 各元素不带换行。
func windowRows(rows []string, cur int, h int) []string {
	start, end := windowBounds(len(rows), cur, h)
	if start >= end {
		return nil
	}
	return rows[start:end]
}

// barLine 在左侧任务列表里把光标行铺成整行高亮；其余场合只用文字颜色。
func (m model) barLine(active, focused bool, plain, styled string) string {
	if !active || !focused || m.leftW < 8 {
		return styled
	}
	return fillLine(m.leftW-2, selectedRowStyle, "▸ "+plain)
}

// fillLine 把文本补齐或截断到 width 后套上样式，使底色铺满这一行。
func fillLine(width int, style lipgloss.Style, text string) string {
	if width < 4 {
		return style.Render(text)
	}
	if lipgloss.Width(text) > width {
		text = ansi.Truncate(text, width, "…")
	}
	if pad := width - lipgloss.Width(text); pad > 0 {
		text += strings.Repeat(" ", pad)
	}
	return style.Render(text)
}

// fitWidth 把一行补齐到指定显示宽度，补上的空格沿用 pad 的底色。
func fitWidth(line string, width int, pad lipgloss.Style) string {
	w := lipgloss.Width(line)
	if w == width || width <= 0 {
		return line
	}
	if w > width {
		return ansi.Truncate(line, width, "…")
	}
	return line + pad.Render(strings.Repeat(" ", width-w))
}

// inputWidth 是表单输入框的可视宽度。
// 扣掉边框、两格缩进、16 列标签、间隔、两列提示符，以及文本框自带的一列光标。
func inputWidth(boxW int) int {
	return max(boxW-24, 8)
}
func titleLine(text string) string {
	return " " + titleMarkStyle.Render("▌ ") + taskTitleStyle.Render(text)
}

// mark 只在当前面板标出光标，其它面板保持安静。
func (m model) mark(p panel, focused bool) string {
	if focused && m.focus == p {
		return selectedMark.Render("▸ ")
	}
	return "  "
}

// rowStyle 当前面板的光标行用强调色，其它面板用正文色。
func (m model) rowStyle(p panel, focused bool) lipgloss.Style {
	if focused && m.focus == p {
		return selectedStyle
	}
	return normalStyle
}

// runBody 任务面板：命令预览，或队列里的主任务 / 子任务主体。
// 主任务只放状态与子任务列表；子任务才有固定命令和可折叠的输出。
func (m model) runBody() string {
	var b strings.Builder
	if m.running || m.queueViewActive() {
		if row, ok := m.focusedBatchRow(); ok {
			b.WriteString(m.batchBody(row))
		} else if _, ok := m.focusedAttemptRow(); ok {
			b.WriteString(m.attemptBody())
		} else if _, ok := m.focusedItemRow(); ok {
			b.WriteString(m.subtaskBody())
		} else {
			b.WriteString(m.itemBody())
		}
		return m.statusBlock() + b.String()
	}
	b.WriteString("  " + descStyle.Render("队列为空。按 w 到工作区，选中文件后按 a 创建。") + "\n")
	return m.statusBlock() + b.String()
}

// statusSuffix 以独立块返回临时提示文本（为空时返回空串）。
func statusSuffix(msg string) string {
	if msg == "" {
		return ""
	}
	return "\n  " + statusStyle.Render(msg) + "\n"
}

// isErrorNotice 判断临时提示是不是错误。界面上的失败文案都以 × 开头。
func isErrorNotice(msg string) bool {
	return strings.HasPrefix(strings.TrimSpace(msg), "×")
}

// statusBlock 把普通提示留在面板正文里。错误改到右上角浮层，避免撑开固定行高。
func (m model) statusBlock() string {
	if isErrorNotice(m.statusMsg) {
		return ""
	}
	return statusSuffix(m.statusMsg)
}

// errorToast 渲染右上角错误卡片，最多两行正文。没有错误时返回空串。
func (m model) errorToast() string {
	msg := strings.TrimSpace(m.statusMsg)
	// 边框 2 列、内边距 2 列，再给屏幕右缘留 1 列。
	maxInner := min(m.width-6, 40)
	if !isErrorNotice(msg) || maxInner < 8 {
		return ""
	}
	if lipgloss.Width(msg) > maxInner*2 {
		msg = ansi.Truncate(msg, maxInner*2, "…")
	}
	lines := strings.Split(wrapText(msg, maxInner), "\n")
	if len(lines) > 2 {
		lines = lines[:2]
		lines[1] = ansi.Truncate(lines[1], maxInner, "…")
	}
	return errorToastStyle.Render(strings.Join(lines, "\n"))
}

// progressBlock 渲染进度条与说明，行数与 runBarH 一致。
// 完成数不计仍可重试的失败项，所以失败后按 r 不会把进度再往前推一格。
func (m model) progressBlock() string {
	settled, failed, _, _, total, paused := m.progressNumbers()
	if total <= 0 {
		return "  " + spinnerText(m.frame) + " " + subtitleStyle.Render("正在启动...") + "\n"
	}
	if !m.focusedBatchRunning() && !paused {
		label, d := m.progressElapsed(true)
		head := fmt.Sprintf("%s: %d/%d 完成，%s %s", m.progressScope(), settled, total, label, d.Round(time.Second).String())
		if failed > 0 {
			head += fmt.Sprintf("，失败 %d", failed)
		}
		style := descStyle
		if m.runErr != nil || failed > 0 {
			style = errorStyle
		}
		return "  " + style.Render(head) + "\n"
	}
	percent := float64(settled) / float64(total)
	return "  " + m.barView(percent) + "\n" + m.progressHint() + "\n"
}

// focusedElapsed 用光标所在主任务自己的起止时间。还没跑过的任务显示 0，不用上一次执行的耗时。
func (m model) focusedElapsed() time.Duration {
	if snap, ok := m.focusedSnapshot(); ok {
		if snap.StartedAt.IsZero() || snap.FinishedAt.IsZero() {
			return 0
		}
		return snap.FinishedAt.Sub(snap.StartedAt)
	}
	return m.elapsed
}

// onSubtaskRow 表示光标停在子任务或它的某一次上，而不是主任务行。
func (m model) onSubtaskRow() bool {
	row, ok := m.focusedRosterRow()
	return ok && row.itemID != ""
}

// focusedItemElapsed 返回光标所在子任务这一次执行的耗时；
// 停在主任务行、还没开始或旧记录没有耗时数据时返回 false。
func (m model) focusedItemElapsed() (time.Duration, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.itemID == "" {
		return 0, false
	}
	return m.itemElapsed(row)
}

// itemElapsed 计算某个子任务行的耗时：已结束的用队列记下的 DurationMs，
// 执行中的用本次开始时刻。次数行只有最近一次留有耗时记录，
// 看更早的次数时返回 false，界面退回主任务总耗时。
func (m model) itemElapsed(row rosterRow) (time.Duration, bool) {
	snap, ok := m.batchByID(row.batchID)
	if !ok || snap == nil {
		return 0, false
	}
	var it *task.Item
	for _, x := range snap.Items {
		if x != nil && x.ID == row.itemID {
			it = x
			break
		}
	}
	if it == nil {
		return 0, false
	}
	if row.attempt > 0 && row.attempt != it.Attempts {
		return 0, false
	}
	switch it.Status {
	case task.StatusDone, task.StatusFailed, task.StatusCanceled, task.StatusInterrupted:
		if it.DurationMs > 0 {
			return time.Duration(it.DurationMs) * time.Millisecond, true
		}
		return 0, false
	case task.StatusRunning:
		start, ok := m.itemStart[itemStartKey(row.batchID, row.itemID)]
		if !ok || start.IsZero() {
			return 0, false
		}
		end := time.Now()
		if !m.pausedAt.IsZero() && m.pausedBatch == row.batchID {
			end = m.pausedAt
		}
		d := end.Sub(start)
		if d < 0 {
			d = 0
		}
		return d, true
	}
	return 0, false
}

// progressScope 给进度行加主语：停在子任务上时进度仍是主任务的，要点明来源。
func (m model) progressScope() string {
	if m.onSubtaskRow() {
		return "主任务进度"
	}
	return "进度"
}

// progressElapsed 给进度行挑耗时来源：主任务行用总耗时；子任务行优先用自己的耗时，
// 还没有数据时退回主任务总耗时并标明来源，免得把总耗时当成子任务耗时。
// idle 为真表示批次已结束（用快照的起止时间），否则用实时计时。
func (m model) progressElapsed(idle bool) (string, time.Duration) {
	if d, ok := m.focusedItemElapsed(); ok {
		return "子任务耗时", d
	}
	label := "耗时"
	if m.onSubtaskRow() {
		label = "主任务耗时"
	}
	if idle {
		return label, m.focusedElapsed()
	}
	return label, m.elapsedNow()
}

// progressHint 组合进度/耗时的一行状态文本，超宽时截断。
func (m model) progressHint() string {
	settled, failed, skipped, canceled, total, paused := m.progressNumbers()
	hint := fmt.Sprintf("%s: %d/%d", m.progressScope(), settled, total)
	if failed > 0 {
		hint += fmt.Sprintf("，失败 %d", failed)
	}
	if canceled > 0 {
		hint += fmt.Sprintf("，取消 %d", canceled)
	}
	if skipped > 0 {
		hint += fmt.Sprintf("，跳过 %d", skipped)
	}
	label, d := m.progressElapsed(false)
	hint += "   " + label + ": " + d.Round(time.Second).String()
	if paused {
		hint += "（已暂停）"
	}
	if len(m.roster) == 0 && m.fileCursor == 0 && m.current != "" {
		hint += "   当前: " + m.current
	}
	hint = subtitleStyle.Render(hint)
	return "  " + ansi.Truncate(hint, max(m.rightW-2, 10), "…")
}

// pinnedCmdText 返回任务面板置顶显示的完整 ffmpeg 命令：
// 队列视图激活时优先光标所在子任务的命令（无论是否正在执行，选中即可查看/复制），
// 其次当前正在执行的任务，最后最近启动的任务。
func (m model) pinnedCmdText() string {
	if row, ok := m.focusedRosterRow(); ok && row.cmd != "" {
		return row.cmd
	}
	if m.current != "" {
		return m.current
	}
	if idx := m.runIdx; idx >= 0 && idx < len(m.files) {
		return m.files[idx].cmd
	}
	return ""
}

// pinnedCmdBlock 渲染执行中固定在主体内容最上方的完整 CLI 命令块：
// 一行说明 + 固定高度的命令区 + 状态行。命令过长时命令区可上下滚动（Tab 聚焦），
// 完整命令仍可用 y 复制。
func (m model) pinnedCmdBlock() string {
	var b strings.Builder
	b.WriteString("  " + m.cmdTitle() + "\n")
	b.WriteString(m.cmdPaneBody())
	b.WriteString(m.subtaskStatusLine())
	return b.String()
}

// cmdLines 把置顶命令按宽度折行成显示行。渲染与滚动共用同一来源。
func (m model) cmdLines() []string {
	highlighted := m.cmdHighlighted()
	if highlighted == "" {
		return nil
	}
	lines := strings.Split(wrapText(highlighted, max(m.rightW-4, 10)), "\n")
	lines[0] = "  " + lines[0]
	return lines
}

// cmdHighlighted 返回按 token 角色着色后的完整命令；命令为空时返回空串。
// syncCmdPane 用它判断命令是否变化，渲染也用它，两边保持同一来源。
func (m model) cmdHighlighted() string {
	cmd := m.pinnedCmdText()
	if cmd == "" {
		return ""
	}
	return highlightCommand(cmd)
}

// cmdTitle 命令区标题：Tab 聚焦时用 ▸ 高亮标出，命令超长时提示可以上下翻。
func (m model) cmdTitle() string {
	title := "固定 · 当前任务完整命令（y 复制）"
	if m.cmdOverflow() {
		title = "固定 · 当前任务完整命令（y 复制 · Tab 后可上下翻）"
	}
	if m.cmdFocus {
		return sectionTitleStyle.Render("▸ " + title)
	}
	return descStyle.Render(title)
}

// cmdPaneBody 命令区正文：高度取 pinCmdMaxLines，对折行后的完整命令开窗，
// 窗口位置来自 cmdVp 的滚动偏移。命令为空时显示等待提示。
func (m model) cmdPaneBody() string {
	lines := m.cmdLines()
	if len(lines) == 0 {
		return "  " + subtitleStyle.Render("等待任务开始…") + "\n"
	}
	h := m.pinCmdMaxLines()
	start := clamp(m.cmdVp.YOffset(), 0, max(len(lines)-h, 0))
	end := min(start+h, len(lines))
	// 命令区高度与 runPinH 的「标题 + pinCmdMaxLines + 状态行」对账，
	// 折行后不足 h 行时补空行，否则输出视口会被算矮、底部留白。
	body := make([]string, 0, h)
	body = append(body, lines[start:end]...)
	for len(body) < h {
		body = append(body, "")
	}
	return strings.Join(body, "\n") + "\n"
}

// cmdOverflow 报告命令折行后是否超出命令区的固定高度。
func (m model) cmdOverflow() bool {
	return len(m.cmdLines()) > m.pinCmdMaxLines()
}

// pinCmdMaxLines 命令区的高度。窗口越矮给得越少，命令过长时在高度内滚动，
// 保证下面的进度和输出区始终可见。
//
// 命令折行后放得下时按实际行数取，不再补空行：短命令不再白占一屏，
// 省下的行数留给输出区。runPinH 与 cmdPaneBody 都读这一个值，行数仍然对得上。
func (m model) pinCmdMaxLines() int {
	inner := max(m.bodyH()-2, 2)
	if h := m.narrowFilePaneH(); h > 0 {
		inner = max(inner-h-1, 2)
	}
	// 内区高度扣掉命令标题、状态行和进度/分隔区后，命令与输出平分剩余空间；3–8 行。
	budget := inner - m.runBarH() - m.statusBlockH() - 3
	limit := max(3, min(8, budget/2))
	if m.pinnedCmdText() == "" {
		return limit
	}
	return max(1, min(limit, len(m.cmdLines())))
}

// outputDivider 把子任务的固定信息和下面的输出区隔开，固定一行。
// Tab 聚焦命令区时输出分隔线变暗，表示滚动键当前不在输出区。
func (m model) outputDivider() string {
	title := "── 输出 ──"
	width := max(m.rightW-2, lipgloss.Width(title))
	pad := max(width-lipgloss.Width(title), 0)
	left, right := pad/2, pad-pad/2
	line := strings.Repeat("─", left) + title + strings.Repeat("─", right)
	style := sectionTitleStyle
	if m.cmdFocus {
		style = descStyle
	}
	return style.Render(truncateText(line, width)) + "\n"
}

// batchBody 是主任务自己的主体：状态、进度和子任务列表，没有输出区。
func (m model) batchBody(row rosterRow) string {
	var b strings.Builder
	b.WriteString(m.batchOverviewBlock(row))
	b.WriteString(m.progressBlock())
	b.WriteString("  " + sectionTitleStyle.Render("子任务") + "\n")
	b.WriteString(m.logVp.View())
	return b.String()
}

// subtaskBody 是子任务行的主体：命令和次数列表，没有 ffmpeg 输出。
func (m model) subtaskBody() string {
	var b strings.Builder
	b.WriteString(m.pinnedCmdBlock())
	b.WriteString(m.taskProgressBlock())
	b.WriteString("  " + sectionTitleStyle.Render("次数") + "\n")
	b.WriteString(m.logVp.View())
	return b.String()
}

// attemptBody 是某一次执行的主体：固定信息下面只放这一次的输出。
func (m model) attemptBody() string {
	var b strings.Builder
	b.WriteString(m.pinnedCmdBlock())
	b.WriteString(m.taskProgressBlock())
	b.WriteString(m.outputDivider())
	b.WriteString(m.logVp.View())
	return b.String()
}

// itemBody 与某一次执行的主体相同：固定信息下面是这一次的输出。
func (m model) itemBody() string {
	return m.attemptBody()
}

// taskChromeH 是滚动区域以上的固定行数。主任务和子任务各自计算，普通提示另占两行。
func (m model) taskChromeH() int {
	h := m.itemFixedH()
	if _, ok := m.focusedBatchRow(); ok {
		h = m.batchFixedH()
	}
	return h + m.statusBlockH()
}

// statusBlockH 是详情顶部临时提示占用的行数。错误改在右上角，不占这里。
func (m model) statusBlockH() int {
	if m.statusMsg == "" || isErrorNotice(m.statusMsg) {
		return 0
	}
	return 2
}

// batchFixedH 与 batchBody 里视口之前的行数一致。
func (m model) batchFixedH() int {
	return 4 + m.runBarH() + 1
}

// itemFixedH 与 itemBody 里视口之前的行数一致。
func (m model) itemFixedH() int {
	return m.runPinH() + m.runBarH() + 1
}

// batchOverviewBlock 渲染主任务总览，固定 4 行，与 runPinH 一致。
func (m model) batchOverviewBlock(row rosterRow) string {
	line := func(s string) string {
		return "  " + descStyle.Render(truncateText(s, max(m.rightW-4, 4))) + "\n"
	}
	if m.queue == nil {
		return line("主任务") + line("") + line("") + line("")
	}
	snap, ok := m.batchByID(row.batchID)
	if !ok || snap == nil {
		return line("主任务已不在队列中") + line("") + line("") + line("")
	}
	c := snap.Counts()
	state := batchStateText(snap.Status)
	if snap.Status == task.StatusRunning {
		state += " " + spinnerFrame(m.frame)
	}
	return line(fmt.Sprintf("主任务 · %s", snap.Name)) +
		line(fmt.Sprintf("状态：%s    完成 %d / 失败 %d / 跳过 %d / 取消 %d，共 %d",
			state, c.Done, c.Failed, c.Skipped, c.Canceled, c.Total)) +
		line("输入: "+snap.InputDir) +
		line("输出: "+snap.OutputDir)
}

// runPinH 置顶区域占用的行数：主任务行为总览，子任务行为固定高度的命令区。
// 行数必须与 pinnedCmdBlock 的实际渲染一致：标题 + 命令区 + 状态行。
func (m model) runPinH() int {
	if _, ok := m.focusedBatchRow(); ok {
		return 4
	}
	if cmd := m.pinnedCmdText(); cmd != "" {
		return 1 + m.pinCmdMaxLines() + 1 // 说明行 + 固定高度命令区 + 状态行
	}
	return 3 // 说明行 + 等待提示 + 状态行
}

// taskProgressBlock 在子任务和单次执行上显示这一次的 ffmpeg 进度。
// 还没有进度快照时仍用主任务的总进度，避免执行一开始出现空白。
func (m model) taskProgressBlock() string {
	if p, ok := m.liveItemProgress(); ok {
		return m.itemProgressBlock(p)
	}
	return m.progressBlock()
}

// itemProgressBlock 渲染单个子任务的进度，固定两行，与 runBarH 一致。
func (m model) itemProgressBlock(p ffmpeg.Progress) string {
	var head string
	if ratio, ok := p.Percent(); ok {
		head = "  " + m.barView(ratio)
	} else {
		head = "  " + spinnerText(m.frame) + " " + subtitleStyle.Render("处理中")
	}
	return head + "\n" + m.itemProgressHint(p) + "\n"
}

// itemProgressHint 写出当前子任务的百分比、已处理时长、速度和帧率。
func (m model) itemProgressHint(p ffmpeg.Progress) string {
	hint := "当前"
	if n, ok := progressPercent(p); ok {
		hint += fmt.Sprintf(" %d%%", n)
	}
	withHour := p.Duration >= time.Hour || p.OutTime >= time.Hour
	switch {
	case p.Duration > 0:
		hint += fmt.Sprintf("  %s / %s", formatClock(p.OutTime, withHour), formatClock(p.Duration, withHour))
	case p.OutTime > 0:
		hint += "  已处理 " + formatClock(p.OutTime, withHour)
	}
	if p.Speed > 0 {
		hint += "  " + trimFloat(p.Speed) + "x"
	}
	if p.FPS > 0 {
		hint += "  " + trimFloat(p.FPS) + " fps"
	}
	// 执行中的子任务顺带报自己的墙钟耗时，别让用户去主任务的总耗时里猜。
	if d, ok := m.focusedItemElapsed(); ok {
		hint += "  子任务耗时 " + d.Round(time.Second).String()
	}
	return "  " + ansi.Truncate(subtitleStyle.Render(hint), max(m.rightW-2, 10), "…")
}

// progressLabel 是列表里用的短进度。
func progressLabel(p ffmpeg.Progress) string {
	if n, ok := progressPercent(p); ok {
		return fmt.Sprintf("%d%%", n)
	}
	if p.OutTime > 0 {
		return formatClock(p.OutTime, p.OutTime >= time.Hour)
	}
	return ""
}

func progressPercent(p ffmpeg.Progress) (int, bool) {
	ratio, ok := p.Percent()
	if !ok {
		return 0, false
	}
	return int(ratio*100 + 0.5), true
}

func formatClock(d time.Duration, withHour bool) string {
	if d < 0 {
		d = 0
	}
	d = d.Round(time.Second)
	h := int(d / time.Hour)
	m := int(d % time.Hour / time.Minute)
	s := int(d % time.Minute / time.Second)
	if withHour || h > 0 {
		return fmt.Sprintf("%d:%02d:%02d", h, m, s)
	}
	return fmt.Sprintf("%02d:%02d", m, s)
}

func trimFloat(v float64) string {
	s := strconv.FormatFloat(v, 'f', 2, 64)
	s = strings.TrimRight(s, "0")
	return strings.TrimRight(s, ".")
}

// runBarH 进度区占用的行数，与 progressBlock / itemProgressBlock 一致。
func (m model) runBarH() int {
	if _, ok := m.liveItemProgress(); ok {
		return 2
	}
	_, _, _, _, total, paused := m.progressNumbers()
	if total <= 0 {
		return 1
	}
	if !m.focusedBatchRunning() && !paused {
		return 1
	}
	return 2
}

// truncateText 截断到指定显示宽度。
func truncateText(s string, w int) string {
	return ansi.Truncate(s, max(w, 4), "…")
}

// ---------- 文件列表 ----------

// filePane 渲染左侧列表。只有真正入队后才显示批次与子任务；未入队时不列出文件。
func (m model) filePane(h int) string {
	if len(m.roster) == 0 {
		return descStyle.Render("暂无任务。按 w 到工作区创建")
	}
	start, end := windowBounds(len(m.roster), m.fileCursor, h)
	rows := make([]string, 0, end-start)
	for i := start; i < end; i++ {
		rows = append(rows, m.rosterRowView(i, m.roster[i]))
	}
	return strings.Join(rows, "\n")
}

// rosterRowView 渲染队列列表的一行。
// 主任务行：名称 + 迷你进度条 + 完成数 + 状态胶囊。
// 子任务行：树形连接线 + 文件名 + 进度胶囊或状态标记。
// 次数行：更深一层的树形连接线 + 次数 + 状态标记。
func (m model) rosterRowView(idx int, row rosterRow) string {
	focused := idx == m.fileCursor
	// 整行可用宽度：扣掉盒子内边距与左侧 2 列光标标记。
	avail := max(m.leftW-4, 4)
	var plain, shown string
	if row.itemID == "" && row.attempt == 0 {
		plain, shown = m.batchRowParts(row, avail)
	} else {
		plain, shown = m.itemRowParts(row, m.rosterTreePrefix(idx), avail)
	}
	styled := m.mark(panelRun, focused) + m.rowStyle(panelRun, focused).Render(shown)
	return m.barLine(m.focus == panelRun, focused, plain, styled)
}

// batchRowParts 组装主任务行：名称后面跟迷你进度条、完成数和状态胶囊。
// 空间不够时依次让出进度条和完成数，名称始终保留。
func (m model) batchRowParts(row rosterRow, avail int) (plain, shown string) {
	pillPlain, pillStyled := batchStatePill(row.state)
	if row.state == fileRunning {
		// 执行中胶囊尾部挂旋转指示，与顶栏、进度区共用同一帧。
		// batchStatePill 保持静态，避免影响直接断言文案的测试。
		pillPlain += " " + spinnerFrame(m.frame)
		pillStyled = stateRunStyle.Render(pillPlain)
		if m.pulseOn() {
			pillStyled = stateRunPulseStyle.Render(pillPlain)
		}
	} else if row.state == fileDone && m.flashOn() {
		pillStyled = stateOkFlashStyle.Render(pillPlain)
	}
	pillW := lipgloss.Width(pillPlain)
	// 一次取数，完成数和进度条共用；避免同一行里重复统计任务计数。
	counts, hasCounts := m.batchCounts(row.batchID)
	countPlain := ""
	countStyled := ""
	if hasCounts {
		countPlain = fmt.Sprintf("%d/%d", counts.settled, counts.total)
		countStyled = overviewNumStyle.Render(countPlain)
	}
	countW := lipgloss.Width(countPlain)
	barW := 6

	// 固定部分：胶囊 + 各自前面的一个空格。
	fixed := pillW + 1
	nameW := avail - fixed
	if countPlain != "" && nameW-countW-1 >= 8 {
		fixed += countW + 1
		nameW -= countW + 1
	} else {
		countPlain, countStyled = "", ""
	}
	if nameW-barW-1 >= 8 {
		fixed += barW + 1
		nameW -= barW + 1
	} else {
		barW = 0
	}

	name := truncateText(row.title, max(nameW, 1))
	plain, shown = name, name
	if barW > 0 {
		filled := 0
		if hasCounts && counts.total > 0 {
			filled = int(float64(counts.settled)/float64(counts.total)*float64(barW) + 0.5)
		}
		bp, bs := m.miniBarView(filled, barW)
		plain += " " + bp
		shown += " " + bs
	}
	if countPlain != "" {
		plain += " " + countPlain
		shown += " " + countStyled
	}
	plain += " " + pillPlain
	shown += " " + pillStyled
	return plain, shown
}

// itemRowParts 组装子任务行与次数行：树形连接线 + 名称 + 进度或状态标记。
func (m model) itemRowParts(row rosterRow, prefix string, avail int) (plain, shown string) {
	markPlain, markStyled := m.itemStateMark(row)
	markW := lipgloss.Width(markPlain)
	nameW := max(avail-lipgloss.Width(prefix)-markW-1, 1)
	name := truncateText(row.title, nameW)
	plain = prefix + name + " " + markPlain
	shown = treeStyle.Render(prefix) + name + " " + markStyled
	return plain, shown
}

// itemStateMark 返回子任务行与次数行末尾的标记：正在执行时是进度胶囊，否则是彩色状态字符。
func (m model) itemStateMark(row rosterRow) (plain, styled string) {
	if row.attempt == 0 && row.state == fileRunning {
		if label := m.itemProgressLabel(row.batchID, row.itemID, task.StatusRunning); label != "" {
			return " " + label + " ", stateRunStyle.Render(" " + label + " ")
		}
	}
	glyph := fileStatusGlyph(row.state)
	return glyph, fileStatusMark(row.state)
}

// miniBar 画一条 width 格宽的迷你进度条：已完成段用实心块，剩余段用浅色轨道。
func miniBar(filled, width int) (plain, styled string) {
	if width <= 0 {
		return "", ""
	}
	filled = clamp(filled, 0, width)
	plain = strings.Repeat("█", filled) + strings.Repeat("░", width-filled)
	styled = miniFillStyle.Render(strings.Repeat("█", filled)) +
		trackStyle.Render(strings.Repeat("░", width-filled))
	return plain, styled
}

// batchStatePill 返回主任务行末尾的状态胶囊。
func batchStatePill(state string) (plain, styled string) {
	text := fileStateText(state)
	plain = " " + text + " "
	switch state {
	case fileRunning:
		return plain, stateRunStyle.Render(plain)
	case filePaused:
		return plain, statePauseStyle.Render(plain)
	case fileDone:
		return plain, stateOkStyle.Render(plain)
	case fileFailed:
		return plain, stateErrStyle.Render(plain)
	default:
		return plain, stateIdleStyle.Render(plain)
	}
}

// batchCounts 返回某个主任务的完成数与总数，供列表里的迷你进度条使用。
func (m model) batchCounts(batchID string) (struct{ settled, total int }, bool) {
	snap, ok := m.batchByID(batchID)
	if !ok || snap == nil {
		return struct{ settled, total int }{}, false
	}
	c := snap.Counts()
	return struct{ settled, total int }{
		settled: c.Done + c.Skipped + c.Canceled,
		total:   c.Total,
	}, true
}

// rosterTreePrefix 返回第 idx 行的树形连接线前缀（纯文本）。
// 子任务挂在主任务下，次数挂在子任务下；最后一个用 └，其余用 ├。
func (m model) rosterTreePrefix(idx int) string {
	if idx < 0 || idx >= len(m.roster) {
		return ""
	}
	row := m.roster[idx]
	switch {
	case row.attempt > 0:
		// 父行不是最后一个子任务时，竖线要一直连下来。
		cont := "│ "
		if p := m.parentItemRow(idx); p >= 0 && m.rowIsLastItem(p) {
			cont = "  "
		}
		if m.rowIsLastAttempt(idx) {
			return cont + "└ "
		}
		return cont + "├ "
	case row.itemID != "":
		if m.rowIsLastItem(idx) {
			return "└ "
		}
		return "├ "
	}
	return ""
}

// parentItemRow 返回第 idx 行所属子任务行的下标；不是次数行时返回 -1。
func (m model) parentItemRow(idx int) int {
	row := m.roster[idx]
	for j := idx - 1; j >= 0; j-- {
		r := m.roster[j]
		if r.batchID != row.batchID {
			return -1
		}
		if r.itemID == row.itemID && r.attempt == 0 {
			return j
		}
	}
	return -1
}

// rowIsLastItem 报告第 idx 行是不是所属主任务下的最后一个子任务。
func (m model) rowIsLastItem(idx int) bool {
	row := m.roster[idx]
	for j := idx + 1; j < len(m.roster); j++ {
		next := m.roster[j]
		if next.batchID != row.batchID {
			return true
		}
		if next.itemID != "" && next.attempt == 0 {
			return false
		}
	}
	return true
}

// rowIsLastAttempt 报告第 idx 行是不是所属子任务下的最后一次执行。
func (m model) rowIsLastAttempt(idx int) bool {
	row := m.roster[idx]
	for j := idx + 1; j < len(m.roster); j++ {
		next := m.roster[j]
		if next.batchID != row.batchID || next.itemID != row.itemID || next.attempt == 0 {
			return true
		}
	}
	return true
}

// fileStatusMark 渲染文件执行状态标记。
func fileStatusMark(state string) string {
	glyph := fileStatusGlyph(state)
	switch state {
	case fileRunning:
		return logLineInfoStyle.Render(glyph)
	case filePaused:
		return statusStyle.Render(glyph)
	case fileDone:
		return logLineDoneStyle.Render(glyph)
	case fileFailed:
		return logLineFailedStyle.Render(glyph)
	default:
		return descStyle.Render(glyph)
	}
}

// fileStatusGlyph 是状态标记的纯文本，选中行高亮时不再套一层颜色。
func fileStatusGlyph(state string) string {
	switch state {
	case fileRunning:
		return "▶"
	case filePaused:
		return "‖"
	case fileDone:
		return "✔"
	case fileFailed:
		return "✘"
	case fileCanceled, fileSkipped:
		return "−"
	default:
		return "○"
	}
}

// wrapText 将文本按显示宽度硬换行（保留 ANSI 颜色序列），供 viewport 展示长命令与日志。
func wrapText(s string, width int) string {
	if width <= 0 {
		return s
	}
	var out []string
	for _, line := range strings.Split(s, "\n") {
		if lipgloss.Width(line) <= width {
			out = append(out, line)
			continue
		}
		out = append(out, strings.Split(ansi.Hardwrap(line, width, false), "\n")...)
	}
	return strings.Join(out, "\n")
}

// ---------- 手绘边框盒子 ----------

// drawBox 手绘圆角边框盒子（带内嵌标题）。contentH > 0 时内容超出的行直接截掉；
// contentH < 0 表示按内容自然高度。
func drawBox(w int, title string, focused, enabled bool, content string, contentH int) string {
	return drawBoxColor(w, title, focused, enabled, content, contentH, "")
}

// drawModalBox 画弹窗盒子：刚打开的几帧用高亮边框做扫光，之后回到常规配色。
func (m model) drawModalBox(w int, title, content string, contentH int) string {
	if m.modalIntro() {
		return drawBoxColor(w, title, true, true, content, contentH, cAccentHi)
	}
	return drawBox(w, title, true, true, content, contentH)
}

// drawBoxColor 与 drawBox 相同；borderOverride 非空时用它画边框与标题。
func drawBoxColor(w int, title string, focused, enabled bool, content string, contentH int, borderOverride string) string {
	borderColor := cBorder
	titleStyle := panelTitleIdleStyle
	switch {
	case !enabled:
		borderColor = cBorderDim
		titleStyle = descStyle
	case borderOverride != "":
		borderColor = borderOverride
		titleStyle = panelTitleStyle
	case focused:
		borderColor = cAccent
		titleStyle = panelTitleStyle
	}
	border := lipgloss.NewStyle().Foreground(lipgloss.Color(borderColor))
	vert := border.Render("│")
	dash := border.Render("─")
	topLeft := border.Render("╭")
	topRight := border.Render("╮")
	bottomLeft := border.Render("╰")
	bottomRight := border.Render("╯")

	innerW := max(w-2, 2)
	var head string
	if title != "" {
		// 标题前放一枚强调色色块，作为面板的身份标记；失焦时跟着边框变暗。
		markColor := cAccent
		if !enabled {
			markColor = cBorderDim
		}
		mark := lipgloss.NewStyle().Foreground(col(markColor)).Render("▌")
		// 标题超长时截断，保证顶边不超宽（"─ " 2 列 + "▌ " 2 列 + 尾部 " " 1 列，留 1 列余量）。
		title = truncateText(title, innerW-6)
		head = "─ " + mark + " " + titleStyle.Render(title) + " "
	} else {
		head = ""
	}
	// 顶边总宽 = 1(╭) + head + fill + 1(╮)，必须与边框体宽度(1+innerW+1)一致。
	fill := max(innerW-lipgloss.Width(head), 0)
	top := topLeft + head + strings.Repeat(dash, fill) + topRight

	lines := strings.Split(strings.TrimSuffix(content, "\n"), "\n")
	if content != "" && len(lines) == 1 && lines[0] == "" {
		lines = nil
	}
	if contentH == 0 {
		lines = nil
	} else if contentH > 0 {
		if len(lines) > contentH {
			lines = lines[:contentH]
		}
		for len(lines) < contentH {
			lines = append(lines, "")
		}
	}

	var body strings.Builder
	for _, ln := range lines {
		inner := truncateText(ln, innerW)
		pad := max(innerW-lipgloss.Width(inner), 0)
		body.WriteString(vert + inner + strings.Repeat(" ", pad) + vert + "\n")
	}
	bottom := bottomLeft + strings.Repeat(dash, innerW) + bottomRight
	out := top + "\n" + body.String() + bottom
	return out
}

// ---------- 底栏快捷键提示 ----------

// footerGroup 是底栏里的一组快捷键提示。level 越大越先被隐藏：
// 0 表示必须保留（退出、新建、帮助），放不下时先让出任务操作，再让出导航。
type footerGroup struct {
	hints []string
	level int
}

const (
	footerKeep = iota // 全局键：退出、新建、预设、帮助
	footerNav         // 导航键
	footerOps         // 任务操作键
)

// footerGroups 按当前界面状态给出底栏分组：导航 | 操作 | 全局。
func (m model) footerGroups() []footerGroup {
	switch {
	case m.modal != nil:
		return m.modalFooterGroups()
	case m.cmdFocus:
		return []footerGroup{
			{hints: []string{"↑/↓ 翻命令", "Tab 切回输出"}, level: footerNav},
			{hints: []string{"esc 返回", "y 复制"}, level: footerKeep},
		}
	case m.outputFocus:
		return []footerGroup{
			{hints: []string{"↑/↓ 滚动输出", "Tab 翻命令"}, level: footerNav},
			{hints: []string{"esc 返回", "y 复制", "q 退出"}, level: footerKeep},
		}
	case m.focus == panelFiles:
		return []footerGroup{
			{hints: []string{"↑/↓ 移动", "space 勾选", "ctrl+a 全选"}, level: footerNav},
			{hints: []string{"a 创建", "E 提取", "i 探测"}, level: footerOps},
			{hints: []string{"w 任务列表", "W 目录", "t 主题", "? 帮助", "q 退出"}, level: footerKeep},
		}
	case m.running || m.queueViewActive():
		ops := []string{"r 重试"}
		if m.canOverwriteFocused() {
			ops = append(ops, "o 覆盖")
		}
		ops = append(ops, "d 删除", "c 取消", "s 跳过")
		if m.canStartFocused() {
			ops = append(ops, "x 开始")
		} else {
			ops = append(ops, "x 中止")
		}
		ops = append(ops, "y 复制", "f 跟随")

		var global []string
		if m.running || m.pausedBatch != "" {
			global = append(global, "w 工作区")
			if m.pausedBatch != "" {
				global = append(global, "esc 中止")
			} else {
				global = append(global, "esc 取消执行")
			}
			global = append(global, "q 退出")
		} else {
			global = append(global, "w 工作区", "p 预设", "t 主题", "? 帮助", "q 退出")
		}
		return []footerGroup{
			{hints: []string{"↑/↓ 切换"}, level: footerNav},
			{hints: ops, level: footerOps},
			{hints: global, level: footerKeep},
		}
	default:
		return []footerGroup{
			{hints: []string{"↑/↓ 选择任务"}, level: footerNav},
			{hints: []string{"w 工作区", "p 转码预设", "t 主题", "? 帮助", "q 退出"}, level: footerKeep},
		}
	}
}

// modalFooterGroups 是弹窗打开时的底栏分组。
func (m model) modalFooterGroups() []footerGroup {
	switch m.modal.kind {
	case modalHelp:
		return []footerGroup{{hints: []string{"↑/↓ 滚动", "esc 关闭"}, level: footerKeep}}
	case modalConfirm:
		if len(m.modal.jobs) > 0 {
			keep := []string{"ctrl+s 加入队列", "s 加入并开始", "esc 返回修改"}
			if m.modal.editBatchID != "" {
				keep = []string{"ctrl+s 保存修改", "esc 返回修改"}
			}
			return []footerGroup{
				{hints: []string{"↑/↓ 选择", "enter 展开/收起"}, level: footerNav},
				{hints: keep, level: footerKeep},
			}
		}
		if m.modal.vp.Height() > 0 {
			return []footerGroup{{hints: []string{"↑/↓ 滚动", "enter 确认", "esc 取消"}, level: footerKeep}}
		}
		return []footerGroup{{hints: []string{"enter 确认", "esc 取消", "? 快捷键"}, level: footerKeep}}
	case modalTask:
		create := "ctrl+s 创建"
		if m.modal.editBatchID != "" {
			create = "ctrl+s 保存修改"
		}
		return []footerGroup{
			{hints: []string{"↑/↓ 切换", "space 勾选", "ctrl+n 加字幕"}, level: footerNav},
			{hints: []string{create, "esc 取消"}, level: footerKeep},
		}
	case modalRename:
		return []footerGroup{{hints: []string{"enter 保存", "esc 取消"}, level: footerKeep}}
	case modalTheme:
		return []footerGroup{
			{hints: []string{"↑/↓ 切换预览"}, level: footerNav},
			{hints: []string{"enter 保存", "esc 还原"}, level: footerKeep},
		}
	case modalWorkspace:
		return []footerGroup{
			{hints: []string{"↑/↓ 选中填入", "tab 补全/进入"}, level: footerNav},
			{hints: []string{"enter 保存", "esc 取消"}, level: footerKeep},
		}
	case modalExtract:
		return []footerGroup{
			{hints: []string{"↑/↓ 切换", "space 勾选", "ctrl+r 探测", "ctrl+a 全选"}, level: footerNav},
			{hints: []string{"ctrl+s 创建", "esc 取消"}, level: footerKeep},
		}
	case modalProbe:
		return []footerGroup{{hints: []string{"↑/↓ 滚动", "esc 关闭"}, level: footerKeep}}
	case modalPresetList:
		return []footerGroup{
			{hints: []string{"↑/↓ 选择"}, level: footerNav},
			{hints: []string{"a 空白新建", "c 复制", "e 编辑", "d 删除", "J/K 排序"}, level: footerOps},
			{hints: []string{"esc 关闭"}, level: footerKeep},
		}
	default:
		return []footerGroup{
			{hints: []string{"↑/↓/Tab 切换", "enter 下一项/保存"}, level: footerNav},
			{hints: []string{"esc 取消", "? 快捷键"}, level: footerKeep},
		}
	}
}

// footer 渲染底栏：一条分隔线加一行分组快捷键。
// 宽度不够时从优先级最低的分组尾部逐条收起（先收任务操作，再收导航），
// 关键的退出、新建、帮助始终保留，不再把最后一个键截成 …。
func (m model) footer() string {
	divider := dividerStyle.Render(strings.Repeat("─", max(m.width, 1)))
	bar := dividerStyle.Background(col(cHeaderBg)).Render("  │  ")
	// 预算扣掉左侧一格内边距。
	budget := max(m.width-1, 1)

	groups := m.footerGroups()
	var rendered []string
	for {
		rendered = renderFooterGroups(groups)
		if lipgloss.Width(strings.Join(rendered, bar)) <= budget {
			break
		}
		next, ok := shrinkFooterGroups(groups)
		if !ok {
			break
		}
		groups = next
	}
	line := footerPadStyle.Render(" ") + strings.Join(rendered, bar)
	return divider + "\n" + fitWidth(ansi.Truncate(line, max(m.width, 1), "…"), m.width, footerPadStyle)
}

// shrinkFooterGroups 从优先级最低的分组尾部去掉一条提示；该组空了就把整组移除。
// 返回收缩后的分组，以及是否还能继续收缩。
func shrinkFooterGroups(groups []footerGroup) ([]footerGroup, bool) {
	idx := -1
	for i := range groups {
		if groups[i].level <= footerKeep || len(groups[i].hints) == 0 {
			continue
		}
		if idx < 0 || groups[i].level > groups[idx].level {
			idx = i
		}
	}
	if idx < 0 {
		return groups, false
	}
	groups[idx].hints = groups[idx].hints[:len(groups[idx].hints)-1]
	if len(groups[idx].hints) == 0 {
		groups = append(groups[:idx:idx], groups[idx+1:]...)
	}
	return groups, true
}

// renderFooterGroups 把每组提示渲染成「按键帽 + 说明」，组内用 · 分隔。
func renderFooterGroups(groups []footerGroup) []string {
	desc := helpDescStyle.Background(col(cHeaderBg))
	sep := helpSepStyle.Background(col(cHeaderBg))
	// 键帽本身不带底色（否则字母会与底色糊在一起），底栏这里单独沿用底栏底色，
	// 避免字母处露出终端默认背景形成色块断层。
	key := helpKeyStyle.Background(col(cHeaderBg))
	out := make([]string, 0, len(groups))
	for _, g := range groups {
		if len(g.hints) == 0 {
			continue
		}
		keys := make([]string, 0, len(g.hints))
		for _, h := range g.hints {
			k, v, ok := strings.Cut(h, " ")
			if !ok {
				keys = append(keys, desc.Render(h))
				continue
			}
			keys = append(keys, key.Render(k)+footerPadStyle.Render(" ")+desc.Render(v))
		}
		out = append(out, strings.Join(keys, sep.Render("  ·  ")))
	}
	return out
}
