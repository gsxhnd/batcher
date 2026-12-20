package tui

import (
	"fmt"
	"slices"
	"strings"

	tea "charm.land/bubbletea/v2"
	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/presets"
	"github.com/gsxhnd/batcher/internal/task"
)

// deletePreset 删除下标 idx 的自定义预设。
func (m *model) deletePreset(idx int) tea.Cmd {
	if idx < 0 || idx >= len(m.presets) {
		return nil
	}
	next := slices.Delete(slices.Clone(m.presets), idx, idx+1)
	err := m.persistPresets(next, "已删除")
	if err == nil {
		m.presetCursor = min(m.presetCursor, max(m.presetManageCount()-1, 0))
	}
	msg := "已删除，已保存到 " + presetHintText()
	if err != nil {
		msg = "× 保存预设失败: " + err.Error()
	}
	m.openPresetList()
	m.notePresetList(msg)
	return nil
}

// movePreset 把当前自定义预设上移（-1）或下移（+1），并保存顺序。
func (m *model) movePreset(delta int) {
	idx, ok := m.listedPreset()
	to := idx + delta
	if !ok || len(m.presets) < 2 || to < 0 || to >= len(m.presets) {
		return
	}
	next := slices.Clone(m.presets)
	next[idx], next[to] = next[to], next[idx]
	if err := m.persistPresets(next, "已调整顺序"); err == nil {
		m.presetCursor = to
	}
}

// presetDisplayName 返回预设列表与删除确认里显示的名称；名称为空时回退到参数。
func presetDisplayName(p presets.Preset) string {
	if p.Name != "" {
		return p.Name
	}
	return p.Args
}

// persistPresets 保存自定义预设（写入任务数据库），并以 action 作为成功提示前缀。
func (m *model) persistPresets(next []presets.Preset, action string) error {
	if err := presets.Save(next); err != nil {
		m.notePresetList("× 保存预设失败: " + err.Error())
		return err
	}
	m.presets = next
	m.notePresetList(action + "，已保存到 " + presetHintText())
	return nil
}

// focusField 聚焦 fields[focus] 并失焦其余字段，返回聚焦输入框的光标闪烁命令。
func focusField(fields []field, focus int) tea.Cmd {
	var cmd tea.Cmd
	target := clamp(focus, 0, len(fields)-1)
	for i := range fields {
		if i == target {
			cmd = fields[i].input.Focus()
		} else {
			fields[i].input.Blur()
		}
	}
	return cmd
}

// ---------- 面板 [5] 任务 ----------

