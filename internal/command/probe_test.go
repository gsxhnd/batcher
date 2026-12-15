package command

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	"github.com/gsxhnd/batcher/internal/ffmpeg"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// TestCodecSuffixProblem 表里有且后缀相容时放行，表里没有的编码不拦截。
func TestCodecSuffixProblem(t *testing.T) {
	assert.Empty(t, codecSuffixProblem("aac", "m4a", audioCodecContainers))
	assert.Empty(t, codecSuffixProblem("pcm_s16le", "mkv", audioCodecContainers))
	assert.NotEmpty(t, codecSuffixProblem("pcm_s16le", "m4a", audioCodecContainers), "pcm 进不了 m4a")
	assert.NotEmpty(t, codecSuffixProblem("ass", "mp4", subtitleCodecContainers), "ass 进不了 mp4")
	assert.NotEmpty(t, codecSuffixProblem("mov_text", "mkv", subtitleCodecContainers), "mov_text 进不了 mkv")
	// 表里没有的编码不拦截，交给 ffmpeg 自己报错，避免表不全导致误拦。
	assert.Empty(t, codecSuffixProblem("some_future_codec", "m4a", audioCodecContainers))
}

// TestCheckExtractCompatMixedAudioCodecs 同一视频的多条音轨编码不同时要逐条校验：
// 实测 aac+pcm 写不进 m4a，只看第一条会漏掉。
func TestCheckExtractCompatMixedAudioCodecs(t *testing.T) {
	streams := []ffmpeg.Stream{
		{Kind: ffmpeg.StreamAudio, Codec: "aac"},
		{Kind: ffmpeg.StreamAudio, Codec: "pcm_s16le"},
	}
	err := checkExtractCompat("/x/1.mkv", streams, "m4a", "")
	require.Error(t, err, "aac+pcm 写不进 m4a")
	assert.Contains(t, err.Error(), "pcm_s16le")

	assert.NoError(t, checkExtractCompat("/x/1.mkv", streams, "mkv", ""), "mkv 两者都能装")
}

// TestCheckExtractCompatMultipleSubtitleStreams 纯字幕容器只装得下一条流。
func TestCheckExtractCompatMultipleSubtitleStreams(t *testing.T) {
	// 两条 subrip 都能进 srt，但 srt 只装得下一条流。
	streams := []ffmpeg.Stream{
		{Kind: ffmpeg.StreamSubtitle, Codec: "subrip"},
		{Kind: ffmpeg.StreamSubtitle, Codec: "subrip"},
	}
	err := checkExtractCompat("/x/1.mkv", streams, "", "srt")
	require.Error(t, err)
	assert.Contains(t, err.Error(), "只能装一条")

	assert.NoError(t, checkExtractCompat("/x/1.mkv", streams, "", "mkv"), "mkv 能装多条字幕")
	// 单条字幕写进 srt 没问题。
	assert.NoError(t, checkExtractCompat("/x/1.mkv", streams[:1], "", "srt"))
}

// TestCheckExtractCompatIgnoresOtherKinds 只校验实际要提取的那类流。
func TestCheckExtractCompatIgnoresOtherKinds(t *testing.T) {
	streams := []ffmpeg.Stream{
		{Kind: ffmpeg.StreamVideo, Codec: "h264"},
		{Kind: ffmpeg.StreamAudio, Codec: "aac"},
		{Kind: ffmpeg.StreamSubtitle, Codec: "ass"},
	}
	// 只提取音频时不校验字幕编码，ass 进不了 m4a 与音频无关。
	assert.NoError(t, checkExtractCompat("/x/1.mkv", streams, "m4a", ""))
	// 只提取字幕时不校验音频编码。
	assert.NoError(t, checkExtractCompat("/x/1.mkv", streams, "", "mkv"))
}

// TestProbeDegradesWhenFileIsNotMedia 占位空文件探测失败时降级：
// 照旧生成全部提取子任务，不因为探测不到而无法创建任务。
func TestProbeDegradesWhenFileIsNotMedia(t *testing.T) {
	in, out := extractFixture(t)
	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mp4",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true, ExtractSubtitle: true})
	require.NoError(t, err, "探测失败不应阻断创建")
	require.Len(t, plan.Jobs, 2, "降级时两类提取子任务都生成")
	assert.Empty(t, plan.ExtractNotes, "探测失败不算“跳过”，不给提示")
}

