package command

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"github.com/gsxhnd/batcher/internal/commandline"
	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/media"
)

// Job 是一个输入视频对应的一次处理，参数直接交给 ffmpeg，不经 shell。
type Job struct {
	Input  string
	Output string
	Args   []string
	// Label 区分同一视频产生的多条子任务（提取音频、提取字幕、去轨道）；
	// 常规转码/封装任务留空。界面据此在列表里标出每条子任务在做什么。
	Label string
	// SubtitleNotes 记录规划时没有配上的字幕及原因（未找到、匹配到多个），按字幕组顺序。
	// 为空表示表单里的每条字幕都写进了命令；入队确认用它提示“没有字幕”。
	SubtitleNotes []string
}

// BatchPlan 保存配置与任务快照；调用方应只读使用 Jobs。
// 预览与执行共用该快照，不在执行时重新扫描或重新生成命令。
type BatchPlan struct {
	Jobs []Job
	// Name 是创建时在表单里填写的队列名称；为空时主任务沿用输入文件夹名。
	Name string
	// ExtractNotes 记录规划阶段因 ffprobe 探测而跳过提取的原因
	// （例如源文件没有音轨）。非空时入队确认要逐条提示给用户。
	ExtractNotes []string
	option       VideoBatchOption
}

// planner 持有规范化后的配置副本，只做只读规划。
type planner struct {
	option *VideoBatchOption
}

// BuildPlan 扫描输入并生成任务，不写入文件、不创建目录。
// 勾选提取时会用 ffprobe 探测每个源文件的流信息（只读，不启动 ffmpeg）；
// 探测失败时降级为照旧生成全部子任务。
// 错误消息保持精简：界面表单里已经能看到用户填的路径，不再重复。
func BuildPlan(ctx context.Context, opt *VideoBatchOption, sel Selection) (*BatchPlan, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	p, err := newPlanner(opt)
	if err != nil {
		return nil, err
	}
	jobs, notes, err := p.planJobs(ctx, sel)
	if err != nil {
		return nil, err
	}
	return &BatchPlan{Jobs: jobs, ExtractNotes: notes, option: *p.option}, nil
}

// Commands 返回各任务参数的副本。
func (p *BatchPlan) Commands() [][]string {
	cmds := make([][]string, 0, len(p.Jobs))
	for _, job := range p.Jobs {
		cmds = append(cmds, slices.Clone(job.Args))
	}
	return cmds
}

// Option 返回规划时使用的配置副本。
func (p *BatchPlan) Option() VideoBatchOption {
	option := p.option
	option.Subtitles = slices.Clone(p.option.Subtitles)
	option.ExtractPicks = slices.Clone(p.option.ExtractPicks)
	option.Inputs = slices.Clone(p.option.Inputs)
	return option
}

// Check 校验任务的输入输出路径；checkExisting 为真时，已存在的输出文件视为错误。
func (p *BatchPlan) Check(ctx context.Context, checkExisting bool) error {
	inputs, outputs := jobPaths(p.Jobs)
	return media.CheckPaths(ctx, inputs, outputs, checkExisting)
}

func jobPaths(jobs []Job) (inputs, outputs []string) {
	inputs = make([]string, 0, len(jobs))
	outputs = make([]string, 0, len(jobs))
	for _, job := range jobs {
		inputs = append(inputs, job.Input)
		outputs = append(outputs, job.Output)
	}
	return inputs, outputs
}

