package tui

// preset_modal.go 是转码预设管理弹窗：列表、新建/复制/编辑/删除与排序。
// 预设本身存取在 internal/presets，这里只做界面与按键。

import (
	"fmt"
	"strings"

	tea "charm.land/bubbletea/v2"
	"github.com/gsxhnd/batcher/internal/presets"
)

func (m model) presetManageCount() int {
	return len(m.presets)
}

// listedPreset 是预设管理列表里的当前项。列表里的每一条都存在数据库中，可以编辑和删除。
func (m model) listedPreset() (int, bool) {
	if m.presetCursor >= 0 && m.presetCursor < len(m.presets) {
		return m.presetCursor, true
	}
	return 0, false
}

func (m *model) notePresetList(msg string) {
	m.setStatus(msg)
	if m.modal != nil && m.modal.kind == modalPresetList {
		m.modal.err = msg
	}
}

// openPresetList 打开转码预设管理。列表来自数据库，每一条都可以编辑和删除。
func (m *model) openPresetList() {
	n := m.presetManageCount()
	if n == 0 {
		m.presetCursor = 0
	} else if m.presetCursor < 0 || m.presetCursor >= n {
		m.presetCursor = 0
	}
	m.showModal(&modal{kind: modalPresetList, title: "转码预设", focus: m.presetCursor})
}

func (m *model) updatePresetList(key string) tea.Cmd {
	n := m.presetManageCount()
	if m.modal != nil {
		m.presetCursor = m.modal.focus
	}
	switch key {
	case "esc":
		m.modal = nil
		return nil
	case "up", "k":
		if n > 0 {
			m.presetCursor = (m.presetCursor - 1 + n) % n
		}
		if m.modal != nil {
			m.modal.err = ""
		}
	case "down", "j":
		if n > 0 {
			m.presetCursor = (m.presetCursor + 1) % n
		}
		if m.modal != nil {
			m.modal.err = ""
		}
	case "a", "n":
		return m.openPresetModal(-1, presets.Preset{})
	case "c":
		return m.copyPresetModal()
	case "e", "enter":
		idx, ok := m.listedPreset()
		if !ok {
			m.notePresetList("还没有预设，按 a 从空白新建")
			return nil
		}
		return m.openPresetModal(idx, m.presets[idx])
	case "d":
		idx, ok := m.listedPreset()
		if !ok {
			m.notePresetList("还没有预设，按 a 从空白新建")
			return nil
		}
		name := presetDisplayName(m.presets[idx])
		m.openConfirmModal("删除预设", fmt.Sprintf("删除「%s」？enter 确认，esc 取消", name),
			func(m *model) tea.Cmd { return m.deletePreset(idx) })
		return nil
	case "K", "shift+up":
		if _, ok := m.listedPreset(); !ok {
			m.notePresetList("还没有预设，按 a 从空白新建")
			return nil
		}
		m.movePreset(-1)
	case "J", "shift+down":
		if _, ok := m.listedPreset(); !ok {
			m.notePresetList("还没有预设，按 a 从空白新建")
			return nil
		}
		m.movePreset(1)
	}
	if m.modal != nil && m.modal.kind == modalPresetList {
		m.modal.focus = m.presetCursor
	}
	return nil
}

// copyPresetModal 把当前选中的自定义预设复制成一条新的自定义预设。
func (m *model) copyPresetModal() tea.Cmd {
	idx, ok := m.listedPreset()
	if !ok {
		m.notePresetList("还没有预设，按 a 从空白新建")
		return nil
	}
	p := m.presets[idx]
	return m.openPresetModal(-1, presets.Preset{Name: p.Name, Args: p.Args})
}

func (m model) presetListContent() string {
	n := m.presetManageCount()
	cur := 0
	if m.modal != nil {
		cur = m.modal.focus
	}
	rows := make([]string, 0, n)
	if n == 0 {
		rows = append(rows, "  "+descStyle.Render("还没有预设"))
	}
	for i := 0; i < n; i++ {
		label := presetDisplayName(m.presets[i])
		mark := "  "
		if i == cur {
			mark = "▸ "
		}
		rows = append(rows, mark+label)
	}
	var b strings.Builder
	for _, line := range windowRows(rows, cur, max(m.bodyH()-10, 6)) {
		b.WriteString(line + "\n")
	}
	if cur >= 0 && cur < len(m.presets) {
		b.WriteString("\n  " + codeStyle.Render(m.presets[cur].Args) + "\n")
	}
	if m.modal != nil && m.modal.err != "" {
		notice := m.modal.err
		style := statusStyle
		if isErrorNotice(notice) {
			style = errorStyle
		}
		b.WriteString("  " + style.Render(notice) + "\n")
	}
	b.WriteString("  " + descStyle.Render("a 空白新建 · c 复制当前 · e 编辑 · d 删除 · J/K 排序 · esc 关闭") + "\n")
	return b.String()
}
