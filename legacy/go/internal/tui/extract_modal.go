package tui

import (
	"context"
	"errors"
	"fmt"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/media"
)

// extractFieldDefs 是独立提取任务弹窗的表单字段：先填源与输出，再探测、勾选。
var extractFieldDefs = []fieldDef{
	{key: "batch_name", label: "队列名称"},
	{key: "input_path", label: "源视频路径"},
	{key: "input_format", label: "源视频后缀"},
	{key: "recursive", label: "递归扫描子目录", kind: fieldBool},
	{key: "output_path", label: "输出目录"},
	{key: "extract_video_format", label: "视频输出后缀"},
	{key: "extract_audio_format", label: "音频输出后缀"},
	{key: "extract_sub_format", label: "字幕输出后缀"},
}

// extractRow 是探测结果里的一条可提取流。
type extractRow struct {
	input   string
	stream  ffmpeg.StreamInfo
	checked bool
}

// extractState 保存提取任务弹窗的探测结果与勾选状态。
type extractState struct {
	rows     []extractRow
	notes    []string // 探测失败或没有可提取流的文件
	cursor   int      // 光标所在的流
	inList   bool     // 焦点在流清单里，而不是表单字段上
	probed   bool     // 已完成一次探测
	probing  bool     // 探测进行中
	seq      seqGen   // 探测序号：过期结果直接丢弃
	debounce seqGen   // 改源参数后延迟自动重探的序号
	ctx      context.Context
	cancel   context.CancelFunc
	srcKey   string // 探测时的源参数；改动后必须重新探测
	// cache 是本次探测开始时从工作区自动探测缓存拷来的 MediaInfo，续链时继续复用。
	cache map[string]*ffmpeg.MediaInfo
}

// extractProbeMsg 是一批 ffprobe 探测的结果；rest 非空表示还有文件没探完。
type extractProbeMsg struct {
	seq   int
	rows  []extractRow
	notes []string
	err   error
	rest  []string // 还没探测的源文件；空表示探测结束
}

// extractReprobeMsg 是改源参数后的延迟自动重探到点；序号对不上（又改过或已关闭）就忽略。
type extractReprobeMsg struct{ seq int }

// extractReprobeDelay 是改源参数后自动重探的延迟：避免边打字边频繁起 ffprobe。
const extractReprobeDelay = 400 * time.Millisecond

// extractProbeBatch 是一轮增量探测的文件数：串行链每轮干一小批，流清单逐行点亮。
const extractProbeBatch = 3

// stop 取消还在进行的探测，并让它的结果作废。
func (st *extractState) stop() {
	st.seq.begin()
	st.debounce.begin()
	st.probing = false
	if st.cancel != nil {
		st.cancel()
		st.cancel = nil
	}
	st.ctx = nil
}

func (st *extractState) checkedCount() int {
	n := 0
	for _, row := range st.rows {
		if row.checked {
			n++
		}
	}
	return n
}

// toggleAll 全选；已经全选时改成全不选。
func (st *extractState) toggleAll() {
	all := len(st.rows) > 0 && st.checkedCount() == len(st.rows)
	for i := range st.rows {
		st.rows[i].checked = !all
	}
}

// picks 把勾选的流转成规划用的清单，顺序与清单一致。
func (st *extractState) picks() []command.ExtractPick {
	var out []command.ExtractPick
	for _, row := range st.rows {
		if !row.checked {
			continue
		}
		out = append(out, command.ExtractPick{
			Input: row.input,
			Index: row.stream.Index,
			Kind:  row.stream.Kind,
			Codec: row.stream.Codec,
			Name:  row.stream.FileName,
		})
	}
	return out
}