// newPlanner 校验并复制配置，不创建目录，也不修改调用方的配置。
func newPlanner(opt *VideoBatchOption) (*planner, error) {
	if opt == nil {
		return nil, errors.New("批处理配置不能为空")
	}
	if opt.OutputPath == "" {
		return nil, errors.New("输出目录不能为空")
	}
	if info, err := os.Stat(opt.OutputPath); err == nil && !info.IsDir() {
		return nil, errors.New("输出路径不是目录")
	} else if err != nil && !os.IsNotExist(err) {
		return nil, fmt.Errorf("检查输出目录: %w", err)
	}
	inputs, err := cleanInputs(opt.Inputs)
	if err != nil {
		return nil, err
	}
	option := *opt
	option.Subtitles = slices.Clone(opt.Subtitles)
	option.ExtractPicks = slices.Clone(opt.ExtractPicks)
	option.Inputs = inputs
	option.InputFormat = strings.ToLower(strings.TrimPrefix(strings.TrimSpace(opt.InputFormat), "."))
	option.OutputFormat = strings.ToLower(strings.TrimPrefix(strings.TrimSpace(opt.OutputFormat), "."))
	option.ExtractAudioFormat = strings.ToLower(strings.TrimPrefix(strings.TrimSpace(opt.ExtractAudioFormat), "."))
	option.ExtractSubFormat = strings.ToLower(strings.TrimPrefix(strings.TrimSpace(opt.ExtractSubFormat), "."))
	option.ExtractVideoFormat = strings.ToLower(strings.TrimPrefix(strings.TrimSpace(opt.ExtractVideoFormat), "."))
	if option.InputFormat == "" && len(option.Inputs) > 0 {
		option.InputFormat = strings.TrimPrefix(strings.ToLower(filepath.Ext(option.Inputs[0])), ".")
	}
	if option.InputPath == "" && len(option.Inputs) > 0 {
		option.InputPath = filepath.Dir(option.Inputs[0])
	}
	for _, item := range []*string{&option.InputPath, &option.OutputPath, &option.FontsPath} {
		if *item == "" {
			continue
		}
		abs, err := filepath.Abs(*item)
		if err != nil {
			return nil, fmt.Errorf("解析路径 %s: %w", *item, err)
		}
		*item = abs
	}
	return &planner{option: &option}, nil
}

// cleanInputs 复制显式输入并转成绝对路径。空切片保持 nil，方便和“按目录扫描”区分。
// 不改调用方的切片。
func cleanInputs(inputs []string) ([]string, error) {
	if len(inputs) == 0 {
		return nil, nil
	}
	out := make([]string, 0, len(inputs))
	for _, item := range inputs {
		item = strings.TrimSpace(item)
		if item == "" {
			continue
		}
		abs, err := filepath.Abs(item)
		if err != nil {
			return nil, fmt.Errorf("解析路径 %s: %w", item, err)
		}
		out = append(out, abs)
	}
	if len(out) == 0 {
		return nil, nil
	}
	return out, nil
}

// fontsParams 为字体目录下的每个字体生成 -attach 参数段。
func (p *planner) fontsParams(ctx context.Context) ([]string, error) {
	if p.option.FontsPath == "" {
		return nil, nil
	}

	// 先确认目录存在，给出一句短提示；遍历错误会带上一长串系统路径，
	// 表单里已经能看到用户填的目录，toast 里不需要重复。
	if _, err := os.Stat(p.option.FontsPath); err != nil {
		if os.IsNotExist(err) {
			return nil, errors.New("字体目录不存在")
		}
		return nil, fmt.Errorf("检查字体目录: %w", err)
	}
	fontsList, err := media.Fonts(ctx, p.option.FontsPath)
	if err != nil {
		return nil, err
	}

	fontsCmdList := make([]string, 0, len(fontsList)*4)
	seenName := make(map[string]string, len(fontsList))
	for _, fontPath := range fontsList {
		// ffmpeg 只按 "/" 拆分 -attach 的路径来生成附件 filename 元数据：Windows 的
		// 反斜杠会让 filename 变成整条路径（如 fonts\黑体.ttf），按文件名匹配的
		// -metadata:s:t:m:filename: 就会落空，mimetype 不会被写入，封装因此失败。
		attachPath := filepath.ToSlash(fontPath)
		base := strings.ToLower(path.Base(attachPath))
		if prev, ok := seenName[base]; ok {
			return nil, fmt.Errorf("字体文件名重复：%s 与 %s", path.Base(prev), path.Base(fontPath))
		}
		seenName[base] = fontPath
		fontsCmdList = append(fontsCmdList,
			"-attach", attachPath,
			"-metadata:s:t:m:filename:"+path.Base(attachPath),
			"mimetype=application/x-truetype-font",
		)
	}

	return fontsCmdList, nil
}

