package tui

import (
	"image/color"
	"strings"

	"charm.land/bubbles/v2/progress"
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
)

// themeID 是主题的持久标识，写进数据库 meta 桶；名字改动不影响已保存的选择。
type themeID string

const (
	themeOcean      themeID = "ocean"  // 深海：青蓝紫（默认，沿用原有配色）
	themeAurora     themeID = "aurora" // 极光：青绿松石
	themeEmber      themeID = "ember"  // 余烬：橙红琥珀
	themeNebula     themeID = "nebula" // 星云：紫粉靛蓝
	themeMonochrome themeID = "mono"   // 石墨：中性冷灰
)

// themeSpec 描述一个可选主题。palette 只覆盖强调色，正文/边框/底色沿用当前明暗基底，
// 保证每个主题在深色和浅色终端下都有足够对比度，同时主题之间观感明显不同。
type themeSpec struct {
	id    themeID
	name  string // 中文显示名
	hint  string // 选择列表里的一句话描述
	dark  palette
	light palette
}

// themeByID 查主题定义，未找到返回 false。
func themeByID(id themeID) (themeSpec, bool) {
	for _, spec := range themes {
		if spec.id == id {
			return spec, true
		}
	}
	return themeSpec{}, false
}

// themeIndex 返回主题在列表中的位置，未知主题视为 0。
func themeIndex(id themeID) int {
	for i, spec := range themes {
		if spec.id == id {
			return i
		}
	}
	return 0
}

