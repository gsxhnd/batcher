# batcher — Agent Notes

Rust workspace：ffmpeg 批处理工具，默认启动 CPUI 桌面 GUI，`--tui` 启动 ratatui + crossterm 终端 TUI。支持转码、添加字幕、内嵌字体、逐轨提取音频/字幕/视频/附件。没有保留 Go 代码。

## 常用命令

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo build -p batcher
cargo run                    # 默认 GUI
cargo run -- --tui           # 终端 TUI，默认以当前目录为源
```

- CI 在 `.github/workflows/test.yml`：`cargo fmt --all -- --check` 和 `cargo test --workspace`。
- `batcher-core` 的队列测试会真实调用 `ffmpeg`，本机需要同时安装 `ffmpeg` 和同发行版的 `ffprobe`。
- GUI 用 CPUI 渲染截图验收（注意是 `cpui = "0.4.3"`，不是 GPUI）。
- 提交信息使用英文 conventional commits。

## Workspace 包

```text
crates/batcher-core/  lib：model / command / plan / media / queue / output / presets / store
crates/batcher-gui/   lib：CPUI 桌面 GUI，app/ 处理交互，engine/ 管理任务、执行与工作区，views/ 渲染
crates/batcher-tui/   lib：ratatui TUI，app/ 处理交互与预览，task_form/ 管理字段，ui/ 渲染
crates/batcher/       唯一 bin：默认 GUI，支持 --gui / --tui / --help / --version
```

默认成员是 `crates/batcher`，`cargo run -- --tui` 进入 TUI。

## 核心模块（batcher-core）

- **`model/`**：`Task`、`Subtask`、`Attempt`、`LogLine`、`Preset`、`SubtitleGroup`、`VideoBatchOption`、`ExtractOption`。`Status` 包含 `Queued/Running/Paused/Done/Failed/Skipped/Cancelled`。给持久化结构新增字段必须加 `#[serde(default)]` 保持旧记录可读；`Task.task_form` 保存 TUI 创建表单快照（JSON），`Task.attempts` 按子任务保存每次尝试状态/耗时/日志。合法的非空 `Preset.command_args` 覆盖结构化编码选项，否则使用结构化字段。
- **`command/`、`plan/`**：生成 argv、校验输出、组装任务快照。规划可用 ffprobe 获取流信息，但不执行 ffmpeg 或创建产物。
  - `build_command` / `build_batch_plan` / `plan_directory_batch` 生成主视频命令；主命令把所有输入排在编码选项之前，**新增字幕通过独立 `-map <input>:s?` 排在原字幕之前**，然后 `-map 0` 保留原视频全部流，元数据用 `-c:s/-c:t/-c:d copy` 与 `-disposition:s:<n>` 设置。TUI 的同目录字幕匹配位于 `plan/subtitle.rs`，精确名优先，其次唯一 `<视频名>.<标记>.<后缀>`，找不到或歧义时记录提示并跳过。
  - `build_track_job` 生成逐轨提取：`-map 0:<index> -c copy`；附件用输入侧 `-dump_attachment:<index> <output> -i <input> -f null -`。后缀留空时根据编码/容器表自动选择，填了不兼容后缀会在规划阶段报错。输出名形如 `<stem>.a<index>.<ext>`、`.s<index>.<ext>`、`.v<index>.<ext>`、`.t<index>.<ext>`。
  - `build_remove_tracks_job` 生成额外的去轨道视频：`-map 0 -map -0:<index>... -c copy`，原视频不动。
  - `finish_plan` 按规范化路径（含大小写不敏感比较）去重输出路径，`check_output`/`input_paths` 用真实路径和 `same_file` 识别输入输出重合、硬链接、符号链接。两端创建任务都通过 `plan::TaskPlan` 校验与组装；`QueueJob::for_task_item` 执行前再次检查输出与输入。