// forbiddenAdvanceOptions 是会劫持进度通道、提前成功退出或另写文件的明确选项。
// 这里只列危险项，不维护庞大的 ffmpeg 参数数据库。
var forbiddenAdvanceOptions = map[string]struct{}{
	"-i": {}, "-y": {}, "-stdin": {}, "-progress": {},
	"-L": {}, "-h": {}, "-?": {}, "-help": {}, "--help": {},
	"-version": {}, "-buildconf": {}, "-formats": {}, "-muxers": {}, "-demuxers": {},
	"-devices": {}, "-codecs": {}, "-decoders": {}, "-encoders": {}, "-bsfs": {},
	"-protocols": {}, "-filters": {}, "-pix_fmts": {}, "-layouts": {}, "-sample_fmts": {},
	"-dispositions": {}, "-colors": {}, "-sources": {}, "-sinks": {}, "-hwaccels": {},
	"-report": {}, "-print_graphs_file": {}, "-vstats": {}, "-vstats_file": {}, "-sdp_file": {},
}

// advanceFlagOptions 是常见的无参数开关，用于识别紧跟其后的额外输出文件。
var advanceFlagOptions = map[string]struct{}{
	"-an": {}, "-vn": {}, "-sn": {}, "-dn": {}, "-shortest": {}, "-bitexact": {},
	"-copyinkf": {}, "-autorotate": {}, "-autoscale": {}, "-stats": {}, "-nostats": {},
	"-qphist": {}, "-psnr": {}, "-re": {},
}

// advanceArgs 解析输出侧的高级参数，不允许额外输入、覆盖输出文件或提前退出。
func (p *planner) advanceArgs() ([]string, error) {
	args, err := commandline.Parse(p.option.Advance)
	if err != nil {
		return nil, fmt.Errorf("解析高级参数: %w", err)
	}
	for i, arg := range args {
		_, forbidden := forbiddenAdvanceOptions[arg]
		if forbidden || arg == "-dump_attachment" || strings.HasPrefix(arg, "-dump_attachment:") {
			return nil, fmt.Errorf("高级参数不允许使用 %s", arg)
		}
		if strings.HasPrefix(arg, "-") {
			continue
		}
		// ffmpeg 选项至多接收一个 argv 值；连续裸参数不会是合法的单个选项值。
		// 对无参数开关也做一次防御，避免把意外文件名交给 ffmpeg 当成第二输出。
		previousIsFlag := false
		if i > 0 {
			_, previousIsFlag = advanceFlagOptions[args[i-1]]
		}
		if i == 0 || !strings.HasPrefix(args[i-1], "-") || previousIsFlag {
			return nil, fmt.Errorf("高级参数不能包含额外输出文件: %s", arg)
		}
	}
	return args, nil
}

// subtitleEntries 返回参与命令生成的字幕列表。
// 仅当 VideoBatchOption.Subtitles 为空时，回退为旧版单字幕字段（兼容 add_sub 流程）。
func (p *planner) subtitleEntries() []SubtitleOption {
	if len(p.option.Subtitles) > 0 {
		return p.option.Subtitles
	}
	if p.option.InputSubSuffix == "" {
		return nil
	}
	return []SubtitleOption{{
		Suffix: p.option.InputSubSuffix,
		Lang:   p.option.InputSubLang,
		Title:  p.option.InputSubTitle,
	}}
}