// themes 是所有可选主题。深海的深色/浅色配色与改造前完全一致，
// 其余主题只改写强调色相关字段，结构色（正文、边框、底色）沿用基底。
var themes = []themeSpec{
	{
		id: themeOcean, name: "深海", hint: "青蓝紫 · 默认",
		dark: palette{}, light: palette{}, // 空覆盖 = 直接用基底
	},
	{
		id: themeAurora, name: "极光", hint: "青绿松石 · 清新",
		dark: palette{
			accent: "#34d399", accentHi: "#6ee7b7", progress: "#2dd4bf", progMid: "#34d399", progHi: "#a3e635",
			label: "#5eead4", info: "#2dd4bf", badgeBg: "#0f766e", selectBg: "#115e59", runBg: "#064e3b",
			okBg: "#064e3b", errBg: "#7f1d1d", ok: "#34d399", stepOk: "#6ee7b7", stepErr: "#fca5a5",
			cmdFlag: "#5eead4", cmdInput: "#7dd3fc", cmdCodec: "#86efac", cmdFilter: "#bef264",
			cmdMeta: "#6ee7b7", cmdOutput: "#5eead4",
		},
		light: palette{
			accent: "#0f766e", accentHi: "#115e59", progress: "#0d9488", progMid: "#059669", progHi: "#65a30d",
			label: "#0f766e", info: "#0f766e", badgeBg: "#0f766e", selectBg: "#0d9488", runBg: "#ccfbf1",
			okBg: "#d1fae5", errBg: "#fee2e2", ok: "#059669", stepOk: "#047857", stepErr: "#dc2626",
			cmdFlag: "#0f766e", cmdInput: "#0369a1", cmdCodec: "#15803d", cmdFilter: "#4d7c0f",
			cmdMeta: "#047857", cmdOutput: "#0f766e",
		},
	},
	{
		id: themeEmber, name: "余烬", hint: "橙红琥珀 · 温暖",
		dark: palette{
			accent: "#fb923c", accentHi: "#fdba74", progress: "#fbbf24", progMid: "#fb923c", progHi: "#f87171",
			label: "#fdba74", info: "#fb923c", badgeBg: "#c2410c", selectBg: "#9a3412", runBg: "#7c2d12",
			okBg: "#3f6212", errBg: "#7f1d1d", ok: "#a3e635", stepOk: "#bef264", stepErr: "#fca5a5",
			cmdFlag: "#fdba74", cmdInput: "#fcd34d", cmdCodec: "#fca5a5", cmdFilter: "#f0abfc",
			cmdMeta: "#bef264", cmdOutput: "#fdba74",
		},
		light: palette{
			accent: "#c2410c", accentHi: "#9a3412", progress: "#ea580c", progMid: "#dc2626", progHi: "#c026d3",
			label: "#c2410c", info: "#c2410c", badgeBg: "#c2410c", selectBg: "#dc2626", runBg: "#ffedd5",
			okBg: "#ecfccb", errBg: "#fee2e2", ok: "#4d7c0f", stepOk: "#3f6212", stepErr: "#b91c1c",
			cmdFlag: "#9a3412", cmdInput: "#b45309", cmdCodec: "#b91c1c", cmdFilter: "#a21caf",
			cmdMeta: "#4d7c0f", cmdOutput: "#9a3412",
		},
	},
	{
		id: themeNebula, name: "星云", hint: "紫粉靛蓝 · 梦幻",
		dark: palette{
			accent: "#c084fc", accentHi: "#d8b4fe", progress: "#a78bfa", progMid: "#e879f9", progHi: "#f472b6",
			label: "#d8b4fe", info: "#c084fc", badgeBg: "#7e22ce", selectBg: "#6b21a8", runBg: "#581c87",
			okBg: "#14532d", errBg: "#831843", ok: "#f0abfc", stepOk: "#f5d0fe", stepErr: "#fda4af",
			cmdFlag: "#d8b4fe", cmdInput: "#a5b4fc", cmdCodec: "#f9a8d4", cmdFilter: "#f0abfc",
			cmdMeta: "#86efac", cmdOutput: "#f0abfc",
		},
		light: palette{
			accent: "#7e22ce", accentHi: "#6b21a8", progress: "#9333ea", progMid: "#c026d3", progHi: "#db2777",
			label: "#7e22ce", info: "#7e22ce", badgeBg: "#7e22ce", selectBg: "#9333ea", runBg: "#f3e8ff",
			okBg: "#dcfce7", errBg: "#fce7f3", ok: "#15803d", stepOk: "#166534", stepErr: "#be185d",
			cmdFlag: "#6b21a8", cmdInput: "#4338ca", cmdCodec: "#be185d", cmdFilter: "#a21caf",
			cmdMeta: "#15803d", cmdOutput: "#7e22ce",
		},
	},
	{
		id: themeMonochrome, name: "石墨", hint: "中性冷灰 · 克制",
		dark: palette{
			accent: "#cbd5e1", accentHi: "#f1f5f9", progress: "#94a3b8", progMid: "#cbd5e1", progHi: "#f1f5f9",
			label: "#e2e8f0", info: "#cbd5e1", badgeBg: "#475569", selectBg: "#334155", runBg: "#1e293b",
			okBg: "#334155", errBg: "#3f3f46", ok: "#e2e8f0", stepOk: "#f1f5f9", stepErr: "#fca5a5",
			cmdFlag: "#e2e8f0", cmdInput: "#cbd5e1", cmdCodec: "#f1f5f9", cmdFilter: "#94a3b8",
			cmdMeta: "#cbd5e1", cmdOutput: "#f1f5f9",
		},
		light: palette{
			accent: "#334155", accentHi: "#1e293b", progress: "#475569", progMid: "#64748b", progHi: "#94a3b8",
			label: "#334155", info: "#334155", badgeBg: "#334155", selectBg: "#475569", runBg: "#e2e8f0",
			okBg: "#f1f5f9", errBg: "#fee2e2", ok: "#334155", stepOk: "#1e293b", stepErr: "#b91c1c",
			cmdFlag: "#334155", cmdInput: "#475569", cmdCodec: "#1e293b", cmdFilter: "#64748b",
			cmdMeta: "#475569", cmdOutput: "#1e293b",
		},
	},
}