// updateRunPanel 任务面板的按键：切换文件、滚动视口。回车只操作已有任务，不入队。
func (m *model) updateRunPanel(msg tea.Msg) tea.Cmd {
	key, ok := msg.(tea.KeyPressMsg)
	if !ok {
		return nil
	}
	switch key.String() {
	case "up", "k":
		if m.cmdFocus {
			m.scrollCmdPane(-1)
			return nil
		}
		if m.outputFocus {
			m.scrollOutput(-1)
			return nil
		}
		m.moveFilePane(-1)
		return nil
	case "down", "j":
		if m.cmdFocus {
			m.scrollCmdPane(1)
			return nil
		}
		if m.outputFocus {
			m.scrollOutput(1)
			return nil
		}
		m.moveFilePane(1)
		return nil
	case "esc":
		if m.outputFocus {
			m.leaveOutput()
			return nil
		}
	case "tab":
		// Tab 在命令区与输出区之间切换滚动焦点；没有命令区的界面不消费。
		if m.running || m.queueViewActive() {
			m.toggleDetailPane()
			return nil
		}
		return nil
	}
	// 队列视图的任务操作键：按光标所在行分发（子任务/批次行）。
	if consumed, cmd := m.runTaskKeys(key.String()); consumed {
		return cmd
	}
	switch key.String() {
	case "f":
		// 跳回正在执行的子任务并恢复自动跟随。
		m.followRunningItem()
		return nil
	case "enter":
		if m.queueViewActive() {
			if m.outputFocus {
				return nil
			}
			row, ok := m.focusedRosterRow()
			if !ok {
				return nil
			}
			if row.attempt > 0 {
				m.openOutput()
				return nil
			}
			if row.itemID != "" {
				m.toggleItemAttempts(row)
				return nil
			}
			m.toggleRosterExpand()
			return nil
		}
		return nil
	case "pgup", "pgdown", "ctrl+u", "ctrl+d":
		if m.running || m.queueViewActive() {
			var cmd tea.Cmd
			if m.cmdFocus {
				m.cmdVp, cmd = m.cmdVp.Update(msg) // 视口自带 pgup/pgdn/半页滚动键位
				return cmd
			}
			m.logVp, cmd = m.logVp.Update(msg)
			// 手动滚动后按是否处于底部决定是否继续跟随新输出。
			m.logFollow = m.logVp.AtBottom()
			return cmd
		}
		return nil
	case "home":
		if m.running || m.queueViewActive() {
			if m.cmdFocus {
				m.cmdVp.GotoTop()
				return nil
			}
			m.logVp.GotoTop()
			m.logFollow = m.logVp.AtBottom()
		}
		return nil
	case "end":
		if m.running || m.queueViewActive() {
			if m.cmdFocus {
				m.cmdVp.GotoBottom()
				return nil
			}
			m.logVp.GotoBottom()
			m.logFollow = true
		}
		return nil
	case "y":
		// y（yank）：复制当前正在查看/执行的完整命令到剪贴板（OSC52）。
		return m.copyShownCommand()
	}
	return nil
}

// runTaskKeys 处理队列视图下的任务操作。按光标所在行分发：
// n 重命名主任务；r 重试（暂停中的失败子任务，或已结束主任务里失败/取消的子任务）；
// d 删除子任务或整个主任务；c 取消主任务；暂停时 s 跳过、x 中止。
// 返回是否消费了该按键，以及要执行的命令（打开输入弹窗时的光标闪烁）。
func (m *model) runTaskKeys(key string) (bool, tea.Cmd) {
	if m.queue == nil {
		return false, nil
	}
	if key == "c" && !m.queueViewActive() {
		if !m.running {
			return false, nil
		}
		m.queue.CancelCurrent()
		m.setStatus("已发送取消请求，等待正在执行的任务结束…")
		return true, nil
	}
	if !m.queueViewActive() {
		return false, nil
	}
	row, ok := m.focusedRosterRow()
	if !ok {
		return false, nil
	}
	// 子任务行上的重试/跳过/中止/覆盖只对暂停中的批次有效；其余情况给一句提示，
	// 否则按下去完全没有反应，和帮助文案对不上。
	if row.itemID != "" && m.pausedBatch != row.batchID {
		if msg, ok := itemRowHint(key); ok {
			m.setStatus(msg)
			return true, nil
		}
	}
	switch key {
	case "n":
		return m.renameFocused(row)
	case "e":
		return m.editFocused(row)
	case "i":
		return m.probeFocused(row)
	case "c":
		return m.cancelFocused(row), nil
	case "d":
		return m.deleteFocused(row), nil
	case "r":
		return m.retryFocused(row), nil
	case "o":
		return m.confirmOverwrite(row), nil
	case "s":
		return m.pauseDecision(row, task.DecisionSkip, "已发送跳过指令"), nil
	case "x":
		if m.startFocused(row) {
			return true, nil
		}
		return m.pauseDecision(row, task.DecisionAbort, "已发送中止指令"), nil
	default:
		return false, nil
	}
}

// itemRowHint 返回子任务行上按 r/s/x/o 时的提示。这些键只对暂停中的批次有效，
// 任务已结束或还在等待时按下去没有意义，提示用户该停在哪一行操作。
func itemRowHint(key string) (string, bool) {
	switch key {
	case "r":
		return "子任务只在任务暂停时才能单独重试；要重试整个任务请停在主任务行按 r", true
	case "s":
		return "只有任务暂停在失败项时才能跳过，当前没有暂停的任务", true
	case "x":
		return "只有任务暂停时才能中止；等待中的任务请停在主任务行按 x 开始", true
	case "o":
		return "只有任务暂停在「输出已存在」时才能覆盖", true
	default:
		return "", false
	}
}