// planJobs 按选中的操作组合，为每个视频生成一条 ffmpeg 命令。
//
// 单一操作与组合操作使用同一个构建器，所有输入必须先于输出选项：
//
//	ffmpeg -nostdin -n -i <视频> [字幕输入] [流映射] [编码参数] [元数据/字体] <输出>
//
// 即一次处理即可完成转码 + 加多条字幕 + 加字体，无需跑多遍。
//
// 添加字幕支持多条：每条字幕是一个独立输入（-i <字幕> -map <n>:s:0），流序号从
// InputSubNo 开始递增。字幕文件按 <视频名>.<后缀> 或 <视频名>.<标记>.<后缀> 匹配；
// 没匹配到的字幕不阻断创建，命令里跳过并记入 Job.SubtitleNotes。
func (p *planner) planJobs(ctx context.Context, sel Selection) ([]Job, []string, error) {
	if err := p.checkPlanInputs(sel); err != nil {
		return nil, nil, err
	}
	videos, err := p.inputVideos(ctx)
	if err != nil {
		return nil, nil, err
	}
	if len(videos) == 0 {
		return nil, nil, nil
	}
	fontsParams, advance, subs, err := p.planExtras(ctx, sel)
	if err != nil {
		return nil, nil, err
	}
	jobs, notes, err := p.buildJobs(ctx, sel, videos, fontsParams, advance, subs)
	if err != nil {
		return nil, nil, err
	}
	inputPaths, outputPaths := jobPaths(jobs)
	if err := media.CheckPaths(ctx, inputPaths, outputPaths, false); err != nil {
		return nil, nil, err
	}
	return jobs, notes, nil
}

// inputVideos 决定这次要处理哪些视频。
// 配置里写了 Inputs 时只认这份清单，目录里其他同后缀文件不会进来；
// 否则按输入目录和后缀扫描。
func (p *planner) inputVideos(ctx context.Context) ([]string, error) {
	if len(p.option.Inputs) == 0 {
		return media.Videos(ctx, p.option.InputPath, p.option.OutputPath, p.option.InputFormat, p.option.Recursive)
	}
	videos := make([]string, 0, len(p.option.Inputs))
	for _, path := range p.option.Inputs {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		info, err := os.Stat(path)
		if err != nil {
			if os.IsNotExist(err) {
				return nil, fmt.Errorf("输入文件不存在: %s", filepath.Base(path))
			}
			return nil, fmt.Errorf("检查输入文件 %s: %w", filepath.Base(path), err)
		}
		if info.IsDir() {
			return nil, fmt.Errorf("输入不是文件: %s", filepath.Base(path))
		}
		videos = append(videos, path)
	}
	return videos, nil
}

// sourceFormat 是这个视频自己的后缀。去轨道和“字幕后缀留空”都跟随它，
// 这样一次勾选多种后缀时不会被表单里的单个源后缀带偏。
func (p *planner) sourceFormat(videoPath string) string {
	ext := strings.TrimPrefix(strings.ToLower(filepath.Ext(videoPath)), ".")
	if ext != "" {
		return ext
	}
	return p.option.InputFormat
}

func (p *planner) checkPlanInputs(sel Selection) error {
	if !sel.Any() {
		return errors.New("至少需要选择一个操作")
	}
	if p.option.InputPath == "" || p.option.InputFormat == "" {
		return errors.New("输入路径和输入后缀不能为空")
	}
	// 只有真正产出视频的任务才需要输出后缀；只做提取时输出后缀用不上。
	if p.needsMainJob(sel) && p.option.OutputFormat == "" {
		return errors.New("输出后缀不能为空")
	}
	suffixes := []string{p.option.InputFormat}
	if p.needsMainJob(sel) {
		suffixes = append(suffixes, p.option.OutputFormat)
	}
	if sel.ExtractAudio {
		if p.option.ExtractAudioFormat == "" {
			return errors.New("提取音频时必须填写音频输出后缀")
		}
		suffixes = append(suffixes, p.option.ExtractAudioFormat)
	}
	if sel.ExtractSubtitle {
		suffixes = append(suffixes, p.extractSubFormat())
	}
	for _, suffix := range suffixes {
		if strings.ContainsAny(suffix, "/\\\x00") || strings.Trim(suffix, ".") == "" {
			return fmt.Errorf("后缀不能包含路径或仅由点组成: %q", suffix)
		}
	}
	if p.option.InputSubNo < 0 {
		return errors.New("字幕流起始序号不能为负数")
	}
	return nil
}

