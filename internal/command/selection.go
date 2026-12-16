package command

import "strings"

// Operation 是单个操作的名称，用于日志与界面标题。
type Operation string

const (
	OperationConvert         Operation = "convert"
	OperationAddSubtitle     Operation = "add_sub"
	OperationAddFonts        Operation = "add_fonts"
	OperationExtractAudio    Operation = "extract_audio"
	OperationExtractSubtitle Operation = "extract_subtitle"
	OperationExtractStreams  Operation = "extract_streams"
)

// Selection 描述一次批处理中启用哪些操作，可任意组合（需至少一项）。
type Selection struct {
	Convert     bool `json:"convert"`     // 转码：使用 Advance 自定义编码参数，输出 OutputFormat 格式
	AddSubtitle bool `json:"addSubtitle"` // 添加字幕：把与视频同名的字幕文件（可多条）封装进视频
	AddFonts    bool `json:"addFonts"`    // 添加字体：把 FontsPath 下的字体文件内嵌到视频
	// ExtractAudio 提取纯音频：把视频里的全部音轨原样复制成一个独立文件。
	ExtractAudio bool `json:"extractAudio"`
	// ExtractSubtitle 提取纯字幕：把视频里的全部字幕流原样复制成一个独立文件。
	ExtractSubtitle bool `json:"extractSubtitle"`
	// ExtractStreams 独立提取任务：先探测源文件，再逐条勾选要提取的流
	// （视频、音频、字幕、附件），每条流一个输出文件。
	ExtractStreams bool `json:"extractStreams"`
}

// Any 返回是否至少勾选了一项操作。
func (s Selection) Any() bool {
	return s.Convert || s.AddSubtitle || s.AddFonts || s.ExtractAudio || s.ExtractSubtitle || s.ExtractStreams
}

// String 返回选中操作的可读描述，用于日志与界面标题。
func (s Selection) String() string {
	var parts []string
	if s.Convert {
		parts = append(parts, string(OperationConvert))
	}
	if s.AddSubtitle {
		parts = append(parts, string(OperationAddSubtitle))
	}
	if s.AddFonts {
		parts = append(parts, string(OperationAddFonts))
	}
	if s.ExtractAudio {
		parts = append(parts, string(OperationExtractAudio))
	}
	if s.ExtractSubtitle {
		parts = append(parts, string(OperationExtractSubtitle))
	}
	if s.ExtractStreams {
		parts = append(parts, string(OperationExtractStreams))
	}
	if len(parts) == 0 {
		return "无"
	}
	return strings.Join(parts, "+")
}