// openExtractForm 打开提取任务弹窗：填源与输出 → 自动探测 → 勾选流 → ctrl+s 创建。
// files 非空时按显式文件清单预填（文件面板入口，可能多个）；为空时用工作区目录当源占位
// （没有工作区则保持默认值）。源路径非空时打开即自动探测，不必先按 ctrl+r。
func (m *model) openExtractForm(files []string) tea.Cmd {
	opt := command.DefaultOption()
	sourceRoot := ""
	switch {
	case len(files) == 1:
		opt.InputPath = files[0]
		opt.InputFormat = media.Ext(files[0])
		opt.OutputPath = defaultOutputDir(filepath.Dir(files[0]))
		sourceRoot = files[0]
	case len(files) > 1:
		// 多个文件跨目录时按工作区目录当源路径，探测只处理勾选的清单。
		root := m.wsDir
		if root == "" {
			root = filepath.Dir(files[0])
		}
		opt.InputPath = root
		opt.InputFormat = media.Ext(files[0])
		opt.OutputPath = defaultOutputDir(root)
		sourceRoot = root
	case m.wsDir != "":
		opt.InputPath = m.wsDir
		opt.OutputPath = defaultOutputDir(m.wsDir)
	}
	fields := make([]field, 0, len(extractFieldDefs))
	for _, def := range extractFieldDefs {
		nf := newField(def)
		switch def.key {
		case "input_path":
			nf.useDefault(opt.InputPath)
		case "input_format":
			nf.useDefault(opt.InputFormat)
		case "output_path":
			nf.useDefault(opt.OutputPath)
		case "batch_name":
			if len(files) == 1 {
				nf.useDefault(media.Stem(files[0]))
			} else {
				nf.input.Placeholder = "留空则用源目录名"
			}
		case "extract_video_format", "extract_audio_format", "extract_sub_format":
			nf.input.Placeholder = "留空自动挑选能装下该编码的容器"
		}
		fields = append(fields, nf)
	}
	md := &modal{kind: modalExtract, title: "提取任务", fields: fields, extract: &extractState{}}
	if len(files) > 1 {
		md.sourceFiles = slices.Clone(files)
		md.sourceRoot = sourceRoot
	}
	anim := m.showModal(md)
	// 文件面板入口带着明确的源文件，打开即探测；空白表单留给用户先填源路径。
	var probe tea.Cmd
	if len(files) > 0 {
		probe = m.startExtractProbe()
	}
	return tea.Batch(focusField(m.modal.fields, 0), anim, probe)
}

// syncExtractDefaults 让输出目录与队列名称的灰色占位跟随源目录。
func (m *model) syncExtractDefaults() {
	md := m.modal
	if md == nil || md.kind != modalExtract {
		return
	}
	var input string
	var output, name *field
	for i := range md.fields {
		switch md.fields[i].def.key {
		case "input_path":
			input = md.fields[i].resolved()
		case "output_path":
			output = &md.fields[i]
		case "batch_name":
			name = &md.fields[i]
		}
	}
	// 改了源路径就丢掉工作区勾选的清单，回到按路径扫描。
	if len(md.sourceFiles) > 0 && filepath.Clean(input) != filepath.Clean(md.sourceRoot) {
		md.sourceFiles = nil
	}
	if output != nil && output.Value() == "" {
		output.useDefault(defaultOutputDir(input))
	}
	if name != nil && name.Value() == "" {
		if base := defaultBatchName(input); base != "" {
			name.useDefault(base)
		} else {
			name.fallback = ""
			name.input.Placeholder = "留空则用源目录名"
		}
	}
}

// extractSourceKey 记录决定探测结果的三个源参数。
func extractSourceKey(fields []field) string {
	input, format, recursive := "", "", false
	if f, _ := fieldByKey(fields, "input_path"); f != nil {
		input = f.resolved()
	}
	if f, _ := fieldByKey(fields, "input_format"); f != nil {
		format = f.resolved()
	}
	if f, _ := fieldByKey(fields, "recursive"); f != nil {
		recursive = f.checked
	}
	return input + "\x00" + format + "\x00" + strconv.FormatBool(recursive)
}

// extractStale 报告探测之后源参数是否又被改动：清单还停在旧结果上，得重新探测。
func extractStale(md *modal) bool {
	return md != nil && md.extract != nil && md.extract.probed &&
		extractSourceKey(md.fields) != md.extract.srcKey
}