// needsMainJob 报告这次是否会产出主视频（转码、封装字幕或内嵌字体）。
// 只勾选提取时不生成主视频任务，输出后缀也就用不上。
func (p *planner) needsMainJob(sel Selection) bool {
	return sel.Convert || sel.AddSubtitle || sel.AddFonts
}

// extractSubFormat 返回提取字幕的输出后缀；留空时跟随源视频后缀。
// 字幕是流复制：ass 进不了 mp4、mov_text 进不了 mkv，跟随源容器最稳。
// 纯字幕容器（ass/srt）只装得下一条字幕流，跟随源容器才能带上全部字幕。
func (p *planner) extractSubFormat() string {
	if p.option.ExtractSubFormat != "" {
		return p.option.ExtractSubFormat
	}
	return p.option.InputFormat
}

func (p *planner) planExtras(ctx context.Context, sel Selection) (fontsParams, advance []string, subs []subtitleInput, err error) {
	if sel.AddFonts {
		switch p.option.OutputFormat {
		case "mkv", "mka":
		default:
			return nil, nil, nil, fmt.Errorf("内嵌字体只支持 mkv/mka，当前是 %s", p.option.OutputFormat)
		}
		if p.option.FontsPath == "" {
			return nil, nil, nil, errors.New("添加字体时必须填写字体目录")
		}
		fontsParams, err = p.fontsParams(ctx)
		if err != nil {
			return nil, nil, nil, err
		}
		if len(fontsParams) == 0 {
			return nil, nil, nil, errors.New("字体目录里没有 ttf/otf/ttc 字体")
		}
	}
	if sel.Convert {
		advance, err = p.advanceArgs()
		if err != nil {
			return nil, nil, nil, err
		}
	}
	if sel.AddSubtitle {
		subs, err = p.subtitleInputs()
		if err != nil {
			return nil, nil, nil, err
		}
		if len(subs) == 0 {
			return nil, nil, nil, errors.New("添加字幕时至少需要一条有效字幕配置")
		}
	}
	return fontsParams, advance, subs, nil
}

// dirInfo 缓存一个视频目录的文件列表与视频主文件名集合，规划期间只计算一次。
type dirInfo struct {
	names []string
	owned map[string]struct{}
}

func (p *planner) buildJobs(ctx context.Context, sel Selection, videos, fontsParams, advance []string, subs []subtitleInput) ([]Job, []string, error) {
	// 同一个视频可能产出多条子任务，统一用一个命名器分配输出，避免互相覆盖。
	namer := media.NewOutputNamer(p.option.OutputPath)
	mainJob := p.needsMainJob(sel)
	jobs := make([]Job, 0, len(videos))
	// 先按目录收集视频主文件名，再在每个目录第一次出现时建立缓存，
	// 避免多视频、多字幕反复扫描目录、遍历全部视频或重建所有权集合。
	stems := make(map[string][]string)
	if sel.AddSubtitle {
		for _, videoPath := range videos {
			dir := filepath.Dir(videoPath)
			stems[dir] = append(stems[dir], media.Stem(videoPath))
		}
	}
	dirs := make(map[string]*dirInfo, len(stems))
	var notes []string
	for _, videoPath := range videos {
		if err := ctx.Err(); err != nil {
			return nil, nil, err
		}
		if mainJob {
			job, err := p.buildMainJob(videoPath, sel, namer, fontsParams, advance, subs, stems, dirs)
			if err != nil {
				return nil, nil, err
			}
			jobs = append(jobs, job)
		}
		extractJobs, extractNotes, err := p.buildExtractJobs(ctx, videoPath, sel, namer)
		if err != nil {
			return nil, nil, err
		}
		jobs = append(jobs, extractJobs...)
		notes = append(notes, extractNotes...)
	}
	return jobs, notes, nil
}

