package command

import (
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
)

// 提取只做流复制（-c copy），不重编码，所以输出后缀必须能装下源编码。
// 下面两张表来自 ffmpeg 8.0.1 实测（每个编码逐个容器试 -c copy）。
// 表里没有的编码不做拦截：宁可让 ffmpeg 自己报错，也不要因为表不全而误拦。

// audioCodecContainers 记录每种音频编码能原样复制进哪些容器后缀。
var audioCodecContainers = map[string][]string{
	"aac":       {"m4a", "mp4", "mkv", "mka", "wav"},
	"ac3":       {"m4a", "mp4", "mkv", "mka", "wav"},
	"alac":      {"m4a", "mp4", "mkv", "mka"},
	"flac":      {"mp4", "mkv", "mka", "flac", "ogg", "opus", "wav"},
	"mp3":       {"mp4", "mkv", "mka", "mp3", "wav"},
	"opus":      {"mp4", "mkv", "mka", "ogg", "opus", "webm"},
	"pcm_s16le": {"mp4", "mkv", "mka", "wav"},
	"pcm_s24le": {"mp4", "mkv", "mka", "wav"},
	"pcm_s32le": {"mp4", "mkv", "mka", "wav"},
	"pcm_u8":    {"mp4", "mkv", "mka", "wav"},
	"pcm_f32le": {"mp4", "mkv", "mka", "wav"},
	"pcm_f64le": {"mp4", "mkv", "mka", "wav"},
	"pcm_s16be": {"mp4", "mkv", "mka", "wav"},
	"pcm_s24be": {"mp4", "mkv", "mka", "wav"},
	"pcm_s32be": {"mp4", "mkv", "mka", "wav"},
	"eac3":      {"m4a", "mp4", "mkv", "mka", "wav"},
	"dts":       {"m4a", "mp4", "mkv", "mka", "wav"},
	"truehd":    {"mkv", "mka"},
	"vorbis":    {"mkv", "mka", "ogg", "webm"},
	"wavpack":   {"mkv", "mka"},
	"ape":       {"mkv", "mka"},
	"wmav2":     {"mkv", "mka", "asf", "wma"},
	"amr_nb":    {"mkv", "mka"},
	"aiff":      {"mkv", "mka", "aiff", "aif"},
}

// subtitleCodecContainers 记录每种字幕编码能原样复制进哪些容器后缀。
// ssa 在 ffprobe 里报告为 ass，两者共用一条规则。
var subtitleCodecContainers = map[string][]string{
	"ass":               {"mkv", "mka", "ass", "ssa"},
	"ssa":               {"mkv", "mka", "ass", "ssa"},
	"subrip":            {"mkv", "mka", "srt"},
	"srt":               {"mkv", "mka", "srt"},
	"mov_text":          {"mp4", "m4a"},
	"webvtt":            {"mkv", "mka", "vtt", "webvtt"},
	"text":              {"mkv", "mka"},
	"microdvd":          {"mkv", "mka"},
	"subviewer":         {"mkv", "mka"},
	"dvdsub":            {"mkv", "mka", "vob"},
	"hdmv_pgs_subtitle": {"mkv", "mka"},
	"dvb_subtitle":      {"mkv", "mka"},
	"xsub":              {"mkv", "mka"},
}

// singleStreamSubtitleContainers 是只装得下一条字幕流的纯字幕容器。
// 实测：两条字幕流写进 .srt/.ass/.ssa/.vtt 一律 "Could not write header"，
// 而 mkv/mka/mp4 可以装多条。
var singleStreamSubtitleContainers = map[string]bool{
	"srt": true, "ass": true, "ssa": true, "vtt": true, "webvtt": true, "sub": true,
}

// videoCodecContainers 记录每种视频编码能原样复制进哪些容器后缀。
// 同样来自 ffmpeg 8.0.1 实测；mkv 放在第一位，作为自动挑选时的兜底容器。
var videoCodecContainers = map[string][]string{
	"h264":       {"mkv", "mp4", "mov"},
	"hevc":       {"mkv", "mp4", "mov"},
	"vp8":        {"mkv", "webm"},
	"vp9":        {"mkv", "mp4", "webm"},
	"mjpeg":      {"mkv", "mp4", "mov"},
	"mpeg2video": {"mkv", "mp4", "mov"},
	"prores":     {"mkv", "mov"},
	"ffv1":       {"mkv", "mp4", "mov"},
}