// updateExtractModal 处理提取任务弹窗里的按键：表单字段与流清单共用上下键。
func (m *model) updateExtractModal(key tea.KeyPressMsg, msg tea.Msg) tea.Cmd {
	md := m.modal
	st := md.extract
	switch key.String() {
	case "esc":
		st.stop()
		m.stopCreate()
		m.modal = nil
		return nil
	case "ctrl+r":
		return m.startExtractProbe()
	case "ctrl+s":
		return m.saveExtractModal()
	case "ctrl+a":
		st.toggleAll()
		return nil
	case "tab", "down", "enter":
		return m.moveExtractFocus(1)
	case "shift+tab", "up":
		return m.moveExtractFocus(-1)
	case " ", "space":
		if st.inList {
			if st.cursor >= 0 && st.cursor < len(st.rows) {
				st.rows[st.cursor].checked = !st.rows[st.cursor].checked
			}
			return nil
		}
		if md.focus >= 0 && md.focus < len(md.fields) && md.fields[md.focus].def.kind == fieldBool {
			md.fields[md.focus].checked = !md.fields[md.focus].checked
			if extractSourceField(md.fields[md.focus].def.key) {
				return m.scheduleExtractReprobe()
			}
			return nil
		}
		return m.updateModalInput(msg)
	default:
		if st.inList || len(md.fields) == 0 {
			return nil
		}
		switch md.fields[md.focus].def.kind {
		case fieldBool, fieldChoice:
			return nil
		}
		return m.updateModalInput(msg)
	}
}

// moveExtractFocus 在表单字段与流清单之间移动光标；到头停住，不绕回另一头。
func (m *model) moveExtractFocus(delta int) tea.Cmd {
	md := m.modal
	st := md.extract
	n := len(md.fields)
	if !st.inList {
		next := md.focus + delta
		if next < 0 {
			return nil
		}
		if next >= n {
			if len(st.rows) == 0 {
				return nil
			}
			st.inList = true
			st.cursor = clamp(st.cursor, 0, len(st.rows)-1)
			return blurFields(md.fields)
		}
		md.focus = next
		return focusField(md.fields, md.focus)
	}
	next := st.cursor + delta
	if next < 0 {
		st.inList = false
		md.focus = max(n-1, 0)
		return focusField(md.fields, md.focus)
	}
	if next >= len(st.rows) {
		return nil
	}
	st.cursor = next
	return nil
}

// blurFields 让全部输入框失焦，焦点交给流清单。
func blurFields(fields []field) tea.Cmd {
	for i := range fields {
		fields[i].input.Blur()
	}
	return nil
}

// startExtractProbe 用 ffprobe 探测源文件里有哪些流。结果按批回报，流清单逐行点亮。
func (m *model) startExtractProbe() tea.Cmd {
	md := m.modal
	st := md.extract
	if st == nil || st.probing {
		return nil
	}
	opt := m.collectExtractOption()
	st.stop()
	seq := st.seq.begin()
	parent := m.ctx
	if parent == nil {
		parent = context.Background()
	}
	ctx, cancel := context.WithCancel(parent)
	st.ctx = ctx
	st.cancel = cancel
	st.probing = true
	st.probed = false
	st.rows = nil
	st.notes = nil
	st.cursor = 0
	st.inList = false
	st.srcKey = extractSourceKey(md.fields)
	st.cache = m.wsExtractProbeCache()
	md.err = ""
	md.info = ""
	cached := st.cache
	return tea.Batch(func() tea.Msg {
		files, err := extractProbeFiles(ctx, opt)
		if err != nil {
			return extractProbeMsg{seq: seq, err: err}
		}
		return probeExtractBatch(ctx, seq, files, cached)
	}, m.startUIAnim())
}

// wsExtractProbeCache 把工作区自动探测缓存里完整的 MediaInfo 拿出来给提取弹窗复用，
// 已经探过的文件不再重复起 ffprobe。
func (m model) wsExtractProbeCache() map[string]*ffmpeg.MediaInfo {
	if len(m.wsProbes) == 0 {
		return nil
	}
	out := make(map[string]*ffmpeg.MediaInfo, len(m.wsProbes))
	for path, e := range m.wsProbes {
		if e.info != nil {
			out[path] = e.info
		}
	}
	return out
}

// scheduleExtractReprobe 在源参数改动后延迟自动重探；只在清单已探测过且刚过期时触发。
func (m *model) scheduleExtractReprobe() tea.Cmd {
	md := m.modal
	if md == nil || md.kind != modalExtract || md.extract == nil || md.extract.probing {
		return nil
	}
	st := md.extract
	if !st.probed || !extractStale(md) {
		return nil
	}
	seq := st.debounce.begin()
	return tea.Tick(extractReprobeDelay, func(time.Time) tea.Msg {
		return extractReprobeMsg{seq: seq}
	})
}