// buildMainJob 生成转码 / 封装字幕 / 内嵌字体的主视频任务。
func (p *planner) buildMainJob(
	videoPath string, sel Selection, namer *media.OutputNamer,
	fontsParams, advance []string, subs []subtitleInput,
	stems map[string][]string, dirs map[string]*dirInfo,
) (Job, error) {
	cmd := []string{"-nostdin", "-n", "-i", videoPath}
	var subtitleOutput []string
	var subNotes []string
	if sel.AddSubtitle {
		dir := filepath.Dir(videoPath)
		info, ok := dirs[dir]
		if !ok {
			names, err := media.ListFiles(dir)
			if err != nil {
				return Job{}, err
			}
			info = &dirInfo{names: names, owned: stemOwners(stems[dir])}
			dirs[dir] = info
		}
		var matched []subtitleInput
		for _, sub := range subs {
			name, err := resolveSubtitleOwned(info.names, media.Stem(videoPath), sub.Suffix, info.owned)
			if err != nil {
				// 没找到或匹配到多个都不阻断创建：这条命令跳过该字幕，
				// 原因记入 Job，由入队确认弹窗提示给用户。
				subNotes = append(subNotes, err.Error())
				continue
			}
			matched = append(matched, subtitleInput{SubtitleOption: sub.SubtitleOption, streamNo: p.option.InputSubNo + len(matched)})
			cmd = append(cmd, "-sub_charenc", "UTF-8", "-i", filepath.Join(dir, name))
		}
		if len(matched) > 0 {
			// 只映射配上的字幕，流序号按本条命令实际带上的字幕重新分配。
			subtitleOutput = p.subtitleOutputArgs(matched)
		} else {
			// 一条都没配上：退化为纯封装，保留视频原有流（含原有字幕）。
			cmd = append(cmd, "-map", "0")
		}
	} else {
		cmd = append(cmd, "-map", "0")
	}
	cmd = append(cmd, subtitleOutput...)
	if sel.Convert {
		// 保留原字幕、附件和数据流，不受容器默认编码器影响。
		cmd = append(cmd, "-c:s", "copy", "-c:t", "copy", "-c:d", "copy")
		cmd = append(cmd, advance...)
	} else {
		cmd = append(cmd, "-c", "copy")
	}
	cmd = append(cmd, fontsParams...)
	output := namer.Name(media.Stem(videoPath), p.option.OutputFormat)
	cmd = append(cmd, output)
	return Job{Input: videoPath, Output: output, Args: cmd, SubtitleNotes: subNotes}, nil
}

