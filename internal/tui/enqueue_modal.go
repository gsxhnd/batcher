package tui

// enqueue_modal.go 是入队确认弹窗：把计划快照列成命令与文件清单，逐条展开确认后
// 入队或应用编辑。创建表单在 task_modal.go，这里只负责确认与展示。

import (
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/command"
)

// cliFlagValues 取出一条 ffmpeg 参数里某个旗标后面的值。
func cliFlagValues(args []string, flag string) []string {
	var out []string
	for i := 0; i+1 < len(args); i++ {
		if args[i] != flag {
			continue
		}
		out = append(out, args[i+1])
		i++
	}
	return out
}

// cliInputs 取出一条 ffmpeg 参数里的全部 -i 输入。
func cliInputs(args []string) []string {
	return cliFlagValues(args, "-i")
}

// enqueueJob 是入队确认里的一条子任务。字体相同的批次不把字体放进每一条。
type enqueueJob struct {
	name  string
	files []string
	fonts []string
	// label 标明这条子任务在做什么（提取音频、提取字幕、去轨道）；常规任务为空。
	label string
	// output 是这条子任务写出的文件，确认列表里直接告诉用户产物落在哪。
	output string
	// subNotes 是这条命令没配上的字幕提示（未找到、匹配到多个）；非空说明对应字幕已跳过。
	subNotes []string
	// noSub 表示勾选了添加字幕但这条命令一条字幕都没配上，确认时标出“没有字幕”。
	noSub bool
}

// jobSpan 是一条子任务在确认列表里占用的行，含标题，不含它前面的空行。
type jobSpan struct {
	start, end int
}

// enqueueJobs 拆出入队确认要展示的标题、共用字体和各子任务。
// 字体由 -attach 写入，不在 -i 里；各任务字体相同时只准备一份。
func enqueueJobs(plan *command.BatchPlan) (header string, shared []string, jobs []enqueueJob, showJobFonts bool) {
	n := 0
	name := ""
	if plan != nil {
		n = len(plan.Jobs)
		name = strings.TrimSpace(plan.Name)
	}
	if name != "" {
		header = fmt.Sprintf("确认将 %d 个任务加入队列「%s」？", n, name)
	} else {
		header = fmt.Sprintf("确认将 %d 个任务加入队列？", n)
	}
	if plan == nil || n == 0 {
		return header, nil, nil, false
	}

	fontSets := make([][]string, n)
	sameFonts := true
	for i, job := range plan.Jobs {
		fontSets[i] = cliFlagValues(job.Args, "-attach")
		if i > 0 && !slices.Equal(fontSets[i], fontSets[0]) {
			sameFonts = false
		}
	}
	if sameFonts && len(fontSets[0]) > 0 {
		shared = fontSets[0]
	}
	showJobFonts = !sameFonts
	jobs = make([]enqueueJob, n)
	for i, job := range plan.Jobs {
		name := filepath.Base(job.Input)
		if name == "" || name == "." {
			name = fmt.Sprintf("任务 %d", i+1)
		}
		jobs[i] = enqueueJob{name: name, files: jobInputs(job), label: job.Label, output: job.Output}
		// 勾选了添加字幕的任务里，命令没有 -sub_charenc 就是一条字幕都没配上。
		// 没勾字幕的计划没有字幕输入也没有提示，不会误标。
		jobs[i].subNotes = job.SubtitleNotes
		jobs[i].noSub = len(job.SubtitleNotes) > 0 && len(cliFlagValues(job.Args, "-sub_charenc")) == 0
		if showJobFonts {
			jobs[i].fonts = fontSets[i]
		}
	}
	return header, shared, jobs, showJobFonts
}

// openEnqueueConfirm 打开入队确认。子任务默认全部展开，enter 收起或展开，ctrl+s 加入队列。
// esc 回到来源的新建任务表单继续改参数；不是从表单进入时（测试等场景）直接关闭。
func (m *model) openEnqueueConfirm(plan *command.BatchPlan, onConfirm func(*model) tea.Cmd) {
	header, shared, jobs, showFonts := enqueueJobs(plan)
	open := make([]bool, len(jobs))
	for i := range open {
		open[i] = true
	}
	var taskForm *modal
	if m.modal != nil && (m.modal.kind == modalTask || m.modal.kind == modalExtract) {
		taskForm = m.modal
	}
	m.showModal(&modal{
		kind:         modalConfirm,
		title:        "确认加入队列",
		prompt:       header,
		jobs:         jobs,
		sharedFonts:  shared,
		showJobFonts: showFonts,
		jobOpen:      open,
		onConfirm:    onConfirm,
		taskForm:     taskForm,
	})
	if plan != nil {
		m.modal.extractNotes = plan.ExtractNotes
	}
	m.layoutConfirm()
}

// enqueueConfirmBody 画出当前展开状态下的入队确认正文。
func (m model) enqueueConfirmBody() string {
	if m.modal == nil {
		return ""
	}
	w, _ := m.confirmModalSize()
	lines, _ := enqueueConfirmLines(m.modal, max(w-2, 4))
	return strings.Join(lines, "\n")
}

// wrapLines 把文本按宽度折行后逐行返回；空字符串也会产生一行空行，保持占位。
func wrapLines(text string, width int) []string {
	return strings.Split(wrapText(text, width), "\n")
}

