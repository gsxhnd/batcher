package tui

import (
	"image/color"

	"charm.land/lipgloss/v2"
)

// palette 是一整套界面配色。深色终端与浅色终端各一份，
// applyTheme 按终端实际背景挑一份写进下面的包级变量。
//
// 深色那份保持原有取值（按 ANSI 256 色索引），界面观感不变；
// 浅色那份把正文压暗、底色提亮，保证对比度。
type palette struct {
	accent      string // 焦点边框、链接
	accentHi    string // 选中文字
	progress    string // 进度条已完成段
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

// darkPalette 是深色终端的配色，与改造前完全一致。
var darkPalette = palette{
	accent:      "73",
	accentHi:    "159",
	progress:    "81",
	text:        "252",
	textDim:     "246",
	muted:       "243",
	border:      "240",
	borderDim:   "237",
	dimBg:       "234",
	input:       "255",
	onColor:     "231",
	placeholder: "241",
	label:       "152",
	stepOk:      "157",
	stepErr:     "224",
	ok:          "114",
	err:         "210",
	warn:        "222",
	info:        "110",
	headerBg:    "236",
	selectBg:    "24",
	keyBg:       "238",
	badgeBg:     "31",
	okBg:        "22",
	errBg:       "52",
	runBg:       "23",

	cmdProg:   "245",
	cmdFlag:   "75",
	cmdInput:  "80",
	cmdCodec:  "180",
	cmdFilter: "141",
	cmdMeta:   "108",
	cmdOutput: "114",

	treeLine:  "239",
	trackBg:   "237",
	pendingBg: "236",
	pendingFg: "246",
}

// lightPalette 是浅色终端的配色：正文压暗、底色提亮，避免浅底浅字。
var lightPalette = palette{
	accent:      "24",
	accentHi:    "18",
	progress:    "31",
	text:        "235",
	textDim:     "241",
	muted:       "244",
	border:      "249",
	borderDim:   "251",
	dimBg:       "253",
	input:       "232",
	onColor:     "231",
	placeholder: "246",
	label:       "24",
	stepOk:      "22",
	stepErr:     "160",
	ok:          "28",
	err:         "160",
	warn:        "130",
	info:        "25",
	headerBg:    "254",
	selectBg:    "153",
	keyBg:       "252",
	badgeBg:     "24",
	okBg:        "194",
	errBg:       "224",
	runBg:       "189",

	cmdProg:   "243",
	cmdFlag:   "25",
	cmdInput:  "30",
	cmdCodec:  "130",
	cmdFilter: "97",
	cmdMeta:   "65",
	cmdOutput: "28",

	treeLine:  "250",
	trackBg:   "248",
	pendingBg: "253",
	pendingFg: "243",
}

// 当前生效的配色。渲染代码直接读这些变量，applyTheme 负责整体替换。
var (
	cAccent      string
	cAccentHi    string
	cProgress    string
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

// themeDark 记录当前是否按深色终端渲染。默认深色，与改造前一致。
var themeDark = true

// applyTheme 按终端背景明暗切换整套配色，并重建所有样式。
// 程序启动时按深色初始化；收到 tea.BackgroundColorMsg 时按实际背景重设。
func applyTheme(isDark bool) {
	themeDark = isDark
	p := darkPalette
	if !isDark {
		p = lightPalette
	}
	cAccent, cAccentHi, cProgress = p.accent, p.accentHi, p.progress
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

// col 把一个 ANSI 256 色索引包成 lipgloss 颜色。
func col(s string) color.Color { return lipgloss.Color(s) }