// buildExtractJobs 生成提取音频、提取字幕和去轨道三类子任务。
//
// 三者都只做流复制（-c copy），不重编码：提取出来的文件与原片里的轨道逐字节一致。
// 提取用 -map 0:a / -map 0:s 取出全部同类轨道。
//
// 规划阶段先用 ffprobe 探测源文件：
//   - 探测成功且没有某类轨道时，不生成对应的提取子任务，原因记入返回的提示；
//   - 探测到编码装不进目标后缀时直接报错，不必等到执行才失败；
//   - 探测失败（ffprobe 未安装、文件不是有效媒体）时降级为照旧生成全部子任务，
//     宁可让 ffmpeg 执行时报错，也不因为探测不到而无法创建任务。
func (p *planner) buildExtractJobs(
	ctx context.Context, videoPath string, sel Selection, namer *media.OutputNamer,
) (jobs []Job, notes []string, err error) {
	stem := media.Stem(videoPath)
	audioSuffix, subSuffix := "", ""
	if sel.ExtractAudio {
		audioSuffix = p.option.ExtractAudioFormat
	}
	if sel.ExtractSubtitle {
		subSuffix = p.option.ExtractSubFormat
		if subSuffix == "" {
			subSuffix = p.sourceFormat(videoPath)
		}
	}

	// 只有真的需要提取时才探测，避免为纯转码任务白起 ffprobe 进程。
	streams, probed := probeStreams(ctx, videoPath, sel.ExtractAudio || sel.ExtractSubtitle)
	if probed {
		if err := checkExtractCompat(videoPath, streams, audioSuffix, subSuffix); err != nil {
			return nil, nil, err
		}
	}

	// 探测成功时按实际存在的轨道决定生成哪些子任务。
	hasAudio, hasSub := sel.ExtractAudio, sel.ExtractSubtitle
	if probed {
		if hasAudio && len(streamsOfKind(streams, ffmpeg.StreamAudio)) == 0 {
			hasAudio = false
			notes = append(notes, fmt.Sprintf("%s 没有音轨，已跳过提取音频", filepath.Base(videoPath)))
		}
		if hasSub && len(streamsOfKind(streams, ffmpeg.StreamSubtitle)) == 0 {
			hasSub = false
			notes = append(notes, fmt.Sprintf("%s 没有字幕流，已跳过提取字幕", filepath.Base(videoPath)))
		}
	}

	if hasAudio {
		output := namer.Name(stem, audioSuffix)
		jobs = append(jobs, Job{
			Input:  videoPath,
			Output: output,
			Label:  "提取音频",
			Args:   []string{"-nostdin", "-n", "-i", videoPath, "-map", "0:a", "-c", "copy", output},
		})
	}
	if hasSub {
		output := namer.Name(stem, subSuffix)
		jobs = append(jobs, Job{
			Input:  videoPath,
			Output: output,
			Label:  "提取字幕",
			Args:   []string{"-nostdin", "-n", "-i", videoPath, "-map", "0:s", "-c", "copy", output},
		})
	}
	// 去轨道：只在真的提取了某类轨道时才生成，否则没有任何轨道可去。
	// 用负映射排除已提取的轨道，源里没有该类轨道时不会报错，附件等其他流原样保留。
	// 输出跟随源视频后缀：纯流复制换容器可能装不下原编码（ass 进不了 mp4）。
	if p.option.RemoveExtracted && (hasAudio || hasSub) {
		cmd := []string{"-nostdin", "-n", "-i", videoPath, "-map", "0"}
		if hasAudio {
			cmd = append(cmd, "-map", "-0:a")
		}
		if hasSub {
			cmd = append(cmd, "-map", "-0:s")
		}
		output := namer.Name(stem, p.sourceFormat(videoPath))
		cmd = append(cmd, "-c", "copy", output)
		jobs = append(jobs, Job{Input: videoPath, Output: output, Label: "去轨道", Args: cmd})
	}
	return jobs, notes, nil
}

// probeStreams 探测源文件的流信息。needed 为假时直接跳过，不起进程。
// 第二个返回值报告探测是否成功：失败时调用方应降级，不把它当成“没有轨道”。
func probeStreams(ctx context.Context, path string, needed bool) ([]ffmpeg.Stream, bool) {
	if !needed {
		return nil, false
	}
	if err := ctx.Err(); err != nil {
		return nil, false
	}
	streams, err := ffmpeg.Streams(ctx, path)
	if err != nil {
		return nil, false
	}
	return streams, true
}

func stemOwners(stems []string) map[string]struct{} {
	owned := make(map[string]struct{}, len(stems))
	for _, stem := range stems {
		owned[strings.ToLower(stem)] = struct{}{}
	}
	return owned
}

// resolveSubtitle 对缺失或歧义给出明确错误，不把问题留到 ffmpeg 执行时才发现。
// stems 是同一目录里的视频主文件名。更长的视频名（Movie 与 Movie.Extended）不会抢走对方的字幕。
func resolveSubtitle(names []string, base, suffix string, stems []string) (string, error) {
	return resolveSubtitleOwned(names, base, suffix, stemOwners(stems))
}

func resolveSubtitleOwned(names []string, base, suffix string, owned map[string]struct{}) (string, error) {
	suffix = strings.TrimLeft(strings.TrimSpace(suffix), ".")
	exact := base + "." + suffix
	// 先找逐字节精确名，不能因目录顺序让 EqualFold 候选抢走真正精确的文件。
	for _, name := range names {
		if name == exact {
			return name, nil
		}
	}
	var matches []string
	for _, name := range names {
		if strings.EqualFold(name, exact) {
			matches = append(matches, name)
			continue
		}
		// 前缀 <base>. 与后缀 .<suffix> 在名字里不能重叠，否则下面取标记段会越界。
		if len(name) < len(base)+len(suffix)+2 ||
			!hasFoldPrefix(name, base+".") || !hasFoldSuffix(name, "."+suffix) {
			continue
		}
		middle := name[len(base)+1 : len(name)-len(suffix)-1]
		if ownedSubtitleStem(base, middle, owned) {
			continue
		}
		matches = append(matches, name)
	}
	switch len(matches) {
	case 0:
		return "", fmt.Errorf("未找到 %s", exact)
	case 1:
		return matches[0], nil
	default:
		return "", fmt.Errorf("后缀 %s 匹配到多个字幕，请用完整后缀", suffix)
	}
}