// renameFocused 重命名光标所在的主任务。子任务行和某一次的行不支持。
func (m *model) renameFocused(row rosterRow) (bool, tea.Cmd) {
	if row.itemID != "" {
		return false, nil
	}
	b, ok := m.batchByID(row.batchID)
	if !ok {
		m.setStatus("× 未找到任务，无法重命名")
		return true, nil
	}
	return true, m.openRenameModal(b)
}

// editFocused 重新编辑光标所在主任务的创建参数。子任务行和某一次的行不支持；
// 运行中或暂停中的批次不能编辑，先中止或等它结束再按 e。
func (m *model) editFocused(row rosterRow) (bool, tea.Cmd) {
	if row.itemID != "" {
		return false, nil
	}
	b, ok := m.batchByID(row.batchID)
	if !ok {
		m.setStatus("× 未找到任务，无法编辑")
		return true, nil
	}
	if b.Status == task.StatusRunning || b.Status == task.StatusPaused {
		m.setStatus("× 任务正在执行或暂停中，无法编辑")
		return true, nil
	}
	if b.Selection.ExtractStreams {
		// 提取任务按探测结果逐条勾选，重新编辑要再探测一次；这里先说清楚，不打开转码表单。
		m.setStatus("× 提取任务暂不支持编辑：按 d 删除后重新创建")
		return true, nil
	}
	return true, m.openEditTaskModal(b)
}

// renameBatch 修改主任务名称并持久化。队列中的任务经队列改名（异步落盘，列表实时刷新）；
// 历史任务先保存副本，成功后再提交内存修改。最后重读数据库并刷新列表。
func (m *model) renameBatch(id, name string) error {
	if m.queue != nil {
		if _, inQueue := m.queue.BatchCopy(id); inQueue {
			if err := m.queue.Rename(id, name); err != nil {
				return err
			}
			m.syncRoster()
			return nil
		}
	}
	b, ok := m.batchByID(id)
	if !ok {
		return fmt.Errorf("未找到任务 %s", id)
	}
	updated := *b
	updated.Name = strings.TrimSpace(name)
	if err := updated.Save(); err != nil {
		return err
	}
	*b = updated
	m.syncRosterFromStore()
	return nil
}

// confirmOverwrite 对「输出已存在」的失败确认一次，然后带覆盖重试。
func (m *model) confirmOverwrite(row rosterRow) bool {
	if m.queue == nil || m.pausedBatch == "" || row.batchID != m.pausedBatch {
		return false
	}
	itemID := row.itemID
	if itemID == "" {
		itemID = m.pausedFailedItem(row.batchID)
	}
	snap, ok := m.batchByID(row.batchID)
	if !ok {
		return false
	}
	var target *task.Item
	for _, it := range snap.Items {
		if it.ID == itemID {
			target = it
			break
		}
	}
	if target == nil || !task.IsOutputExists(target.Error) {
		m.setStatus("当前失败不是输出文件已存在，不能覆盖")
		return true
	}
	batchID, id, path := row.batchID, target.ID, target.Output
	m.openConfirmModal("覆盖已有文件", fmt.Sprintf("输出文件已存在：\n%s\n\n覆盖会替换该文件，无法恢复。enter 覆盖并重试，esc 取消", path), func(m *model) tea.Cmd {
		if err := m.queue.PrepareOverwrite(batchID, id); err != nil {
			m.setStatus("× 覆盖失败: " + err.Error())
			return nil
		}
		m.queue.Decide(task.DecisionRetry)
		m.clearPause("已确认覆盖，正在重试")
		return nil
	})
	return true
}