// realMedia 运行时用 ffmpeg 生成一个带指定音轨与字幕的真实媒体文件。
// 本机没装 ffmpeg 时跳过该用例。
func realMedia(t *testing.T, dir, name string, audioCodecs []string, subCodecs []string) string {
	t.Helper()
	if _, err := exec.LookPath("ffmpeg"); err != nil {
		t.Skip("本机未安装 ffmpeg，跳过真实媒体用例")
	}
	path := filepath.Join(dir, name)
	args := []string{"-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=5:duration=1"}
	for range audioCodecs {
		args = append(args, "-f", "lavfi", "-i", "sine=frequency=440:duration=1")
	}
	for i := range subCodecs {
		sub := filepath.Join(dir, filepath.Base(name)+".sub"+string(rune('a'+i))+".srt")
		require.NoError(t, os.WriteFile(sub, []byte("1\n00:00:00,000 --> 00:00:01,000\nhi\n\n"), 0o644))
		args = append(args, "-i", sub)
	}
	args = append(args, "-map", "0:v")
	for i := range audioCodecs {
		args = append(args, "-map", string(rune('1'+i))+":a")
	}
	for i := range subCodecs {
		args = append(args, "-map", string(rune('1'+len(audioCodecs)+i))+":s")
	}
	args = append(args, "-c:v", "libx264")
	for i, codec := range audioCodecs {
		args = append(args, "-c:a:"+itoa(i), codec)
	}
	for i, codec := range subCodecs {
		args = append(args, "-c:s:"+itoa(i), codec)
	}
	args = append(args, path)
	out, err := exec.Command("ffmpeg", args...).CombinedOutput()
	require.NoError(t, err, "生成测试媒体失败: %s", out)
	return path
}

func itoa(i int) string {
	return string(rune('0' + i))
}

// TestProbeSkipsMissingTracks 探测到源里没有音轨/字幕时，不生成对应子任务并给出提示。
func TestProbeSkipsMissingTracks(t *testing.T) {
	in, out := t.TempDir(), t.TempDir()
	realMedia(t, in, "1.mkv", []string{"aac"}, nil)

	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mkv",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true, ExtractSubtitle: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1, "没有字幕流就不该生成提取字幕子任务")
	assert.Equal(t, "提取音频", plan.Jobs[0].Label)
	require.Len(t, plan.ExtractNotes, 1)
	assert.Contains(t, plan.ExtractNotes[0], "没有字幕流")
}

// TestProbeRejectsIncompatibleSuffix 探测到编码装不进目标后缀时在规划阶段就报错。
func TestProbeRejectsIncompatibleSuffix(t *testing.T) {
	in, out := t.TempDir(), t.TempDir()
	realMedia(t, in, "1.mkv", []string{"pcm_s16le"}, nil)

	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mkv",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
	}
	_, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.Error(t, err, "pcm 进不了 m4a，应在规划阶段拦截")
	assert.Contains(t, err.Error(), "pcm_s16le")

	// 换成能装的容器就能正常规划。
	opt.ExtractAudioFormat = "mkv"
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, 1)
}

// TestProbeSkipsStripWhenNothingExtracted 去掉轨道的子任务只在真的提取到轨道时才生成。
func TestProbeSkipsStripWhenNothingExtracted(t *testing.T) {
	in, out := t.TempDir(), t.TempDir()
	realMedia(t, in, "1.mkv", nil, nil)

	opt := &VideoBatchOption{
		InputPath:          in,
		InputFormat:        "mkv",
		OutputPath:         out,
		ExtractAudioFormat: "m4a",
		RemoveExtracted:    true,
	}
	plan, err := BuildPlan(context.Background(), opt, Selection{ExtractAudio: true, ExtractSubtitle: true})
	require.NoError(t, err)
	assert.Empty(t, plan.Jobs, "既没音轨也没字幕时不该生成任何子任务")
	assert.Len(t, plan.ExtractNotes, 2)
}
