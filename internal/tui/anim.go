package tui

import (
	"image/color"
	"math"
	"strings"
	"time"

	"charm.land/bubbles/v2/progress"
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
)

// anim.go 放执行期间的轻量动画：旋转指示器（spinner）。
//
// 动画刻意只由 animTickMsg 驱动，并按 runID 隔离。这样：
//   - 空闲与暂停（帧冻结）时不会自己改变画面，行宽与静态渲染完全一致；
//   - 测试直接调用 render/progressBlock 时不经 Update，画面是确定的，
//     不会让"结束后耗时停住"这类断言偶发失败；
//   - 批次结束（eventing=false）后 tick 自然停止，不留下后台定时器。

// spinnerFrames 是 braille 点阵旋转帧。每帧都是单宽字符，
// 不会改变列表行、顶栏或进度区的列数。
var spinnerFrames = []string{"⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"}

// spinnerFrame 返回第 frame 帧的旋转字符，frame 为负也安全。
func spinnerFrame(frame int) string {
	n := len(spinnerFrames)
	if n == 0 {
		return ""
	}
	i := frame % n
	if i < 0 {
		i += n
	}
	return spinnerFrames[i]
}

// spinnerText 返回带样式的旋转指示。执行中的几处提示共用它，
// 保证整屏动画始终同步在同一帧上。
func spinnerText(frame int) string {
	return spinnerStyle.Render(spinnerFrame(frame))
}

// animTickMsg 驱动执行期间的旋转动画。runID 防止旧批次的动画串到新批次。
type animTickMsg struct{ runID int }

// animInterval 是每帧停留时间：10 帧 × 100ms = 每秒转一圈。
const animInterval = 100 * time.Millisecond

// animTickCmd 安排下一帧动画。只有仍在执行的批次会重挂，
// 于是空闲时不产生任何定时器，执行结束也会自然停止。
func animTickCmd(runID int) tea.Cmd {
	return tea.Tick(animInterval, func(time.Time) tea.Msg {
		return animTickMsg{runID: runID}
	})
}

// ---------- 与执行无关的界面动画 ----------

// uiTickMsg 驱动与执行无关的界面动画：弹窗打开的扫光、探测中的旋转指示、
// 批次完成的闪烁。它只在需要时挂起，不需要时自然停止。
type uiTickMsg struct{}

// uiAnimInterval 是界面动画每帧停留时间。
const uiAnimInterval = 90 * time.Millisecond

// modalIntroFrames 是弹窗打开时高亮边框持续的帧数。
const modalIntroFrames = 6

// flashFrames 是批次完成后状态胶囊闪烁的帧数。
const flashFrames = 14

// pulseFrames 是呼吸类动画每档停留的帧数。
const pulseFrames = 5

// shimmerFrames 是进度条流光扫完一遍的帧数。
const shimmerFrames = 24

// shimmerBand 是流光高亮带的宽度（按整条进度条的比例）。
const shimmerBand = 0.22

func uiTickCmd() tea.Cmd {
	return tea.Tick(uiAnimInterval, func(time.Time) tea.Msg { return uiTickMsg{} })
}

// animatingRun 报告当前画面是否处在执行动画里：执行中且没有暂停。
// 暂停时一切脉动与流光都停住，静态渲染与平时完全一致。
func (m model) animatingRun() bool { return m.running && m.pausedBatch == "" }

// pulseOn 报告当前是否处在呼吸动画的亮档。
func (m model) pulseOn() bool {
	return m.animatingRun() && (m.frame/pulseFrames)%2 == 1
}

// flashOn 报告当前是否处在完成闪烁的亮帧。
func (m model) flashOn() bool { return m.flash > 0 && (m.flash/2)%2 == 1 }

// modalIntro 报告当前弹窗是否还在打开后的高亮扫光里。
func (m model) modalIntro() bool { return m.modal != nil && m.modalAge < modalIntroFrames }

// needUIAnim 报告是否还有界面动画要跑：弹窗扫光、探测中、或者完成闪烁没结束。
func (m model) needUIAnim() bool {
	if m.flash > 0 {
		return true
	}
	if m.modal == nil {
		return false
	}
	return m.modalIntro() || m.modal.animating()
}

// startUIAnim 在需要时挂起下一帧界面动画；已经有一帧在路上就不再重复挂。
func (m *model) startUIAnim() tea.Cmd {
	if m.uiTicking || !m.needUIAnim() {
		return nil
	}
	m.uiTicking = true
	return uiTickCmd()
}

// barView 渲染进度条。执行中时在已填充段上移动一条高亮带（流光），
// 其余时候与静态进度条完全一致。
func (m model) barView(ratio float64) string {
	if !m.animatingRun() {
		return m.bar.ViewAs(ratio)
	}
	ramp := lipgloss.Blend1D(8, col(cProgress), col(cAccentHi))
	phase := float64(m.frame%shimmerFrames) / shimmerFrames
	bar := progress.New(
		progress.WithColorFunc(func(total, current float64) color.Color {
			// 高亮带从进度条起点扫到已填充段的末端之外，再折回起点。
			center := phase*(total+shimmerBand) - shimmerBand/2
			d := math.Abs(current-center) / shimmerBand
			if d >= 1 {
				return ramp[0]
			}
			return ramp[int((1-d)*float64(len(ramp)-1))]
		}),
		progress.WithScaled(true),
	)
	bar.SetWidth(m.bar.Width())
	bar.Full, bar.Empty = m.bar.Full, m.bar.Empty
	bar.EmptyColor = m.bar.EmptyColor
	bar.ShowPercentage = m.bar.ShowPercentage
	bar.PercentFormat = m.bar.PercentFormat
	bar.PercentageStyle = m.bar.PercentageStyle
	return bar.ViewAs(ratio)
}

// miniBarView 渲染列表里的迷你进度条。执行中时末端一格在 █ 与 ▓ 之间闪动，
// 字符数不变，行宽不受影响。
func (m model) miniBarView(filled, width int) (plain, styled string) {
	if !m.animatingRun() || filled <= 0 || filled >= width {
		return miniBar(filled, width)
	}
	head := "█"
	if (m.frame/pulseFrames)%2 == 1 {
		head = "▓"
	}
	fill := strings.Repeat("█", filled-1) + head
	rest := strings.Repeat("░", width-filled)
	return fill + rest, miniFillStyle.Render(fill) + trackStyle.Render(rest)
}
