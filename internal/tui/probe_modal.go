package tui

import (
	"context"
	"fmt"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
)

// mediaInfoMsg 是媒体信息弹窗里一次 ffprobe 探测的结果。
type mediaInfoMsg struct {
	seq  int
	info ffmpeg.MediaInfo
	err  error
}

// probeFocused 读取光标所在行的源文件的媒体信息。停在主任务行时取第一条子任务的源文件。
func (m *model) probeFocused(row rosterRow) (bool, tea.Cmd) {
	snap, ok := m.batchByID(row.batchID)
	if !ok || snap == nil {
		m.setStatus("× 未找到任务，无法读取媒体信息")
		return true, nil
	}
	path := ""
	for _, it := range snap.Items {
		if it == nil || it.Input == "" {
			continue
		}
		if row.itemID == "" || it.ID == row.itemID {
			path = it.Input
			break
		}
	}
	if path == "" {
		m.setStatus("× 这一行没有可探测的源文件")
		return true, nil
	}
	return true, m.openProbeModal(path)
}

// openProbeModal 打开媒体信息弹窗并开始探测。
func (m *model) openProbeModal(path string) tea.Cmd {
	m.probeSeq++
	seq := m.probeSeq
	anim := m.showModal(&modal{kind: modalProbe, title: "媒体信息", probePath: path, probing: true, seq: seq})
	m.resizeModal()
	parent := m.ctx
	if parent == nil {
		parent = context.Background()
	}
	ctx, cancel := context.WithCancel(parent)
	return tea.Batch(func() tea.Msg {
		defer cancel()
		info, err := ffmpeg.Probe(ctx, path)
		return mediaInfoMsg{seq: seq, info: info, err: err}
	}, anim)
}

// applyMediaInfo 收下探测结果；弹窗已关闭或已经换成另一次探测时直接丢弃。
func (m *model) applyMediaInfo(msg mediaInfoMsg) tea.Cmd {
	md := m.modal
	if md == nil || md.kind != modalProbe || md.seq != msg.seq {
		return nil
	}
	md.probing = false
	if msg.err != nil {
		md.err = msg.err.Error()
		m.resizeModal()
		return nil
	}
	info := msg.info
	md.media = &info
	md.err = ""
	m.resizeModal()
	return nil
}

// updateProbeModal 处理媒体信息弹窗里的按键：esc 关闭，上下键滚动内容。
func (m *model) updateProbeModal(key tea.KeyPressMsg, msg tea.Msg) tea.Cmd {
	switch key.String() {
	case "esc", "enter", "i", "space":
		m.modal = nil
		return nil
	case "up", "k", "down", "j", "pgup", "pgdown", "ctrl+u", "ctrl+d", "home", "end":
		var cmd tea.Cmd
		m.modal.vp, cmd = m.modal.vp.Update(msg)
		return cmd
	}
	return nil
}

// probeContent 是媒体信息弹窗的正文：探测中给旋转指示，成功后给容器概览与逐条流。
func (m model) probeContent() string {
	md := m.modal
	var b strings.Builder
	b.WriteString("  " + descStyle.Render("文件") + "  " + normalStyle.Render(md.probePath) + "\n")
	switch {
	case md.probing:
		b.WriteString("\n  " + spinnerText(m.uiFrame) + " " + statusStyle.Render("正在用 ffprobe 探测…") + "\n")
		return b.String()
	case md.err != "":
		b.WriteString("\n  " + errorStyle.Render("× "+md.err) + "\n")
		return b.String()
	case md.media == nil:
		return b.String()
	}

	info := *md.media
	var overview []string
	if info.Format != "" {
		overview = append(overview, "容器 "+info.Format)
	}
	if info.Duration > 0 {
		overview = append(overview, "时长 "+formatClock(info.Duration, info.Duration >= time.Hour))
	}
	if info.Size > 0 {
		overview = append(overview, "大小 "+humanSize(info.Size))
	}
	if info.BitRate > 0 {
		overview = append(overview, "码率 "+humanBitrate(info.BitRate))
	}
	if len(overview) > 0 {
		b.WriteString("  " + descStyle.Render(strings.Join(overview, " · ")) + "\n")
	}

	b.WriteString("\n  " + sectionTitleStyle.Render(fmt.Sprintf("流清单（共 %d 条）", len(info.Streams))) + "\n")
	for _, s := range info.Streams {
		head := fmt.Sprintf("#%d %s %s", s.Index, streamKindLabel(s.Kind), s.Codec)
		if s.Codec == "" {
			head = fmt.Sprintf("#%d %s", s.Index, streamKindLabel(s.Kind))
		}
		b.WriteString("  " + normalStyle.Render(head) + "\n")
		if detail := streamDetail(s); detail != "" {
			b.WriteString("    " + descStyle.Render(detail) + "\n")
		}
	}
	return b.String()
}

// humanSize 把字节数写成便于阅读的 KB/MB/GB。
func humanSize(n int64) string {
	const unit = 1024
	if n < unit {
		return fmt.Sprintf("%d B", n)
	}
	units := []string{"KB", "MB", "GB", "TB"}
	v := float64(n)
	i := -1
	for v >= unit && i < len(units)-1 {
		v /= unit
		i++
	}
	return fmt.Sprintf("%.1f %s", v, units[i])
}

// humanBitrate 把每秒比特数写成 kb/s 或 Mb/s。
func humanBitrate(n int64) string {
	if n >= 1_000_000 {
		return fmt.Sprintf("%.1f Mb/s", float64(n)/1e6)
	}
	return fmt.Sprintf("%d kb/s", n/1000)
}
