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

	"charm.land/bubbles/v2/progress"
	"charm.land/bubbles/v2/viewport"
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/media"
	"github.com/gsxhnd/batcher/internal/presets"
	"github.com/gsxhnd/batcher/internal/store"
	"github.com/gsxhnd/batcher/internal/task"
)

// panel 描述主界面里可以聚焦的面板。创建任务在工作区文件面板里完成，
// 任务列表只查看和操作已有任务；预设管理等仍在弹窗里。
type panel int

const (
	panelRun   panel = iota
	panelFiles       // 左栏换成工作区文件面板
)

// 文件任务的执行状态（左侧列表标记用）。
const (
	filePending  = ""         // 待执行
	fileRunning  = "running"  // 执行中
	filePaused   = "paused"   // 主任务暂停，等待重试/跳过/中止
	fileDone     = "done"     // 完成
	fileFailed   = "failed"   // 失败
	fileCanceled = "canceled" // 已取消
	fileSkipped  = "skipped"  // 已跳过
)

// fileItem 描述任务面板文件列表中的一个源文件任务。
type fileItem struct {
	input       string          // 源文件路径
	output      string          // 输出文件路径
	cmd         string          // 已格式化的完整 ffmpeg 命令
	state       string          // filePending / fileRunning / filePaused / fileDone / fileFailed / fileCanceled / fileSkipped
	logs        []string        // 该任务执行时的 ffmpeg 输出（按行，带样式）
	attempts    []attemptLog    // 按次数分开的输出，左侧列表挂在子任务下面
	progress    ffmpeg.Progress // 当前这次执行的 ffmpeg 进度
	hasProgress bool            // 收到过进度快照；重试开始时清掉，避免沿用上一次
	removed     bool            // 子任务已从队列删除：不再计入日志序号和总数
}

// attemptLog 是子任务的一次执行。
type attemptLog struct {
	n      int
	status string
	lines  []string
}

// rosterRow 是任务面板左侧列表的一行：主任务、子任务，或子任务下的一次执行。
type rosterRow struct {
	batchID string // 所属主任务 ID
	itemID  string // 子任务 ID；空表示主任务行
	attempt int    // 第几次；0 表示不是次数行
	title   string // 展示名
	state   string // filePending 等
	cmd     string // 子任务和次数行带完整命令；主任务行为空
}

type model struct {
	width, height int
	ctx           context.Context // 程序生命周期；退出时取消所有后台工作

	focus panel // 当前聚焦的面板

	// 转码参数预设，来自数据库。
	presets      []presets.Preset
	presetCursor int
	statusMsg    string        // 界面上的临时提示；以 × 开头的错误显示在右上角
	sel          textSelection // 鼠标拖选的范围，松手后写入剪贴板

	// 弹窗（创建任务、预设管理、编辑与确认），非空时按键全部交给弹窗
	modal        *modal
	db           *store.DB
	savedList    []*task.Batch
	liveBatches  map[string]*task.Batch // syncRoster 刷新的队列快照，界面读取不再逐条加锁拷贝
	forget       map[string]struct{}    // 要从列表和数据库删掉的主任务
	creating     bool
	createSeq    int
	createCancel context.CancelFunc
	createSel    command.Selection
	probeSeq     int // 媒体信息弹窗的探测序号：过期结果直接丢弃

	// themeCursor  主题选择器光标；themeBefore 是打开选择器前的主题，esc 时还原。
	themeCursor int
	themeBefore themeID

	// 任务面板：左侧文件列表，右侧命令/日志
	files      []fileItem
	fileCursor int  // 光标：0 = 全部汇总，1.. = 第 i 个源文件
	fileFollow bool // 执行时右侧自动跟随正在执行的文件（手动切换后停止）
	// outputFocus 为真时，上下键滚动当前这一次的输出，而不是移动左侧列表。
	// 只有 esc 退出这一层。
	outputFocus bool
	runIdx      int // 正在执行的文件下标（files 内），-1 表示当前无执行中任务
	leftW       int // 左侧面板栏宽度
	rightW      int // 右侧内容区宽度

	// 执行
	running             bool
	total               int
	done                int
	failed              int
	canceled            int
	skipped             int
	current             string
	logs                []string
	logVp               viewport.Model
	bar                 progress.Model
	startAt             time.Time      // 开始执行时间（用于显示耗时）
	elapsed             time.Duration  // 批处理总耗时（结束时记录）
	logFollow           bool           // 日志是否贴底跟随最新输出（用户向上滚动后暂停）
	cmdVp               viewport.Model // 命令区视口：高度固定，超长命令在这里上下滚动
	cmdFocus            bool           // Tab 聚焦命令区：滚动键作用于命令而不是输出
	cmdContent          string         // 命令区已设置的内容，用于检测命令变化并回到顶部
	evCh                chan tea.Msg   // 状态、日志与结束结果有序传递
	eventing            bool
	runErr              error
	storeErr            error // 队列落盘错误独立保留，普通完成提示不能把它覆盖
	runID               int
	logDirty            bool
	logRefreshScheduled bool
	frame               int // 执行中的动画帧计数；由 animTickMsg 推进，暂停时冻结

	// 与执行无关的界面动画：弹窗扫光、探测中的旋转指示、批次完成的闪烁。
	uiFrame   int  // 界面动画帧计数；只在有动画要跑时推进
	uiTicking bool // 已经有一帧界面动画在路上
	modalAge  int  // 当前弹窗打开后经过的帧数
	flash     int  // 批次完成后状态胶囊闪烁的剩余帧数

	// 工作区：用户指定的一个既有文件夹，文件面板浏览、探测与预填创建都以它为基准。
	wsDir      string
	wsFiles    []wsFile
	wsStatus   map[string]wsStatus // 路径键 → 任务状态汇总
	wsCursor   int
	wsScanSeq  int             // 扫描序号：过期结果直接丢弃
	wsErr      string          // 工作区面板的错误提示（目录不存在、扫描失败）
	wsSelected map[string]bool // 路径键 → 已勾选。空表示单选：创建时用光标所在文件
	wsWatch    *media.Watcher  // 文件监听；目录有增删改时合并成一次重扫信号
	wsEvCh     <-chan struct{}
	wsWatchGen int // 工作区代次。切换目录后，旧的 fsChangedMsg 不能再把监听挂上去
	// 指定工作区目录弹窗里的路径补全候选（只提示目录）。
	wsSuggest    []string
	wsSuggestIdx int

	// 任务队列
	activeBatch string    // 正在执行或暂停中的批次 ID
	pausedBatch string    // 非空时队列处于暂停等待决策（批次 ID）
	pausedAt    time.Time // 非零时处于暂停等待决策，计时冻结到该时刻
	queue       *task.Queue

	// 子任务本次开始时刻：收到 item_started 时记下，执行中的子任务按它显示自己的耗时。
	itemStart map[string]time.Time

	// 队列视图：主任务 + 可展开的子任务 + 子任务下可展开的每一次。
	roster           []rosterRow
	expanded         map[string]bool // 主任务 ID → 是否展开子任务（未记录时：运行/暂停的主任务默认展开）
	itemExpanded     map[string]bool // 主任务 ID + 子任务 ID → 是否展开次数
	rosterPinBatch   string          // 光标钉住的主任务
	rosterPinItem    string          // 光标钉住的子任务（空 = 钉在主任务行）
	rosterPinAttempt int             // 光标钉住的次数；0 = 钉在主任务或子任务行
	filesBatch       string          // files/logs 所属的主任务 ID
}

func newModel() model {
	m := model{
		ctx:    context.Background(),
		focus:  panelRun,
		bar:    newProgressBar(),
		runIdx: -1,
	}
	user, err := presets.Load()
	if err != nil {
		m.setStatus("× 读取自定义预设失败: " + err.Error())
	}
	m.presets = user
	return m
}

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

// modalTaskForm 返回入队确认背后保存的创建表单，没有时返回 nil。
func (m model) modalTaskForm() *modal {
	if m.modal == nil {
		return nil
	}
	return m.modal.taskForm
}

// initQueue 在拥有最终 ctx 与事件通道后启动队列消费者；事件写入缓冲 channel，
// 由 listenEvents 转发进 Bubble Tea 主循环。
func (m *model) initQueue(ch chan tea.Msg) {
	m.evCh = ch
	ctx := m.ctx // 捕获一次，回调不读 model 字段，避免与 Update 循环的值拷贝竞态
	m.queue = task.NewQueue(ctx, func(e task.QueueEvent) {
		select {
		case ch <- queueEventMsg{evt: e}:
		case <-ctx.Done():
		}
	})
}

// presetHintText 返回任务数据库路径，预设和任务都写在这里。
func presetHintText() string {
	dir, err := store.Dir()
	if err != nil {
		return "数据库（无法解析位置: " + err.Error() + "）"
	}
	return filepath.Join(dir, store.FileName)
}

// setFocus 切换聚焦面板并重算详情区高度。
func (m *model) setFocus(p panel) {
	if m.focus == p {
		return
	}
	m.focus = p
	m.refreshRunHeights()
}

// ---------- tea.Model ----------

func (m model) Init() tea.Cmd {
	// 从程序启动起就常驻监听队列事件通道；只有 queueEventMsg 消费后重挂下一轮。
	// 文件监听同理：启动时用一个 fsChangedMsg 踢一脚，由该分支扫描并挂上监听。
	var cmds []tea.Cmd
	if m.evCh != nil {
		cmds = append(cmds, listenEvents(m.ctx, m.evCh))
	}
	if m.wsDir != "" {
		gen := m.wsWatchGen
		cmds = append(cmds, func() tea.Msg { return fsChangedMsg{gen: gen} })
	}
	switch len(cmds) {
	case 0:
		return nil
	case 1:
		return cmds[0]
	}
	return tea.Batch(cmds...)
}