// pausedFailedItem 返回暂停批次里当前失败的子任务。
func (m model) pausedFailedItem(batchID string) string {
	snap, ok := m.batchByID(batchID)
	if !ok {
		return ""
	}
	for _, it := range snap.Items {
		if it.Status == task.StatusFailed {
			return it.ID
		}
	}
	return ""
}

// retryFocused 重试光标所在任务。暂停中重试当前失败的子任务；已结束的主任务把失败项重新排队。
func (m *model) retryFocused(row rosterRow) bool {
	if row.itemID != "" && m.pausedBatch != row.batchID {
		return false
	}
	if row.itemID != "" {
		m.queue.Decide(task.DecisionRetry)
		m.clearPause("已发送重试指令")
		return true
	}
	if err := m.queue.RetryBatch(row.batchID); err != nil {
		if saved, ok := m.batchByID(row.batchID); ok {
			if err2 := m.queue.Requeue(saved); err2 != nil {
				m.setStatus("× 重试失败: " + err2.Error())
				return true
			}
			m.setStatus("已重新排队")
			return true
		}
		m.setStatus("× 重试失败: " + err.Error())
		return true
	}
	if m.pausedBatch == row.batchID {
		m.clearPause("已发送重试指令，等待执行")
		return true
	}
	m.setStatus("已发送重试指令，等待执行")
	return true
}

// canStartRow 报告该行是一条还在等待、可以手动开始的主任务。暂停中的批次留给中止键。
func (m model) canStartRow(row rosterRow) bool {
	if m.queue == nil || row.batchID == "" || row.itemID != "" || m.pausedBatch == row.batchID {
		return false
	}
	snap, ok := m.batchByID(row.batchID)
	return ok && snap.Status == task.StatusPending
}

// startFocused 开始光标所在、还在等待的主任务。暂停中的批次留给中止键。
func (m *model) startFocused(row rosterRow) bool {
	if !m.canStartRow(row) {
		return false
	}
	busy := m.running || m.pausedBatch != ""
	if _, inQueue := m.queue.BatchCopy(row.batchID); !inQueue {
		// 重启后 pending 历史任务只存在数据库里；Requeue 会按原 ID 放回队列并启动。
		snap, ok := m.batchByID(row.batchID)
		if !ok {
			m.setStatus("× 开始失败: 未找到任务 " + row.batchID)
			return true
		}
		if err := m.queue.Requeue(snap); err != nil {
			m.setStatus("× 开始失败: " + err.Error())
			return true
		}
	} else if err := m.queue.Start(row.batchID); err != nil {
		m.setStatus("× 开始失败: " + err.Error())
		return true
	}
	if busy {
		m.setStatus("已安排执行，当前任务结束后开始")
		return true
	}
	m.setStatus("已开始执行")
	return true
}

// canOverwriteFocused 表示光标所在的暂停任务是因为输出文件已存在而失败。
func (m model) canOverwriteFocused() bool {
	row, ok := m.focusedRosterRow()
	if m.queue == nil || m.pausedBatch == "" || !ok {
		return false
	}
	if row.batchID != m.pausedBatch {
		return false
	}
	id := row.itemID
	if id == "" {
		id = m.pausedFailedItem(row.batchID)
	}
	snap, ok := m.batchByID(row.batchID)
	if !ok {
		return false
	}
	for _, it := range snap.Items {
		if it.ID == id && task.IsOutputExists(it.Error) {
			return true
		}
	}
	return false
}

// canStartFocused 表示光标在一条等待执行的主任务上，底栏把 x 显示为开始。
func (m model) canStartFocused() bool {
	row, ok := m.focusedRosterRow()
	if !ok {
		return false
	}
	return m.canStartRow(row)
}

// pauseDecision 在暂停等待时发送跳过或中止。子任务行与主任务行都作用于当前暂停的批次。
func (m *model) pauseDecision(row rosterRow, d task.PauseDecision, msg string) bool {
	if m.pausedBatch == "" || m.pausedBatch != row.batchID {
		return false
	}
	m.queue.Decide(d)
	m.clearPause(msg)
	return true
}

