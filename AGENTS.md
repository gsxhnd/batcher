# batcher — Agent Notes

Go TUI 工具（Bubble Tea v2）：批量调用 ffmpeg 做转码/字幕封装/字体内嵌。没有 CLI 子命令、没有 GUI —— 唯一入口是 `cmd/batcher`，交互全部走 TUI。

## 常用命令

```bash
go build ./... && go vet ./...          # 构建 + 静态检查
go test -race ./internal/... ./cmd/batcher/...   # 全部测试（CI 同款）
go test ./internal/command/... -run TestBuildPlanConvertCommands   # 只跑一个测试
gofmt -l internal cmd                   # 格式检查；提交前对改动文件跑 gofmt -w
go run ./cmd/batcher                    # 本地启动 TUI（需终端，CI 无法运行）
```

没有 Taskfile（已移除），一切用原生 go 命令。发布走 `.goreleaser.yaml`（`cmd/batcher`），版本记录在 `CHANGELOG.md`。

## 结构与数据流

- 包划分（依赖单向 `tui → {task, store} → {command, media, ffmpeg, presets}`，`task` 不导入 `store`，没有环）：`internal/command` 只读规划（配置、`Selection`、`BuildPlan`/`BatchPlan`/`Job`、`FormatCommand`），**规划不创建目录、不启动进程**；`internal/commandline` 负责参数的拆分、引用和规范化，不调用 shell；`internal/media` 负责扫描、规范化路径与路径/文件身份校验（`CheckPaths`，含 `os.SameFile`）；`internal/ffmpeg` 只管进程（`Runner` 启动单个 ffmpeg 并转成 `Event`）；`internal/task` 的队列按顺序执行计划快照，**只有 `Runner` 真正起 ffmpeg 进程，输出目录也只在执行时创建**；每次尝试先写同目录临时文件，成功后由 `output_commit*.go` 校验并提交，失败/取消只清临时文件，覆盖授权仅单次 attempt；`internal/testutil` 是各包测试共用的占位文件。`BatchPlan`/`Job` 保存预览与执行共用的快照，执行不得重扫目录。单一操作和组合操作共用 `internal/command/plan.go` 的构建器，所有输入必须在输出编码选项之前；转码+字幕+字体拼进同一条命令，不要拆成多条。默认禁止覆盖输出，新增字幕排在原字幕之前，避免依赖媒体探测计算字幕偏移。
- `internal/store`：`go.etcd.io/bbolt` 数据库 `batcher.db`，放在**可执行文件所在目录**（`store.Dir()`，可用 `BATCHER_DATA_DIR` 覆盖）。桶为 `tasks`、`presets`、`meta`。`Open` 首次打开时把旧的 `presets/advance_presets.json` 导入一次（`meta.presetsImported`）；`OpenDir` 不导入。`task` 通过 `BatchStore` + `BindStore` 存任务，`presets` 通过 `Store` + `Bind` 存自定义预设。入队 `Save` 不创建输出目录。`d` 删除任务时先弹确认，确认后先记 `forget`，队列移除事件里再删库，避免随后的 `Save` 把记录写回去；退出时 `Queue.Stop` 后还要清理未消费移除事件的 `forget`，并上报最终落盘/删除错误。
- `internal/presets`：`builtin.go` 是代码内置预设（只读）。自定义预设的主存储是上面的 bbolt，不再写 `advance_presets.json`。`LoadFrom` / `SaveTo` / `Dir`（`<exe>/presets`，可用 `BATCHER_PRESETS_DIR` 覆盖）只服务旧文件导入和文件层测试。
- `internal/tui`：按职责分文件 —— `model.go`（状态/消息/事件分发、队列事件映射）、`roster.go`（任务列表的数据合并、行构建、状态文本与导航）、`panels.go`（任务列表按键）、`modal.go`（弹窗）、`task_modal.go`（创建任务表单）、`enqueue_modal.go`（入队确认弹窗）、`preset_modal.go`（预设管理弹窗）、`extract_modal.go`（提取任务弹窗：探测、流清单与勾选）、`probe_modal.go`（媒体信息弹窗）、`workspace.go`（工作区目录弹窗、文件面板目录树、路径补全与视频自动探测）、`theme.go`（主题定义、全局配色、组件随主题刷新与主题选择弹窗）、`accents.go`（渐变文字与徽标）、`fields.go`、`views.go`、`styles.go`、`select.go`（鼠标拖选）、`run.go`（打开数据库并绑定）。主界面是左右两栏：左侧任务列表，右侧当前任务的状态、命令和日志；宽度小于 90 时上下叠成一列。**没有五面板向导，也没有 `phase` 状态机**。工作区文件面板 `a` 打开**一个**新建任务弹窗（任务列表只查看状态；`空格` 勾选可勾选文件，`ctrl+a` 全选，`result/` 产物不可勾选；有勾选用勾选视频，没勾选时光标在目录行上则以整个目录为输入（目录扫描模式，源后缀取直接子级视频里最常见的后缀），停在文件上则用光标那一个视频；显式文件清单写在 `VideoBatchOption.Inputs`，改了源路径就回到目录扫描；入队成功后清空工作区勾选），转码/字幕/字体、路径、队列名称、预设、高级参数和字幕组都在同一张表单里，`enter` 在转码预设上展开列表并用上下键选择，其余字段间前进，末字段或 `ctrl+s` 先确认每条命令的 `-i` 输入再入队（表单填的队列名称随计划快照走，留空取输入文件夹名；入队确认里 `esc`/`n` 回到创建表单继续改参数，表单内容保留，再按 `esc` 才真正关闭；`ctrl+s`/`y` 加入队列停在等待，`s` 加入并立即开始，编辑任务的确认弹窗没有 `s`）；`ctrl+n` 加一组字幕，`ctrl+d` 删当前组；没选中的字幕组收成一行。主界面 `p` 打开转码预设管理：列表来自数据库，`a` 从空白新建，`c` 复制当前条，`e` 编辑，`d` 确认删除，`J`/`K` 排序；保存或取消后回到列表。第一次打开且库中还没有预设时写入内置预设，已经有记录则保持原样。执行中或暂停时也可以在工作区按 `a` 创建，新任务排在当前任务之后。表单弹窗内 `enter` 在中间字段推进、末字段直接保存，`ctrl+s` 任意位置保存，`esc` 取消；确认类弹窗仍是 enter 确认。状态由 `modal` + `running` + `pausedBatch` 组合表达。执行由 `internal/task.Queue` 驱动：创建后 `ctrl+s` 入队停在等待（在主任务上按 `x` 开始），`s` 入队并开始执行（当前有任务时排到它之后），队列事件经 `queueEventMsg`/`initQueue` 的缓冲 channel 进入 Update 循环；**事件监听链必须常驻：只有 `Init()` 与 Update 的 `queueEventMsg` 分支挂 `listenEvents`，其他消息不得挂（会泄漏或断链，空闲时手动开始后事件无法送达，有 `TestQueueEventsFlowWhenIdle` 拦截）**。按键分发顺序是固定优先级：`q` 退出（文本框里的 `q` 仍是输入；创建任务、预设管理和帮助弹窗打开时不退出，先 `esc` 关掉；执行中先确认）> 弹窗 > 输出查看 > 运行/暂停时的 `esc` > 全局键（`a`/`p`/`?`）> 任务列表；弹窗必须吞掉按键。鼠标右键点任务行进入详情输出，左键点任务行选中、点详情区退出输出查看（拖选复制不变；文件面板里左键点行只移动文件面板光标，右键不动作）；弹窗打开时忽略。列表由 `syncRoster` 合并队列中的批次和库里的历史任务：主任务行可展开子任务和每一次尝试，`enter` 折叠/展开，`y` 复制光标命令，`n` 重命名主任务（`modalRename` 单字段弹窗预填当前名，`enter`/`ctrl+s` 保存、`esc` 取消，空名拒绝；队列里的任务走 `Queue.Rename` 异步落盘并即时刷新列表，不在队列里的历史任务直接改库副本再 `syncRosterFromStore`），`e` 重新编辑主任务详情（`openEditTaskModal` 复用创建表单并预填 `Batch.Option`/`Selection` 与队列名称，确认弹窗换成「确认更新任务」；队列里的批次走 `Queue.ReplacePlan` 原地替换计划——等待中原地更新、终态批次重置为等待、运行/暂停中拒绝——历史任务按同 ID 重建记录写库；替换后回到等待按 `x` 开始），`f` 跳回执行中的子任务；右侧始终显示光标所在子任务的完整命令，命令区高度固定（`pinCmdMaxLines`，随窗口 3–8 行），超长命令按 `Tab` 聚焦后用 ↑/↓/pgup/pgdn/滚轮在固定高度内上下滚动（`cmdVp` 只存滚动状态，渲染走 `cmdLines` 开窗，`runPinH` 与渲染共用 `pinCmdMaxLines` 对账；`syncCmdPane` 在命令变化时回到顶部）；`Tab` 在命令区/输出区之间切换滚动焦点，聚焦侧标题用 ▸ 标出，`esc` 先退命令焦点再退输出查看。暂停时计时冻结。队列操作键按光标行分发（`runTaskKeys`）：等待中的主任务 `x` 开始；暂停时 `r` 重试 / `s` 跳过 / `x` 中止，输出已存在时 `o` 确认一次后覆盖并重试；批次行 `r` 重试整个任务（已结束批次走 `RetryBatch`，不在队列里的历史任务走 `Requeue`），`d` 先弹确认、确认后从列表和数据库删除（运行中拒绝）。停在子任务行按 `r`/`s`/`x`/`o` 而批次不在暂停中时只给一句提示（`itemRowHint`），不静默吞键。日志里的 `[名次/总数]` 一律走 `logOrdinal`：删除子任务后名次和总数都按未删除的子任务算，`syncFilesRemoved` 在每次状态事件后把 `fileItem.removed` 和 `m.total` 对齐快照。`esc` 在暂停时中止当前批次，执行中取消当前批次。空闲时 `q` 直接退出；执行中 `q` 先确认，确认后退出并中止当前任务；暂停在失败项上时没有进程在跑，`q` 直接退出。删除暂停中的批次会收到 `QueueBatchRemoved`，TUI 必须收尾（`handleDone`），否则 `running` 残留会让退出一直提示“任务正在执行”。**执行中（含暂停）仍可用 `a` 创建主任务**，新任务排在当前任务之后；弹窗打开时主界面被压暗，按键和滚轮只作用于弹窗。
- 提取任务弹窗（`extract_modal.go`，工作区 `E` 打开）：`E` 只提取光标所在的视频，忽略勾选状态（单文件走源路径本身；多文件清单走显式 `Inputs`，与创建任务同一套 `sourceFiles`/`keptInputs` 语义，改了源路径自动回到目录扫描）；带文件打开时**自动探测**（空白表单仍手动 `ctrl+r`），优先复用工作区自动探测缓存 `wsProbes` 里的 `MediaInfo`（`wsExtractProbeCache`），没命中的文件才起 ffprobe；探测按批增量回报（`extractProbeBatch` 每轮 3 个文件，`extractProbeMsg.rest` 续链），流清单逐行点亮；改了源参数后清单**立即标过期**（`extractStale` 对比 `extractSourceKey`），并延迟约 400ms 自动重新探测（`extractReprobeMsg` + `debounce` 序号，`ctrl+r` 可立即探测），保存前必须重新探测。
- 工作区渲染热路径不碰磁盘：`wsFile.key` 在扫描时缓存 `media.PathKey`（渲染逐行调 `PathKey` 会反复解析符号链接），目录树行由 `rebuildWsTree` 在扫描/展开折叠时预热缓存（渲染是值接收者拿拷贝，写不回缓存）；`wsSyncStatus` 只在任务状态事件后跑，ffmpeg 日志/进度高频事件不触发全量重算。文件面板的树形连接线（├ └ │）统一走 `treeStyle`（**不要用 `gutterStyle`**，它是失焦边框色，暗色下几乎不可见）；行布局里文件名补齐到 `nameW`、大小列右对齐定宽，`nameW` 最小 8 保证名字完整；行内摘要（分辨率 · 音/字幕轨数 · 时长）按可用宽度截断，不挤掉文件名与大小列；文件面板聚焦时左栏按屏幕宽度加宽到最多 64 列（`setFocus` 调 `resizePanes`），摘要才看得全。工作区扫描包含 `result/` 下的产物（`wsFile.product`，行内类别显示为「产物」，只能查看/探测，不能勾选或作为任务源）；文件监听仍排除输出目录，批次结束和切回文件面板时主动重扫刷新。**一个逻辑行只能占一行，绝不折行**：单行渲染禁止用带 `Width(n)` 的样式（`labelStyle` 的 Width 会把超宽文本折成多行，目录名用 `labelTrimStyle` + `truncateText`）；树线过深时 `fitTreePrefix` 从左侧省略成「…└」，把宽度让给文件名和大小列（`TestWorkspaceDeepNestFitsInBox` 拦截）。
- 工作区文件面板聚焦时右栏是「文件信息」（`rightPane` 切换）：勾选的文件逐个展开 probe 数据（`wsInfoTargets` 取勾选清单，最多 `wsInfoMaxFiles` 个），没勾选看光标文件；数据取自动探测缓存 `wsProbes`（视频与字幕都探测、字体除外，`info` 存完整 `MediaInfo`，行内摘要 `summary` 是分辨率 · 音/字幕轨数 · 时长，`mediaInfoLines` 与媒体信息弹窗共用渲染），没探完给「稍候」提示。`i` 弹窗走独立的 `probeSeq`，不与自动探测链混用。`mediaInfoLines` 的排版约定：概览是 `infoKeyStyle`（固定 6 列）对齐的键值行，流清单标题带 `streamKindCounts` 类型统计，逐条流用 `treeStyle` 树形连接线（`├ └ │`），每条流 = `streamHeadLine`（序号 + 按类型着色的 `streamKindStyle` + 编码 + profile）+ `streamBodyLines`（`streamSpecLine` 规格行 + 码率/语言/标题/默认轨/强制的元数据行）；`StreamInfo` 的 FrameRate/BitDepth/ChannelLayout/SampleFormat 等字段由 `parseMediaInfo` 解析，帧率走 `parseFrameRate`（r_frame_rate 优先、0/0 退回 avg_frame_rate）。
- 侧栏列表走 `windowRows` 保证光标行可见。`drawBox` 手绘边框时任何样式串里的 `\n` 必须放在 `Render()` 之外，顶边 `fill = innerW - 标题宽`（不要多减），否则线框错位（有 `TestDrawBoxWidthsAligned`/`TestRenderRowsUniform` 拦截）。执行中的耗时用 `elapsedNow()`，暂停时它会停住；已经结束的任务用该批次的 `FinishedAt - StartedAt`。进度行停在子任务或次数行上时，耗时优先用这个子任务自己的（已结束取 `Item.DurationMs`，执行中取 `itemStart` 记的开始时刻，看更早的次数没有记录），并把标签写成「子任务耗时」；只有还没有数据时才退回总耗时，标签写成「主任务耗时」，同一行的进度也改称「主任务进度」，不能把总耗时冒充成子任务耗时。