// ---------- 消息 ----------

// createPlanMsg 是新建任务弹窗里一次目录扫描的结果。
type createPlanMsg struct {
	seq  int
	plan *command.BatchPlan
	err  error
	// name 是表单里填写的队列名称；写入计划快照，供确认与入队使用。
	name string
}

type logRefreshMsg struct{ runID int }

type tickMsg struct{ runID int }

// queueEventMsg 把 task.QueueEvent 安全地送进 Bubble Tea 主循环。
type queueEventMsg struct{ evt task.QueueEvent }

// ---------- 命令 ----------

// maxLogLines 限制日志缓冲行数，避免长任务占用过多内存。
const maxLogLines = 1000

func listenEvents(ctx context.Context, ch <-chan tea.Msg) tea.Cmd {
	return func() tea.Msg {
		select {
		case <-ctx.Done():
			return nil
		case msg := <-ch:
			return msg
		}
	}
}

// tickCmd 每秒触发一次重绘，用于任务面板显示实时耗时。
func tickCmd(runID int) tea.Cmd {
	return tea.Tick(time.Second, func(time.Time) tea.Msg { return tickMsg{runID: runID} })
}

// ---------- Update ----------

func (m model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case createPlanMsg:
		if msg.seq != m.createSeq {
			// 旧扫描不能取消或清理后一次扫描的状态。
			return m, nil
		}
		m.creating = false
		if m.createCancel != nil {
			m.createCancel()
			m.createCancel = nil
		}
		if m.modal == nil || (m.modal.kind != modalTask && m.modal.kind != modalExtract) {
			return m, nil
		}
		m.modal.info = ""
		if msg.err != nil {
			m.setStatus("× " + msg.err.Error())
			return m, nil
		}
		if msg.plan == nil || len(msg.plan.Jobs) == 0 {
			// 扫描到了视频但子任务全被探测跳过时，说清原因，别误报成“没有视频”。
			if msg.plan != nil && len(msg.plan.ExtractNotes) > 0 {
				m.setStatus("× 没有可提取的内容：" + msg.plan.ExtractNotes[0])
			} else {
				m.setStatus("× 未找到匹配的视频文件")
			}
			return m, nil
		}
		plan := msg.plan
		plan.Name = msg.name
		sel := m.createSel
		if editID := m.modal.editBatchID; editID != "" {
			// 编辑已有任务：确认后用新计划替换原任务，而不是再入队一个新任务。
			m.openEditEnqueueConfirm(plan, editID, func(m *model) tea.Cmd {
				return m.applyTaskEdit(editID, plan, sel)
			})
			return m, nil
		}
		m.openEnqueueConfirm(plan, func(m *model) tea.Cmd {
			return m.enqueue(plan, sel)
		})
		return m, nil

	case tea.WindowSizeMsg:
		m.clearSelection()
		m.width, m.height = msg.Width, msg.Height
		m.resizePanes()
		m.resizeModal()
		m.syncLogPane()
		return m, nil

	case queueEventMsg:
		// 无条件重挂监听：队列事件流不依赖执行状态（此前空闲或批次收尾时监听断链，
		// 导致入队后界面永远看不到执行）。不变式：只有 Init 与本分支挂 listenEvents，
		// 其他消息一律不得挂，保证任意时刻至多一个监听器在消费队列事件。
		m.wsSyncStatus()
		if m.evCh == nil {
			return m, m.handleQueueEvent(msg.evt)
		}
		return m, tea.Batch(m.handleQueueEvent(msg.evt), listenEvents(m.ctx, m.evCh))

	case wsScanMsg:
		return m, m.applyWsScan(msg)

	case fsChangedMsg:
		// 文件监听链与队列事件链同构：只有 Init 与本分支挂 listenFS。
		// 切换工作区时旧监听可能还交出一次信号，代次不对就丢掉，不能再挂一条。
		if msg.gen != m.wsWatchGen {
			return m, nil
		}
		m.wsSyncStatus()
		if m.wsEvCh == nil && m.wsWatch != nil {
			ctx := m.ctx
			if ctx == nil {
				ctx = context.Background()
			}
			m.wsEvCh = m.wsWatch.Start(ctx)
		}
		scan := m.scanWorkspace()
		var listen tea.Cmd
		if m.wsEvCh != nil {
			listen = listenFS(m.ctx, m.wsEvCh, m.wsWatchGen)
		}
		switch {
		case scan != nil && listen != nil:
			return m, tea.Batch(scan, listen)
		case listen != nil:
			return m, listen
		default:
			return m, scan
		}

	case tickMsg:
		if m.eventing && msg.runID == m.runID {
			return m, tickCmd(m.runID)
		}
		return m, nil

	case animTickMsg:
		// 动画 tick 常驻整个执行过程：暂停时冻结帧、恢复后接着转，
		// 结束（eventing 归零）后不再重挂，空闲时零开销。
		if m.eventing && msg.runID == m.runID {
			if m.pausedBatch == "" {
				m.frame++
			}
			return m, animTickCmd(m.runID)
		}
		return m, nil

	case uiTickMsg:
		// 界面动画只在需要时重挂：弹窗扫光结束、探测完成、闪烁结束后自然停止。
		m.uiTicking = false
		m.uiFrame++
		if m.modal != nil && m.modalAge < modalIntroFrames {
			m.modalAge++
		}
		if m.flash > 0 {
			m.flash--
		}
		if md := m.modal; md != nil && md.kind == modalProbe && md.probing {
			// 媒体信息弹窗的内容在视口里，旋转指示要跟着帧重新写入才会动。
			m.resizeModal()
		}
		return m, m.startUIAnim()

	case extractProbeMsg:
		return m, m.applyExtractProbe(msg)

	case mediaInfoMsg:
		return m, m.applyMediaInfo(msg)

	case logRefreshMsg:
		if msg.runID == m.runID {
			m.logRefreshScheduled = false
			if m.logDirty {
				m.syncLogPane()
				m.logDirty = false
			}
		}
		return m, nil

	case tea.BackgroundColorMsg:
		// 终端背景明暗变化时整体换配色；包级样式随之重建。
		m.applyBackground(msg.IsDark())
		return m, nil

	case tea.MouseClickMsg:
		return m, m.handleMouseClick(msg)
	case tea.MouseMotionMsg:
		return m, m.handleMouseMotion(msg)
	case tea.MouseReleaseMsg:
		return m, m.handleMouseRelease(msg)
	case tea.MouseWheelMsg:
		m.clearSelection()
		return m, m.handleMouse(msg)
	case tea.PasteMsg:
		m.clearSelection()
	}

	if key, ok := msg.(tea.KeyPressMsg); ok {
		m.clearSelection()
		if key.String() == "ctrl+c" {
			// 真正的停止放在 Run 退出之后：这里同步 Stop 会在事件通道塞满时把界面卡死。
			return m, tea.Quit
		}
		return m, m.handleKey(key)
	}
	if m.modal != nil {
		return m, m.updateModal(msg)
	}
	return m, nil
}

// handleKey 按当前状态分发按键：q 只退出 > 弹窗 > 输出查看 > 运行/暂停时的 esc > 全局键 > 任务列表。
// 文本框里的 q 仍是输入，不退出。
func (m *model) handleKey(key tea.KeyPressMsg) tea.Cmd {
	s := key.String()
	if s == "q" && !m.typingInField() {
		if m.modalHoldsQuit() {
			return nil
		}
		return m.requestQuit()
	}
	if m.modal != nil {
		return m.updateModal(key)
	}

	if m.cmdFocus {
		// Tab 聚焦命令区后，esc 先退回输出/列表，enter 等不作用于列表。
		switch s {
		case "esc":
			m.cmdFocus = false
			m.refreshRunHeights()
			return nil
		case "enter", "shift+tab":
			return nil
		}
	}
	if m.outputFocus {
		switch s {
		case "esc":
			m.leaveOutput()
			return nil
		case "enter", "shift+tab":
			return nil
		}
	}

	if (m.running || m.pausedBatch != "") && s == "esc" {
		return m.cancelRunning()
	}

	switch s {
	case "a":
		if m.focus == panelFiles {
			return m.openTaskFromWorkspace()
		}
		m.setStatus("任务列表只查看状态。按 w 到工作区，空格勾选，ctrl+a 全选，a 创建")
		return nil
	case "E":
		if m.focus == panelFiles {
			return m.openExtractModalForFile()
		}
		m.setStatus("任务列表只查看状态。按 w 到工作区，把光标移到视频上按 E 提取")
		return nil
	case "w":
		if m.focus == panelFiles {
			m.setFocus(panelRun)
		} else {
			m.setFocus(panelFiles)
		}
		return nil
	case "W":
		return m.openWorkspaceModal()
	case "p":
		m.openPresetList()
		return nil
	case "t":
		m.openThemeModal()
		return nil
	case "?":
		m.openHelpModal()
		return nil
	}
	if m.focus == panelFiles {
		return m.workspaceKeys(s)
	}
	return m.updateRunPanel(key)
}

// typingInField 表示当前按键会写进文本框。这时 q 是路径或参数里的字母，不是退出。
func (m *model) typingInField() bool {
	md := m.modal
	if md == nil || md.picking {
		return false
	}
	switch md.kind {
	case modalTask, modalPreset, modalRename, modalExtract, modalWorkspace:
	default:
		return false
	}
	if md.extract != nil && md.extract.inList {
		return false
	}
	if md.focus < 0 || md.focus >= len(md.fields) {
		return false
	}
	switch md.fields[md.focus].def.kind {
	case fieldBool, fieldChoice:
		return false
	default:
		return true
	}
}

