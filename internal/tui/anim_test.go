package tui

import (
	"strings"
	"testing"

	"charm.land/lipgloss/v2"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// TestSpinnerFrameCycles 帧序列首尾相接，负数索引与越界都安全，且始终单宽。
func TestSpinnerFrameCycles(t *testing.T) {
	n := len(spinnerFrames)
	require.Greater(t, n, 1)
	for i := 0; i < n; i++ {
		assert.Equal(t, spinnerFrames[i], spinnerFrame(i))
		assert.Equal(t, spinnerFrames[i], spinnerFrame(i+n), "应循环")
		assert.Equal(t, spinnerFrames[i], spinnerFrame(i-n), "负数帧也应循环")
		assert.Equal(t, 1, lipgloss.Width(spinnerFrame(i)), "旋转帧必须是单宽字符")
	}
}

// TestAnimTickLifecycle 帧只在真正执行时推进；暂停冻结、恢复续转、结束停止。
func TestAnimTickLifecycle(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.eventing = true
	m.runID = 7

	next, cmd := m.Update(animTickMsg{runID: 7})
	m = next.(model)
	assert.Equal(t, 1, m.frame, "执行中应推进一帧")
	require.NotNil(t, cmd, "执行中应重挂下一帧")

	m.pausedBatch = "batch-1"
	next, cmd = m.Update(animTickMsg{runID: 7})
	m = next.(model)
	assert.Equal(t, 1, m.frame, "暂停时帧冻结")
	require.NotNil(t, cmd, "暂停时仍重挂，恢复后无需重新初始化动画")

	m.pausedBatch = ""
	next, _ = m.Update(animTickMsg{runID: 7})
	m = next.(model)
	assert.Equal(t, 2, m.frame, "恢复后接着转")

	next, cmd = m.Update(animTickMsg{runID: 6})
	m = next.(model)
	assert.Equal(t, 2, m.frame, "旧批次的动画不能推进当前批次")
	assert.Nil(t, cmd)

	m.eventing = false
	next, cmd = m.Update(animTickMsg{runID: 7})
	m = next.(model)
	assert.Equal(t, 2, m.frame)
	assert.Nil(t, cmd, "结束后不再重挂，空闲时零开销")
}

// TestSpinnerKeepsRowWidths 每一帧渲染都保持整页行宽一致，不破坏手绘边框。
func TestSpinnerKeepsRowWidths(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.running = true
	m.eventing = true
	m.runID = 1
	m.total = 0 // 走"正在启动..."分支，进度区带旋转指示

	for frame := 0; frame < len(spinnerFrames); frame++ {
		m.frame = frame
		for i, ln := range strings.Split(m.render(), "\n") {
			assert.Equal(t, m.width, lipgloss.Width(ln), "第 %d 帧第 %d 行宽度不一致", frame, i+1)
		}
	}
}

// TestSpinnerOnlyWhileRunning 执行中出现旋转指示，结束后不残留。
func TestSpinnerOnlyWhileRunning(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.running = true
	m.frame = 0
	assert.Contains(t, m.render(), spinnerFrame(0), "执行中应显示旋转指示")

	m.running = false
	m.frame = 3
	assert.NotContains(t, m.render(), spinnerFrame(3), "结束后不应残留动画")
}

// TestUIAnimOnlyWhenNeeded 界面动画只在弹窗扫光、探测中或完成闪烁时挂起，其余时候自然停止。
func TestUIAnimOnlyWhenNeeded(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()

	assert.Nil(t, m.startUIAnim(), "空闲时不挂界面动画")
	next, cmd := m.Update(uiTickMsg{})
	m = next.(model)
	assert.Nil(t, cmd, "没有动画要跑时不重挂")
	assert.Equal(t, 1, m.uiFrame, "帧照常推进")

	_ = m.openTaskModal()
	require.NotNil(t, m.modal)
	assert.True(t, m.uiTicking, "打开弹窗时挂起扫光")
	assert.Nil(t, m.startUIAnim(), "已经有一帧在路上时不重复挂")

	for i := 0; i <= modalIntroFrames; i++ {
		next, cmd = m.Update(uiTickMsg{})
		m = next.(model)
	}
	assert.False(t, m.modalIntro(), "扫光结束")
	assert.Nil(t, cmd, "扫光结束后没有别的动画要跑")

	m.flash = flashFrames
	assert.NotNil(t, m.startUIAnim(), "批次完成的闪烁要挂起动画")
	m.flash = 0
	m.uiTicking = false
	assert.Nil(t, m.startUIAnim())
}

// TestUIAnimKeepsRowWidths 流光、呼吸与完成闪烁只换颜色或等宽字符，整页行宽不变。
func TestUIAnimKeepsRowWidths(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	m.running = true
	m.eventing = true
	m.total, m.done = 10, 5

	for _, frame := range []int{0, pulseFrames, pulseFrames * 2, shimmerFrames - 1} {
		m.frame = frame
		for i, ln := range strings.Split(m.render(), "\n") {
			assert.Equal(t, m.width, lipgloss.Width(ln), "第 %d 帧第 %d 行宽度不一致", frame, i+1)
		}
	}

	m.running = false
	m.flash = flashFrames
	for i, ln := range strings.Split(m.render(), "\n") {
		assert.Equal(t, m.width, lipgloss.Width(ln), "完成闪烁第 %d 行宽度不一致", i+1)
	}
}

// TestModalIntroKeepsBoxWidth 弹窗打开的高亮边框不改变盒子宽度。
func TestModalIntroKeepsBoxWidth(t *testing.T) {
	isolatePresets(t)
	m := newModel()
	m.width, m.height = 100, 30
	m.resizePanes()
	_ = m.openTaskModal()
	require.NotNil(t, m.modal)

	for age := 0; age <= modalIntroFrames; age++ {
		m.modalAge = age
		lines := strings.Split(m.modalView(), "\n")
		want := lipgloss.Width(lines[0])
		for i, ln := range lines {
			assert.Equal(t, want, lipgloss.Width(ln), "第 %d 帧第 %d 行宽度不一致", age, i+1)
		}
	}
}