// applyExtractReprobe 收下延迟重探到点信号：序号还对得上且清单仍过期就开始探测。
func (m *model) applyExtractReprobe(msg extractReprobeMsg) tea.Cmd {
	md := m.modal
	if md == nil || md.kind != modalExtract || md.extract == nil || md.extract.debounce.stale(msg.seq) {
		return nil
	}
	if md.extract.probing || !extractStale(md) {
		return nil
	}
	return m.startExtractProbe()
}

// extractSourceField 报告这个字段是否决定探测用的源参数。
func extractSourceField(key string) bool {
	switch key {
	case "input_path", "input_format", "recursive":
		return true
	}
	return false
}

// extractProbeFiles 确定要探测的源文件：有显式清单只探清单，否则按目录扫描。
func extractProbeFiles(ctx context.Context, opt command.VideoBatchOption) ([]string, error) {
	if len(opt.Inputs) > 0 {
		return slices.Clone(opt.Inputs), nil
	}
	videos, err := media.Videos(ctx, opt.InputPath, opt.OutputPath, opt.InputFormat, opt.Recursive)
	if err != nil {
		return nil, err
	}
	if len(videos) == 0 {
		return nil, errors.New("未找到匹配的视频文件")
	}
	return videos, nil
}

// probeExtractBatch 探测 files 的前一小批，只保留能提取的流（视频、音频、字幕、附件）。
// cached 是工作区自动探测缓存：命中就直接用，没命中才起 ffprobe。
// rest 是还没探的文件；空表示这一轮就是最后一批。
func probeExtractBatch(ctx context.Context, seq int, files []string, cached map[string]*ffmpeg.MediaInfo) extractProbeMsg {
	n := min(len(files), extractProbeBatch)
	batch, rest := files[:n], files[n:]
	var rows []extractRow
	var notes []string
	for _, path := range batch {
		if err := ctx.Err(); err != nil {
			return extractProbeMsg{seq: seq, err: err}
		}
		info := cached[path]
		if info == nil {
			probed, err := wsProbeFn(ctx, path)
			if err != nil {
				notes = append(notes, fmt.Sprintf("%s 探测失败：%v", filepath.Base(path), err))
				continue
			}
			info = &probed
		}
		found := 0
		for _, s := range info.Streams {
			switch s.Kind {
			case ffmpeg.StreamVideo, ffmpeg.StreamAudio, ffmpeg.StreamSubtitle, ffmpeg.StreamAttachment:
			default:
				continue
			}
			rows = append(rows, extractRow{input: path, stream: s})
			found++
		}
		if found == 0 {
			notes = append(notes, filepath.Base(path)+" 里没有可提取的流")
		}
	}
	return extractProbeMsg{seq: seq, rows: rows, notes: notes, rest: rest}
}

// applyExtractProbe 收下一批探测结果；过期或弹窗已关闭的结果直接丢弃。
// 还有 rest 就接着探下一批，全部完成后才把焦点交给清单。
func (m *model) applyExtractProbe(msg extractProbeMsg) tea.Cmd {
	md := m.modal
	if md == nil || md.kind != modalExtract || md.extract == nil || md.extract.seq.stale(msg.seq) {
		return nil
	}
	st := md.extract
	if msg.err != nil {
		st.probing = false
		if st.cancel != nil {
			st.cancel()
			st.cancel = nil
		}
		st.ctx = nil
		st.probed = false
		st.notes = append(st.notes, msg.notes...)
		md.err = msg.err.Error()
		return nil
	}
	st.rows = append(st.rows, msg.rows...)
	st.notes = append(st.notes, msg.notes...)
	if len(msg.rest) > 0 {
		ctx := st.ctx
		if ctx == nil {
			ctx = context.Background()
		}
		seq := msg.seq
		rest := msg.rest
		cached := st.cache
		return func() tea.Msg {
			return probeExtractBatch(ctx, seq, rest, cached)
		}
	}
	st.probing = false
	if st.cancel != nil {
		st.cancel()
		st.cancel = nil
	}
	st.ctx = nil
	if len(st.rows) == 0 {
		st.probed = false
		md.err = "探测完成，但没有可提取的流"
		return nil
	}
	st.probed = true
	st.cursor = clamp(st.cursor, 0, len(st.rows)-1)
	md.err = ""
	// 探测完直接把焦点交给清单，紧接着就能勾选。
	st.inList = true
	return blurFields(md.fields)
}