// modalHoldsQuit 表示创建任务、预设管理或帮助还开着。这时 q 不退出程序，先用 esc 关掉弹窗。
func (m *model) modalHoldsQuit() bool {
	md := m.modal
	if md == nil || md.quitting {
		return false
	}
	switch md.kind {
	case modalTask, modalPreset, modalRename, modalPresetList, modalHelp, modalExtract, modalProbe, modalWorkspace, modalTheme:
		return true
	case modalConfirm:
		return len(md.jobs) > 0 || md.returnTo == returnPresetList
	default:
		return false
	}
}

// requestQuit 退出界面。正在执行 ffmpeg 时先确认，避免一次按键中止转码；
// 暂停在失败项上时没有进程在跑，直接退出。
func (m *model) requestQuit() tea.Cmd {
	if m.modal != nil && m.modal.quitting {
		return nil
	}
	if m.running && m.pausedBatch == "" {
		m.stopCreate()
		m.openConfirmModal("退出", "任务还在执行，退出会中止当前任务。\n\nenter 退出，esc 留下", func(m *model) tea.Cmd {
			return tea.Quit
		})
		if m.modal != nil {
			m.modal.quitting = true
		}
		return nil
	}
	return tea.Quit
}

// stopCreate 取消还没完成的任务扫描，避免退出确认打开后扫描结果再弹出。
func (m *model) stopCreate() {
	m.createSeq++
	m.creating = false
	if m.createCancel != nil {
		m.createCancel()
		m.createCancel = nil
	}
	if md := m.modal; md != nil && md.extract != nil {
		md.extract.stop()
	}
}

// cancelRunning 结束当前批次：暂停中中止，执行中取消。界面保持到队列收尾。
func (m *model) cancelRunning() tea.Cmd {
	if m.pausedBatch != "" {
		if m.queue != nil {
			m.queue.Decide(task.DecisionAbort)
		}
		m.clearPause("已发送中止指令")
		return nil
	}
	if m.queue != nil {
		m.queue.CancelCurrent()
		m.setStatus("已发送取消请求，等待正在执行的任务结束…")
	}
	return nil
}

// handleMouse 处理鼠标滚轮事件：任务面板滚动命令/日志，帮助弹窗滚动帮助文本，其余面板忽略。
func (m *model) handleMouse(msg tea.MouseWheelMsg) tea.Cmd {
	var cmd tea.Cmd
	switch {
	case m.modal != nil && (m.modal.kind == modalHelp || (m.modal.kind == modalConfirm && m.modal.vp.Height() > 0)):
		m.modal.vp, cmd = m.modal.vp.Update(msg)
	case m.modal != nil:
		return nil
	case m.running || m.queueViewActive():
		if m.cmdFocus {
			m.cmdVp, cmd = m.cmdVp.Update(msg)
			break
		}
		m.logVp, cmd = m.logVp.Update(msg)
		m.logFollow = m.logVp.AtBottom()
	}
	return cmd
}

// handleEvent 将 ffmpeg 事件写入全局日志与对应文件的日志，并更新进度条。
// 事件 Index 与 files 顺序一致，因此可直接定位到源文件条目。
func (m *model) handleEvent(e ffmpeg.Event) tea.Cmd {
	switch e.Type {
	case ffmpeg.EventProgress:
		// 进度不写日志。只更新当前子任务的快照，界面在下一次渲染时画出它自己的进度条。
		if e.Progress == nil || e.Index < 0 || e.Index >= len(m.files) {
			return nil
		}
		before := m.runBarH()
		m.files[e.Index].progress = *e.Progress
		m.files[e.Index].hasProgress = true
		if m.width > 0 && m.runBarH() != before {
			m.refreshRunHeights()
		}
		return nil
	case ffmpeg.EventCommandStart:
		m.current = e.Command
		m.runIdx = e.Index
		m.beginAttempt(e.Index)
		n := m.attemptNumber(e.Index)
		line := fmt.Sprintf("▶ 第 %d 次开始", n)
		m.recordLine(e.Index, line, fileRunning, logLineInfoStyle)
		if m.fileFollow {
			m.fileCursor = e.Index + 1
		}
	case ffmpeg.EventLog:
		m.recordLine(e.Index, "    "+e.Message, "", logLineDefaultStyle)
	case ffmpeg.EventCommandDone:
		ord, total := m.logOrdinal(e.Index, e.Total)
		m.recordLine(e.Index, fmt.Sprintf("✔ [%d/%d] 完成", ord, total), fileDone, logLineDoneStyle)
	case ffmpeg.EventCommandFailed:
		ord, total := m.logOrdinal(e.Index, e.Total)
		m.recordLine(e.Index, fmt.Sprintf("✘ [%d/%d] 失败: %s", ord, total, e.Message), fileFailed, logLineFailedStyle)
	case ffmpeg.EventCommandCanceled:
		ord, total := m.logOrdinal(e.Index, e.Total)
		m.recordLine(e.Index, fmt.Sprintf("− [%d/%d] 已取消", ord, total), fileCanceled, logLineInfoStyle)
	}
	if e.Type == ffmpeg.EventLog {
		m.logDirty = true
		if m.logRefreshScheduled {
			return nil
		}
		m.logRefreshScheduled = true
		runID := m.runID
		return tea.Tick(50*time.Millisecond, func(time.Time) tea.Msg { return logRefreshMsg{runID: runID} })
	}
	if e.Type == ffmpeg.EventCommandDone || e.Type == ffmpeg.EventCommandFailed || e.Type == ffmpeg.EventCommandCanceled {
		if e.Index == m.runIdx {
			m.current, m.runIdx = "", -1
			for i := len(m.files) - 1; i >= 0; i-- {
				if m.files[i].state == fileRunning {
					m.current, m.runIdx = m.files[i].cmd, i
					if m.fileFollow {
						m.fileCursor = i + 1
					}
					break
				}
			}
		}
	}
	// 当前命令变化时置顶固定区域行数会变，日志视口高度需同步重算。
	if m.running {
		m.refreshRunHeights()
	}
	m.syncLogPane()
	m.logDirty = false
	return nil
}

// recordLine 把一行输出同时写入全局日志与第 idx 个文件的日志；state 为空时不修改文件状态。
func (m *model) recordLine(idx int, line, state string, s lipgloss.Style) {
	if idx < 0 || idx >= len(m.files) {
		m.appendLog(line, s)
		return
	}
	it := &m.files[idx]
	if state != "" && state != it.state {
		// 同一子任务重试时先离开失败态，避免失败和完成各算一次进度。
		m.adjustCount(it.state, -1)
		m.adjustCount(state, 1)
		it.state = state
	}
	rendered := s.Render(line)
	it.logs = appendRendered(it.logs, rendered)
	m.logs = appendRendered(m.logs, rendered)
	if n := len(it.attempts); n > 0 {
		a := &it.attempts[n-1]
		if state != "" {
			a.status = state
		}
		a.lines = appendRendered(a.lines, rendered)
	}
}

// adjustCount 按文件状态增减进度计数。空状态与执行中不计入结果。
func (m *model) adjustCount(state string, delta int) {
	switch state {
	case fileDone:
		m.done += delta
	case fileFailed:
		m.failed += delta
	case fileCanceled:
		m.canceled += delta
	case fileSkipped:
		m.skipped += delta
	}
}

// appendFileLog 向日志缓冲追加一行（带样式），超过上限时丢弃旧行。
func appendFileLog(logs []string, line string, s lipgloss.Style) []string {
	return appendRendered(logs, s.Render(line))
}

func appendRendered(logs []string, rendered string) []string {
	logs = append(logs, rendered)
	if n := len(logs) - maxLogLines; n > 0 {
		// 用 slices.Delete 截掉前缀，释放已淘汰字符串的引用。
		logs = slices.Delete(logs, 0, n)
	}
	return logs
}

// buildFileItems 直接使用计划中的结构化任务，不依赖 ffmpeg 参数的位置。
func buildFileItems(jobs []command.Job) []fileItem {
	items := make([]fileItem, 0, len(jobs))
	for _, job := range jobs {
		items = append(items, fileItem{input: job.Input, output: job.Output, cmd: command.FormatCommand(job.Args)})
	}
	return items
}

func (m *model) appendLog(line string, s lipgloss.Style) {
	m.logs = appendFileLog(m.logs, line, s)
}

// bodyH 返回主体区可用行数（去掉顶栏 1、底栏 2）。
func (m model) bodyH() int {
	return max(m.height-3, 3)
}

// sideW 左侧面板栏宽度，rightW 右侧内容区宽度。
func (m *model) resizePanes() {
	const gutter = 1
	sideW := 34
	// 保证右侧内容区至少 46 列，窄终端时压缩左侧。左右之间留一列间隔。
	if right := m.width - sideW - gutter; right < 46 {
		sideW = max(24, m.width-46-gutter)
	}
	m.leftW = min(sideW, max(12, m.width-14))
	m.rightW = max(m.width-m.leftW-gutter, 12)
	if m.width < narrowWidth {
		m.leftW, m.rightW = m.width, m.width
	}

	m.logVp.SetWidth(max(m.rightW-2, 10))
	m.logVp.SetHeight(max(m.bodyH()-2, 3))
	m.bar.SetWidth(max(m.rightW-4, 10))
	// 视口实际高度按视图构成重算（预览头部/置顶命令/进度条占用的行数）。
	m.refreshRunHeights()
}

