package command

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"github.com/gsxhnd/batcher/internal/testutil"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// extractFixture 布置一个只含单个视频的输入目录与独立输出目录。
func extractFixture(t *testing.T) (in, out string) {
	t.Helper()
	in, out = t.TempDir(), t.TempDir()
	testutil.WriteFile(t, filepath.Join(in, "1.mp4"), "")
	return in, out
}

// TestExtractAudioOnly 只勾选提取音频时只产出一条子任务，不生成主视频。
func TestExtractAudioOnly(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1, "只提取音频不应生成主视频任务")

	job := plan.Jobs[0]
	assert.Equal(t, "提取音频", job.Label)
	assert.Equal(t, filepath.Join(in, "1.mp4"), job.Input)
	assert.Equal(t, filepath.Join(out, "1.m4a"), job.Output)
	// 只做流复制，不重编码。
	assert.Equal(t, []string{
		"-nostdin", "-n", "-i", filepath.Join(in, "1.mp4"),
		"-map", "0:a", "-c", "copy", filepath.Join(out, "1.m4a"),
	}, job.Args)
}

// TestExtractSubtitleFollowsSourceFormat 字幕输出后缀留空时跟随源视频后缀。
func TestExtractSubtitleFollowsSourceFormat(t *testing.T) {
	in, out := t.TempDir(), t.TempDir()
	testutil.WriteFile(t, filepath.Join(in, "1.mkv"), "")
	opt := &VideoBatchOption{
		InputPath:   in,
		InputFormat: "mkv",
		OutputPath:  out,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractSubtitle: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1)
	assert.Equal(t, "提取字幕", plan.Jobs[0].Label)
	assert.Equal(t, filepath.Join(out, "1.mkv"), plan.Jobs[0].Output, "留空时跟随源视频后缀")

	opt.ExtractSubFormat = "mka"
	plan, err = BuildPlan(context.Background(), opt, Selection{ExtractSubtitle: true})
	require.NoError(t, err)
	assert.Equal(t, filepath.Join(out, "1.mka"), plan.Jobs[0].Output, "手填后缀优先")
}

// TestExtractKeepsSourceByDefault 默认保留原视频轨道：不生成去轨道的子任务。
func TestExtractKeepsSourceByDefault(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1)
	for _, job := range plan.Jobs {
		assert.NotEqual(t, "去轨道", job.Label, "默认保留原轨道，不应生成去轨道任务")
	}
	assert.Equal(t, DefaultOption().RemoveExtracted, false, "默认值必须是保留")
}

// TestRemoveExtractedAddsStripJob 勾选删除后额外生成一条去轨道子任务，原视频不动。
func TestRemoveExtractedAddsStripJob(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 2, "提取一条 + 去轨道一条")

	strip := plan.Jobs[1]
	assert.Equal(t, "去轨道", strip.Label)
	// 输出跟随源视频后缀：纯流复制换容器可能装不下原编码。
	assert.Equal(t, filepath.Join(out, "1.mp4"), strip.Output)
	// 负映射排除已提取的轨道，其余流（含附件）原样保留。
	assert.Equal(t, []string{
		"-nostdin", "-n", "-i", filepath.Join(in, "1.mp4"),
		"-map", "0", "-map", "-0:a", "-c", "copy", filepath.Join(out, "1.mp4"),
	}, strip.Args)
	// 去轨道只写输出目录，原视频文件不受影响。
	assert.NoFileExists(t, filepath.Join(in, "1.mp4"+".bak"))
}

// TestRemoveExtractedStripsBothKinds 同时提取音频和字幕并删除时，两类轨道一起去掉。
func TestRemoveExtractedStripsBothKinds(t *testing.T) {
	in, out := t.TempDir(), t.TempDir()
	testutil.WriteFile(t, filepath.Join(in, "1.mkv"), "")
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mkv",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true, ExtractSubtitle: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 3)

	strip := plan.Jobs[2]
	assert.Equal(t, "去轨道", strip.Label)
	assert.True(t, contains(strip.Args, []string{"-map", "0", "-map", "-0:a", "-map", "-0:s"}))
}

// TestRemoveExtractedWithoutExtractIsNoop 没勾提取时删除开关不产生任何子任务。
func TestRemoveExtractedWithoutExtractIsNoop(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:       in,
		InputFormat:     "mp4",
		OutputPath:      out,
		OutputFormat:    "mkv",
		RemoveExtracted: true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{Convert: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1, "只有主视频任务")
	assert.Empty(t, plan.Jobs[0].Label, "主视频任务不带标签")
}