// palette 是一整套界面配色。深色终端与浅色终端各一份基底，
// 主题在基底上覆盖强调色，得到最终配色。
type palette struct {
	accent      string // 焦点边框、链接
	accentHi    string // 选中文字
	progress    string // 进度条渐变起点
	progMid     string // 进度条渐变中段
	progHi      string // 进度条渐变末段
	text        string // 正文
	textDim     string // 次要正文
	muted       string // 说明文字
	border      string // 面板边框
	borderDim   string // 失焦面板边框
	dimBg       string // 弹窗打开时压暗主界面
	input       string // 输入框正文
	onColor     string // 有底色元素上的文字
	placeholder string // 输入框占位
	label       string // 表单标签
	stepOk      string // 成功状态文字
	stepErr     string // 失败状态文字
	ok          string // 成功标记
	err         string // 错误标记
	warn        string // 警告
	info        string // 进行中
	headerBg    string // 顶栏与底栏底色
	selectBg    string // 列表选中行底色
	keyBg       string // 按键帽底色
	badgeBg     string // 应用徽标底色
	okBg        string // 成功胶囊底色
	errBg       string // 失败胶囊底色
	runBg       string // 进行中胶囊底色

	// 命令语法着色：ffmpeg 命令按 token 角色分色。
	cmdProg   string // 程序名
	cmdFlag   string // 选项名
	cmdInput  string // 输入路径
	cmdCodec  string // 编码器与取值
	cmdFilter string // 滤镜与字符集
	cmdMeta   string // 元数据与附件
	cmdOutput string // 输出路径

	// 列表状态胶囊与树形连接线。
	treeLine  string // 树形连接线
	trackBg   string // 迷你进度条轨道
	pendingBg string // 等待态胶囊底色
	pendingFg string // 等待态胶囊文字
}

// darkPalette 是深色终端的基底配色：深蓝灰底 + 青/蓝/紫强调色，红绿黄保留语义。
// 用 hex 真彩表达，Bubble Tea 渲染器会按终端能力自动降级到 256/16 色。
var darkPalette = palette{
	accent:      "#56b6c2", // 青：焦点边框、分区标题
	accentHi:    "#7fd8e4", // 亮青：选中文字
	progress:    "#38bdf8", // 天蓝：进度条渐变起点
	progMid:     "#818cf8", // 靛蓝：进度条渐变中段
	progHi:      "#c084fc", // 紫：进度条渐变末段
	text:        "#cbd5e1", // 正文
	textDim:     "#94a3b8", // 次要正文
	muted:       "#64748b", // 说明文字
	border:      "#334155", // 面板边框
	borderDim:   "#1e293b", // 失焦面板边框
	dimBg:       "#0b1120", // 弹窗压暗底
	input:       "#e2e8f0", // 输入框正文
	onColor:     "#0b1120", // 有底色元素上的文字
	placeholder: "#64748b",
	label:       "#7dd3fc", // 表单标签
	stepOk:      "#4ade80",
	stepErr:     "#f87171",
	ok:          "#34d399",
	err:         "#f87171",
	warn:        "#fbbf24",
	info:        "#38bdf8",
	headerBg:    "#111c2f", // 顶栏与底栏底色
	selectBg:    "#1d4ed8", // 列表选中行底色
	keyBg:       "#334155", // 按键帽底色
	badgeBg:     "#2563eb", // 应用徽标底色
	okBg:        "#14532d", // 成功胶囊底色
	errBg:       "#7f1d1d", // 失败胶囊底色
	runBg:       "#1e3a8a", // 进行中胶囊底色

	cmdProg:   "#94a3b8", // 程序名
	cmdFlag:   "#67e8f9", // 选项名
	cmdInput:  "#7dd3fc", // 输入路径
	cmdCodec:  "#c4b5fd", // 编码器
	cmdFilter: "#f0abfc", // 滤镜
	cmdMeta:   "#86efac", // 元数据
	cmdOutput: "#6ee7b7", // 输出路径

	treeLine:  "#334155",
	trackBg:   "#1e293b",
	pendingBg: "#1e293b",
	pendingFg: "#94a3b8",
}