// 主任务把剩余高度留给子任务状态，子任务把剩余高度留给输出。
func (m *model) refreshRunHeights() {
	inner := max(m.bodyH()-2, 2)
	if h := m.narrowFilePaneH(); h > 0 {
		inner = max(inner-h-1, 2)
	}
	m.cmdVp.SetHeight(m.pinCmdMaxLines())
	if m.running || m.queueViewActive() {
		// 视口取固定区之外的剩余行数；空间紧张时给 1 行而不是强行撑高，
		// 否则「固定区 + 视口」会超出 inner，详情面板底部被顶出盒子。
		m.logVp.SetHeight(max(inner-m.taskChromeH(), 1))
	}
}

// narrowFilePaneH 是窄终端任务列表的实际行数，须给命令与日志保留空间。
func (m model) narrowFilePaneH() int {
	rows := len(m.files)
	if len(m.roster) > 0 {
		rows = len(m.roster)
	}
	if m.width >= narrowWidth || m.focus != panelRun || rows == 0 {
		return 0
	}
	return min(rows+1, max(1, min(6, m.bodyH()/4)))
}

// moveFilePane 移动任务面板左侧列表光标并刷新右侧内容；手动切换会停止自动跟随。
// 空闲时为预览文件列表（0 为“全部”），队列视图激活后为批次/子任务行。
func (m *model) moveFilePane(delta int) {
	hi := len(m.files) // 预览列表含“全部”项，可到 len(files)
	if len(m.roster) > 0 {
		hi = len(m.roster) - 1 // 队列列表无“全部”项
	}
	if hi < 0 {
		return
	}
	next := min(hi, max(0, m.fileCursor+delta))
	if next == m.fileCursor {
		return
	}
	m.jumpToRosterRow(next)
}

// jumpToRosterRow 把光标跳到列表第 idx 行并刷新右侧内容；手动跳转会停止自动跟随。
func (m *model) jumpToRosterRow(idx int) {
	m.fileCursor = idx
	if m.running {
		m.fileFollow = false
	}
	m.pinRosterCursor()
	if m.width > 0 && (m.running || len(m.roster) > 0) {
		m.refreshRunHeights()
	}
	m.syncLogPane()
}

// rosterRowAt 把屏幕格子换算成任务列表的行下标。列表内容在宽布局的左栏、
// 窄布局的顶部区块，都从第 2 行开始（第 0 行顶栏，第 1 行边框）。
// 返回 false 表示点击不在任务列表的行上。
func (m model) rosterRowAt(x, y int) (int, bool) {
	if m.modal != nil || len(m.roster) == 0 || m.width == 0 {
		return 0, false
	}
	h := m.bodyH() - 2
	if m.width < narrowWidth {
		if m.narrowFilePaneH() <= 0 {
			return 0, false
		}
		h = m.narrowFilePaneH()
	} else if x < 0 || x >= m.leftW {
		return 0, false // 宽布局只认左栏
	}
	if h <= 0 || y < 2 || y >= 2+h {
		return 0, false
	}
	start, end := windowBounds(len(m.roster), m.fileCursor, h)
	idx := start + (y - 2)
	if idx >= end {
		return 0, false
	}
	return idx, true
}

// pinRosterCursor 记录光标所在行，供事件重建列表后恢复位置。
func (m *model) pinRosterCursor() {
	if len(m.roster) == 0 {
		return
	}
	idx := clamp(m.fileCursor, 0, len(m.roster)-1)
	m.rosterPinBatch, m.rosterPinItem, m.rosterPinAttempt = m.roster[idx].batchID, m.roster[idx].itemID, m.roster[idx].attempt
	m.fileCursor = clamp(m.fileCursor, 0, max(len(m.roster)-1, 0))
}

// toggleRosterExpand 展开或折叠光标所在的主任务。
func (m *model) toggleRosterExpand() {
	if len(m.roster) == 0 {
		return
	}
	row := m.roster[clamp(m.fileCursor, 0, len(m.roster)-1)]
	if row.itemID != "" {
		return
	}
	if m.expanded == nil {
		m.expanded = make(map[string]bool)
	}
	open := false
	if m.fileCursor+1 < len(m.roster) {
		next := m.roster[m.fileCursor+1]
		open = next.batchID == row.batchID && next.itemID != ""
	}
	m.expanded[row.batchID] = !open
	m.rosterPinAttempt = 0
	m.pinRosterCursor()
	m.syncRoster()
}

// toggleItemAttempts 展开或折叠光标所在子任务下面的每一次。
func (m *model) toggleItemAttempts(row rosterRow) {
	if m.itemExpanded == nil {
		m.itemExpanded = make(map[string]bool)
	}
	open := false
	if m.fileCursor+1 < len(m.roster) {
		next := m.roster[m.fileCursor+1]
		open = next.batchID == row.batchID && next.itemID == row.itemID && next.attempt > 0
	}
	m.itemExpanded[row.batchID+"\n"+row.itemID] = !open
	m.rosterPinAttempt = 0
	m.pinRosterCursor()
	m.syncRoster()
}

// leaveOutput 退出子任务输出查看，上下键恢复为移动左侧列表。
func (m *model) leaveOutput() {
	m.outputFocus = false
	m.cmdFocus = false
	m.refreshRunHeights()
	m.setStatus("")
}

// openOutput 进入当前子任务的输出查看。
func (m *model) openOutput() {
	m.outputFocus = true
	m.cmdFocus = false
	m.fileFollow = false
	m.logFollow = true
	m.pinRosterCursor()
	m.syncLogPane()
	m.logVp.GotoBottom()
	m.setStatus("↑/↓ 滚动输出，esc 返回")
}

// scrollOutput 在输出查看中按行滚动，离开底部后暂停跟随新输出。
func (m *model) scrollOutput(delta int) {
	if delta < 0 {
		m.logVp.ScrollUp(-delta)
	} else if delta > 0 {
		m.logVp.ScrollDown(delta)
	}
	m.logFollow = m.logVp.AtBottom()
}

// toggleDetailPane 在命令区与输出区之间切换滚动焦点（Tab）。
// 聚焦哪一侧，↑/↓/pgup/pgdn/滚轮就滚动哪一侧，聚焦侧的标题用 ▸ 标出。
func (m *model) toggleDetailPane() {
	if row, ok := m.focusedRosterRow(); ok && row.itemID == "" {
		return // 主任务行没有命令区
	}
	if m.pinnedCmdText() == "" {
		m.setStatus("当前没有命令区，输出直接滚动")
		return
	}
	m.cmdFocus = !m.cmdFocus
	if !m.cmdFocus {
		// 从列表按 Tab 切到命令、再切回来时，输出也必须接管滚动键。
		// 进入命令区时不清 outputFocus，esc 才能先退命令、再退输出查看。
		m.outputFocus = true
	}
	m.refreshRunHeights()
}

// scrollCmdPane 滚动命令区（Tab 聚焦后 ↑/↓/pgup/pgdn 生效）。
func (m *model) scrollCmdPane(delta int) {
	if delta < 0 {
		m.cmdVp.ScrollUp(-delta)
	} else if delta > 0 {
		m.cmdVp.ScrollDown(delta)
	}
}

// syncCmdPane 按光标所在行刷新命令区内容与尺寸。
// 命令变化时回到顶部；同一条命令保持滚动位置。
func (m *model) syncCmdPane() {
	m.cmdVp.SetWidth(max(m.rightW-4, 10))
	m.cmdVp.SetHeight(m.pinCmdMaxLines())
	wrapped := ""
	if m.pinnedCmdText() != "" {
		wrapped = wrapText(m.cmdHighlighted(), max(m.rightW-4, 10))
	}
	if wrapped != m.cmdContent {
		m.cmdContent = wrapped
		m.cmdVp.SetContent(wrapped)
		m.cmdVp.GotoTop()
	}
}
func (m *model) followRunningItem() {
	m.outputFocus = false
	if len(m.roster) == 0 {
		if m.runIdx >= 0 && m.runIdx < len(m.files) && m.files[m.runIdx].state == fileRunning {
			m.fileFollow = true
			m.fileCursor = m.runIdx + 1
			m.logFollow = true
			m.syncLogPane()
		}
		return
	}
	for i, row := range m.roster {
		if row.state == fileRunning && row.attempt > 0 {
			m.fileCursor = i
			m.rosterPinBatch, m.rosterPinItem, m.rosterPinAttempt = row.batchID, row.itemID, row.attempt
			m.fileFollow = true
			m.logFollow = true
			m.syncLogPane()
			return
		}
	}
	for i, row := range m.roster {
		if row.state == fileRunning && row.itemID != "" {
			m.fileCursor = i
			m.rosterPinBatch, m.rosterPinItem, m.rosterPinAttempt = row.batchID, row.itemID, 0
			m.fileFollow = true
			m.logFollow = true
			m.syncLogPane()
			return
		}
	}
}

// queueViewActive 表示任务面板右侧当前展示队列视图（批次+子任务）
// 而不是命令预览；从入队到用户重新生成配置前保持为真。
func (m model) queueViewActive() bool {
	return len(m.roster) > 0
}

// 队列视图激活且未运行时，批次/子任务行显示该子任务的错误尾部；批次行为摘要。
func (m *model) syncLogPane() {
	m.syncCmdPane()
	if len(m.roster) > 0 {
		m.syncRosterLogPane()
		return
	}
	var lines []string
	switch idx := m.fileCursor - 1; {
	case len(m.files) == 0:
	case idx < 0:
		lines = m.logs
	case idx < len(m.files):
		lines = m.files[idx].logs
	}
	m.setLogContent(wrapText(strings.Join(lines, "\n"), m.rightW-2))
}

