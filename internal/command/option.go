// Package command 把配置与操作组合规划成 ffmpeg 命令，只读规划：
// 不创建目录、不写文件，也不启动外部进程。
package command

import "slices"

// VideoBatchOption 描述一次批量处理所需的全部参数。
type VideoBatchOption struct {
	InputPath   string `json:"inputPath"`
	InputFormat string `json:"inputFormat"`
	// Inputs 非空时只处理这些文件，不再按 InputPath 与 InputFormat 扫描目录。
	// 工作区勾选文件创建任务时写入；按目录扫描的任务留空。
	Inputs []string `json:"inputs,omitempty"`
	// Recursive 为真时递归扫描输入目录的全部子目录（并排除独立的输出子目录）；
	// 默认只扫描输入目录的第一层。
	Recursive      bool   `json:"recursive,omitempty"`
	OutputPath     string `json:"outputPath"`
	OutputFormat   string `json:"outputFormat"`
	FontsPath      string `json:"fontsPath"`
	InputSubSuffix string `json:"inputSubSuffix"`
	// InputSubNo 默认 0，新增字幕排在原字幕之前；非 0 时兼容旧版显式指定原字幕数量的映射。
	InputSubNo    int    `json:"inputSubNo"`
	InputSubTitle string `json:"inputSubTitle"`
	InputSubLang  string `json:"inputSubLang"`
	// Subtitles 为多条字幕列表；为空时回退到 InputSub* 单字幕字段。
	Subtitles []SubtitleOption `json:"subtitles,omitempty"`
	Advance   string           `json:"advance"`
	// ExtractAudioFormat 是提取纯音频的输出后缀。提取只做流复制不重编码，
	// 后缀必须能装下源音频编码（aac 用 m4a/mp4，pcm 用 mkv 等），否则该子任务会失败。
	ExtractAudioFormat string `json:"extractAudioFormat,omitempty"`
	// ExtractSubFormat 是提取纯字幕的输出后缀；留空时跟随源视频后缀。
	// 字幕同样是流复制：ass 进不了 mp4、mov_text 进不了 mkv，跟随源容器最稳。
	ExtractSubFormat string `json:"extractSubFormat,omitempty"`
	// ExtractVideoFormat 是独立提取任务里视频流的输出后缀；留空时自动挑能装下该编码的容器。
	ExtractVideoFormat string `json:"extractVideoFormat,omitempty"`
	// ExtractPicks 是独立提取任务里逐条勾选要提取的流；由探测结果生成，执行时不再重扫。
	ExtractPicks []ExtractPick `json:"extractPicks,omitempty"`
	// RemoveExtracted 为真时，额外在输出目录生成一份去掉已提取轨道的新视频；
	// 原视频文件始终不动。默认保留原轨道，只做提取。
	RemoveExtracted bool `json:"removeExtracted,omitempty"`
}

// Clone 返回配置的深拷贝，切片字段与原配置互不影响。
// 保存快照、跨 goroutine 传递前都应走这里，新增切片字段时只需改这一处。
func (o VideoBatchOption) Clone() VideoBatchOption {
	out := o
	out.Subtitles = slices.Clone(o.Subtitles)
	out.ExtractPicks = slices.Clone(o.ExtractPicks)
	out.Inputs = slices.Clone(o.Inputs)
	return out
}

// DefaultOption 返回各字段的默认值，TUI 表单初始值来自这里。
func DefaultOption() VideoBatchOption {
	return VideoBatchOption{
		InputPath:          "./",
		InputFormat:        "mp4",
		Recursive:          false, // 默认只扫描输入目录第一层
		OutputPath:         "./result/",
		OutputFormat:       "mkv",
		InputSubSuffix:     "ass",
		InputSubNo:         0,
		InputSubLang:       "chi",
		InputSubTitle:      "Chinese",
		ExtractAudioFormat: "m4a",
		ExtractSubFormat:   "",    // 留空跟随源视频后缀
		ExtractVideoFormat: "",    // 留空自动挑能装下该编码的容器
		RemoveExtracted:    false, // 默认保留原视频里的轨道
	}
}

// SubtitleOption 描述一条字幕：文件按 <视频名>.<Suffix> 或 <视频名>.<其他>.<Suffix> 匹配，
// 例如视频 1.mp4 的字幕可以是 1.ass，也可以是 1.chi.ass。
type SubtitleOption struct {
	Suffix string `json:"suffix"` // 字幕扩展名，如 ass / srt
	Lang   string `json:"lang"`   // 语言缩写，如 chi / eng
	Title  string `json:"title"`  // 字幕轨道标题
	// Default 标记该轨道为默认字幕流（mkv 中生成 -disposition:s:<n> default；
	// 其余轨道显式置 0，避免输出中出现多重默认轨道）。
	Default bool `json:"default,omitempty"`
}