// lightPalette 是浅色终端的基底配色：正文压暗、底色提亮，避免浅底浅字。
var lightPalette = palette{
	accent:      "#0e7490", // 青：焦点边框、分区标题
	accentHi:    "#155e75", // 深青：选中文字
	progress:    "#0284c7", // 蓝：进度条渐变起点
	progMid:     "#6d28d9", // 紫蓝：进度条渐变中段
	progHi:      "#a21caf", // 洋红：进度条渐变末段
	text:        "#1e293b", // 正文
	textDim:     "#475569", // 次要正文
	muted:       "#64748b", // 说明文字
	border:      "#cbd5e1", // 面板边框
	borderDim:   "#e2e8f0", // 失焦面板边框
	dimBg:       "#f1f5f9", // 弹窗压暗底
	input:       "#0f172a", // 输入框正文
	onColor:     "#f8fafc", // 有底色元素上的文字
	placeholder: "#94a3b8",
	label:       "#0e7490",
	stepOk:      "#15803d",
	stepErr:     "#dc2626",
	ok:          "#059669",
	err:         "#dc2626",
	warn:        "#b45309",
	info:        "#0369a1",
	headerBg:    "#f1f5f9", // 顶栏与底栏底色
	selectBg:    "#2563eb", // 列表选中行底色
	keyBg:       "#e2e8f0", // 按键帽底色
	badgeBg:     "#1d4ed8", // 应用徽标底色
	okBg:        "#dcfce7", // 成功胶囊底色
	errBg:       "#fee2e2", // 失败胶囊底色
	runBg:       "#dbeafe", // 进行中胶囊底色

	cmdProg:   "#475569",
	cmdFlag:   "#0e7490",
	cmdInput:  "#0369a1",
	cmdCodec:  "#7c3aed",
	cmdFilter: "#a21caf",
	cmdMeta:   "#15803d",
	cmdOutput: "#047857",

	treeLine:  "#cbd5e1",
	trackBg:   "#e2e8f0",
	pendingBg: "#e2e8f0",
	pendingFg: "#475569",
}

// 当前生效的配色。渲染代码直接读这些变量，applyTheme 负责整体替换。
var (
	cAccent      string
	cAccentHi    string
	cProgress    string
	cProgMid     string
	cProgHi      string
	cText        string
	cTextDim     string
	cMuted       string
	cBorder      string
	cBorderDim   string
	cDimBg       string
	cInput       string
	cOnColor     string
	cPlaceholder string
	cLabel       string
	cStepOk      string
	cStepErr     string
	cOk          string
	cErr         string
	cWarn        string
	cInfo        string
	cHeaderBg    string
	cSelectBg    string
	cKeyBg       string
	cBadgeBg     string
	cOkBg        string
	cErrBg       string
	cRunBg       string

	cCmdProg   string
	cCmdFlag   string
	cCmdInput  string
	cCmdCodec  string
	cCmdFilter string
	cCmdMeta   string
	cCmdOutput string

	cTreeLine  string
	cTrackBg   string
	cPendingBg string
	cPendingFg string
)

// currentTheme 是用户选中的主题；themeDark 记录当前是否按深色渲染。
var (
	currentTheme = themeOcean
	themeDark    = true
)

// overlayPalette 把主题的强调色覆盖到明暗基底上。空字符串表示沿用基底，
// 这样主题只需声明自己想改的几项，正文/边框/底色始终跟着终端背景走。
// 可覆盖的字段集中列在下面一张表里，新增可换色字段时只改这一处。
func overlayPalette(base, over palette) palette {
	for _, f := range []struct{ dst, src *string }{
		{&base.accent, &over.accent},
		{&base.accentHi, &over.accentHi},
		{&base.progress, &over.progress},
		{&base.progMid, &over.progMid},
		{&base.progHi, &over.progHi},
		{&base.label, &over.label},
		{&base.info, &over.info},
		{&base.ok, &over.ok},
		{&base.err, &over.err},
		{&base.warn, &over.warn},
		{&base.stepOk, &over.stepOk},
		{&base.stepErr, &over.stepErr},
		{&base.badgeBg, &over.badgeBg},
		{&base.okBg, &over.okBg},
		{&base.errBg, &over.errBg},
		{&base.runBg, &over.runBg},
		{&base.selectBg, &over.selectBg},
		{&base.cmdProg, &over.cmdProg},
		{&base.cmdFlag, &over.cmdFlag},
		{&base.cmdInput, &over.cmdInput},
		{&base.cmdCodec, &over.cmdCodec},
		{&base.cmdFilter, &over.cmdFilter},
		{&base.cmdMeta, &over.cmdMeta},
		{&base.cmdOutput, &over.cmdOutput},
	} {
		if *f.src != "" {
			*f.dst = *f.src
		}
	}
	return base
}