// syncRosterLogPane 按批次列表光标刷新右侧输出区。
// 主任务行不放子任务日志；子任务行只放该任务自己的 ffmpeg 输出。
func (m *model) syncRosterLogPane() {
	if len(m.roster) == 0 {
		return
	}
	row := m.roster[clamp(m.fileCursor, 0, len(m.roster)-1)]
	var lines []string
	switch {
	case row.itemID == "":
		lines = m.batchItemLines(row.batchID)
	case row.attempt > 0:
		m.setLogContent(wrapText(strings.Join(m.oneAttemptLines(row), "\n"), m.rightW-2))
		return
	default:
		lines = m.attemptListLines(row)
	}
	m.setLogContent(wrapText(strings.Join(lines, "\n"), m.rightW-2))
}

// setLogContent 写入输出视口。
func (m *model) setLogContent(content string) {
	m.logVp.SetContent(content)
	if m.logFollow {
		m.logVp.GotoBottom()
	}
}

// subtaskStatusLine 是子任务固定区的一行状态，不随输出滚动。
func (m model) subtaskStatusLine() string {
	text := "状态：" + m.focusedItemStateText()
	if n := m.focusedAttemptNumber(); n > 0 {
		text += fmt.Sprintf(" · 第 %d 次", n)
	}
	if row, ok := m.focusedRosterRow(); ok && m.queue != nil {
		if snap, ok := m.batchByID(row.batchID); ok {
			for _, it := range snap.Items {
				if it.ID != row.itemID || it.Status != task.StatusFailed || it.Error == "" {
					continue
				}
				errLine := it.Error
				if i := strings.IndexByte(errLine, '\n'); i >= 0 {
					errLine = errLine[:i]
				}
				text += "  " + errLine
				break
			}
		}
	}
	return "  " + descStyle.Render(truncateText(text, max(m.rightW-4, 4))) + "\n"
}

// focusedItemStateText 返回当前子任务的中文状态。
func (m model) focusedItemStateText() string {
	if row, ok := m.focusedRosterRow(); ok && row.itemID != "" {
		return fileStateText(row.state)
	}
	if m.runIdx >= 0 && m.runIdx < len(m.files) {
		return fileStateText(m.files[m.runIdx].state)
	}
	return "等待"
}

// focusedFileIndex 返回当前子任务在 files 中的下标。主任务行没有对应文件。
func (m model) focusedFileIndex() int {
	if row, ok := m.focusedRosterRow(); ok {
		if row.itemID != "" && row.batchID == m.filesBatch {
			if idx := itemIndexOf(row.itemID); idx >= 0 && idx < len(m.files) {
				return idx
			}
		}
		return -1
	}
	if m.runIdx >= 0 && m.runIdx < len(m.files) {
		return m.runIdx
	}
	return -1
}

// focusedAttemptNumber 返回光标这一次的序号；停在子任务上时返回最近一次。
func (m model) focusedAttemptNumber() int {
	if row, ok := m.focusedRosterRow(); ok && row.attempt > 0 {
		return row.attempt
	}
	if idx := m.focusedFileIndex(); idx >= 0 {
		if n := m.attemptNumber(idx); n > 0 {
			return n
		}
	}
	row, ok := m.focusedRosterRow()
	if m.queue == nil || !ok {
		return 0
	}
	snap, ok := m.batchByID(row.batchID)
	if !ok {
		return 0
	}
	for _, it := range snap.Items {
		if it.ID == row.itemID {
			return it.Attempts
		}
	}
	return 0
}

// attemptNumber 返回该文件最后一次执行的序号。
func (m model) attemptNumber(idx int) int {
	if idx < 0 || idx >= len(m.files) || len(m.files[idx].attempts) == 0 {
		return 0
	}
	return m.files[idx].attempts[len(m.files[idx].attempts)-1].n
}

// beginAttempt 为一次新的执行记一节输出。
func (m *model) beginAttempt(idx int) {
	if idx < 0 || idx >= len(m.files) {
		return
	}
	it := &m.files[idx]
	n := len(it.attempts) + 1
	if m.queue != nil && m.activeBatch != "" {
		if snap, ok := m.batchByID(m.activeBatch); ok && idx < len(snap.Items) && snap.Items[idx].Attempts > n {
			n = snap.Items[idx].Attempts
		}
	}
	it.attempts = append(it.attempts, attemptLog{n: n, status: fileRunning})
	it.progress = ffmpeg.Progress{}
	it.hasProgress = false
	m.logFollow = true
}

// oneAttemptLines 返回左侧选中的这一次的输出。
func (m model) oneAttemptLines(row rosterRow) []string {
	if row.batchID == m.filesBatch {
		if idx := itemIndexOf(row.itemID); idx >= 0 && idx < len(m.files) {
			for _, a := range m.files[idx].attempts {
				if a.n != row.attempt {
					continue
				}
				if len(a.lines) == 0 {
					break
				}
				return a.lines
			}
		}
	}
	if m.queue != nil {
		if snap, ok := m.batchByID(row.batchID); ok {
			for _, it := range snap.Items {
				if it.ID != row.itemID {
					continue
				}
				n := row.attempt
				if n >= 1 && n <= len(it.AttemptLogs) && len(it.AttemptLogs[n-1]) > 0 {
					out := make([]string, len(it.AttemptLogs[n-1]))
					for i, line := range it.AttemptLogs[n-1] {
						style := logLineDefaultStyle
						if i == len(it.AttemptLogs[n-1])-1 && it.Status == task.StatusFailed && n == it.Attempts {
							style = logLineFailedStyle
						}
						out[i] = style.Render(line)
					}
					return out
				}
				if n == it.Attempts && len(it.StderrTail) > 0 {
					out := make([]string, len(it.StderrTail))
					for i, line := range it.StderrTail {
						out[i] = logLineDefaultStyle.Render(line)
					}
					return out
				}
				if n == it.Attempts && it.Error != "" {
					return []string{logLineFailedStyle.Render(it.Error)}
				}
			}
		}
	}
	return []string{descStyle.Render("这次输出未保留")}
}

// attemptListLines 是子任务右侧的次数列表，不含 ffmpeg 输出。
func (m model) attemptListLines(row rosterRow) []string {
	snaps := m.attemptSnapshots(row.batchID, row.itemID)
	if len(snaps) == 0 {
		return []string{descStyle.Render("还没有执行")}
	}
	lines := make([]string, 0, len(snaps))
	for _, a := range snaps {
		lines = append(lines, descStyle.Render(fmt.Sprintf("第 %d 次  %s", a.n, fileStateText(a.status))))
		if a.status != fileFailed {
			continue
		}
		for _, ln := range m.oneAttemptLines(rosterRow{batchID: row.batchID, itemID: row.itemID, attempt: a.n}) {
			if strings.Contains(ln, "这次输出未保留") || strings.Contains(ln, "（无输出）") {
				continue
			}
			lines = append(lines, ln)
		}
	}
	return lines
}

// batchItemLines 是主任务下的子任务状态，不含 ffmpeg 输出。
func (m model) batchItemLines(batchID string) []string {
	if m.queue == nil {
		return []string{descStyle.Render("暂无子任务")}
	}
	snap, ok := m.batchByID(batchID)
	if !ok || snap == nil {
		return []string{descStyle.Render("任务已不在队列中")}
	}
	var lines []string
	for _, it := range snap.Items {
		if it.Removed {
			continue
		}
		line := itemStateText(it.Status) + "  " + filepath.Base(it.Input)
		if it.Label != "" {
			line += "  · " + it.Label
		}
		if it.Attempts > 0 {
			line += fmt.Sprintf("  第 %d 次", it.Attempts)
		}
		if label := m.itemProgressLabel(batchID, it.ID, it.Status); label != "" {
			line += "  " + label
		}
		style := descStyle
		switch it.Status {
		case task.StatusFailed:
			style = logLineFailedStyle
		case task.StatusDone:
			style = logLineDoneStyle
		case task.StatusRunning:
			style = subtitleStyle
		}
		lines = append(lines, style.Render(line))
	}
	if len(lines) == 0 {
		lines = append(lines, descStyle.Render("没有子任务"))
	}
	return lines
}

// fileStateText 把界面里的文件状态转成中文。
func fileStateText(state string) string {
	switch state {
	case fileRunning:
		return "执行中"
	case filePaused:
		return "已暂停"
	case fileDone:
		return "已完成"
	case fileFailed:
		return "失败"
	case fileSkipped:
		return "已跳过"
	case fileCanceled:
		return "已取消"
	default:
		return "等待"
	}
}

// itemStateText 返回子任务状态的中文名。
func itemStateText(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return "执行中"
	case task.StatusDone:
		return "已完成"
	case task.StatusFailed:
		return "失败"
	case task.StatusSkipped:
		return "已跳过"
	case task.StatusCanceled:
		return "已取消"
	case task.StatusInterrupted:
		return "已中断"
	default:
		return "等待"
	}
}

// quitCleanup 退出前停止队列并等待最终落盘，再删除还没来得及处理移除事件的任务。
// 删除后立即退出时事件可能仍留在通道里，这里必须直接清库，避免重启后任务复活。
func (m model) quitCleanup() error {
	if m.createCancel != nil {
		m.createCancel()
	}
	if m.wsWatch != nil {
		_ = m.wsWatch.Close()
	}
	var errs []error
	if m.queue != nil {
		if err := m.queue.Stop(); err != nil {
			errs = append(errs, fmt.Errorf("停止任务队列: %w", err))
		}
	}
	if m.db != nil {
		for id := range m.forget {
			if err := m.db.DeleteTask(id); err != nil {
				errs = append(errs, fmt.Errorf("删除任务记录 %s: %w", id, err))
			}
		}
	}
	return errors.Join(errs...)
}

