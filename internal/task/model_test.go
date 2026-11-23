package task

import (
	"context"
	"fmt"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gsxhnd/batcher/internal/command"
	"github.com/gsxhnd/batcher/internal/testutil"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

var fixedNow = time.Date(2026, 11, 10, 8, 0, 0, 0, time.UTC)

// fixturePlan 用占位文件生成一份四个子任务的转码计划，输出目录尚未创建。
func fixturePlan(t *testing.T) (*command.BatchPlan, testutil.Fixture) {
	t.Helper()
	fx := testutil.NewFixture(t)
	opt := command.DefaultOption()
	opt.InputPath, opt.InputFormat, opt.OutputPath = fx.Root, "mp4", fx.Out
	opt.Recursive = true // fixture 视频在子目录里
	plan, err := command.BuildPlan(context.Background(), &opt, command.Selection{Convert: true})
	require.NoError(t, err)
	require.Len(t, plan.Jobs, len(fx.MP4s))
	return plan, fx
}

func TestNewBatchFromPlan(t *testing.T) {
	plan, fx := fixturePlan(t)
	sel := command.Selection{Convert: true}
	b := NewBatch("batch-1", plan, sel, fixedNow)

	assert.Equal(t, recordVersion, b.Version)
	assert.Equal(t, "batch-1", b.ID)
	assert.Equal(t, filepath.Base(fx.Root), b.Name, "主任务名称取输入文件夹名")
	assert.Equal(t, fx.Root, b.InputDir)
	assert.Equal(t, fx.Out, b.OutputDir)
	assert.Equal(t, StatusPending, b.Status)
	assert.Equal(t, fixedNow, b.CreatedAt)
	assert.True(t, b.StartedAt.IsZero())
	assert.Equal(t, sel, b.Selection)
	require.Len(t, b.Items, len(plan.Jobs))
	for i, it := range b.Items {
		job := plan.Jobs[i]
		assert.Equal(t, fmt.Sprintf("%03d", i+1), it.ID)
		assert.Equal(t, job.Input, it.Input)
		assert.Equal(t, job.Output, it.Output)
		assert.Equal(t, StatusPending, it.Status)
		assert.Zero(t, it.Attempts)
		assert.False(t, it.PartialOutput)
		assert.Equal(t, job.Args, it.PlanArgs)
	}
}

func TestNewBatchUsesPlanName(t *testing.T) {
	plan, fx := fixturePlan(t)
	plan.Name = "  我的队列  "
	b := NewBatch("batch-1", plan, command.Selection{Convert: true}, fixedNow)
	assert.Equal(t, "我的队列", b.Name, "队列名称去首尾空白后优先于文件夹名")

	plan.Name = "   "
	b = NewBatch("batch-2", plan, command.Selection{Convert: true}, fixedNow)
	assert.Equal(t, filepath.Base(fx.Root), b.Name, "空白名称回退到输入文件夹名")
}

func TestNewBatchMakesInputOutputAbsolute(t *testing.T) {
	dir := t.TempDir()
	t.Chdir(dir)
	in := filepath.Join("src", "a.mp4")
	out := filepath.Join("dst", "a.mkv")
	plan := &command.BatchPlan{Jobs: []command.Job{{
		Input:  in,
		Output: out,
		Args:   []string{"-i", in, "-c", "copy", out},
	}}}
	b := NewBatch("batch-abs", plan, command.Selection{Convert: true}, fixedNow)
	absIn, err := filepath.Abs(in)
	require.NoError(t, err)
	absOut, err := filepath.Abs(out)
	require.NoError(t, err)
	require.Len(t, b.Items, 1)
	assert.Equal(t, absIn, b.Items[0].Input)
	assert.Equal(t, absOut, b.Items[0].Output)
	assert.Equal(t, []string{"-i", absIn, "-c", "copy", absOut}, b.Items[0].PlanArgs)
	assert.Equal(t, []string{"-i", in, "-c", "copy", out}, plan.Jobs[0].Args, "原计划保持调用方传入的路径")
}

func TestNewBatchCopiesPlan(t *testing.T) {
	plan, _ := fixturePlan(t)
	b := NewBatch("batch-1", plan, command.Selection{Convert: true}, fixedNow)
	b.Items[0].PlanArgs[0] = "调用方修改副本"
	assert.Equal(t, "-nostdin", plan.Jobs[0].Args[0], "记录不能与计划快照共享切片")
	b.Option.InputFormat = "改"
	assert.Equal(t, "mp4", plan.Option().InputFormat)
}

func TestBatchCounts(t *testing.T) {
	b := &Batch{Items: []*Item{
		{Status: StatusDone}, {Status: StatusDone}, {Status: StatusFailed}, {Status: StatusSkipped},
		{Status: StatusRunning}, {Status: StatusPending}, {Status: StatusCanceled}, {Status: StatusInterrupted}, nil,
	}}
	assert.Equal(t, Counts{Total: 8, Pending: 1, Running: 1, Done: 2, Failed: 1, Skipped: 1, Canceled: 1, Interrupted: 1}, b.Counts())
	assert.NotPanics(t, func() {
		cp := copyBatch(b)
		assert.Len(t, cp.Items, len(b.Items))
		assert.Nil(t, cp.Items[len(cp.Items)-1])
	})
}

func TestStatusTerminal(t *testing.T) {
	for _, s := range []Status{StatusDone, StatusFailed, StatusSkipped, StatusCanceled, StatusInterrupted} {
		assert.True(t, s.Terminal(), string(s))
	}
	for _, s := range []Status{StatusPending, StatusRunning, StatusPaused} {
		assert.False(t, s.Terminal(), string(s))
	}
}

func TestIsOutputExists(t *testing.T) {
	tests := []struct {
		name string
		msg  string
		want bool
	}{
		{name: "空错误", msg: "", want: false},
		{name: "规划输出冲突", msg: "输出文件已存在: /tmp/a.mkv", want: true},
		{name: "ffmpeg 单引号", msg: "File '/tmp/a.mkv' already exists. Exiting.", want: true},
		{name: "ffmpeg 双引号大写", msg: "FILE \"/tmp/a.mkv\" ALREADY EXISTS.", want: true},
		{name: "输入文件错误", msg: "输入文件已存在但无法读取", want: false},
		{name: "字幕错误", msg: "字幕已存在", want: false},
		{name: "宽泛英文", msg: "resource already exists", want: false},
		{name: "输入路径碰巧包含英文", msg: "Input #0, mov, from 'already exists.mp4'", want: false},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			assert.Equal(t, tt.want, IsOutputExists(tt.msg))
		})
	}
}

