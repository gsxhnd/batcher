package tui

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/signal"
	"strings"
	"syscall"

	tea "charm.land/bubbletea/v2"
	"github.com/gsxhnd/batcher/internal/presets"
	"github.com/gsxhnd/batcher/internal/store"
	"github.com/gsxhnd/batcher/internal/task"
)

// version/buildDate/gitCommit 由 GoReleaser 在发布时通过 ldflags 注入；
// 本地直接 go run 时保持默认值，标题栏不显示版本号。
var (
	version   = ""
	buildDate = ""
	gitCommit = ""
)

// badgeVersion 返回标题栏徽标中的版本号后缀，未注入版本时为空。
func badgeVersion() string {
	if version == "" {
		return ""
	}
	return " " + version
}

// Run 启动交互式 TUI（备用屏幕全屏模式，由 View 的 AltScreen 开启）。
func Run() error {
	db, err := store.Open()
	if err != nil {
		return fmt.Errorf("打开数据库: %w", err)
	}
	defer db.Close()
	task.BindStore(db)
	presets.Bind(db)
	if err := task.RecoverStored(); err != nil {
		return fmt.Errorf("恢复中断的任务: %w", err)
	}

	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer cancel()
	m := newModel()
	m.db = db
	m.ctx = ctx
	m.initQueue(make(chan tea.Msg, 256))
	m.syncRosterFromStore()
	if dir, err := db.WorkspaceDir(); err == nil && dir != "" {
		// 恢复上次指定的工作区；首次扫描与文件监听由 Init 的 fsChangedMsg 踢起。
		m.setWorkspace(dir)
	}
	if id, err := db.Theme(); err == nil && id != "" {
		// 恢复上次选中的主题；未知或失效的标识由 applyTheme 回落到默认主题。
		applyTheme(themeID(id), themeDark)
		m.refreshThemeComponents()
	}
	if warns := db.Warnings(); len(warns) > 0 {
		m.setStatus("× " + strings.Join(warns, "；"))
	}
	p := tea.NewProgram(m, tea.WithContext(ctx))
	final, err := p.Run()
	canceled := ctx.Err() != nil
	cancel()
	var cleanupErr error
	if final, ok := final.(model); ok {
		// 停止任务队列并等待消费者退出：已启动的子任务完成取消与资源回收，记录落盘。
		cleanupErr = final.quitCleanup()
	}
	var runErr error
	if err != nil && (!errors.Is(err, tea.ErrProgramKilled) || !canceled || errors.Is(err, tea.ErrProgramPanic)) {
		runErr = fmt.Errorf("运行终端界面: %w", err)
	}
	// 界面错误和停止时的最终保存错误都要返回，不能因其中一项而丢掉另一项。
	return errors.Join(runErr, cleanupErr)
}