// itemState 把子任务状态转成文件列表标记所用的常量。
func itemState(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return fileRunning
	case task.StatusDone:
		return fileDone
	case task.StatusFailed:
		return fileFailed
	case task.StatusCanceled, task.StatusInterrupted:
		return fileCanceled
	case task.StatusSkipped:
		return fileSkipped
	default:
		return filePending
	}
}

// batchState 汇总主任务行使用的状态标记。
func batchState(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return fileRunning
	case task.StatusPaused:
		return filePaused
	case task.StatusDone:
		return fileDone
	case task.StatusFailed:
		return fileFailed
	case task.StatusCanceled, task.StatusInterrupted:
		return fileCanceled
	default:
		return filePending
	}
}

// batchStateText 批次行的中文状态词。
func batchStateText(s task.Status) string {
	switch s {
	case task.StatusRunning:
		return "执行中"
	case task.StatusPaused:
		return "已暂停"
	case task.StatusDone:
		return "已完成"
	case task.StatusFailed:
		return "失败"
	case task.StatusCanceled:
		return "已取消"
	case task.StatusInterrupted:
		return "已中断"
	default:
		return "等待执行"
	}
}

// itemAttemptsOpen 表示这个子任务的次数是否展开。正在执行或已经失败时默认展开，方便直接看输出。
func (m *model) itemAttemptsOpen(b *task.Batch, it *task.Item) bool {
	if m.itemExpanded != nil {
		if v, ok := m.itemExpanded[b.ID+"\n"+it.ID]; ok {
			return v
		}
	}
	if it.Status == task.StatusRunning || it.Status == task.StatusFailed {
		return true
	}
	return false
}

// attemptSnap 是左侧次数行需要的序号和状态。
type attemptSnap struct {
	n      int
	status string
}

// attemptSnapshots 返回一个子任务的各次执行。当前批次优先用界面里记下的输出。
func (m model) attemptSnapshots(batchID, itemID string) []attemptSnap {
	if batchID == m.filesBatch {
		if idx := itemIndexOf(itemID); idx >= 0 && idx < len(m.files) && len(m.files[idx].attempts) > 0 {
			out := make([]attemptSnap, len(m.files[idx].attempts))
			for i, a := range m.files[idx].attempts {
				st := a.status
				if st == "" {
					st = filePending
				}
				out[i] = attemptSnap{n: a.n, status: st}
			}
			return out
		}
	}
	if m.queue == nil {
		return nil
	}
	snap, ok := m.batchByID(batchID)
	if !ok {
		return nil
	}
	for _, it := range snap.Items {
		if it.ID != itemID || it.Attempts <= 0 {
			continue
		}
		out := make([]attemptSnap, it.Attempts)
		for i := 1; i <= it.Attempts; i++ {
			st := fileFailed
			if i == it.Attempts {
				st = itemState(it.Status)
			}
			out[i-1] = attemptSnap{n: i, status: st}
		}
		return out
	}
	return nil
}

// syncRosterFromStore 重新读取数据库后再建列表。启动、删除和任务移出队列时用它。
func (m *model) syncRosterFromStore() {
	m.reloadSaved()
	m.syncRoster()
}

// syncRoster 从队列快照和已保存的任务重建左侧列表（含展开的子任务行），
// 并尽量把光标恢复到钉住的行。队列里的状态优先于数据库里的副本。
func (m *model) syncRoster() {
	m.syncRosterSnapshot(m.refreshLiveBatches())
}

// syncRosterSnapshot 用调用方已取得的一份队列快照重建列表，避免一次事件重复 Copies。
func (m *model) syncRosterSnapshot(live []*task.Batch) {
	rows := make([]rosterRow, 0, 8)
	for _, b := range m.rosterBatchesSnapshot(live) {
		// 主任务行只放名称；状态、完成数和进度条由 rosterRowView 按当前快照渲染，
		// 避免同一行里重复写两遍状态。
		rows = append(rows, rosterRow{
			batchID: b.ID,
			title:   b.Name,
			state:   batchState(b.Status),
		})
		open, seen := m.expanded[b.ID]
		if !seen {
			open = b.Status == task.StatusRunning || b.Status == task.StatusPaused
		}
		if !open {
			continue
		}
		for _, it := range b.Items {
			if it.Removed {
				continue
			}
			cmd := command.FormatCommand(it.PlanArgs)
			rows = append(rows, rosterRow{
				batchID: b.ID,
				itemID:  it.ID,
				title:   itemTitle(it),
				state:   itemState(it.Status),
				cmd:     cmd,
			})
			if !m.itemAttemptsOpen(b, it) {
				continue
			}
			for _, a := range m.attemptSnapshots(b.ID, it.ID) {
				rows = append(rows, rosterRow{
					batchID: b.ID,
					itemID:  it.ID,
					attempt: a.n,
					title:   fmt.Sprintf("第 %d 次", a.n),
					state:   a.status,
					cmd:     cmd,
				})
			}
		}
	}
	m.roster = rows
	// 恢复光标到钉住的行；找不到时夹取到有效范围。
	exact, fallback := -1, -1
	for i, row := range rows {
		if row.batchID != m.rosterPinBatch || row.itemID != m.rosterPinItem {
			continue
		}
		if row.attempt == 0 {
			fallback = i
		}
		if row.attempt == m.rosterPinAttempt {
			exact = i
			break
		}
	}
	switch {
	case exact >= 0:
		m.fileCursor = exact
	case fallback >= 0:
		m.fileCursor = fallback
	default:
		m.fileCursor = clamp(m.fileCursor, 0, max(len(rows)-1, 0))
	}
	if m.outputFocus {
		rowOK := m.fileCursor >= 0 && m.fileCursor < len(m.roster) && m.roster[m.fileCursor].attempt > 0
		if !rowOK {
			m.outputFocus = false
		}
	}
	if m.cmdFocus && m.pinnedCmdText() == "" {
		m.cmdFocus = false
	}
	if m.width > 0 && (m.running || len(rows) > 0) {
		m.refreshRunHeights()
	}
}

// handleDone 收尾一次执行：更新计数与提示，应用运行期间暂存的计划。
func (m *model) handleDone(err error) tea.Cmd {
	m.eventing = false
	m.runErr = err
	m.elapsed = m.elapsedNow().Round(time.Second)
	m.running = false
	switch {
	case errors.Is(err, context.Canceled) || errors.Is(err, context.DeadlineExceeded):
		for i := range m.files {
			if m.files[i].state == filePending || m.files[i].state == fileRunning {
				m.files[i].state = fileCanceled
				m.canceled++
			}
		}
		m.setStatus("批处理已取消，配置与日志已保留")
	case err != nil:
		m.setStatus("× 批处理已结束: " + err.Error())
	default:
		m.setStatus("✔ 批处理完成")
	}
	if m.storeErr != nil {
		// 落盘失败独立粘住，不能被这次批处理的普通完成结果覆盖。
		m.setStatus("× 保存任务记录失败: " + m.storeErr.Error())
	}
	m.current = ""
	m.runIdx = -1
	m.activeBatch = ""
	m.pausedBatch = ""
	m.logDirty = false
	m.logRefreshScheduled = false
	m.refreshRunHeights()
	m.syncLogPane()
	return nil
}

// progressNumbers 返回当前应展示的进度。队列视图以光标所在主任务的快照为准，
// 完成数只计完成、跳过和取消；失败单独显示，重试不会把同一次失败再算进去。
func (m model) progressNumbers() (settled, failed, skipped, canceled, total int, paused bool) {
	if snap, ok := m.focusedSnapshot(); ok {
		c := snap.Counts()
		paused = m.running && snap.ID == m.activeBatch && snap.Status == task.StatusPaused
		return c.Done + c.Skipped + c.Canceled, c.Failed, c.Skipped, c.Canceled, c.Total, paused
	}
	return m.done + m.skipped + m.canceled, m.failed, m.skipped, m.canceled, m.total, m.pausedBatch != ""
}

// focusedBatchRunning 只有光标所在的 active batch 才使用全局执行态和实时计时。
// 执行 A 时查看 B，B 必须按自己的快照画完成状态与耗时。
func (m model) focusedBatchRunning() bool {
	if !m.running {
		return false
	}
	snap, ok := m.focusedSnapshot()
	return !ok || snap.ID == m.activeBatch
}

// liveItemProgress 返回光标所在、且正在执行的那一次的 ffmpeg 进度。
// 主任务行、已结束的子任务、以及不是当前这一次的历史输出都不带实时进度。
func (m model) liveItemProgress() (ffmpeg.Progress, bool) {
	return m.fileProgress(m.progressFileIndex())
}

// progressFileIndex 定位当前要展示进度的子任务。没有队列列表时用正在执行的文件。
func (m model) progressFileIndex() int {
	if row, ok := m.focusedRosterRow(); ok {
		if row.itemID == "" || row.batchID != m.filesBatch {
			return -1
		}
		idx := itemIndexOf(row.itemID)
		if row.attempt > 0 && row.attempt != m.attemptNumber(idx) {
			return -1
		}
		return idx
	}
	if m.runIdx >= 0 && m.runIdx < len(m.files) {
		return m.runIdx
	}
	return -1
}