// paletteFor 按主题与终端背景算出最终配色，不改全局状态。
func paletteFor(id themeID, isDark bool) palette {
	spec, _ := themeByID(id)
	base, over := lightPalette, spec.light
	if isDark {
		base, over = darkPalette, spec.dark
	}
	return overlayPalette(base, over)
}

// applyTheme 应用指定主题，并重建全部样式。
// 与 applyBackground 分离：终端背景变化只改明暗，主题切换改整套强调色。
func applyTheme(id themeID, isDark bool) {
	themeDark = isDark
	if _, ok := themeByID(id); ok {
		currentTheme = id
	}
	p := paletteFor(id, isDark)
	cAccent, cAccentHi, cProgress = p.accent, p.accentHi, p.progress
	cProgMid, cProgHi = p.progMid, p.progHi
	cText, cTextDim, cMuted = p.text, p.textDim, p.muted
	cBorder, cBorderDim, cDimBg = p.border, p.borderDim, p.dimBg
	cInput, cOnColor, cPlaceholder = p.input, p.onColor, p.placeholder
	cLabel, cStepOk, cStepErr = p.label, p.stepOk, p.stepErr
	cOk, cErr, cWarn, cInfo = p.ok, p.err, p.warn, p.info
	cHeaderBg, cSelectBg, cKeyBg = p.headerBg, p.selectBg, p.keyBg
	cBadgeBg, cOkBg, cErrBg, cRunBg = p.badgeBg, p.okBg, p.errBg, p.runBg

	cCmdProg, cCmdFlag, cCmdInput = p.cmdProg, p.cmdFlag, p.cmdInput
	cCmdCodec, cCmdFilter, cCmdMeta, cCmdOutput = p.cmdCodec, p.cmdFilter, p.cmdMeta, p.cmdOutput

	cTreeLine, cTrackBg, cPendingBg, cPendingFg = p.treeLine, p.trackBg, p.pendingBg, p.pendingFg

	buildStyles()
}

// col 把一个颜色字符串包成 lipgloss 颜色。
func col(s string) color.Color { return lipgloss.Color(s) }

// ---------- 组件随主题刷新 ----------

// newProgressBar 按当前配色建一条进度条。
func newProgressBar() progress.Model {
	bar := progress.New(
		progress.WithColors(progressStops()...),
		progress.WithScaled(true),
	)
	bar.EmptyColor = col(cKeyBg)
	bar.PercentageStyle = lipgloss.NewStyle().Foreground(col(cAccentHi)).Bold(true)
	return bar
}

// applyBackground 按终端背景明暗切换整套配色，并刷新已经建好的组件样式。
// 包级样式由 applyTheme 重建；进度条和输入框是按颜色快照建的，需要单独换一遍。
// 主题选择保持不变，只调整明暗基底。
func (m *model) applyBackground(isDark bool) {
	if isDark == themeDark {
		return
	}
	applyTheme(currentTheme, isDark)
	m.refreshThemeComponents()
}

// refreshThemeComponents 在主题或明暗变化后刷新按颜色快照建好的组件。
func (m *model) refreshThemeComponents() {
	width := m.bar.Width()
	m.bar = newProgressBar()
	if width > 0 {
		m.bar.SetWidth(width)
	}
	m.refreshFieldStyles()
}

