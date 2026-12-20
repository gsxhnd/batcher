package tui

import (
	"math"
	"regexp"
	"strconv"
	"strings"
	"testing"

	"github.com/gsxhnd/batcher/internal/store"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// withTheme 在测试后还原主题全局状态，避免污染其他用例。
func withTheme(t *testing.T) {
	t.Helper()
	id, dark := currentTheme, themeDark
	t.Cleanup(func() { applyTheme(id, dark) })
}

// themeTestModel 建一个带临时数据库的 model，供主题落库测试用。
func themeTestModel(t *testing.T) model {
	t.Helper()
	db, err := store.OpenDir(t.TempDir())
	require.NoError(t, err)
	t.Cleanup(func() { _ = db.Close() })
	m := newModel()
	m.db = db
	m.width, m.height = 110, 32
	m.resizePanes()
	return m
}

func TestThemesHaveDistinctIdentity(t *testing.T) {
	withTheme(t)
	require.GreaterOrEqual(t, len(themes), 3)
	seenID := map[themeID]bool{}
	seenAccent := map[string]bool{}
	for _, spec := range themes {
		assert.False(t, seenID[spec.id], "主题 ID 不能重复: %s", spec.id)
		seenID[spec.id] = true
		assert.NotEmpty(t, spec.name)
		// 深海沿用基底，其余主题必须有自己的强调色。
		if spec.id != themeOcean {
			assert.NotEmpty(t, spec.dark.accent, "主题 %s 缺少深色强调色", spec.id)
			assert.NotEmpty(t, spec.light.accent, "主题 %s 缺少浅色强调色", spec.id)
		}
	}
	// 每个主题在深色下算出的强调色应彼此不同。
	for _, spec := range themes {
		p := paletteFor(spec.id, true)
		assert.False(t, seenAccent[p.accent], "主题 %s 的强调色与其他主题相同", spec.id)
		seenAccent[p.accent] = true
	}
}

func TestPaletteForOceanMatchesBase(t *testing.T) {
	withTheme(t)
	assert.Equal(t, darkPalette, paletteFor(themeOcean, true))
	assert.Equal(t, lightPalette, paletteFor(themeOcean, false))
}

func TestPaletteForOnlyOverridesAccents(t *testing.T) {
	withTheme(t)
	base := paletteFor(themeOcean, true)
	other := paletteFor(themeAurora, true)
	// 结构色不随主题变化，保证对比度稳定。
	assert.Equal(t, base.text, other.text)
	assert.Equal(t, base.border, other.border)
	assert.Equal(t, base.headerBg, other.headerBg)
	// 强调色确实变了。
	assert.NotEqual(t, base.accent, other.accent)
	assert.NotEqual(t, base.progress, other.progress)
}

func TestApplyThemeSetsGlobalsAndStyles(t *testing.T) {
	withTheme(t)
	for _, spec := range themes {
		applyTheme(spec.id, true)
		p := paletteFor(spec.id, true)
		assert.Equal(t, spec.id, currentTheme)
		assert.Equal(t, p.accent, cAccent)
		assert.Equal(t, p.badgeBg, cBadgeBg)
		// 徽标渐变跟随进度色带，同样随主题变化。
		stops := brandStops()
		require.Len(t, stops, 3)
	}
}

func TestThemeModalPreviewAndCommit(t *testing.T) {
	withTheme(t)
	applyTheme(themeOcean, true)
	m := themeTestModel(t)

	press(&m, "t")
	require.NotNil(t, m.modal)
	require.Equal(t, modalTheme, m.modal.kind)
	assert.Equal(t, themeOcean, m.themeBefore)
	assert.Equal(t, themeOcean, currentTheme, "打开选择器不应立即改主题")

	// 下移一格：实时预览，但还没落库。
	press(&m, "down")
	assert.Equal(t, themes[1].id, currentTheme)
	assert.NotNil(t, m.modal, "预览时不关闭弹窗")

	// esc 还原到打开前的主题。
	press(&m, "esc")
	assert.Nil(t, m.modal)
	assert.Equal(t, themeOcean, currentTheme, "esc 应还原主题")
}

func TestThemeModalCommitPersists(t *testing.T) {
	withTheme(t)
	applyTheme(themeOcean, true)
	m := themeTestModel(t)

	press(&m, "t")
	press(&m, "down")
	press(&m, "down")
	press(&m, "enter")

	require.Nil(t, m.modal)
	want := themes[2].id
	assert.Equal(t, want, currentTheme)
	saved, err := m.db.Theme()
	require.NoError(t, err)
	assert.Equal(t, string(want), saved)
	assert.Contains(t, m.statusMsg, themes[2].name)
}

func TestThemeModalHoldsQuit(t *testing.T) {
	isolatePresets(t)
	withTheme(t)
	m := newModel()
	press(&m, "t")
	require.NotNil(t, m.modal)
	assert.True(t, m.modalHoldsQuit(), "主题选择器打开时 q 不应退出")
}

func TestHelpShowsThemeShortcut(t *testing.T) {
	withTheme(t)
	assert.Contains(t, helpText(), "t")
	assert.Contains(t, helpText(), "主题切换")
}

// 快捷键字母曾经用 cOnColor 压在 cKeyBg 上：深色主题近黑字配深灰底、
// 浅色主题近白字配浅灰底，两套主题下字母都糊成一片。这里用 WCAG 对比度
// 把「至少 4.5:1」锁死，并禁止键帽再出现独立底色块。
func TestShortcutKeysHaveReadableContrast(t *testing.T) {
	withTheme(t)
	fgRe := regexp.MustCompile(`38;2;(\d+);(\d+);(\d+)`)

	for _, spec := range themes {
		for _, dark := range []bool{true, false} {
			applyTheme(spec.id, dark)
			name := spec.name + "/深色"
			if !dark {
				name = spec.name + "/浅色"
			}
			t.Run(name, func(t *testing.T) {
				rendered := helpKeyStyle.Render("a")
				assert.NotContains(t, rendered, "48;2;", "键帽不应再铺独立底色")
				m := fgRe.FindStringSubmatch(rendered)
				require.Len(t, m, 4, "快捷键字母必须有明确前景色: %q", rendered)
				fg := rgb3(t, m[1], m[2], m[3])
				bg := hexRGB(t, cHeaderBg)
				assert.GreaterOrEqual(t, contrastRatio(fg, bg), 4.5,
					"快捷键字母与底栏底色对比度不足: fg=%s bg=%s", rendered, cHeaderBg)

				// 底栏里键帽沿用底栏底色，不能重新引入旧的 cKeyBg 色块。
				groups := renderFooterGroups([]footerGroup{{hints: []string{"a 创建"}, level: footerKeep}})
				require.Len(t, groups, 1)
				assert.NotContains(t, groups[0], keyBgRGB(t),
					"底栏键帽不应再出现独立按键帽底色")
			})
		}
	}
}

func rgb3(t *testing.T, r, g, b string) [3]float64 {
	t.Helper()
	vals := [3]float64{}
	for i, s := range []string{r, g, b} {
		n, err := strconv.ParseFloat(s, 64)
		require.NoError(t, err)
		vals[i] = n
	}
	return vals
}

func hexRGB(t *testing.T, hex string) [3]float64 {
	t.Helper()
	h := strings.TrimPrefix(hex, "#")
	require.Len(t, h, 6)
	v, err := strconv.ParseUint(h, 16, 32)
	require.NoError(t, err)
	return [3]float64{float64((v >> 16) & 0xff), float64((v >> 8) & 0xff), float64(v & 0xff)}
}

// keyBgRGB 返回当前主题按键帽底色的 ANSI 真彩序列，用于断言它没被塞回底栏。
func keyBgRGB(t *testing.T) string {
	t.Helper()
	c := hexRGB(t, cKeyBg)
	return "48;2;" + strconv.Itoa(int(c[0])) + ";" + strconv.Itoa(int(c[1])) + ";" + strconv.Itoa(int(c[2]))
}

func relativeLuminance(c [3]float64) float64 {
	linear := func(v float64) float64 {
		v /= 255
		if v <= 0.04045 {
			return v / 12.92
		}
		return math.Pow((v+0.055)/1.055, 2.4)
	}
	return 0.2126*linear(c[0]) + 0.7152*linear(c[1]) + 0.0722*linear(c[2])
}

func contrastRatio(a, b [3]float64) float64 {
	la, lb := relativeLuminance(a), relativeLuminance(b)
	if la < lb {
		la, lb = lb, la
	}
	return (la + 0.05) / (lb + 0.05)
}