- **`media/`**：`scan_inputs_with` 扫描视频并排除输出目录；默认只扫第一层，递归时遍历子目录、跳过点目录与 `node_modules`/`target`、避免目录环，并且不把 `.d.ts` 声明文件当成 `.ts` 视频。`scan_dir` 只读取目录一层（直接子目录与直接子视频文件），供工作区懒加载使用。`probe` 调用 ffprobe，解析流类型、编码/profile、帧率、像素格式、位深、声道、采样率、语言、标题、默认/强制轨等；`StreamInfo`/`StreamKind` 可 serde。`scan_fonts` 识别 ttf/otf/ttc。
- **`queue/`**：`spawn_jobs` 在后台线程顺序执行一个批次的 `QueueJob`，发送 `Started/CommandStarted/Progress/Log/CommandFinished/Finished/Failed/Cancelled` 事件；只在 ffmpeg 上注入 `-progress pipe:1 -nostats`。`RunHandle.stop()` 取消并 kill 子进程，`join()` 等待 worker。带输出时先创建同目录临时文件，ffmpeg 写临时文件（对 ffmpeg 参数使用临时文件专属 `-y`，正式文件仍由提交器保护），成功再提交，失败/取消清理临时文件；目标已存在且无授权时在启动前失败。`with_input_probe` 让 worker 线程执行时 probe 输入时长，避免阻塞界面。
- **`output.rs`**：`OutputCommit` 创建独占临时文件（保留目标扩展名），提交前检查临时输出是非空普通文件；不覆盖时用 `renameat_with(RENAME_NOREPLACE)`（macOS/Linux，依赖 rustix）或 `MoveFileExW`（Windows），回退硬链接；覆盖模式原子替换。`authorize_overwrite` 只对下一次提交生效，即使提交失败也会消耗授权。
- **`store.rs`**：SQLite（SeaORM + sqlx-sqlite），默认 `~/.config/batcher/batcher.db`（`BATCHER_DATA_DIR` 覆盖目录，`open_dir` 只打开不导入旧文件）。关系型表结构见 `store/schema.rs`：`tasks`（主表）、`task_jobs`（子任务，PK `(task_id, position)`）、`task_attempts`（每次尝试）、`task_logs`（任务级日志 `scope = -1`，尝试日志用子任务序号）、`presets`（`position` 保序）、`meta`（少量程序设置，仍是 KV）。只有 ffmpeg argv 与 `task_form` 表单快照保留 JSON 文本列。打开时开 `foreign_keys`/WAL，删任务级联清子表；`save_task` 在一个事务里整批替换子表。`store/migrate.rs` 在打开时把旧 KV 库（`tasks(id, payload)`/`presets(id, payload)`）一次性搬进新表：先读出 payload，再在同一事务里删旧表、建新表、写入，失败整体回滚；迁移成功后不保留任何备份表，重复打开不会再次迁移。`initialize_presets(data_dir)` 在没有预设记录（`presetsSaved` 标记）时导入一次 `presets/advance_presets.json`（`presetsImported` 标记），支持对象或字符串数组；损坏记录去重写入 `warnings()`，损坏的任务 JSON 跳过不崩溃。`close()` 释放运行时/数据库连接。没有 bbolt 迁移。
- **`presets.rs`**：内置预设和 `preset_args` 文本生成；合法的非空 `command_args` 优先，结构化参数与执行命令共用 `command/encode.rs` 的规则。

## TUI（batcher-tui）

- **入口与渲染**：`lib.rs` 的 `run()` 打开 `Store::open_dir(default_data_dir())`，进入 ratatui 主循环；启用鼠标捕获和 bracketed paste，支持左键选行/右键看日志/滚轮滚动、拖选文字写入 OSC 52 剪贴板（`base64`），Ctrl+C 直接退出；退出时 `App::close()` 取消并等待当前任务、落盘错误并关闭数据库。`tick()` 驱动计时、独立提取探测和新任务探测轮询。`ui.rs` 分发页面与弹窗，`ui/` 负责具体绘制，主题调色板在 render 最后整体重着色。
- **页面与模式**：`Page::Queue` / `Page::Presets`；没有工作区页面。`Mode` 包括 Normal、NewTask、Extract、PresetEdit、ConfirmDelete、ConfirmDeletePreset、Preview、ConfirmOverwrite、ConfirmQuit、Rename、Theme、Probe、Help。TUI 默认源是**启动时的当前目录**（`App.startup_dir`），重启不恢复上次目录；用户可在源/输出字段改路径或指定单文件。新建任务默认扫描启动目录，源后缀自动取启动目录最常见的视频后缀。
- **队列执行（`execution.rs`）**：TUI 自己维护 `active: Option<ActiveBatch>` 和 `scheduled: VecDeque<String>`，一次只执行一个主任务、主任务内按子任务顺序串行。`start_selected` 把等待任务排入队列并启动；`drain_events()` 处理 `QueueEvent`。失败时记录尝试日志/耗时并暂停，可 `r` 重试、`s` 跳过、`o` 确认覆盖一次后重试、`x` 中止；主任务行 `r` 重试所有未完成项；取消/退出时状态落盘。执行中 `q` 进入 `ConfirmQuit`，确认后退出并取消当前批。`Attempt` 保存每次尝试日志，展开主任务可查看子任务和每次尝试。`dirty_tasks` 记录暂时落盘失败的任务，退出/最终保存时重试。
- **新建与编辑任务**：
  - 表单状态在 `task_form.rs::Draft`，校验和预览规划在 `app/task/plan.rs`。`field_list()` 按勾选操作动态返回字段：**未勾选转码时不生成 Preset/Advance（不显示转码区）**；没有主视频任务（`convert || add_subtitle || add_fonts` 全否）时也不显示输出后缀；字体、提取后缀、删除轨道、字幕字段按开关展开；勾选提取音频/字幕且探测完成后追加 `FieldKey::ExtractTrack` 行。修改字段可见性后必须保持 `field` 指向有效字段（`normalize_focus`）。
  - 表单提交 `Ctrl+S` 调用 `plan_new_task()`：校验操作/后缀/字幕/字体/路径，扫描输入，生成 `Task` 快照并进入 `Mode::Preview`；预览中 `Esc` 回表单继续编辑，`y`/`Ctrl+S` 只入队，`s` 入队并开始。编辑任务（`e`）复用同一表单，`task.task_form` 恢复 `Draft`（含预设 ID 和 `extract_picks`），确认时用同 ID 替换主任务并重置等待；运行中/失败暂停中的任务不可编辑。
  - **提取音频/字幕必须先 probe 后勾选**：`Draft.extract_picks` 保存用户勾选的 `ExtractPick`（含完整 `StreamInfo`，随表单快照落盘）；`Draft.extract_candidates`、`extract_probe_pending/done/error/notes` 是 `#[serde(skip)]` 的临时 UI 状态。`probe.rs` 的 `TaskProbe` / `sync_new_task_probe` 以源、输出、输入后缀、递归组成 key 做去抖（约 300ms）异步 ffprobe，只收集音频/字幕流。源路径等变化会清空旧候选和勾选；新探测结果返回后按 input+stream index 过滤勾选。`plan_new_task` 在探测未完成时阻止提交；有某类候选却一个都没勾选时聚焦对应轨道并报错；没有任何对应轨道时记录跳过提示并继续主任务（若没有其他子任务则报错）。TUI 不再让核心批量 `0:a`/`0:s` 提取；`build_track_job` 逐条生成，`remove_extracted` 用所选轨道生成 `build_remove_tracks_job`。
  - 独立提取入口 `E`：`ExtractForm`（`extract.rs`）自动探测启动目录或源路径下全部视频的可提取流（视频/音频/字幕/附件），支持空格勾选、`Ctrl+A` 全选/清空、`Ctrl+R` 重新探测；`Ctrl+S` 生成预览。`ExtractForm` 与新建任务表单的探测独立，不要混用状态。
