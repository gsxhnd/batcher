package ffmpeg

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"os/exec"
	"runtime"
	"strconv"
	"strings"
	"time"
)

// ffprobeBin 是读取媒体信息的可执行文件，测试中可替换。
var ffprobeBin = func() string {
	if runtime.GOOS == "windows" {
		return "ffprobe.exe"
	}
	return "ffprobe"
}()

// Duration 用 ffprobe 读取媒体总时长。ffprobe 未安装或文件没有时长信息时返回错误，
// 调用方应降级为只显示已处理时长，而不是让任务失败。
func Duration(ctx context.Context, path string) (time.Duration, error) {
	out, err := exec.CommandContext(ctx, ffprobeBin,
		"-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1", "-i", path,
	).Output()
	if err != nil {
		return 0, fmt.Errorf("读取媒体时长 %s: %w", path, err)
	}
	return parseDuration(string(out))
}

// StreamKind 是 ffprobe 报告的流类型。
type StreamKind string

const (
	StreamVideo    StreamKind = "video"
	StreamAudio    StreamKind = "audio"
	StreamSubtitle StreamKind = "subtitle"
)

// Stream 描述源文件里的一条流。提取只关心类型与编码：
// 编码决定它能不能原样复制进目标容器。
type Stream struct {
	Kind  StreamKind
	Codec string
}

// Streams 用 ffprobe 读出媒体文件里的全部流。
// ffprobe 未安装、文件不存在或不是有效媒体时返回错误；调用方应降级处理，
// 不要因为探测不到就让任务无法创建。
func Streams(ctx context.Context, path string) ([]Stream, error) {
	out, err := exec.CommandContext(ctx, ffprobeBin,
		"-v", "error", "-show_entries", "stream=codec_type,codec_name", "-of", "json", "-i", path,
	).Output()
	if err != nil {
		return nil, fmt.Errorf("探测媒体流 %s: %w", path, err)
	}
	return parseStreams(out)
}

// parseStreams 解析 ffprobe 的 JSON 输出。ffprobe 失败时仍可能在 stdout 里留下
// 半截内容，所以这里只认结构完整的对象，解析不了就当作探测失败。
func parseStreams(data []byte) ([]Stream, error) {
	var probe struct {
		Streams []struct {
			CodecType string `json:"codec_type"`
			CodecName string `json:"codec_name"`
		} `json:"streams"`
	}
	if err := json.Unmarshal(data, &probe); err != nil {
		return nil, fmt.Errorf("解析 ffprobe 输出: %w", err)
	}
	streams := make([]Stream, 0, len(probe.Streams))
	for _, s := range probe.Streams {
		kind := StreamKind(s.CodecType)
		switch kind {
		case StreamVideo, StreamAudio, StreamSubtitle:
		default:
			// 附件、数据流等不影响提取，跳过。
			continue
		}
		if s.CodecName == "" {
			continue
		}
		streams = append(streams, Stream{Kind: kind, Codec: strings.ToLower(s.CodecName)})
	}
	return streams, nil
}

func parseDuration(s string) (time.Duration, error) {
	s = strings.TrimSpace(s)
	secs, err := strconv.ParseFloat(s, 64)
	if err != nil || math.IsNaN(secs) || math.IsInf(secs, 0) || secs <= 0 || secs > 1e8 {
		return 0, fmt.Errorf("无效的媒体时长: %q", s)
	}
	return time.Duration(secs * float64(time.Second)), nil
}