// collectExtractOption 读取表单里的源、输出与后缀；勾选的流另由 picks 填入。
// 源路径还停在工作区勾选的原路径上时，只处理勾选的文件清单。
func (m *model) collectExtractOption() command.VideoBatchOption {
	md := m.modal
	opt := command.VideoBatchOption{}
	for i := range md.fields {
		f := &md.fields[i]
		switch f.def.key {
		case "input_path":
			opt.InputPath = f.resolved()
		case "input_format":
			opt.InputFormat = f.resolved()
		case "output_path":
			opt.OutputPath = f.resolved()
		case "recursive":
			opt.Recursive = f.checked
		case "extract_video_format":
			opt.ExtractVideoFormat = f.Value()
		case "extract_audio_format":
			opt.ExtractAudioFormat = f.Value()
		case "extract_sub_format":
			opt.ExtractSubFormat = f.Value()
		}
	}
	opt.Inputs = md.keptInputs(opt.InputPath)
	return opt
}

// saveExtractModal 校验探测结果与勾选，再生成提取任务。
func (m *model) saveExtractModal() tea.Cmd {
	md := m.modal
	st := md.extract
	if md == nil || st == nil || m.creating {
		return nil
	}
	if !st.probed || extractStale(md) {
		md.err = "源参数已改动或还没探测，请等重新探测完成（或按 ctrl+r 立即探测）"
		return nil
	}
	picks := st.picks()
	if len(picks) == 0 {
		md.err = "请至少勾选一条要提取的流"
		return nil
	}
	name := ""
	if f, _ := fieldByKey(md.fields, "batch_name"); f != nil {
		name = f.Value()
	}
	opt := m.collectExtractOption()
	opt.ExtractPicks = picks
	md.err = ""
	return m.startExtractScan(opt, name)
}

// startExtractScan 按勾选的流生成提取计划；结果回来后走与新建任务相同的入队确认。
func (m *model) startExtractScan(opt command.VideoBatchOption, name string) tea.Cmd {
	sel := command.Selection{ExtractStreams: true}
	m.createSel = sel
	m.creating = true
	seq := m.createSeq.begin()
	if m.createCancel != nil {
		m.createCancel()
	}
	parent := m.ctx
	if parent == nil {
		parent = context.Background()
	}
	ctx, cancel := context.WithCancel(parent)
	m.createCancel = cancel
	m.modal.info = "正在生成提取任务…"
	m.setStatus("")
	return func() tea.Msg {
		plan, err := command.BuildExtractPlan(ctx, &opt, opt.ExtractPicks)
		return createPlanMsg{seq: seq, plan: plan, err: err, name: name}
	}
}

// ---------- 渲染 ----------

// extractModalSize 限制提取弹窗的宽度。
func (m model) extractModalSize() (w int) {
	w = 76
	if m.width > 0 {
		w = min(76, max(m.width-6, 40))
	}
	return w
}

// extractFieldHint 是字段右侧的补充说明。
func extractFieldHint(key string) string {
	switch key {
	case "input_path":
		return "探测这个目录下的源文件"
	case "recursive":
		return "space 勾选后扫描全部子目录"
	case "output_path":
		return "留空则写到源目录下的 result"
	case "batch_name":
		return "留空则用源目录名"
	case "extract_video_format", "extract_audio_format", "extract_sub_format":
		return "留空自动挑选能装下该编码的容器"
	default:
		return ""
	}
}

