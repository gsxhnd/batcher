package media

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"time"

	"github.com/fsnotify/fsnotify"
)

// watchDebounce 是文件事件的防抖窗口：转码产出的临时文件会造成事件风暴，
// 统一合并成一次信号再让调用方重扫。测试里可缩短。
var watchDebounce = 400 * time.Millisecond

// Watcher 盯住一个目录树里的文件增删改。事件按 watchDebounce 合并成一次信号；
// 只通知“有变化”，不解释具体事件，重扫规则统一走 WalkFiles。
type Watcher struct {
	root       string // 规范化后的根目录
	excludeKey string // 忽略子树的规范化键；空表示不忽略
	out        chan struct{}
	w          *fsnotify.Watcher
	mu         sync.Mutex
	watched    map[string]bool
	closeOnce  sync.Once
}

// NewWatcher 为 root 建文件监听。exclude 是要忽略的子树（一般是输出目录），传空表示不忽略。
// root 必须已存在且是目录；应用只引用用户指定的目录，不代建。
func NewWatcher(root, exclude string) (*Watcher, error) {
	rootKey, err := canonicalPath(root)
	if err != nil {
		return nil, fmt.Errorf("解析监听根目录: %w", err)
	}
	info, err := os.Stat(rootKey)
	if err != nil {
		return nil, fmt.Errorf("监听根目录: %w", err)
	}
	if !info.IsDir() {
		return nil, fmt.Errorf("监听根目录不是目录: %s", root)
	}
	w := &Watcher{
		root:    rootKey,
		out:     make(chan struct{}, 1),
		watched: make(map[string]bool),
	}
	if exclude != "" {
		key, err := canonicalPath(exclude)
		if err != nil {
			return nil, fmt.Errorf("解析排除目录: %w", err)
		}
		w.excludeKey = key
	}
	fw, err := fsnotify.NewWatcher()
	if err != nil {
		return nil, fmt.Errorf("创建文件监听: %w", err)
	}
	w.w = fw
	if err := w.addRecursive(rootKey); err != nil {
		_ = fw.Close()
		return nil, err
	}
	return w, nil
}

// Start 在后台处理事件。返回的通道收到信号表示目录树有变化、该重扫了；
// 信号是合并且有缓冲的，调用方错过一次也没关系，下一次变化还会再来。
func (w *Watcher) Start(ctx context.Context) <-chan struct{} {
	go w.run(ctx)
	return w.out
}

// Close 释放底层句柄，可重复调用。
func (w *Watcher) Close() error {
	var err error
	w.closeOnce.Do(func() {
		err = w.w.Close()
	})
	return err
}

func (w *Watcher) run(ctx context.Context) {
	// 退出时关上信号通道，调用方的监听才能结束。否则切换工作区后旧的 listenFS 会一直堵着。
	defer close(w.out)
	timer := time.NewTimer(watchDebounce)
	stopTimer(timer)
	defer timer.Stop()
	pending := false
	for {
		select {
		case <-ctx.Done():
			return
		case ev, ok := <-w.w.Events:
			if !ok {
				return
			}
			if w.ignorable(ev.Name) {
				continue
			}
			w.noteEvent(ev)
			pending = true
			resetTimer(timer, watchDebounce)
		case _, ok := <-w.w.Errors:
			if !ok {
				return
			}
			// 监听报错也重扫一次：宁可多扫一次，不要悄悄漏掉变化。
			pending = true
			resetTimer(timer, watchDebounce)
		case <-timer.C:
			if !pending {
				continue
			}
			pending = false
			select {
			case w.out <- struct{}{}:
			default:
			}
		}
	}
}

// noteEvent 处理单个事件：新目录补挂监听，删掉的目录摘掉监听。
func (w *Watcher) noteEvent(ev fsnotify.Event) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if ev.Has(fsnotify.Create) {
		if info, err := os.Stat(ev.Name); err == nil && info.IsDir() {
			_ = w.addRecursive(ev.Name)
		}
	}
	if ev.Has(fsnotify.Remove) || ev.Has(fsnotify.Rename) {
		w.dropUnder(ev.Name)
	}
}

// ignorable 判断事件要不要理会：排除子树、点文件/点目录都不影响扫描结果。
func (w *Watcher) ignorable(path string) bool {
	key := filepath.Clean(path)
	if underDir(key, w.excludeKey) {
		return true
	}
	rel, err := filepath.Rel(w.root, key)
	if err != nil {
		return true
	}
	for _, part := range strings.Split(rel, string(filepath.Separator)) {
		if part != "." && strings.HasPrefix(part, ".") {
			return true
		}
	}
	return false
}

// addRecursive 递归给目录树挂上监听；点目录和排除子树跳过。
// 单个目录挂不上就跳过，尽量多挂；只有根目录都遍历不了才报错。
func (w *Watcher) addRecursive(dir string) error {
	return filepath.WalkDir(dir, func(path string, entry os.DirEntry, err error) error {
		if err != nil {
			if path == dir {
				return err
			}
			return nil
		}
		if !entry.IsDir() {
			return nil
		}
		if path != dir {
			if strings.HasPrefix(entry.Name(), ".") {
				return filepath.SkipDir
			}
			if underDir(path, w.excludeKey) {
				return filepath.SkipDir
			}
		}
		w.addWatch(path)
		return nil
	})
}

// addWatch 挂一个目录的监听；已挂过的不再重复。
func (w *Watcher) addWatch(dir string) {
	if w.watched[dir] {
		return
	}
	if err := w.w.Add(dir); err != nil {
		return
	}
	w.watched[dir] = true
}

// dropUnder 摘掉某个目录及其子树的监听（目录已经被删或改名）。调用方需持有 w.mu。
func (w *Watcher) dropUnder(path string) {
	key := filepath.Clean(path)
	for dir := range w.watched {
		if underDir(dir, key) {
			delete(w.watched, dir)
		}
	}
}

// underDir 判断 key 是否等于 dir 或位于 dir 之下。
func underDir(key, dir string) bool {
	if dir == "" {
		return false
	}
	prefix := strings.TrimSuffix(dir, string(filepath.Separator)) + string(filepath.Separator)
	if runtime.GOOS == "windows" {
		return strings.EqualFold(key, dir) || strings.HasPrefix(strings.ToLower(key), strings.ToLower(prefix))
	}
	return key == dir || strings.HasPrefix(key, prefix)
}

func stopTimer(t *time.Timer) {
	if !t.Stop() {
		select {
		case <-t.C:
		default:
		}
	}
}

func resetTimer(t *time.Timer, d time.Duration) {
	stopTimer(t)
	t.Reset(d)
}