## 预设相关的坑

- 预设管理列表就是数据库里的预设（`presetManageCount` = 已保存条数）。第一次打开且库里还没有预设键时，把内置预设写入 bbolt；键已经存在则不再插入。之后每一条都可以 `e` 编辑、`d` 删除。`a` 打开空白表单；`c` 复制当前条。列表里的提示写在弹窗内（`modal.err`），不要只写到被压暗的主界面。创建任务弹窗里的预设字段另有「手动输入」，选项来自数据库。
- TUI 测试用 `isolatePresets`：`store.OpenDir(t.TempDir())` 后 `task.BindStore` 与 `presets.Bind`，结束时关闭并解绑。`internal/store` 用 `BATCHER_DATA_DIR`；`internal/presets` 的文件测试替换 `executablePath`。**不要让任何测试读写可执行文件旁边的 `batcher.db` 或 `presets/`。** `task` 包测试用包内 `memStore`，不要为了测 bbolt 去导入 `internal/store`（会形成 import cycle）。

## 测试约定

- 命令单元测试使用临时占位文件：`internal/testutil` 的 `NewFixture(t)` 在 `t.TempDir()` 自动生成；`internal/task/integration_test.go` 另外运行时生成微型真实媒体，用 ffprobe 校验组合结果。**不要新建 repo 内 testdata/，也不要手工 touch 占位文件**。期望值用 `testutil.Outputs`/`testutil.AttachCmd` helper 动态算，不要硬编码路径。
- `internal/ffmpeg` 的 `Runner` 测试和 `internal/task` 的执行测试会真实调用 ffmpeg（`-version`、故意失败的命令），本机必须装 ffmpeg。
- 断言用 testify（assert/require），与现有测试保持一致。

## 约定

- 界面文案、注释、错误信息一律中文；错误用 `fmt.Errorf + %w` 包裹。
- 新增 `VideoBatchOption` 字段需要同时改：`internal/command/option.go`（结构体 + `DefaultOption`，切片字段还要登记进 `Clone()`）、`internal/tui/task_modal.go`（创建任务表单的 `defs` 和 `saveTaskModal`）。
- 新增内置预设要评估：CPU 编码（x264/x265）、NVIDIA、Apple VideoToolbox、无损 `-c copy`；音频轨道用 `-c:a copy`。
