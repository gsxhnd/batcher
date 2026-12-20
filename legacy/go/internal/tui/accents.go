package tui

import (
	"image/color"
	"strings"

	"charm.land/lipgloss/v2"
)

// accents.go 放静态视觉强调：渐变文字、品牌徽标、多段色带。
// 这些都在一次渲染里完成，不依赖任何帧循环——空闲与暂停时画面同样成立。

// brandStops 是徽标使用的渐变色标，跟随当前主题的进度色带。
func brandStops() []color.Color {
	return progressStops()
}

// gradientRamp 在 stops 之间插值出 n 级色带。n<=0 返回 nil。
func gradientRamp(n int, stops ...color.Color) []color.Color {
	if n <= 0 {
		return nil
	}
	if len(stops) == 0 {
		return nil
	}
	if len(stops) == 1 {
		ramp := make([]color.Color, n)
		for i := range ramp {
			ramp[i] = stops[0]
		}
		return ramp
	}
	return lipgloss.Blend1D(n, stops...)
}

// gradientText 把文本按列染成多段渐变，每列自带底色，避免嵌套样式把背景冲掉。
// 返回串的显示宽度与输入一致（每列一个字符）。
func gradientText(word, bg string, stops ...color.Color) string {
	runes := []rune(word)
	if len(runes) == 0 {
		return ""
	}
	ramp := gradientRamp(len(runes), stops...)
	bgColor := col(bg)
	var b strings.Builder
	for i, r := range runes {
		b.WriteString(lipgloss.NewStyle().
			Bold(true).
			Foreground(ramp[i]).
			Background(bgColor).
			Render(string(r)))
	}
	return b.String()
}

// brandMark 渲染顶栏应用徽标：青→蓝→紫渐变字，保留原来的胶囊底色与左右内边距。
func brandMark() string {
	word := "batcher" + badgeVersion()
	bg := cBadgeBg
	inner := gradientText(word, bg, brandStops()...)
	pad := lipgloss.NewStyle().Background(col(bg)).Render(" ")
	return pad + inner + pad
}

// progressStops 是进度条填充段的渐变色标：起 → 中 → 末，随明暗主题切换。
func progressStops() []color.Color {
	return []color.Color{
		col(cProgress),
		col(cProgMid),
		col(cProgHi),
	}
}