func TestItemAddStderrKeepsTail(t *testing.T) {
	it := &Item{}
	for i := range 60 {
		it.AddStderr(fmt.Sprintf("l%d", i))
	}
	require.Len(t, it.StderrTail, maxStderrTail)
	assert.Equal(t, "l10", it.StderrTail[0])
	assert.Equal(t, "l59", it.StderrTail[len(it.StderrTail)-1])
}

func TestItemAppendAttemptLogKeepsTail(t *testing.T) {
	it := &Item{}
	// 没有先调用 BeginAttemptLog 时也会自动开一段；空行不写入、也不开段。
	it.AppendAttemptLog("")
	require.Empty(t, it.AttemptLogs)
	for i := range 60 {
		it.AppendAttemptLog(fmt.Sprintf("l%d", i))
	}
	require.Len(t, it.AttemptLogs, 1)
	require.Len(t, it.AttemptLogs[0], maxStderrTail)
	assert.Equal(t, "l10", it.AttemptLogs[0][0])
	assert.Equal(t, "l59", it.AttemptLogs[0][len(it.AttemptLogs[0])-1])
}

func TestNewIDIsUniqueAndSortable(t *testing.T) {
	seen := make(map[string]bool)
	for range 50 {
		id := NewID(fixedNow)
		assert.True(t, strings.HasPrefix(id, "20261110-080000-"), id)
		assert.Len(t, id, 24)
		assert.False(t, seen[id], "ID 不能重复: %s", id)
		seen[id] = true
	}
	assert.Less(t, NewID(fixedNow), NewID(fixedNow.Add(time.Second)))
}
