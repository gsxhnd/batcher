// Package tui 是 batcher 的交互式终端界面，基于 bubbletea v2 / bubbles v2 / lipgloss v2 构建，
// 复用 internal/command、internal/task、internal/ffmpeg 等核心包的规划、执行与事件能力，不重复实现业务逻辑。
package tui

import "charm.land/lipgloss/v2"

// 样式统一在 buildStyles 里按当前配色重建：applyTheme 切换明暗时整体刷新。
// 配色取值见 theme.go。
var (
	subtitleStyle     lipgloss.Style
	taskTitleStyle    lipgloss.Style
	titleMarkStyle    lipgloss.Style
	spinnerStyle      lipgloss.Style // 执行中的旋转指示
	selectedStyle     lipgloss.Style
	selectedMark      lipgloss.Style
	selectedRowStyle  lipgloss.Style
	normalStyle       lipgloss.Style
	descStyle         lipgloss.Style
	codeStyle         lipgloss.Style
	labelStyle        lipgloss.Style
	labelFocusedStyle lipgloss.Style
	// labelTrimStyle 与 labelStyle 同色但不带 Width：Width 会把超宽文本折行，
	// 文件面板这类单行渲染只能截断，不能折行。
	labelTrimStyle  lipgloss.Style
	checkedStyle    lipgloss.Style
	uncheckedStyle  lipgloss.Style
	errorStyle      lipgloss.Style
	errorToastStyle lipgloss.Style
	dragSelectStyle lipgloss.Style
	statusStyle     lipgloss.Style
	appBadgeStyle   lipgloss.Style
	headerBarStyle  lipgloss.Style
	stepActiveStyle lipgloss.Style
	stepTodoStyle   lipgloss.Style
	stepOkStyle     lipgloss.Style
	stepErrStyle    lipgloss.Style
	dividerStyle    lipgloss.Style
	gutterStyle     lipgloss.Style
	helpKeyStyle    lipgloss.Style
	helpDescStyle   lipgloss.Style
	helpSepStyle    lipgloss.Style
	footerPadStyle  lipgloss.Style

	sectionTitleStyle   lipgloss.Style
	panelTitleStyle     lipgloss.Style
	panelTitleIdleStyle lipgloss.Style

	logLineInfoStyle    lipgloss.Style
	logLineDoneStyle    lipgloss.Style
	logLineFailedStyle  lipgloss.Style
	logLineDefaultStyle lipgloss.Style

	// cmdPinStyle 执行中置顶完整 CLI 命令的兜底样式（解析失败时整条按它显示）。
	cmdPinStyle lipgloss.Style

	// dimStyle 弹窗打开时压暗主界面的底色。
	dimStyle lipgloss.Style

	// 命令语法着色：按 token 角色分色，取代改造前整条单一暖黄。
	cmdProgStyle   lipgloss.Style
	cmdFlagStyle   lipgloss.Style
	cmdInputStyle  lipgloss.Style
	cmdCodecStyle  lipgloss.Style
	cmdFilterStyle lipgloss.Style
	cmdMetaStyle   lipgloss.Style
	cmdOutputStyle lipgloss.Style

	// 列表里的树形连接线、迷你进度条轨道与状态胶囊。
	treeStyle       lipgloss.Style
	trackStyle      lipgloss.Style
	miniFillStyle   lipgloss.Style
	stateRunStyle   lipgloss.Style
	stateOkStyle    lipgloss.Style
	stateErrStyle   lipgloss.Style
	statePauseStyle lipgloss.Style
	stateIdleStyle  lipgloss.Style

	// 动画用的亮档样式：只在执行脉动与完成闪烁的那几帧换上，文案与宽度都不变。
	stepActivePulseStyle lipgloss.Style
	stepOkFlashStyle     lipgloss.Style
	stateRunPulseStyle   lipgloss.Style
	stateOkFlashStyle    lipgloss.Style

	// 顶栏队列概览。
	overviewStyle    lipgloss.Style
	overviewNumStyle lipgloss.Style

	// 媒体信息面板：概览的键值对齐列、流标题与按类型着色的流名。
	infoKeyStyle    lipgloss.Style
	infoValStyle    lipgloss.Style
	infoIdxStyle    lipgloss.Style
	infoVideoStyle  lipgloss.Style
	infoAudioStyle  lipgloss.Style
	infoSubStyle    lipgloss.Style
	infoAttachStyle lipgloss.Style
)

