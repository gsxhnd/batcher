package tui

import (
	"strings"

	"charm.land/lipgloss/v2"
	"github.com/gsxhnd/batcher/internal/commandline"
)

// 命令语法着色：把一条 ffmpeg 命令按 token 角色分色，取代改造前整条单一暖黄。
//
// 只做展示，不改动命令本身：pinnedCmdText() 仍返回原始文本，y 复制拿到的也是原文。
// 解析失败（引号未闭合等）时整条回退到 cmdPinStyle，保证任何输入都能显示。

// cmdFlagNoValue 是不带取值的开关。ffmpeg 的选项至多接收一个 argv 值，
// 不在这张表里的选项一律把紧随其后的那个 token 当作自己的取值。
var cmdFlagNoValue = map[string]struct{}{
	"-nostdin": {}, "-n": {}, "-y": {}, "-hide_banner": {}, "-autoexit": {},
	"-an": {}, "-vn": {}, "-sn": {}, "-dn": {}, "-shortest": {}, "-bitexact": {},
	"-copyinkf": {}, "-autorotate": {}, "-autoscale": {}, "-stats": {}, "-nostats": {},
	"-qphist": {}, "-psnr": {}, "-re": {}, "-copyts": {}, "-start_at_zero": {},
	"-ignore_unknown": {}, "-copy_unknown": {},
}

// cmdInputFlags 的取值是输入路径。
var cmdInputFlags = map[string]struct{}{
	"-i": {}, "-attach": {}, "-dump_attachment": {}, "-itsoffset": {}, "-ss": {}, "-t": {},
}

// cmdCodecFlags 的取值是编码器名或编码参数。
var cmdCodecFlags = map[string]struct{}{
	"-c": {}, "-codec": {}, "-c:v": {}, "-c:a": {}, "-c:s": {}, "-c:t": {}, "-c:d": {},
	"-codec:v": {}, "-codec:a": {}, "-codec:s": {},
	"-b": {}, "-b:v": {}, "-b:a": {}, "-crf": {}, "-qp": {}, "-q": {}, "-q:v": {}, "-q:a": {},
	"-preset": {}, "-tune": {}, "-profile": {}, "-profile:v": {}, "-profile:a": {},
	"-level": {}, "-level:v": {}, "-pix_fmt": {}, "-g": {}, "-bf": {}, "-r": {}, "-s": {},
	"-aspect": {}, "-ar": {}, "-ac": {}, "-ab": {}, "-maxrate": {}, "-bufsize": {},
	"-x264-params": {}, "-x265-params": {}, "-threads": {}, "-force_key_frames": {},
}

// cmdFilterFlags 的取值是滤镜表达式或字符集。
var cmdFilterFlags = map[string]struct{}{
	"-vf": {}, "-af": {}, "-sf": {}, "-filter": {}, "-filter:v": {}, "-filter:a": {},
	"-filter:s": {}, "-filter_complex": {}, "-lavfi": {}, "-sub_charenc": {},
}

// cmdMetaFlags 的取值是元数据、轨道属性或附件属性。
var cmdMetaFlags = map[string]struct{}{
	"-metadata": {}, "-disposition": {}, "-title": {}, "-language": {}, "-comment": {},
	"-movflags": {}, "-max_muxing_queue_size": {}, "-default_mode": {},
}

// cmdFlagValueRole 返回某个选项的取值该用哪种颜色。
func cmdFlagValueRole(flag string) lipgloss.Style {
	switch {
	case hasFlag(cmdInputFlags, flag):
		return cmdInputStyle
	case hasFlag(cmdCodecFlags, flag):
		return cmdCodecStyle
	case hasFlag(cmdFilterFlags, flag):
		return cmdFilterStyle
	case hasFlag(cmdMetaFlags, flag):
		return cmdMetaStyle
	}
	// -metadata:s:t:m:filename:x.ttf 这类带流限定的选项按元数据着色。
	if strings.HasPrefix(flag, "-metadata") || strings.HasPrefix(flag, "-disposition") {
		return cmdMetaStyle
	}
	if strings.HasPrefix(flag, "-c:") || strings.HasPrefix(flag, "-codec:") {
		return cmdCodecStyle
	}
	if strings.HasPrefix(flag, "-filter") {
		return cmdFilterStyle
	}
	return normalStyle
}

// hasFlag 查表；选项带流限定（如 -c:v:0）时回退到冒号前的主名。
func hasFlag(set map[string]struct{}, flag string) bool {
	if _, ok := set[flag]; ok {
		return true
	}
	if i := strings.LastIndex(flag, ":"); i > 0 {
		if _, ok := set[flag[:i]]; ok {
			return true
		}
	}
	return false
}

// highlightCommand 把一条完整命令渲染成带颜色的文本。
// 首个 token 是程序名；选项按角色着色并吃掉紧随其后的取值；
// 最后一个没被任何选项吃掉的裸参数是输出路径。
func highlightCommand(cmd string) string {
	args, err := commandline.Parse(cmd)
	if err != nil || len(args) == 0 {
		return cmdPinStyle.Render(cmd)
	}

	// 先找出输出路径：最后一个既不是选项、也没被前一个选项吃掉的裸参数。
	outputAt := -1
	for i := len(args) - 1; i > 0; i-- {
		if strings.HasPrefix(args[i], "-") {
			continue
		}
		if i > 0 && takesValue(args[i-1]) {
			continue
		}
		outputAt = i
		break
	}

	parts := make([]string, 0, len(args))
	parts = append(parts, cmdProgStyle.Render(args[0]))
	for i := 1; i < len(args); i++ {
		arg := args[i]
		switch {
		case i == outputAt:
			parts = append(parts, cmdOutputStyle.Render(arg))
		case strings.HasPrefix(arg, "-"):
			parts = append(parts, cmdFlagStyle.Render(arg))
			if takesValue(arg) && i+1 < len(args) && !strings.HasPrefix(args[i+1], "-") {
				i++
				parts = append(parts, cmdFlagValueRole(arg).Render(args[i]))
			}
		default:
			parts = append(parts, normalStyle.Render(arg))
		}
	}
	return strings.Join(parts, " ")
}

// takesValue 报告这个选项是否吃掉紧随其后的一个 token。
func takesValue(flag string) bool {
	if _, ok := cmdFlagNoValue[flag]; ok {
		return false
	}
	return strings.HasPrefix(flag, "-")
}