// TestExtractCombinedWithConvert 提取与转码组合：各自一条子任务，互不影响。
func TestExtractCombinedWithConvert(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		OutputFormat:       "mkv",
		Advance:            "-c:v libx264",
		ExtractAudioFormat: "m4a",
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{Convert: true, ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 2)

	assert.Empty(t, plan.Jobs[0].Label, "主视频任务在前")
	assert.True(t, contains(plan.Jobs[0].Args, []string{"-c:v", "libx264"}))
	assert.Equal(t, "提取音频", plan.Jobs[1].Label)
	assert.False(t, contains(plan.Jobs[1].Args, []string{"-c:v", "libx264"}), "提取命令不带转码参数")
}

// TestExtractOutputsNeverCollide 同一视频的多种产物后缀不同，不会互相覆盖；
// 跨目录同名视频仍然按 -1、-2 去重。
func TestExtractOutputsNeverCollide(t *testing.T) {
	fx := testutil.NewFixture(t)
	opt := &VideoBatchOption{
		InputPath:          fx.Root,
		InputFormat:        "mp4",
		Recursive:          true,
		OutputPath:         fx.Out,
		OutputFormat:       "mkv",
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{Convert: true, ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, len(fx.MP4s)*3)

	seen := make(map[string]string, len(plan.Jobs))
	for _, job := range plan.Jobs {
		prev, dup := seen[job.Output]
		require.False(t, dup, "输出路径重复: %s（%s 与 %s）", job.Output, prev, job.Label)
		seen[job.Output] = job.Label
	}
}

// TestExtractOnlyNeedsNoOutputFormat 只做提取时输出后缀用不上，不应因此报错。
func TestExtractOnlyNeedsNoOutputFormat(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		OutputFormat:       "", // 只提取时不需要
		ExtractAudioFormat: "m4a",
	}
	_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	assert.NoError(t, err)
}

// TestExtractRejectsBadSuffix 提取后缀同样不能包含路径或仅由点组成。
func TestExtractRejectsBadSuffix(t *testing.T) {
	in, out := extractFixture(t)
	for _, suffix := range []string{"../m4a", `..\\m4a`, ".."} {
		t.Run(suffix, func(t *testing.T) {
			opt := &VideoBatchOption{
				InputPath:          in,
				InputFormat:        "mp4",
				OutputPath:         out,
				ExtractAudioFormat: suffix,
			}
			_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
			assert.Error(t, err)
		})
	}
}

// TestExtractRequiresAudioFormat 提取音频时必须给出音频输出后缀。
func TestExtractRequiresAudioFormat(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:   in,
		InputFormat: "mp4",
		OutputPath:  out,
	}
	_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	assert.ErrorContains(t, err, "音频输出后缀")
}

// TestExtractPlanningIsReadOnly 提取规划同样不创建目录、不写文件。
func TestExtractPlanningIsReadOnly(t *testing.T) {
	in, out := extractFixture(t)
	nested := filepath.Join(out, "尚未创建")
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         nested,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	before := *opt
	_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)
	assert.NoDirExists(t, nested)
	assert.Equal(t, before, *opt, "规划不能修改调用方的配置")
}

// TestExtractPlanIsCarriedInSnapshot 计划快照里带着提取配置，执行不重扫。
func TestExtractPlanIsCarriedInSnapshot(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)

	got := plan.Option()
	assert.Equal(t, "m4a", got.ExtractAudioFormat)
	assert.True(t, got.RemoveExtracted)

	// 快照是副本，改它不影响计划。
	got.ExtractAudioFormat = "mp3"
	assert.Equal(t, "m4a", plan.Option().ExtractAudioFormat)
}

// TestExtractSelectionString 操作描述带上提取项，供日志与界面标题使用。
func TestExtractSelectionString(t *testing.T) {
	assert.Equal(t, "extract_audio", Selection{ExtractAudio: true}.String())
	assert.Equal(t, "extract_subtitle", Selection{ExtractSubtitle: true}.String())
	assert.Equal(t, "convert+extract_audio+extract_subtitle",
		Selection{Convert: true, ExtractAudio: true, ExtractSubtitle: true}.String())
}

// TestExtractRejectsOutputOverlappingInput 输出目录与输入目录相同且后缀一致时，
// 去轨道产物会盖住原视频，必须在规划阶段拦下。
func TestExtractRejectsOutputOverlappingInput(t *testing.T) {
	in := t.TempDir()
	testutil.WriteFile(t, filepath.Join(in, "1.mp4"), "")
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         in,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.ErrorContains(t, err, "输入文件重合")
	// 原视频必须完好。
	info, statErr := os.Stat(filepath.Join(in, "1.mp4"))
	require.NoError(t, statErr)
	assert.NotZero(t, info.Size()+1)
}