// buildStyles 按当前配色重建全部样式。包初始化时由 applyTheme 调用一次。
func buildStyles() {
	subtitleStyle = lipgloss.NewStyle().Foreground(col(cTextDim)).Padding(0, 1)
	taskTitleStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi))
	titleMarkStyle = lipgloss.NewStyle().Foreground(col(cAccent)).Bold(true)
	spinnerStyle = lipgloss.NewStyle().Foreground(col(cAccentHi)).Bold(true)
	selectedStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi))
	selectedMark = lipgloss.NewStyle().Foreground(col(cAccent)).Bold(true)
	// selectedRowStyle 铺满侧栏一行的选中底色。只用于整行渲染，避免套在已有颜色上被重置。
	selectedRowStyle = lipgloss.NewStyle().Foreground(col(cInput)).Background(col(cSelectBg)).Bold(true)

	normalStyle = lipgloss.NewStyle().Foreground(col(cText))
	descStyle = lipgloss.NewStyle().Foreground(col(cMuted))
	codeStyle = lipgloss.NewStyle().Foreground(col(cWarn))
	labelStyle = lipgloss.NewStyle().Foreground(col(cLabel)).Width(16)
	labelFocusedStyle = lipgloss.NewStyle().Foreground(col(cAccentHi)).Bold(true).Width(16)
	labelTrimStyle = lipgloss.NewStyle().Foreground(col(cLabel))

	checkedStyle = lipgloss.NewStyle().Foreground(col(cOk)).Bold(true)
	uncheckedStyle = lipgloss.NewStyle().Foreground(col(cMuted))

	errorStyle = lipgloss.NewStyle().Foreground(col(cErr)).Bold(true)
	// errorToastStyle 右上角错误卡片：和面板一样的圆角边框，底色跟顶栏齐，只把字和边框标红。
	errorToastStyle = lipgloss.NewStyle().
		Foreground(col(cErr)).
		Background(col(cHeaderBg)).
		Border(lipgloss.RoundedBorder()).
		BorderForeground(col(cErr)).
		BorderBackground(col(cHeaderBg)).
		Padding(0, 1)

	// dragSelectStyle 鼠标拖选时盖住被选中的格子。
	dragSelectStyle = lipgloss.NewStyle().Foreground(col(cOnColor)).Background(col(cSelectBg))

	statusStyle = lipgloss.NewStyle().Foreground(col(cInfo))
	appBadgeStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cOnColor)).Background(col(cBadgeBg)).Padding(0, 1)
	headerBarStyle = lipgloss.NewStyle().Background(col(cHeaderBg))

	stepActiveStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi)).Background(col(cRunBg))
	stepTodoStyle = lipgloss.NewStyle().Foreground(col(cText)).Background(col(cHeaderBg))
	stepOkStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cStepOk)).Background(col(cOkBg))
	stepErrStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cStepErr)).Background(col(cErrBg))

	dividerStyle = lipgloss.NewStyle().Foreground(col(cBorder))
	gutterStyle = lipgloss.NewStyle().Foreground(col(cBorderDim))
	// 快捷键字母不再铺按键帽底色：cOnColor 是给亮底元素用的反色文字，压在 cKeyBg
	// 这种贴近背景的底色上会糊成一片（明暗两套主题都看不清）。改用主题强调色粗体，
	// 沿用所在面板的底色，既保证对比度又跟随主题切换。
	helpKeyStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi))
	helpDescStyle = lipgloss.NewStyle().Foreground(col(cTextDim))
	helpSepStyle = lipgloss.NewStyle().Foreground(col(cMuted))
	footerPadStyle = lipgloss.NewStyle().Background(col(cHeaderBg))

	sectionTitleStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccent))
	panelTitleStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi))
	panelTitleIdleStyle = lipgloss.NewStyle().Foreground(col(cTextDim))

	logLineInfoStyle = lipgloss.NewStyle().Foreground(col(cAccent))
	logLineDoneStyle = lipgloss.NewStyle().Foreground(col(cOk))
	logLineFailedStyle = lipgloss.NewStyle().Foreground(col(cErr))
	logLineDefaultStyle = lipgloss.NewStyle().Foreground(col(cTextDim))

	cmdPinStyle = lipgloss.NewStyle().Foreground(col(cWarn)).Bold(true)

	// dimStyle 弹窗打开时压暗主界面：前景再压暗一档，让弹窗成为唯一焦点。
	dimStyle = lipgloss.NewStyle().Foreground(col(cBorderDim)).Background(col(cDimBg))

	cmdProgStyle = lipgloss.NewStyle().Foreground(col(cCmdProg))
	cmdFlagStyle = lipgloss.NewStyle().Foreground(col(cCmdFlag))
	cmdInputStyle = lipgloss.NewStyle().Foreground(col(cCmdInput))
	cmdCodecStyle = lipgloss.NewStyle().Foreground(col(cCmdCodec))
	cmdFilterStyle = lipgloss.NewStyle().Foreground(col(cCmdFilter))
	cmdMetaStyle = lipgloss.NewStyle().Foreground(col(cCmdMeta))
	cmdOutputStyle = lipgloss.NewStyle().Foreground(col(cCmdOutput))

	treeStyle = lipgloss.NewStyle().Foreground(col(cTreeLine))
	trackStyle = lipgloss.NewStyle().Foreground(col(cTrackBg))
	miniFillStyle = lipgloss.NewStyle().Foreground(col(cProgress))
	stateRunStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cAccentHi)).Background(col(cRunBg))
	stateOkStyle = lipgloss.NewStyle().Foreground(col(cStepOk)).Background(col(cOkBg))
	stateErrStyle = lipgloss.NewStyle().Foreground(col(cStepErr)).Background(col(cErrBg))
	statePauseStyle = lipgloss.NewStyle().Foreground(col(cWarn)).Background(col(cKeyBg))
	stateIdleStyle = lipgloss.NewStyle().Foreground(col(cPendingFg)).Background(col(cPendingBg))

	stepActivePulseStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cOnColor)).Background(col(cAccent))
	stepOkFlashStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cOnColor)).Background(col(cOk))
	stateRunPulseStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cOnColor)).Background(col(cAccent))
	stateOkFlashStyle = lipgloss.NewStyle().Bold(true).Foreground(col(cOnColor)).Background(col(cOk))

	// 顶栏队列概览：底色跟顶栏齐，否则会在标题栏里露出一段默认底色。
	overviewStyle = lipgloss.NewStyle().Foreground(col(cTextDim)).Background(col(cHeaderBg))
	overviewNumStyle = lipgloss.NewStyle().Foreground(col(cText)).Bold(true).Background(col(cHeaderBg))

	// 媒体信息面板：概览按固定宽度对齐键值，流名按类型着色一眼分清。
	infoKeyStyle = lipgloss.NewStyle().Foreground(col(cLabel)).Width(6)
	infoValStyle = lipgloss.NewStyle().Foreground(col(cText))
	infoIdxStyle = lipgloss.NewStyle().Foreground(col(cTextDim))
	infoVideoStyle = lipgloss.NewStyle().Foreground(col(cAccentHi)).Bold(true)
	infoAudioStyle = lipgloss.NewStyle().Foreground(col(cInfo)).Bold(true)
	infoSubStyle = lipgloss.NewStyle().Foreground(col(cWarn)).Bold(true)
	infoAttachStyle = lipgloss.NewStyle().Foreground(col(cOk)).Bold(true)
}

func init() { applyTheme(themeOcean, true) }
