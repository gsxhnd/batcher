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
	StreamVideo      StreamKind = "video"
	StreamAudio      StreamKind = "audio"
	StreamSubtitle   StreamKind = "subtitle"
	StreamAttachment StreamKind = "attachment"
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

// StreamInfo 描述媒体文件里一条流的完整信息，用于界面展示与逐流提取。
// Index 是 ffprobe 报告的绝对流序号，-map 0:<Index> 直接引用它。
type StreamInfo struct {
	Index    int
	Kind     StreamKind
	Codec    string
	Profile  string // 编码档位，如 High、LC
	Language string
	Title    string
	Default  bool
	Forced   bool

	// 视频
	Width       int
	Height      int
	FrameRate   float64 // 帧率（fps），解析不出时为 0
	PixelFormat string  // 像素格式，如 yuv420p
	BitDepth    int     // 位深（bits_per_raw_sample）

	// 音频
	Channels      int
	ChannelLayout string // 声道布局，如 stereo
	SampleRate    int
	SampleFormat  string // 采样格式，如 fltp

	BitRate  int64
	FileName string // 附件流的原始文件名
}

// MediaInfo 是 ffprobe 对单个媒体文件的完整探测结果。
type MediaInfo struct {
	Path     string
	Format   string
	Duration time.Duration
	Size     int64
	BitRate  int64
	Streams  []StreamInfo
}

// Probe 用 ffprobe 读出媒体文件的容器信息与全部流（含附件、数据流）。
// 与 Streams 不同，这里不做过滤，调用方自行决定要展示或提取哪些流。
func Probe(ctx context.Context, path string) (MediaInfo, error) {
	out, err := exec.CommandContext(ctx, ffprobeBin,
		"-v", "error", "-show_format", "-show_streams", "-of", "json", "-i", path,
	).Output()
	if err != nil {
		return MediaInfo{}, fmt.Errorf("探测媒体信息 %s: %w", path, err)
	}
	info, err := parseMediaInfo(out)
	if err != nil {
		return MediaInfo{}, fmt.Errorf("探测媒体信息 %s: %w", path, err)
	}
	info.Path = path
	return info, nil
}

// parseMediaInfo 解析 ffprobe 的 -show_format -show_streams 输出。
// ffprobe 失败时仍可能在 stdout 里留下半截内容，所以只认结构完整的 JSON。
func parseMediaInfo(data []byte) (MediaInfo, error) {
	var probe struct {
		Streams []struct {
			Index         int    `json:"index"`
			CodecType     string `json:"codec_type"`
			CodecName     string `json:"codec_name"`
			Profile       string `json:"profile"`
			Width         int    `json:"width"`
			Height        int    `json:"height"`
			RFrameRate    string `json:"r_frame_rate"`
			AvgFrameRate  string `json:"avg_frame_rate"`
			PixFmt        string `json:"pix_fmt"`
			Channels      int    `json:"channels"`
			ChannelLayout string `json:"channel_layout"`
			SampleRate    string `json:"sample_rate"`
			SampleFmt     string `json:"sample_fmt"`
			BitRate       string `json:"bit_rate"`
			BitsPerRaw    string `json:"bits_per_raw_sample"`
			Disposition   struct {
				Default int `json:"default"`
				Forced  int `json:"forced"`
			} `json:"disposition"`
			Tags map[string]string `json:"tags"`
		} `json:"streams"`
		Format struct {
			FormatName string `json:"format_name"`
			Duration   string `json:"duration"`
			Size       string `json:"size"`
			BitRate    string `json:"bit_rate"`
		} `json:"format"`
	}
	if err := json.Unmarshal(data, &probe); err != nil {
		return MediaInfo{}, fmt.Errorf("解析 ffprobe 输出: %w", err)
	}
	info := MediaInfo{
		Format:  probe.Format.FormatName,
		Size:    parseInt64(probe.Format.Size),
		BitRate: parseInt64(probe.Format.BitRate),
	}
	if secs := parseFloat(probe.Format.Duration); secs > 0 && secs < 1e8 {
		info.Duration = time.Duration(secs * float64(time.Second))
	}
	info.Streams = make([]StreamInfo, 0, len(probe.Streams))
	for _, s := range probe.Streams {
		stream := StreamInfo{
			Index:         s.Index,
			Kind:          StreamKind(s.CodecType),
			Codec:         strings.ToLower(s.CodecName),
			Profile:       strings.TrimSpace(s.Profile),
			Width:         s.Width,
			Height:        s.Height,
			FrameRate:     parseFrameRate(s.RFrameRate, s.AvgFrameRate),
			PixelFormat:   strings.TrimSpace(s.PixFmt),
			BitDepth:      int(parseInt64(s.BitsPerRaw)),
			Channels:      s.Channels,
			ChannelLayout: strings.TrimSpace(s.ChannelLayout),
			SampleRate:    int(parseInt64(s.SampleRate)),
			SampleFormat:  strings.TrimSpace(s.SampleFmt),
			BitRate:       parseInt64(s.BitRate),
			Default:       s.Disposition.Default != 0,
			Forced:        s.Disposition.Forced != 0,
		}
		if s.Tags != nil {
			stream.Language = s.Tags["language"]
			stream.Title = s.Tags["title"]
			stream.FileName = s.Tags["filename"]
		}
		info.Streams = append(info.Streams, stream)
	}
	return info, nil
}

// parseFrameRate 读帧率：优先 r_frame_rate，无效（0/0）时退回 avg_frame_rate。
// 两者都读不出时返回 0。
func parseFrameRate(r, avg string) float64 {
	if v := parseRational(r); v > 0 {
		return v
	}
	return parseRational(avg)
}

// parseRational 解析 ffprobe 的 "30000/1001" 这类有理数，直接给数值时按浮点读。
func parseRational(s string) float64 {
	s = strings.TrimSpace(s)
	if s == "" {
		return 0
	}
	if num, den, ok := strings.Cut(s, "/"); ok {
		a := parseFloat(num)
		b := parseFloat(den)
		if a <= 0 || b <= 0 {
			return 0
		}
		return a / b
	}
	return parseFloat(s)
}

// parseInt64 读取 ffprobe 里以字符串给出的数值字段，解析不了时返回 0。
func parseInt64(s string) int64 {
	v, err := strconv.ParseInt(strings.TrimSpace(s), 10, 64)
	if err != nil {
		return 0
	}
	return v
}

func parseFloat(s string) float64 {
	v, err := strconv.ParseFloat(strings.TrimSpace(s), 64)
	if err != nil || math.IsNaN(v) || math.IsInf(v, 0) {
		return 0
	}
	return v
}

func parseDuration(s string) (time.Duration, error) {
	s = strings.TrimSpace(s)
	secs, err := strconv.ParseFloat(s, 64)
	if err != nil || math.IsNaN(secs) || math.IsInf(secs, 0) || secs <= 0 || secs > 1e8 {
		return 0, fmt.Errorf("无效的媒体时长: %q", s)
	}
	return time.Duration(secs * float64(time.Second)), nil
}