// deleteFocused 删除光标所在的子任务，或把整个主任务移出队列。
// 删除不可撤销，先弹确认；真正删除时再按当时的队列状态重新判断。
func (m *model) deleteFocused(row rosterRow) bool {
	if msg := m.deleteBlockReason(row); msg != "" {
		m.setStatus(msg)
		return true
	}
	batchID, itemID := row.batchID, row.itemID
	title, prompt := m.deletePrompt(row)
	m.openConfirmModal(title, prompt, func(m *model) tea.Cmd {
		m.doDelete(batchID, itemID)
		return nil
	})
	return true
}

// deleteBlockReason 返回现在不能删除的原因；为空表示可以删。
// 队列自己也会拒绝，这里提前拦下只是为了不给一个注定失败的确认框。
func (m *model) deleteBlockReason(row rosterRow) string {
	snap, ok := m.batchByID(row.batchID)
	if !ok {
		return "" // 交给 doDelete 报「未找到」
	}
	if row.itemID == "" {
		if snap.Status == task.StatusRunning {
			return "× 任务正在执行，无法删除"
		}
		return ""
	}
	for _, it := range snap.Items {
		if it != nil && it.ID == row.itemID && it.Status == task.StatusRunning {
			return "× 子任务正在执行，无法删除"
		}
	}
	return ""
}

// deletePrompt 生成删除确认框的标题与说明。
func (m *model) deletePrompt(row rosterRow) (title, prompt string) {
	if row.itemID == "" {
		name := row.title
		if snap, ok := m.batchByID(row.batchID); ok && snap.Name != "" {
			name = snap.Name
		}
		return "删除任务", fmt.Sprintf("删除任务「%s」？\n任务会从列表和数据库里永久删除，无法恢复。\n\nenter 删除，esc 取消", name)
	}
	path := row.title
	if snap, ok := m.batchByID(row.batchID); ok {
		for _, it := range snap.Items {
			if it != nil && it.ID == row.itemID && it.Input != "" {
				path = it.Input
			}
		}
	}
	return "删除子任务", fmt.Sprintf("删除子任务？\n%s\n\n子任务会从所属任务里永久移除，无法恢复。\n\nenter 删除，esc 取消", path)
}

// doDelete 真正执行删除。确认框打开期间队列状态可能已经变化，这里按 ID 重新判断。
func (m *model) doDelete(batchID, itemID string) {
	if itemID == "" {
		if _, inQueue := m.queue.BatchCopy(batchID); !inQueue {
			if m.db != nil {
				if err := m.db.DeleteTask(batchID); err != nil {
					m.setStatus("× 删除失败: " + err.Error())
					return
				}
			}
			m.setStatus("已删除任务")
			m.syncRosterFromStore()
			return
		}
		if m.forget == nil {
			m.forget = map[string]struct{}{}
		}
		m.forget[batchID] = struct{}{}
		if err := m.queue.Discard(batchID); err != nil {
			if _, inQueue := m.queue.BatchCopy(batchID); inQueue {
				// 只有拒绝移除才撤销删除意图；已移除但旧快照落盘失败时仍要删掉库中记录。
				delete(m.forget, batchID)
				m.setStatus("× 删除失败: " + err.Error())
				return
			}
			m.setStatus("× 任务已移出队列，等待删除记录；落盘错误: " + err.Error())
			return
		}
		if m.pausedBatch == batchID {
			m.clearPause("已删除任务")
			return
		}
		m.setStatus("已删除任务")
		return
	}
	pausedItem := false
	if snap, ok := m.batchByID(batchID); ok && snap.Status == task.StatusPaused {
		for _, it := range snap.Items {
			if it.ID == itemID && it.Status == task.StatusFailed {
				pausedItem = true
			}
		}
	}
	if err := m.queue.DiscardItem(batchID, itemID); err != nil {
		m.setStatus("× 删除失败: " + err.Error())
		return
	}
	if pausedItem {
		m.clearPause("已删除子任务")
		return
	}
	m.setStatus("已删除子任务")
}

