package tui

import (
	"context"
	"fmt"
	"math"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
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
	seq := m.probeSeq.begin()
	anim := m.showModal(&modal{kind: modalProbe, title: "媒体信息", probePath: path, probing: true})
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
	if md == nil || md.kind != modalProbe || m.probeSeq.stale(msg.seq) {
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

	b.WriteString("\n")
	for _, ln := range mediaInfoLines(*md.media) {
		b.WriteString(ln + "\n")
	}
	return b.String()
}

// mediaInfoLines 把探测结果排成两块：键值对齐的概览，以及树形连接线的逐条流。
// 每条流先一行类型着色的标题（序号/类型/编码/档位），再一到两行细节。
// 弹窗与主窗口右栏共用。
func mediaInfoLines(info ffmpeg.MediaInfo) []string {
	out := []string{"  " + sectionTitleStyle.Render("概览")}
	for _, kv := range mediaOverviewRows(info) {
		out = append(out, "  "+infoKeyStyle.Render(kv[0])+infoValStyle.Render(kv[1]))
	}

	out = append(out, "")
	head := fmt.Sprintf("流清单（共 %d 条）", len(info.Streams))
	if counts := streamKindCounts(info.Streams); counts != "" {
		head += "  " + counts
	}
	out = append(out, "  "+sectionTitleStyle.Render(head))
	for i, s := range info.Streams {
		conn, cont := "├ ", "│ "
		if i == len(info.Streams)-1 {
			conn, cont = "└ ", "  "
		}
		out = append(out, "  "+treeStyle.Render(conn)+streamHeadLine(s))
		for _, row := range streamBodyLines(s) {
			out = append(out, "  "+treeStyle.Render(cont)+"  "+row)
		}
	}
	return out
}

// mediaOverviewRows 是概览区的键值行：容器、时长、大小、码率，跳过没有的项。
func mediaOverviewRows(info ffmpeg.MediaInfo) [][2]string {
	var rows [][2]string
	if info.Format != "" {
		rows = append(rows, [2]string{"容器", info.Format})
	}
	if info.Duration > 0 {
		rows = append(rows, [2]string{"时长", formatClock(info.Duration, info.Duration >= time.Hour)})
	}
	if info.Size > 0 {
		rows = append(rows, [2]string{"大小", humanSize(info.Size)})
	}
	if info.BitRate > 0 {
		rows = append(rows, [2]string{"码率", humanBitrate(info.BitRate)})
	}
	return rows
}

// streamKindCounts 把流按类型数成一句概览，如「1 视频 · 2 音频」。
func streamKindCounts(streams []ffmpeg.StreamInfo) string {
	order := []ffmpeg.StreamKind{ffmpeg.StreamVideo, ffmpeg.StreamAudio, ffmpeg.StreamSubtitle, ffmpeg.StreamAttachment}
	counts := make(map[ffmpeg.StreamKind]int, len(order))
	other := 0
	for _, s := range streams {
		switch s.Kind {
		case ffmpeg.StreamVideo, ffmpeg.StreamAudio, ffmpeg.StreamSubtitle, ffmpeg.StreamAttachment:
			counts[s.Kind]++
		default:
			other++
		}
	}
	var parts []string
	for _, k := range order {
		if n := counts[k]; n > 0 {
			parts = append(parts, fmt.Sprintf("%d %s", n, streamKindLabel(k)))
		}
	}
	if other > 0 {
		parts = append(parts, fmt.Sprintf("%d 其他", other))
	}
	return strings.Join(parts, " · ")
}

// streamKindStyle 是流类型的着色：视频/音频/字幕/附件各一色，标题行一眼分清。
func streamKindStyle(kind ffmpeg.StreamKind) lipgloss.Style {
	switch kind {
	case ffmpeg.StreamVideo:
		return infoVideoStyle
	case ffmpeg.StreamAudio:
		return infoAudioStyle
	case ffmpeg.StreamSubtitle:
		return infoSubStyle
	case ffmpeg.StreamAttachment:
		return infoAttachStyle
	default:
		return descStyle
	}
}

// streamHeadLine 是一条流的标题行：序号 + 着色类型 + 编码 + 编码档位。
func streamHeadLine(s ffmpeg.StreamInfo) string {
	head := infoIdxStyle.Render(fmt.Sprintf("#%-2d", s.Index)) + " " +
		streamKindStyle(s.Kind).Render(streamKindLabel(s.Kind))
	if s.Codec != "" {
		head += " " + codeStyle.Render(s.Codec)
	}
	if s.Profile != "" {
		head += " " + descStyle.Render(s.Profile)
	}
	return head
}

// streamBodyLines 是一条流的细节：先规格（分辨率/帧率、声道/采样），再码率与标签。
func streamBodyLines(s ffmpeg.StreamInfo) []string {
	var rows []string
	if spec := streamSpecLine(s); spec != "" {
		rows = append(rows, infoValStyle.Render(spec))
	}
	var meta []string
	if s.BitRate > 0 {
		meta = append(meta, humanBitrate(s.BitRate))
	}
	if s.Language != "" {
		meta = append(meta, s.Language)
	}
	if s.Title != "" {
		meta = append(meta, "「"+s.Title+"」")
	}
	if s.Default {
		meta = append(meta, "默认轨")
	}
	if s.Forced {
		meta = append(meta, "强制")
	}
	if len(meta) > 0 {
		rows = append(rows, descStyle.Render(strings.Join(meta, " · ")))
	}
	return rows
}

// streamSpecLine 按类型拼规格行：视频给分辨率/帧率/像素/位深，音频给声道/采样，附件给原始文件名。
func streamSpecLine(s ffmpeg.StreamInfo) string {
	var parts []string
	switch s.Kind {
	case ffmpeg.StreamVideo:
		if s.Width > 0 && s.Height > 0 {
			parts = append(parts, fmt.Sprintf("%dx%d", s.Width, s.Height))
		}
		if v := formatFrameRate(s.FrameRate); v != "" {
			parts = append(parts, v)
		}
		if s.PixelFormat != "" {
			parts = append(parts, s.PixelFormat)
		}
		if s.BitDepth > 0 {
			parts = append(parts, fmt.Sprintf("%d bit", s.BitDepth))
		}
	case ffmpeg.StreamAudio:
		if s.Channels > 0 {
			ch := fmt.Sprintf("%d 声道", s.Channels)
			if s.ChannelLayout != "" {
				ch += " " + s.ChannelLayout
			}
			parts = append(parts, ch)
		}
		if s.SampleRate > 0 {
			parts = append(parts, fmt.Sprintf("%d Hz", s.SampleRate))
		}
		if s.SampleFormat != "" {
			parts = append(parts, s.SampleFormat)
		}
	case ffmpeg.StreamAttachment:
		if s.FileName != "" {
			parts = append(parts, s.FileName)
		}
	}
	return strings.Join(parts, " · ")
}

// formatFrameRate 把帧率写成「24 fps」或「23.976 fps」。
func formatFrameRate(fps float64) string {
	if fps <= 0 {
		return ""
	}
	if r := math.Round(fps); math.Abs(fps-r) < 0.001 {
		return fmt.Sprintf("%.0f fps", r)
	}
	return fmt.Sprintf("%.3f fps", fps)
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
