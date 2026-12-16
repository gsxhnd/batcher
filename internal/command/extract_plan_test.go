package command

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/gsxhnd/batcher/internal/testutil"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// extractPlanFixture 布置一个只含单个占位视频的输入目录；输出目录故意不存在，
// 用来验证规划阶段不创建目录。
func extractPlanFixture(t *testing.T, name string) (in, out string) {
	t.Helper()
	root := t.TempDir()
	in = filepath.Join(root, "in")
	require.NoError(t, os.MkdirAll(in, 0o755))
	testutil.WriteFile(t, filepath.Join(in, name), "")
	return in, filepath.Join(root, "out")
}

// TestBuildExtractPlanCopiesEachPickedStream 勾选的几条流各生成一条只做流复制的子任务。
func TestBuildExtractPlanCopiesEachPickedStream(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mkv")
	input := filepath.Join(in, "1.mkv")
	opt := &VideoBatchOption{OutputPath: out}
	picks := []ExtractPick{
		{Input: input, Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264"},
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac"},
		{Input: input, Index: 2, Kind: ffmpeg.StreamSubtitle, Codec: "ass"},
	}

	plan, err := BuildExtractPlan(context.Background(), opt, picks)
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 3)

	assert.Equal(t, Job{
		Input:  input,
		Output: filepath.Join(out, "1.v0.mkv"),
		Label:  "提取视频 #0",
		Args:   []string{"-nostdin", "-n", "-i", input, "-map", "0:0", "-c", "copy", filepath.Join(out, "1.v0.mkv")},
	}, plan.Jobs[0])
	assert.Equal(t, filepath.Join(out, "1.a1.mkv"), plan.Jobs[1].Output, "mkv 装得下 aac，沿用源后缀")
	assert.Equal(t, "提取音频 #1", plan.Jobs[1].Label)
	assert.Equal(t, filepath.Join(out, "1.s2.mkv"), plan.Jobs[2].Output)
	assert.Equal(t, "提取字幕 #2", plan.Jobs[2].Label)

	assert.NoDirExists(t, out, "规划阶段不创建输出目录")
	assert.Equal(t, picks, plan.Option().ExtractPicks, "计划快照要带上勾选的流，执行时不再重扫")
}

// TestBuildExtractPlanAttachmentUsesDumpAttachment 附件不能靠容器复制导出，
// 必须用输入选项 -dump_attachment 写在 -i 之前，并挂一个丢弃的空输出。
func TestBuildExtractPlanAttachmentUsesDumpAttachment(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mkv")
	input := filepath.Join(in, "1.mkv")
	opt := &VideoBatchOption{OutputPath: out}
	picks := []ExtractPick{{Input: input, Index: 3, Kind: ffmpeg.StreamAttachment, Codec: "ttf", Name: "font.ttf"}}

	plan, err := BuildExtractPlan(context.Background(), opt, picks)
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1)

	output := filepath.Join(out, "1.t3.ttf")
	assert.Equal(t, output, plan.Jobs[0].Output, "附件后缀跟原始文件名")
	assert.Equal(t, "提取附件 #3 font.ttf", plan.Jobs[0].Label)
	assert.Equal(t, []string{
		"-nostdin", "-n",
		"-dump_attachment:3", output,
		"-i", input,
		"-f", "null", "-",
	}, plan.Jobs[0].Args)
}

// TestBuildExtractPlanAttachmentWithoutName 附件没有原始文件名时退回 bin 后缀。
func TestBuildExtractPlanAttachmentWithoutName(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mkv")
	input := filepath.Join(in, "1.mkv")
	opt := &VideoBatchOption{OutputPath: out}

	plan, err := BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: input, Index: 3, Kind: ffmpeg.StreamAttachment, Codec: "ttf"},
	})
	require.NoError(t, err)
	assert.Equal(t, filepath.Join(out, "1.t3.bin"), plan.Jobs[0].Output)
}

// TestBuildExtractPlanAutoSuffix 没填后缀时自动挑一个装得下该编码的容器：
// 源后缀装得下就沿用，装不下先用编码的原生容器，最后才退回表里第一项。
func TestBuildExtractPlanAutoSuffix(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mp4")
	input := filepath.Join(in, "1.mp4")
	opt := &VideoBatchOption{OutputPath: out}
	picks := []ExtractPick{
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "truehd"},
		{Input: input, Index: 2, Kind: ffmpeg.StreamSubtitle, Codec: "ass"},
	}

	plan, err := BuildExtractPlan(context.Background(), opt, picks)
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 2)
	assert.Equal(t, filepath.Join(out, "1.a1.mkv"), plan.Jobs[0].Output, "truehd 进不了 mp4，退回表里第一项 mkv")
	assert.Equal(t, filepath.Join(out, "1.s2.ass"), plan.Jobs[1].Output, "ass 进不了 mp4，用它的原生后缀")
}

// TestBuildExtractPlanExplicitSuffix 填了后缀就按填的走，并校验编码装不装得下。
func TestBuildExtractPlanExplicitSuffix(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mkv")
	input := filepath.Join(in, "1.mkv")

	opt := &VideoBatchOption{OutputPath: out, ExtractAudioFormat: ".M4A", ExtractVideoFormat: "mp4"}
	plan, err := BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: input, Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264"},
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac"},
	})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 2)
	assert.Equal(t, filepath.Join(out, "1.v0.mp4"), plan.Jobs[0].Output)
	assert.Equal(t, filepath.Join(out, "1.a1.m4a"), plan.Jobs[1].Output, "后缀要规范化成小写、不带点")

	opt.ExtractAudioFormat = "m4a"
	_, err = BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "pcm_s16le"},
	})
	require.Error(t, err, "pcm 进不了 m4a，应在规划阶段拦截")
	assert.Contains(t, err.Error(), "pcm_s16le")
}

// TestBuildExtractPlanRejectsBadPicks 空清单、重复勾选、不存在的源文件和不支持的类型都要报错。
func TestBuildExtractPlanRejectsBadPicks(t *testing.T) {
	in, out := extractPlanFixture(t, "1.mkv")
	input := filepath.Join(in, "1.mkv")
	opt := &VideoBatchOption{OutputPath: out}

	_, err := BuildExtractPlan(context.Background(), opt, nil)
	require.Error(t, err)
	assert.Contains(t, err.Error(), "至少需要勾选")

	_, err = BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac"},
		{Input: input, Index: 1, Kind: ffmpeg.StreamAudio, Codec: "aac"},
	})
	require.Error(t, err)
	assert.Contains(t, err.Error(), "重复勾选")

	_, err = BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: filepath.Join(in, "missing.mkv"), Index: 0, Kind: ffmpeg.StreamVideo, Codec: "h264"},
	})
	require.Error(t, err)
	assert.Contains(t, err.Error(), "源文件不存在")

	_, err = BuildExtractPlan(context.Background(), opt, []ExtractPick{
		{Input: input, Index: 4, Kind: ffmpeg.StreamKind("data"), Codec: "bin_data"},
	})
	require.Error(t, err)
	assert.Contains(t, err.Error(), "不支持提取")
}