// ownedSubtitleStem 判断标记段本身或它的某个前缀是否是更长的视频名。
// 例如 Movie.Extended.chi.ass 只属于 Movie.Extended，不能再归 Movie 所有。
func ownedSubtitleStem(base, middle string, owned map[string]struct{}) bool {
	for i := 0; i <= len(middle); i++ {
		if i < len(middle) && middle[i] != '.' {
			continue
		}
		if _, ok := owned[strings.ToLower(base+"."+middle[:i])]; ok {
			return true
		}
	}
	return false
}

func hasFoldPrefix(s, prefix string) bool {
	return len(s) >= len(prefix) && strings.EqualFold(s[:len(prefix)], prefix)
}

func hasFoldSuffix(s, suffix string) bool {
	return len(s) >= len(suffix) && strings.EqualFold(s[len(s)-len(suffix):], suffix)
}

// subtitleInput 是一条有效字幕（Suffix 非空）及其在输出中的流序号。
type subtitleInput struct {
	SubtitleOption
	streamNo int
}

// subtitleInputs 返回跳过空后缀后的有效字幕，并按顺序分配字幕流序号（从 InputSubNo 开始）。
func (p *planner) subtitleInputs() ([]subtitleInput, error) {
	entries := p.subtitleEntries()
	inputs := make([]subtitleInput, 0, len(entries))
	defaults := 0
	for _, sub := range entries {
		if sub.Suffix == "" {
			continue
		}
		inputs = append(inputs, subtitleInput{SubtitleOption: sub, streamNo: p.option.InputSubNo + len(inputs)})
		if sub.Default {
			defaults++
		}
	}
	if defaults > 1 {
		return nil, errors.New("只能指定一条默认字幕轨道")
	}
	return inputs, nil
}

// subtitleOutputArgs 先保留非字幕流，再放新增字幕，最后保留原字幕。
// 默认序号因此不依赖原视频的字幕数量；显式设置 InputSubNo 时兼容旧版原字幕在前的映射。
func (p *planner) subtitleOutputArgs(subs []subtitleInput) []string {
	args := []string{"-map", "0"}
	if p.option.InputSubNo == 0 {
		args = append(args, "-map", "-0:s?")
	}
	for i := range subs {
		// 只取字幕输入的第一条字幕流，避免 MKV 字幕容器把视频、音频等全部流带入输出。
		args = append(args, "-map", strconv.Itoa(i+1)+":s:0")
	}
	if p.option.InputSubNo == 0 {
		args = append(args, "-map", "0:s?")
	}

	// 第二遍：同时收集 metadata 参数和是否存在默认轨道，避免多次遍历。
	hasDefault := false
	for _, sub := range subs {
		args = append(args,
			fmt.Sprintf("-metadata:s:s:%d", sub.streamNo), fmt.Sprintf("language=%s", sub.Lang),
			fmt.Sprintf("-metadata:s:s:%d", sub.streamNo), fmt.Sprintf("title=%s", sub.Title),
		)
		if sub.Default {
			hasDefault = true
		}
	}

	// 有默认轨道时才写 disposition，其余轨道显式置 0 以防多重默认。
	if hasDefault {
		// 只清除原字幕的默认标记，保留 forced 等其他 disposition。
		args = append(args, "-disposition:s", "-default")
		for _, sub := range subs {
			flag := "0"
			if sub.Default {
				flag = "default"
			}
			args = append(args, fmt.Sprintf("-disposition:s:%d", sub.streamNo), flag)
		}
	}
	return args
}