// fileProgress 返回仍在执行的子任务进度。结束后不再把它当成当前进度。
func (m model) fileProgress(idx int) (ffmpeg.Progress, bool) {
	if idx < 0 || idx >= len(m.files) || !m.files[idx].hasProgress || m.files[idx].state != fileRunning {
		return ffmpeg.Progress{}, false
	}
	return m.files[idx].progress, true
}

// itemProgressLabel 给列表一行用的短进度：有总时长时是百分比，否则是已处理时长。
func (m model) itemProgressLabel(batchID, itemID string, status task.Status) string {
	if status != task.StatusRunning || batchID != m.filesBatch {
		return ""
	}
	p, ok := m.fileProgress(itemIndexOf(itemID))
	if !ok {
		return ""
	}
	return progressLabel(p)
}

// focusedSnapshot 返回光标所在主任务；没有队列列表时返回当前正在执行的批次。
func (m model) focusedSnapshot() (*task.Batch, bool) {
	id := m.activeBatch
	if row, ok := m.focusedRosterRow(); ok {
		id = row.batchID
	}
	if id == "" {
		return nil, false
	}
	return m.batchByID(id)
}

// batchByID 先取 liveBatches 里的队列副本；快照还没刷新到（刚入队、尚未重建列表）时
// 才回落到逐条加锁深拷贝，最后取数据库里的任务。渲染路径正常只走第一步。
func (m model) batchByID(id string) (*task.Batch, bool) {
	if id == "" {
		return nil, false
	}
	if b, ok := m.liveBatches[id]; ok && b != nil {
		return b, true
	}
	if m.queue != nil {
		if b, ok := m.queue.BatchCopy(id); ok {
			return b, true
		}
	}
	for _, b := range m.savedList {
		if b != nil && b.ID == id {
			return b, true
		}
	}
	return nil, false
}

// refreshLiveBatches 从队列取一份深拷贝快照，刷新 liveBatches 并按队列顺序返回。
func (m *model) refreshLiveBatches() []*task.Batch {
	m.liveBatches = nil
	if m.queue == nil {
		return nil
	}
	copies := m.queue.Copies()
	live := make(map[string]*task.Batch, len(copies))
	ordered := make([]*task.Batch, 0, len(copies))
	for _, b := range copies {
		if b != nil {
			live[b.ID] = b
			ordered = append(ordered, b)
		}
	}
	m.liveBatches = live
	return ordered
}

// rosterBatches 返回列表要显示的主任务：队列里的实时副本在前，库里没出现在队列中的历史任务在后。
// 队列副本与 liveBatches 取自同一份快照，界面读取和这次建列表看到的内容一致。
func (m *model) rosterBatches() []*task.Batch {
	return m.rosterBatchesSnapshot(m.refreshLiveBatches())
}

// rosterBatchesSnapshot 合并已经刷进 liveBatches 的队列快照与历史任务。
func (m *model) rosterBatchesSnapshot(live []*task.Batch) []*task.Batch {
	out := make([]*task.Batch, 0, len(live)+len(m.savedList))
	out = append(out, live...)
	for _, b := range m.savedList {
		if b == nil {
			continue
		}
		if _, inQueue := m.liveBatches[b.ID]; inQueue {
			continue
		}
		out = append(out, b)
	}
	return out
}

// reloadSaved 从数据库重新读取任务列表。未打开数据库时保持原样。
func (m *model) reloadSaved() {
	if m.db == nil {
		return
	}
	list, err := m.db.ListTasks()
	if err != nil {
		m.setStatus("× 读取任务失败: " + err.Error())
		return
	}
	m.savedList = list
}

// focusedBatchRow 返回光标所在的主任务行。
func (m model) focusedBatchRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.itemID != "" {
		return rosterRow{}, false
	}
	return row, true
}

// focusedItemRow 返回光标所在的子任务行（不是某一次）。
func (m model) focusedItemRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.itemID == "" || row.attempt > 0 {
		return rosterRow{}, false
	}
	return row, true
}

// focusedAttemptRow 返回光标所在的一次执行。
func (m model) focusedAttemptRow() (rosterRow, bool) {
	row, ok := m.focusedRosterRow()
	if !ok || row.attempt <= 0 {
		return rosterRow{}, false
	}
	return row, true
}

func (m model) focusedRosterRow() (rosterRow, bool) {
	if len(m.roster) == 0 || m.fileCursor < 0 || m.fileCursor >= len(m.roster) {
		return rosterRow{}, false
	}
	return m.roster[m.fileCursor], true
}

// queueEventWhenIdle 报告该事件在没有批次执行时也要刷新任务列表。
func queueEventWhenIdle(t task.QueueEventType) bool {
	switch t {
	case task.QueueBatchAdded, task.QueueBatchStarted, task.QueueBatchRemoved, task.QueueStopped,
		task.QueueBatchCanceled, task.QueueBatchDone, task.QueueBatchFailed, task.QueueItemCanceled:
		return true
	default:
		return false
	}
}

// elapsedNow 返回当前执行耗时；暂停等待决策期间冻结到暂停时刻，
// 恢复执行时把暂停时长从起点扣除，保证“子任务失败等待决策”不算进任务耗时。
func (m model) elapsedNow() time.Duration {
	end := time.Now()
	if !m.pausedAt.IsZero() {
		end = m.pausedAt
	}
	return end.Sub(m.startAt)
}

// markItemStart 记下子任务本次开始的时刻，执行中的子任务按它算自己的耗时。
func (m *model) markItemStart(batchID, itemID string) {
	if batchID == "" || itemID == "" {
		return
	}
	if m.itemStart == nil {
		m.itemStart = make(map[string]time.Time, 4)
	}
	m.itemStart[itemStartKey(batchID, itemID)] = time.Now()
}

// itemStartKey 是子任务开始时刻表的键：主任务 ID 与子任务 ID 拼在一起。
func itemStartKey(batchID, itemID string) string {
	return batchID + "\x00" + itemID
}

// setStatus 更新临时提示，并按它是否占详情行数重算滚动区高度。
func (m *model) setStatus(msg string) {
	if m.statusMsg == msg {
		return
	}
	m.statusMsg = msg
	if m.width > 0 {
		m.refreshRunHeights()
	}
}

// clearPause 在决策已经发出后结束界面上的暂停态，避免连按被当成下一次决策。
func (m *model) clearPause(msg string) {
	m.pausedBatch = ""
	m.resumeTimer()
	m.setStatus(msg)
}

// pauseTimer 在进入暂停等待决策时冻结计时。
func (m *model) pauseTimer() {
	if m.pausedAt.IsZero() {
		m.pausedAt = time.Now()
	}
}

// resumeTimer 在暂停结束（恢复执行或批次收尾）时把暂停时长从起点扣除。
func (m *model) resumeTimer() {
	if m.pausedAt.IsZero() {
		return
	}
	m.startAt = m.startAt.Add(time.Since(m.pausedAt))
	m.pausedAt = time.Time{}
}

// itemIndexOf 把子任务 ID（"001" 形式）转换成文件列表下标。
func itemIndexOf(itemID string) int {
	n, err := strconv.Atoi(strings.TrimSpace(itemID))
	if err != nil {
		return -1
	}
	return n - 1
}

// itemTitle 是子任务在列表里的展示名：源文件名加上它在做什么。
// 同一个视频可能产出多条子任务（提取音频、提取字幕、去轨道），靠标签区分。
func itemTitle(it *task.Item) string {
	title := filepath.Base(it.Input)
	if it.Label != "" {
		title += " · " + it.Label
	}
	return title
}

// buildQueueItems 把队列批次快照转换成任务面板的文件列表。
func buildQueueItems(items []*task.Item) []fileItem {
	fs := make([]fileItem, 0, len(items))
	for _, it := range items {
		fs = append(fs, fileItem{
			input:   it.Input,
			output:  it.Output,
			cmd:     command.FormatCommand(it.PlanArgs),
			state:   itemState(it.Status),
			removed: it.Removed,
		})
	}
	return fs
}

// syncFilesRemoved 让执行面板跟上子任务删除：被删掉的子任务不再计入日志序号和总数。
func (m *model) syncFilesRemoved() {
	if len(m.files) == 0 || m.filesBatch == "" {
		return
	}
	snap, ok := m.batchByID(m.filesBatch)
	if !ok {
		return
	}
	total := 0
	for i, it := range snap.Items {
		if i >= len(m.files) || it == nil {
			break
		}
		m.files[i].removed = it.Removed
		if !it.Removed {
			total++
		}
	}
	// 只有正在执行的这个批次才改顶部计数，避免动到别的批次的统计。
	if m.running && m.filesBatch == m.activeBatch && total > 0 {
		m.total = total
	}
}

// logOrdinal 返回日志里 [名次/总数] 的两个数字。删除子任务后总数会变小，
// 名次和总数必须都按未删除的子任务算，否则会出现 [3/2]。
// 没有子任务被删除时沿用事件自带的总数，保持既有日志格式。
func (m *model) logOrdinal(idx, fallbackTotal int) (int, int) {
	removed, total, ord := false, 0, 0
	for i := range m.files {
		if m.files[i].removed {
			removed = true
			continue
		}
		total++
		if i == idx {
			ord = total
		}
	}
	if !removed || total == 0 {
		return idx + 1, fallbackTotal
	}
	if ord == 0 {
		// 被删除的子任务自己也会收到一条取消日志，名次不能超过总数。
		ord = min(idx+1, total)
	}
	return ord, total
}