- **预设与主题**：`Page::Presets` 管理数据库预设：`a` 新建、`c` 复制、`e` 编辑（名称/描述/完整 FFmpeg 参数，参数不能为空且不能重复，改过结构化参数时写入 `command_args`）、`d` 删除自定义、`J/K` 排序；内置预设不可删除。`t` 打开主题列表实时预览，Enter 保存到 `meta.tuiTheme`，Esc 还原。
- **列表/详情**：任务列表行展开为 `TaskRow::Batch` / `Item(i)` / `Attempt(i,n)`；`Enter` 展开/收起或切换详情聚焦，`Tab` 在命令/日志间切换，`f` 定位执行中项，`y` 复制命令（OSC 52），`i` 查看源文件 ffprobe 信息，`N` 重命名主任务，`d` 确认删除主任务或子任务（运行中拒绝删除主任务；删空子任务后主任务取消）。右栏命令/日志都可滚动（日志默认贴底）。`render_confirm` 需区分主任务/子任务。

## GUI（batcher-gui）

- CPUI 无边框桌面窗口，`crates/batcher/src/main.rs` 默认调用 `batcher_gui::run()`。页面包括任务队列、文件工作区（目录树、勾选、result/ 产物、预览信息；单文件右键菜单可创建任务/提取任务/删除文件）、转码预设、设置；工作区目录按展开懒加载，只读取展开目录的一层内容，不递归扫描整个工作区；设置持久化到 `~/.config/batcher/shell.conf`（`BATCHER_SHELL_CONFIG` 覆盖）。侧边栏顺序：文件工作区、任务队列、转码预设。
- `model.rs`/`components.rs`/`views/queue/` 必须覆盖 `Status::Skipped`/`Cancelled`；预设摘要使用 Core 的 `preset_args`；预设编辑页允许清除 `Preset.command_args` 回到结构化设置。
- 任务列表行有自定义右键菜单：修改任务（用 `Task.task_form` 里的 `{"gui": …}` 快照重新打开新建/提取表单，保存后沿用原 id 重新规划并重置进度，不自动开始）、重命名任务、重新执行任务（`engine.rerun`：重置全部子任务并允许覆盖已有输出后立即开始）、删除任务；执行中的任务这几项都不可用。GUI 新建任务会把表单快照写进 `task_form`（`model.rs` 的 `FormSnapshot`），没有快照的旧任务或 TUI 任务只能重命名/重新执行。

## 测试约定

- 新逻辑优先补对应 crate 的单元测试；TUI 测试在 `crates/batcher-tui/src/app/tests.rs` 中用 `temp_store` + `TestBackend` 渲染，绝不读写真实 `~/.config/batcher/batcher.db`。
- 需要真实媒体的测试运行时用 ffmpeg 生成小文件到临时目录，不新增 repo 内 testdata。
- 修改解析/规划/输出提交时同时检查旧任务 JSON 反序列化兼容（新增字段加 serde default）和 GUI 对枚举新变体的匹配。
- 手工 TUI 验收可用隔离 `BATCHER_DATA_DIR` + tmux/伪终端；注意 TUI 渲染含宽字符，测试过滤空白后断言文本更稳。

## 约定

- 界面文案、注释、错误信息一律中文；Rust 错误给库用 `thiserror`，二进制入口可用 `Box<dyn Error>`，避免生产代码 `unwrap`。
- 保持 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo build -p batcher` 通过后再提交。
- 不提交构建/缓存/临时文件；`target/`、`testdata/`、`result/` 已在 `.gitignore`。