// enqueueConfirmLines 按展开状态生成确认列表，并标出每条子任务的行范围。
func enqueueConfirmLines(md *modal, width int) ([]string, []jobSpan) {
	width = max(width, 8)
	var lines []string
	add := func(s string) {
		lines = append(lines, wrapLines(s, width)...)
	}
	add(md.prompt)
	if len(md.sharedFonts) > 0 {
		add("")
		add(sectionTitleStyle.Render(fontSectionTitle(len(md.sharedFonts))))
		for _, font := range md.sharedFonts {
			add("  " + font)
		}
	}
	// 探测后被跳过的提取子任务列在最前面：它决定实际入队的任务比勾选的少。
	if len(md.extractNotes) > 0 {
		add("")
		add(sectionTitleStyle.Render("已跳过"))
		for _, note := range md.extractNotes {
			add("  " + errorStyle.Render("· "+note))
		}
	}
	spans := make([]jobSpan, len(md.jobs))
	for i, job := range md.jobs {
		add("")
		start := len(lines)
		open := i < len(md.jobOpen) && md.jobOpen[i]
		add(fitLine(jobHeaderLine(job, i, open, i == md.focus, md.showJobFonts), width))
		if open {
			lines = append(lines, pathSection(job.files, "文件", width)...)
			if job.output != "" {
				lines = append(lines, pathSection([]string{job.output}, "输出", width)...)
			}
			if md.showJobFonts {
				lines = append(lines, pathSection(job.fonts, fontSectionTitle(len(job.fonts)), width)...)
			}
			lines = append(lines, subtitleNoticeLines(job, width)...)
		}
		spans[i] = jobSpan{start: start, end: max(len(lines)-1, start)}
	}
	return lines, spans
}

// subtitleNoticeLines 提示这条子任务的字幕匹配结果：一条都没配上时标出“没有字幕”，
// 只缺一部分时逐条给出原因。字幕全部配上的子任务不额外占行。
func subtitleNoticeLines(job enqueueJob, width int) []string {
	if !job.noSub && len(job.subNotes) == 0 {
		return nil
	}
	var lines []string
	add := func(s string) {
		lines = append(lines, wrapLines(s, width)...)
	}
	add("  " + sectionTitleStyle.Render("字幕"))
	if job.noSub {
		add("    " + errorStyle.Render("没有字幕"))
	}
	for _, note := range job.subNotes {
		add("    " + errorStyle.Render("· "+note+"（已跳过）"))
	}
	return lines
}

func jobHeaderLine(job enqueueJob, index int, open, focused, showFonts bool) string {
	mark := "▾"
	if !open {
		mark = "▸"
	}
	title := fmt.Sprintf("%s [%d] %s", mark, index+1, job.name)
	// 同一个视频可能产出多条子任务，标题上直接标出这条在做什么。
	if job.label != "" {
		title += "  · " + job.label
	}
	if !open {
		title += "  " + jobFoldSummary(job, showFonts)
	}
	switch {
	case focused:
		return selectedStyle.Render(title)
	case open:
		return sectionTitleStyle.Render(title)
	default:
		return descStyle.Render(title)
	}
}

func jobFoldSummary(job enqueueJob, showFonts bool) string {
	parts := []string{countPhrase(len(job.files), "文件")}
	if showFonts {
		parts = append(parts, countPhrase(len(job.fonts), "字体"))
	}
	if job.noSub {
		parts = append(parts, "没有字幕")
	} else if len(job.subNotes) > 0 {
		parts = append(parts, fmt.Sprintf("缺 %d 条字幕", len(job.subNotes)))
	}
	return strings.Join(parts, " · ")
}

func countPhrase(n int, name string) string {
	if n == 0 {
		return "没有" + name
	}
	return fmt.Sprintf("%d 个%s", n, name)
}

// fontSectionTitle 带数量的字体小节标题，让确认弹窗一眼看出内嵌了几个字体。
// 空列表沿用「字体」，交给 pathSection 显示「（没有字体）」。
func fontSectionTitle(n int) string {
	if n == 0 {
		return "字体"
	}
	return fmt.Sprintf("字体（共 %d 个）", n)
}

func pathSection(paths []string, title string, width int) []string {
	var lines []string
	add := func(s string) {
		lines = append(lines, wrapLines(s, width)...)
	}
	add("  " + descStyle.Render(title))
	if len(paths) == 0 {
		add("    " + descStyle.Render("（没有"+title+"）"))
		return lines
	}
	for _, p := range paths {
		add("    " + p)
	}
	return lines
}

func fitLine(s string, width int) string {
	if lipgloss.Width(s) <= width {
		return s
	}
	return truncateText(s, width)
}

// openEditEnqueueConfirm 打开编辑任务后的确认弹窗：标题与提示改为「更新任务」，
// 说明会用新参数替换原有执行记录；ctrl+s 应用修改，esc 回到编辑表单继续改参数。
func (m *model) openEditEnqueueConfirm(plan *command.BatchPlan, editID string, onConfirm func(*model) tea.Cmd) {
	m.openEnqueueConfirm(plan, onConfirm)
	md := m.modal
	if md == nil {
		return
	}
	md.title = "确认更新任务"
	md.editBatchID = editID
	if name := strings.TrimSpace(plan.Name); name != "" {
		md.prompt = fmt.Sprintf("确认用新参数更新任务「%s」？原有执行记录会被替换，更新后回到等待，按 x 开始", name)
	} else {
		md.prompt = "确认用新参数更新任务？原有执行记录会被替换，更新后回到等待，按 x 开始"
	}
	m.layoutConfirm()
}

func jobInputs(job command.Job) []string {
	inputs := cliInputs(job.Args)
	if len(inputs) == 0 && job.Input != "" {
		return []string{job.Input}
	}
	return inputs
}