// handleQueueEvent 把队列事件映射到既有执行状态。ffmpeg 日志与进度都走 handleEvent；
// 起停状态仍由队列子任务事件驱动，避免和进度快照重复计数。
func (m *model) handleQueueEvent(e task.QueueEvent) tea.Cmd {
	if e.Type == task.QueueStoreError {
		m.storeErr = e.Err
		if m.storeErr == nil {
			m.storeErr = errors.New("未知错误")
		}
		m.setStatus("× 保存任务记录失败: " + m.storeErr.Error())
		return nil
	}
	// ffmpeg 日志与进度事件不改变任务和子任务状态，不必为它们逐条深拷贝整个队列；
	// 状态变化走下面的事件，进入时才刷新快照。
	if e.Type == task.QueueFFmpeg {
		if !m.running || e.BatchID != m.activeBatch || e.FFmpegEvt == nil {
			return nil
		}
		switch e.FFmpegEvt.Type {
		case ffmpeg.EventLog, ffmpeg.EventProgress:
			evt := *e.FFmpegEvt
			// 执行器发出的下标可能是 0；以子任务 ID 为准，避免第二条任务的输出写进第一条。
			if idx := itemIndexOf(e.ItemID); idx >= 0 {
				evt.Index = idx
			}
			if m.total > 0 {
				evt.Total = m.total
			}
			return m.handleEvent(evt)
		default:
			return nil
		}
	}
	live := m.refreshLiveBatches()
	// 子任务可能被删除：先让执行面板的序号和总数跟上快照。
	m.syncFilesRemoved()
	// 入队、开始、删除、取消以及子任务删除都要在空闲时刷新列表。
	// 正在执行的批次的结束事件仍走下面的收尾；其他批次的结束只刷新列表。
	if !m.running && !queueEventWhenIdle(e.Type) {
		return nil
	}
	var cmd tea.Cmd
	switch e.Type {
	case task.QueueBatchAdded:
		// 入队时的状态提示由 tryStartRun 设置，这里不再覆盖。
	case task.QueueBatchStarted:
		cmd = m.applyBatchStart(e.BatchID)
		// 默认把光标钉在新批次的批次行上，保持其展开视图。
		m.rosterPinBatch, m.rosterPinItem, m.rosterPinAttempt = e.BatchID, "", 0
	case task.QueueItemStarted:
		// 决策（重试/跳过）已生效，队列恢复执行：把暂停时长从总耗时扣除。
		m.pausedBatch = ""
		m.resumeTimer()
		m.markItemStart(e.BatchID, e.ItemID)
		if idx := itemIndexOf(e.ItemID); idx >= 0 && idx < len(m.files) {
			cmd = m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandStart, Index: idx, Total: m.total, Command: m.files[idx].cmd})
			// 正在看这个子任务时，重试后光标跟到新的一次；浏览其他任务时不抢走光标。
			if m.fileFollow || (m.rosterPinBatch == e.BatchID && m.rosterPinItem == e.ItemID) {
				m.rosterPinBatch, m.rosterPinItem = e.BatchID, e.ItemID
				m.rosterPinAttempt = m.attemptNumber(idx)
			}
		}
	case task.QueueItemDone:
		if idx := itemIndexOf(e.ItemID); idx >= 0 && idx < len(m.files) {
			cmd = m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandDone, Index: idx, Total: m.total})
		}
	case task.QueueItemFailed:
		if idx := itemIndexOf(e.ItemID); idx >= 0 && idx < len(m.files) {
			msg := ""
			if e.Err != nil {
				msg = e.Err.Error()
			}
			cmd = m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandFailed, Index: idx, Total: m.total, Message: msg})
		}
	case task.QueueItemCanceled:
		if m.running && e.BatchID == m.activeBatch {
			if idx := itemIndexOf(e.ItemID); idx >= 0 && idx < len(m.files) {
				cmd = m.handleEvent(ffmpeg.Event{Type: ffmpeg.EventCommandCanceled, Index: idx, Total: m.total})
			}
		}
	case task.QueueItemSkipped:
		m.resumeTimer()
		m.pausedBatch = ""
		if idx := itemIndexOf(e.ItemID); idx >= 0 && idx < len(m.files) {
			ord, total := m.logOrdinal(idx, m.total)
			m.recordLine(idx, fmt.Sprintf("− [%d/%d] 已跳过", ord, total), fileSkipped, logLineInfoStyle)
			m.syncLogPane()
		}
	case task.QueueItemRetry:
		// 次数在下一次开始时记入新的一节输出，这里只结束暂停。
		m.pausedBatch = ""
		m.resumeTimer()
	case task.QueueBatchPaused:
		m.pausedBatch = e.BatchID
		m.pauseTimer()
		if e.Err != nil && task.IsOutputExists(e.Err.Error()) {
			m.setStatus("输出文件已存在，任务已暂停：r 重试 / o 覆盖 / s 跳过 / x 中止")
		} else {
			m.setStatus("任务已暂停：r 重试 / s 跳过 / x 中止")
		}
	case task.QueueBatchDone, task.QueueBatchFailed, task.QueueBatchCanceled:
		// 只有正在执行时才收尾；取消队列里等待中的其他批次只刷新列表。
		if m.running {
			cmd = m.applyBatchFinish(e)
		}
	case task.QueueBatchRemoved:
		// 删除的是当前暂停中的批次：队列只发移除事件，这里手动收尾恢复空闲。
		if m.running && e.BatchID == m.activeBatch {
			m.resumeTimer()
			cmd = m.handleDone(context.Canceled)
			// 任务已删除：清掉这次执行的统计，避免顶部继续提示“上次执行已取消”。
			m.runErr = nil
			m.total, m.done, m.failed, m.skipped, m.canceled = 0, 0, 0, 0, 0
			m.setStatus("已删除任务")
		}
	case task.QueueStopped:
		// 由 quitCleanup 或程序 ctx 触发，无需界面处理。
	}
	if e.Type == task.QueueBatchRemoved {
		m.dropForgotten(e.BatchID)
		m.reloadSaved()
	}
	// 状态处理与列表重建共用上面的 live 快照；batchByID 仍可为缺失 ID 回退查询队列/数据库。
	m.syncRosterSnapshot(live)
	m.syncLogPane()
	return cmd
}

// dropForgotten 在队列已经移除主任务之后，把它从数据库里删掉。
func (m *model) dropForgotten(id string) {
	if _, ok := m.forget[id]; !ok {
		return
	}
	delete(m.forget, id)
	if m.db == nil {
		return
	}
	if err := m.db.DeleteTask(id); err != nil {
		m.setStatus("× 删除任务记录失败: " + err.Error())
	}
}

// applyBatchStart 从队列快照重建文件列表并初始化执行状态。
func (m *model) applyBatchStart(batchID string) tea.Cmd {
	if batchID == "" {
		return nil
	}
	snap, ok := m.batchByID(batchID)
	if !ok {
		return nil
	}
	m.activeBatch = batchID
	m.pausedBatch = ""
	m.pausedAt = time.Time{}
	m.runID++
	m.running = true
	m.eventing = true
	m.runErr = nil
	m.total = snap.Counts().Total
	m.done, m.failed, m.canceled, m.skipped = 0, 0, 0, 0
	m.logs = nil
	m.logDirty, m.logRefreshScheduled = false, false
	m.current = ""
	m.runIdx = -1
	m.files = buildQueueItems(snap.Items)
	m.fileCursor = 0
	m.filesBatch = batchID
	m.fileFollow = true
	m.startAt = snap.StartedAt
	if m.startAt.IsZero() {
		// 兼容旧记录和测试里的手工事件；正常队列快照一定带真实开始时间。
		m.startAt = time.Now()
	}
	m.elapsed = 0
	m.appendLog(fmt.Sprintf("▶ 开始执行批次，共 %d 个任务", m.total), logLineInfoStyle)
	m.setFocus(panelRun)
	m.refreshRunHeights()
	m.syncLogPane()
	m.logVp.GotoBottom()
	m.frame = 0
	return tea.Batch(tickCmd(m.runID), animTickCmd(m.runID))
}

// applyBatchFinish 用队列快照对账文件状态与计数，再走统一收尾；
// 取消的批次按被取消提示，未启动的子任务也同步为 canceled。
func (m *model) applyBatchFinish(e task.QueueEvent) tea.Cmd {
	if m.running && e.BatchID != m.activeBatch {
		return nil // 结束的是旧批次消息，忽略
	}
	m.resumeTimer()
	if snap, ok := m.batchByID(e.BatchID); ok {
		for i, it := range snap.Items {
			if i >= len(m.files) {
				break
			}
			m.files[i].state = itemState(it.Status)
			m.files[i].removed = it.Removed
		}
		// 按快照状态修正对账：事件计数可能遗漏未启动的子任务，删除的子任务不再计入总数。
		c := snap.Counts()
		m.done, m.failed, m.skipped = c.Done, c.Failed, c.Skipped
		m.canceled = c.Canceled
		if c.Total > 0 {
			m.total = c.Total
		}
	}
	var err error
	switch e.Type {
	case task.QueueBatchDone:
		err = nil
	case task.QueueBatchCanceled:
		err = context.Canceled
	default:
		if e.Err != nil {
			err = e.Err
		} else {
			err = errors.New("主任务失败")
		}
	}
	cmd := m.handleDone(err)
	if e.Type == task.QueueBatchDone {
		// 正常完成时让状态胶囊闪几下，确认"这一批已经结束"。
		m.flash = flashFrames
		if anim := m.startUIAnim(); anim != nil {
			cmd = tea.Batch(cmd, anim)
		}
	}
	return cmd
}

func clamp(v, lo, hi int) int { return min(hi, max(lo, v)) }