// nativeSuffix 记录编码最贴合的原生容器后缀，自动挑选后缀时优先于表里的第一项。
var nativeSuffix = map[string]string{
	"flac": "flac", "mp3": "mp3", "opus": "opus", "aiff": "aiff",
	"ass": "ass", "ssa": "ssa", "subrip": "srt", "srt": "srt", "webvtt": "vtt",
}

// codecTable 返回某一类流用的编码/容器兼容表；附件流不走容器复制，返回 nil。
func codecTable(kind ffmpeg.StreamKind) map[string][]string {
	switch kind {
	case ffmpeg.StreamVideo:
		return videoCodecContainers
	case ffmpeg.StreamAudio:
		return audioCodecContainers
	case ffmpeg.StreamSubtitle:
		return subtitleCodecContainers
	default:
		return nil
	}
}

// streamKindName 返回流类型的中文名，用于标签与错误信息。
func streamKindName(kind ffmpeg.StreamKind) string {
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
		return "未知"
	}
}

// autoSuffix 为一条流自动挑一个装得下它的输出后缀：
// 源文件后缀能用就用源后缀，其次是编码的原生容器，最后退回表里的第一项。
// 表里没有该编码时不拦截，直接沿用源后缀，让 ffmpeg 自己报错。
func autoSuffix(codec, sourceSuffix string, table map[string][]string) string {
	if sourceSuffix == "" {
		sourceSuffix = "mkv"
	}
	allowed, known := table[codec]
	if !known {
		return sourceSuffix
	}
	if slices.Contains(allowed, sourceSuffix) {
		return sourceSuffix
	}
	if native, ok := nativeSuffix[codec]; ok && slices.Contains(allowed, native) {
		return native
	}
	return allowed[0]
}

// streamsOfKind 返回探测结果里某一类流的编码列表，顺序与源文件一致。
func streamsOfKind(streams []ffmpeg.Stream, kind ffmpeg.StreamKind) []string {
	var codecs []string
	for _, s := range streams {
		if s.Kind == kind {
			codecs = append(codecs, s.Codec)
		}
	}
	return codecs
}

// codecSuffixProblem 报告某个编码能否原样复制进目标后缀。
// 返回空串表示没问题（或表里没有该编码，不拦截）。
func codecSuffixProblem(codec, suffix string, table map[string][]string) string {
	allowed, known := table[codec]
	if !known {
		return ""
	}
	if slices.Contains(allowed, suffix) {
		return ""
	}
	return fmt.Sprintf("编码 %s 不能原样复制进 .%s（可用：%s）", codec, suffix, strings.Join(allowed, " / "))
}

// checkExtractCompat 在规划阶段校验提取出来的流能否装进目标后缀。
// 只在探测成功时调用；探测失败时调用方降级为照旧生成子任务。
//
// 音频与字幕分开校验：同一视频可能有多条音轨且编码不同（实测 aac+pcm 写不进 m4a），
// 因此每一条流都要过一遍，而不是只看第一条。
func checkExtractCompat(videoPath string, streams []ffmpeg.Stream, audioSuffix, subSuffix string) error {
	if audioSuffix != "" {
		for _, codec := range streamsOfKind(streams, ffmpeg.StreamAudio) {
			if problem := codecSuffixProblem(codec, audioSuffix, audioCodecContainers); problem != "" {
				return fmt.Errorf("%s 的音轨%s", filepath.Base(videoPath), problem)
			}
		}
	}
	if subSuffix != "" {
		codecs := streamsOfKind(streams, ffmpeg.StreamSubtitle)
		for _, codec := range codecs {
			if problem := codecSuffixProblem(codec, subSuffix, subtitleCodecContainers); problem != "" {
				return fmt.Errorf("%s 的字幕%s", filepath.Base(videoPath), problem)
			}
		}
		// 纯字幕容器只装得下一条流，多条字幕必须换能装多流的容器。
		if len(codecs) > 1 && singleStreamSubtitleContainers[subSuffix] {
			return fmt.Errorf("%s 有 %d 条字幕流，.%s 只能装一条；请改用 mkv / mka 等容器",
				filepath.Base(videoPath), len(codecs), subSuffix)
		}
	}
	return nil
}