// cancelFocused 取消光标所在的主任务：执行中的停止当前命令，等待中的不再开始。
func (m *model) cancelFocused(row rosterRow) bool {
	if err := m.queue.CancelBatch(row.batchID); err != nil {
		m.setStatus("× 取消失败: " + err.Error())
		return true
	}
	if m.pausedBatch == row.batchID {
		m.clearPause("已发送取消请求，等待任务结束")
		return true
	}
	m.setStatus("已发送取消请求")
	return true
}

// batchCommands 返回指定批次全部子任务的完整命令行。
func (m *model) batchCommands(batchID string) []string {
	snap, ok := m.batchByID(batchID)
	if !ok {
		return nil
	}
	cmds := make([]string, 0, len(snap.Items))
	for _, it := range snap.Items {
		cmds = append(cmds, command.FormatCommand(it.PlanArgs))
	}
	return cmds
}

// ---------- 执行 ----------

// copyShownCommand 把任务面板正在展示的命令复制到系统剪贴板。
// 执行中或队列视图复制光标所在子任务的完整 CLI，批次行复制整批命令。
// 通过 OSC52 终端转义序列写入，无需外部依赖；由终端负责转贴到系统剪贴板。
func (m *model) copyShownCommand() tea.Cmd {
	if m.running || m.queueViewActive() {
		if row, ok := m.focusedRosterRow(); ok && row.cmd == "" {
			// 批次行：复制该批次全部子任务命令。
			commands := m.batchCommands(row.batchID)
			if len(commands) == 0 {
				m.setStatus("× 尚无命令可复制，等待任务开始")
				return nil
			}
			m.setStatus(fmt.Sprintf("✔ 已复制批次全部 %d 条命令到剪贴板", len(commands)))
			return tea.SetClipboard(strings.Join(commands, "\n"))
		}
		cmd := m.pinnedCmdText()
		if cmd == "" {
			m.setStatus("× 尚无命令可复制，等待任务开始")
			return nil
		}
		m.setStatus("✔ 已复制所选任务的完整命令到剪贴板")
		return tea.SetClipboard(cmd)
	}
	m.setStatus("× 尚无命令可复制，等待任务开始")
	return nil
}

// enqueue 把计划交给任务队列。入队后停在等待，需在主任务上按 x 开始。
func (m *model) enqueue(plan *command.BatchPlan, sel command.Selection) tea.Cmd {
	return m.enqueuePlan(plan, sel, false)
}

// enqueueAndStart 入队后立即开始执行；当前有任务在跑时排到它结束之后。
func (m *model) enqueueAndStart(plan *command.BatchPlan, sel command.Selection) tea.Cmd {
	return m.enqueuePlan(plan, sel, true)
}

func (m *model) enqueuePlan(plan *command.BatchPlan, sel command.Selection, start bool) tea.Cmd {
	if m.queue == nil {
		m.setStatus("× 队列未就绪，请重启程序")
		return nil
	}
	b, err := m.queue.Enqueue(plan, sel)
	if err != nil {
		m.setStatus("× 入队失败: " + err.Error())
		return nil
	}
	// 入队成功后清空工作区勾选，避免残留勾选影响下一次单文件操作。
	m.wsSelected = nil
	label := fmt.Sprintf("（%d 个任务）", len(b.Items))
	if name := strings.TrimSpace(plan.Name); name != "" {
		label = fmt.Sprintf("「%s」（%d 个任务）", name, len(b.Items))
	}
	if start {
		busy := m.running || m.pausedBatch != ""
		if err := m.queue.Start(b.ID); err != nil {
			m.setStatus("已加入队列" + label + "，开始失败: " + err.Error())
			return nil
		}
		if busy {
			m.setStatus("已加入队列" + label + "，当前任务结束后开始")
		} else {
			m.setStatus("已加入队列" + label + "并开始执行")
		}
		return nil
	}
	m.setStatus("已加入队列" + label + "，在该任务上按 x 开始")
	return nil
}
