package command

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/media"
)

// ExtractPick 描述独立提取任务里勾选的一条流。
// Input 是源文件，Index 是 ffprobe 报告的绝对流序号，-map 0:<Index> 直接引用它。
type ExtractPick struct {
	Input string            `json:"input"`
	Index int               `json:"index"`
	Kind  ffmpeg.StreamKind `json:"kind"`
	Codec string            `json:"codec,omitempty"`
	Name  string            `json:"name,omitempty"` // 附件流的原始文件名，决定导出文件的后缀
}

// BuildExtractPlan 按探测后勾选的流清单生成提取任务：每条流一个输出文件，只做流复制。
// 附件不能靠容器复制导出（实测会产出损坏文件），改用输入选项 -dump_attachment 单独写出。
// 与 BuildPlan 一样只读规划：不创建目录、不写文件、不启动进程。
func BuildExtractPlan(ctx context.Context, opt *VideoBatchOption, picks []ExtractPick) (*BatchPlan, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if len(picks) == 0 {
		return nil, errors.New("至少需要勾选一条要提取的流")
	}
	p, err := newPlanner(opt)
	if err != nil {
		return nil, err
	}
	p.option.ExtractPicks = append([]ExtractPick(nil), picks...)

	namer := media.NewOutputNamer(p.option.OutputPath)
	jobs := make([]Job, 0, len(picks))
	seen := make(map[string]bool, len(picks))
	for _, pick := range p.option.ExtractPicks {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		key := strings.ToLower(pick.Input) + "#" + strconv.Itoa(pick.Index)
		if seen[key] {
			return nil, fmt.Errorf("%s 的流 #%d 被重复勾选", filepath.Base(pick.Input), pick.Index)
		}
		seen[key] = true
		job, err := p.extractJob(pick, namer)
		if err != nil {
			return nil, err
		}
		jobs = append(jobs, job)
	}
	inputs, outputs := jobPaths(jobs)
	if err := media.CheckPaths(ctx, inputs, outputs, false); err != nil {
		return nil, err
	}
	return &BatchPlan{Jobs: jobs, option: *p.option}, nil
}

// extractJob 为一条流生成对应的子任务。
func (p *planner) extractJob(pick ExtractPick, namer *media.OutputNamer) (Job, error) {
	input := strings.TrimSpace(pick.Input)
	if input == "" {
		return Job{}, errors.New("提取任务的源文件不能为空")
	}
	if pick.Index < 0 {
		return Job{}, fmt.Errorf("%s 的流序号不能为负数", filepath.Base(input))
	}
	if _, err := os.Stat(input); err != nil {
		if os.IsNotExist(err) {
			return Job{}, fmt.Errorf("源文件不存在: %s", filepath.Base(input))
		}
		return Job{}, fmt.Errorf("检查源文件 %s: %w", filepath.Base(input), err)
	}
	kind := pick.Kind
	switch kind {
	case ffmpeg.StreamVideo, ffmpeg.StreamAudio, ffmpeg.StreamSubtitle, ffmpeg.StreamAttachment:
	default:
		return Job{}, fmt.Errorf("%s 的流 #%d 类型 %q 不支持提取", filepath.Base(input), pick.Index, kind)
	}

	base := fmt.Sprintf("%s.%s%d", media.Stem(input), streamLetter(kind), pick.Index)
	label := fmt.Sprintf("提取%s #%d", streamKindName(kind), pick.Index)
	if kind == ffmpeg.StreamAttachment {
		output := namer.Name(base, attachmentSuffix(pick.Name))
		if pick.Name != "" {
			label += " " + pick.Name
		}
		// -dump_attachment 是输入选项，必须写在 -i 之前；同时 ffmpeg 要求至少一个输出，
		// 挂一个丢弃的空输出即可，真正写出的文件由 -dump_attachment 负责。
		args := []string{
			"-nostdin", "-n",
			"-dump_attachment:" + strconv.Itoa(pick.Index), output,
			"-i", input,
			"-f", "null", "-",
		}
		return Job{Input: input, Output: output, Label: label, Args: args}, nil
	}

	codec := strings.ToLower(strings.TrimSpace(pick.Codec))
	suffix, err := p.extractSuffix(kind, codec, input)
	if err != nil {
		return Job{}, err
	}
	output := namer.Name(base, suffix)
	args := []string{
		"-nostdin", "-n",
		"-i", input,
		"-map", "0:" + strconv.Itoa(pick.Index),
		"-c", "copy",
		output,
	}
	return Job{Input: input, Output: output, Label: label, Args: args}, nil
}

// extractSuffix 决定一条流写进哪个后缀：表单填了就按填的校验，没填就自动挑。
func (p *planner) extractSuffix(kind ffmpeg.StreamKind, codec, input string) (string, error) {
	var want string
	switch kind {
	case ffmpeg.StreamVideo:
		want = p.option.ExtractVideoFormat
	case ffmpeg.StreamAudio:
		want = p.option.ExtractAudioFormat
	case ffmpeg.StreamSubtitle:
		want = p.option.ExtractSubFormat
	}
	table := codecTable(kind)
	if want == "" {
		return autoSuffix(codec, sourceSuffix(input), table), nil
	}
	if problem := codecSuffixProblem(codec, want, table); problem != "" {
		return "", fmt.Errorf("%s 的%s%s", filepath.Base(input), streamKindName(kind), problem)
	}
	return want, nil
}

// sourceSuffix 返回源文件的后缀（不含点，小写）。
func sourceSuffix(path string) string {
	return strings.ToLower(strings.TrimPrefix(filepath.Ext(path), "."))
}

// attachmentSuffix 从附件原始文件名里取后缀；取不到时退回 bin。
func attachmentSuffix(name string) string {
	suffix := sourceSuffix(name)
	if suffix == "" || len(suffix) > 16 || strings.ContainsAny(suffix, "/\\\x00") {
		return "bin"
	}
	return suffix
}

// streamLetter 是输出文件名里区分流类型的字母。
func streamLetter(kind ffmpeg.StreamKind) string {
	switch kind {
	case ffmpeg.StreamVideo:
		return "v"
	case ffmpeg.StreamAudio:
		return "a"
	case ffmpeg.StreamSubtitle:
		return "s"
	case ffmpeg.StreamAttachment:
		return "t"
	default:
		return "x"
	}
}