// extractModalView 渲染提取任务弹窗：表单在上，流清单在下，清单随光标滚动。
func (m model) extractModalView() string {
	md := m.modal
	st := md.extract
	w := m.extractModalSize()
	var b strings.Builder
	fieldLines := 0
	for i := range md.fields {
		f := &md.fields[i]
		focused := !st.inList && i == md.focus
		for _, ln := range taskFieldLines(f, focused, false, w, extractFieldHint(f.def.key)) {
			b.WriteString(ln)
			fieldLines++
		}
	}
	b.WriteString("  " + dividerStyle.Render(strings.Repeat("─", max(w-4, 4))) + "\n")
	b.WriteString(m.extractListHeader() + "\n")

	rows := make([]string, 0, len(st.rows))
	for i, row := range st.rows {
		rows = append(rows, extractRowLine(row, st.inList && i == st.cursor, w))
	}
	listH := max(m.bodyH()-fieldLines-10, 4)
	for _, ln := range windowRows(rows, st.cursor, listH) {
		b.WriteString(ln + "\n")
	}
	for i, note := range st.notes {
		if i >= 3 {
			b.WriteString("  " + descStyle.Render(fmt.Sprintf("…另有 %d 条提示", len(st.notes)-3)) + "\n")
			break
		}
		b.WriteString("  " + errorStyle.Render("· "+note) + "\n")
	}
	if md.info != "" {
		b.WriteString("  " + statusStyle.Render(md.info) + "\n")
	}
	if md.err != "" {
		b.WriteString("  " + errorStyle.Render("× "+md.err) + "\n")
	}
	b.WriteString("  " + descStyle.Render("ctrl+r 探测 · space 勾选 · ctrl+a 全选 · ctrl+s 创建 · esc 取消") + "\n")
	return m.drawModalBox(w, md.title, b.String(), -1)
}

// extractListHeader 是流清单的标题行：探测中、待探测、已过期、已探测几种状态。
func (m model) extractListHeader() string {
	md := m.modal
	st := md.extract
	switch {
	case st.probing:
		return "  " + spinnerText(m.uiFrame) + " " +
			statusStyle.Render(fmt.Sprintf("正在用 ffprobe 探测源文件…（已发现 %d 条流）", len(st.rows)))
	case !st.probed:
		return "  " + descStyle.Render("还没有探测：填好源路径与后缀，按 ctrl+r 探测源文件里有哪些流")
	case extractStale(md):
		return "  " + errorStyle.Render("源参数已改动，清单已过期：即将自动重新探测（ctrl+r 立即探测）")
	}
	return "  " + sectionTitleStyle.Render("流清单") + "  " +
		descStyle.Render(fmt.Sprintf("已勾选 %d / 共 %d 条", st.checkedCount(), len(st.rows)))
}

// extractRowLine 画清单里的一条流：勾选框 + 文件名 + 流序号 + 类型 + 编码 + 细节。
func extractRowLine(row extractRow, focused bool, boxW int) string {
	mark := uncheckedStyle.Render("[ ]")
	if row.checked {
		mark = checkedStyle.Render("[✔]")
	}
	lead := "  "
	if focused {
		lead = titleMarkStyle.Render("▌") + " "
	}
	text := fmt.Sprintf("%s #%d %s %s", filepath.Base(row.input), row.stream.Index,
		streamKindLabel(row.stream.Kind), row.stream.Codec)
	if detail := streamDetail(row.stream); detail != "" {
		text += "  " + detail
	}
	return lead + mark + " " + truncateText(text, max(boxW-8, 8))
}

// streamKindLabel 是流类型的中文名。
func streamKindLabel(kind ffmpeg.StreamKind) string {
	switch kind {
	case ffmpeg.StreamVideo:
		return "视频"
	case ffmpeg.StreamAudio:
		return "音频"
	case ffmpeg.StreamSubtitle:
		return "字幕"
	case ffmpeg.StreamAttachment:
		return "附件"
	default:
		return "其他"
	}
}

// streamDetail 把一条流的分辨率、声道、语言、标题等细节拼成一行。
func streamDetail(s ffmpeg.StreamInfo) string {
	var parts []string
	switch s.Kind {
	case ffmpeg.StreamVideo:
		if s.Width > 0 && s.Height > 0 {
			parts = append(parts, fmt.Sprintf("%dx%d", s.Width, s.Height))
		}
		if v := formatFrameRate(s.FrameRate); v != "" {
			parts = append(parts, v)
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
	case ffmpeg.StreamAttachment:
		if s.FileName != "" {
			parts = append(parts, s.FileName)
		}
	}
	if s.Language != "" {
		parts = append(parts, s.Language)
	}
	if s.Title != "" {
		parts = append(parts, "「"+s.Title+"」")
	}
	if s.Default {
		parts = append(parts, "默认")
	}
	if s.Forced {
		parts = append(parts, "强制")
	}
	return strings.Join(parts, " · ")
}