// previewTheme 只切换内存中的主题并重建样式，不落库。选择器用 ↑/↓ 实时预览。
func (m *model) previewTheme(id themeID) {
	if _, ok := themeByID(id); !ok {
		return
	}
	applyTheme(id, themeDark)
	m.refreshThemeComponents()
}

// commitTheme 把当前主题写回数据库，让下次启动沿用选择。
func (m *model) commitTheme() {
	if m.db != nil {
		if err := m.db.SetTheme(string(currentTheme)); err != nil {
			m.setStatus("× 保存主题失败: " + err.Error())
			return
		}
	}
	if spec, ok := themeByID(currentTheme); ok {
		m.setStatus("已切换主题：" + spec.name)
	}
}

// refreshFieldStyles 让当前打开的弹窗（含入队确认背后保存的表单）用上新配色。
func (m *model) refreshFieldStyles() {
	for _, md := range []*modal{m.modal, m.modalTaskForm()} {
		if md == nil {
			continue
		}
		for i := range md.fields {
			md.fields[i].input.SetStyles(fieldInputStyles())
		}
	}
}

// ---------- 主题选择弹窗 ----------

// openThemeModal 打开主题选择器。打开前的主题先记下，esc 取消时还原，
// 上下键移动光标只预览不落库，enter 才保存。
func (m *model) openThemeModal() {
	m.themeBefore = currentTheme
	m.themeCursor = themeIndex(currentTheme)
	m.showModal(&modal{kind: modalTheme, title: "主题", focus: m.themeCursor})
}

// updateThemeList 处理主题选择器按键：上下键实时预览，enter 保存，esc 还原。
func (m *model) updateThemeList(key string) tea.Cmd {
	n := len(themes)
	switch key {
	case "esc":
		if m.themeBefore != currentTheme {
			m.previewTheme(m.themeBefore)
		}
		m.modal = nil
		return nil
	case "up", "k":
		if n > 0 {
			m.themeCursor = (m.themeCursor - 1 + n) % n
			m.previewTheme(themes[m.themeCursor].id)
		}
	case "down", "j":
		if n > 0 {
			m.themeCursor = (m.themeCursor + 1) % n
			m.previewTheme(themes[m.themeCursor].id)
		}
	case "enter", "ctrl+s":
		m.commitTheme()
		m.modal = nil
		return nil
	}
	if m.modal != nil && m.modal.kind == modalTheme {
		m.modal.focus = m.themeCursor
	}
	return nil
}

// themeListContent 渲染主题列表：光标、选中标记、名称、说明与当前主题的配色预览块。
func (m model) themeListContent() string {
	cur := clamp(m.themeCursor, 0, len(themes)-1)
	rows := make([]string, 0, len(themes))
	for i, spec := range themes {
		mark := "  "
		if i == cur {
			mark = "▸ "
		}
		label := spec.name
		if spec.id == currentTheme {
			label += "  " + checkedStyle.Render("● 使用中")
		}
		row := mark + label + "  " + descStyle.Render(spec.hint)
		if i == cur {
			row = selectedStyle.Render(row)
		}
		rows = append(rows, row)
	}
	var b strings.Builder
	for _, line := range windowRows(rows, cur, len(rows)) {
		b.WriteString(line + "\n")
	}
	b.WriteString("\n  " + descStyle.Render("配色预览：") + " " + themeSwatches() + "\n")
	b.WriteString("  " + descStyle.Render("↑/↓ 切换预览 · enter 保存 · esc 还原") + "\n")
	return b.String()
}

// themeSwatches 用当前主题的色带渲染一排色块，直观展示强调色、进度色与状态色。
func themeSwatches() string {
	colors := []string{cAccent, cProgress, cProgMid, cProgHi, cBadgeBg, cOk, cWarn, cErr}
	var b strings.Builder
	for _, c := range colors {
		b.WriteString(lipgloss.NewStyle().Background(col(c)).Render("  "))
	}
	return b.String()
}
