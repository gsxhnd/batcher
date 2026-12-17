package media

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// setWatchDebounce 临时缩短防抖窗口，测试结束恢复。
func setWatchDebounce(t *testing.T, d time.Duration) {
	t.Helper()
	old := watchDebounce
	watchDebounce = d
	t.Cleanup(func() { watchDebounce = old })
}

func startWatcher(t *testing.T, root, exclude string) <-chan struct{} {
	t.Helper()
	w, err := NewWatcher(root, exclude)
	require.NoError(t, err)
	t.Cleanup(func() { _ = w.Close() })
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(cancel)
	return w.Start(ctx)
}

// expectSignal 等一次信号；超时记失败。
func expectSignal(t *testing.T, ch <-chan struct{}, what string) {
	t.Helper()
	select {
	case <-ch:
	case <-time.After(3 * time.Second):
		t.Fatalf("等不到 %s 的变化信号", what)
	}
}

func expectNoSignal(t *testing.T, ch <-chan struct{}, d time.Duration, what string) {
	t.Helper()
	select {
	case <-ch:
		t.Fatalf("不该收到 %s 的变化信号", what)
	case <-time.After(d):
	}
}

func TestWatchCloseUnblocks(t *testing.T) {
	root := t.TempDir()
	w, err := NewWatcher(root, "")
	require.NoError(t, err)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	ch := w.Start(ctx)
	require.NoError(t, w.Close())

	deadline := time.After(2 * time.Second)
	for {
		select {
		case _, ok := <-ch:
			if !ok {
				return
			}
		case <-deadline:
			t.Fatal("关闭监听后信号通道没有关上")
		}
	}
}

func TestWatchSignalsOnCreate(t *testing.T) {
	setWatchDebounce(t, 20*time.Millisecond)
	root := t.TempDir()
	ch := startWatcher(t, root, "")

	require.NoError(t, os.WriteFile(filepath.Join(root, "a.mkv"), nil, 0o644))
	expectSignal(t, ch, "新建文件")
}

func TestWatchCoalescesBurst(t *testing.T) {
	setWatchDebounce(t, 50*time.Millisecond)
	root := t.TempDir()
	ch := startWatcher(t, root, "")

	for i := 0; i < 5; i++ {
		require.NoError(t, os.WriteFile(filepath.Join(root, "f"+string(rune('a'+i))+".mkv"), nil, 0o644))
	}
	expectSignal(t, ch, "连发事件")
	expectNoSignal(t, ch, 200*time.Millisecond, "防抖合并后的重复信号")
}

func TestWatchIgnoresExcludeSubtree(t *testing.T) {
	setWatchDebounce(t, 20*time.Millisecond)
	root := t.TempDir()
	out := filepath.Join(root, "result")
	require.NoError(t, os.MkdirAll(out, 0o755))
	ch := startWatcher(t, root, out)

	require.NoError(t, os.WriteFile(filepath.Join(out, "tmp.partial"), nil, 0o644))
	expectNoSignal(t, ch, 300*time.Millisecond, "输出目录里的临时文件")

	require.NoError(t, os.WriteFile(filepath.Join(root, "a.mkv"), nil, 0o644))
	expectSignal(t, ch, "根目录新建文件")
}

func TestWatchIgnoresDotEntries(t *testing.T) {
	setWatchDebounce(t, 20*time.Millisecond)
	root := t.TempDir()
	ch := startWatcher(t, root, "")

	require.NoError(t, os.MkdirAll(filepath.Join(root, ".hidden"), 0o755))
	require.NoError(t, os.WriteFile(filepath.Join(root, ".hidden", "x.mkv"), nil, 0o644))
	require.NoError(t, os.WriteFile(filepath.Join(root, ".DS_Store"), nil, 0o644))
	expectNoSignal(t, ch, 300*time.Millisecond, "点文件/点目录")

	require.NoError(t, os.WriteFile(filepath.Join(root, "a.mkv"), nil, 0o644))
	expectSignal(t, ch, "正常文件")
}

func TestWatchFollowsNewSubdir(t *testing.T) {
	setWatchDebounce(t, 20*time.Millisecond)
	root := t.TempDir()
	ch := startWatcher(t, root, "")

	child := filepath.Join(root, "sub")
	require.NoError(t, os.MkdirAll(child, 0o755))
	expectSignal(t, ch, "新建子目录")

	require.NoError(t, os.WriteFile(filepath.Join(child, "a.mkv"), nil, 0o644))
	expectSignal(t, ch, "新子目录里的文件")
}

func TestWatchNoticesDeleteAndRename(t *testing.T) {
	setWatchDebounce(t, 20*time.Millisecond)
	root := t.TempDir()
	target := filepath.Join(root, "a.mkv")
	require.NoError(t, os.WriteFile(target, nil, 0o644))
	ch := startWatcher(t, root, "")

	require.NoError(t, os.Rename(target, filepath.Join(root, "b.mkv")))
	expectSignal(t, ch, "重命名")
	require.NoError(t, os.Remove(filepath.Join(root, "b.mkv")))
	expectSignal(t, ch, "删除")
}

func TestNewWatcherRejectsMissingRoot(t *testing.T) {
	_, err := NewWatcher(filepath.Join(t.TempDir(), "nope"), "")
	require.Error(t, err, "根目录不存在要报错，不代建")
}

func TestNewWatcherRejectsFileRoot(t *testing.T) {
	root := t.TempDir()
	f := filepath.Join(root, "a.mkv")
	require.NoError(t, os.WriteFile(f, nil, 0o644))
	_, err := NewWatcher(f, "")
	require.Error(t, err)
	assert.Contains(t, err.Error(), "不是目录")
}
