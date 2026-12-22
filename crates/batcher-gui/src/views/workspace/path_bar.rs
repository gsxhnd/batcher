//! 工作区顶部的路径栏。
//!
//! 面包屑与显式路径编辑共用同一行；候选列表以浮层展示。

use std::path::{Component, Path, PathBuf};

use crate::components::ghost_icon;
use crate::i18n::{Lang, tr};
use crate::settings::selected_fill;
use crate::views::sheets::path::{smart_dir_suggestions, suggestion_label};
use cpui::{IconName, Key, Place, Shortcut, Style, Ui};

/// 路径栏的返回动作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PathBarAction {
    None,
    /// 点击了面包屑中的某一级目录，跳转到该目录。
    Jump(PathBuf),
    /// 应用输入框里的内容。
    Apply,
    /// 把输入框还原成当前目录。
    Reset,
    /// 弹出系统文件夹选择框。
    ChooseFolder,
    /// 在文件管理器中打开当前目录。
    OpenFolder,
    /// 复制当前目录的完整路径。
    CopyPath,
}

/// 一个可点击的目录段：`label` 是显示文字，`path` 是点击后要切换到的完整目录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Crumb {
    pub label: String,
    pub path: PathBuf,
}

/// 补全弹层跨帧保留的状态。
#[derive(Clone, Default)]
struct PathBarState {
    editing: bool,
    open: bool,
    active: Option<usize>,
    focused: bool,
    overlay: Option<cpui::Rect>,
}

/// 把绝对路径拆成从根到当前目录的面包屑段。
///
/// 根目录段用 `/`（Unix）或盘符（Windows）表示，中间段按路径组件逐级累加。
/// 段数过多时折叠中间部分为一个 `…` 段，点击该段跳到折叠区的第一个目录，
/// 避免长路径把地址栏撑爆。
pub(super) fn split_crumbs(path: &Path) -> Vec<Crumb> {
    let mut crumbs: Vec<Crumb> = Vec::new();
    let mut acc = PathBuf::new();

    for component in path.components() {
        match component {
            Component::RootDir => {
                acc.push(component.as_os_str());
                crumbs.push(Crumb {
                    label: "/".to_string(),
                    path: acc.clone(),
                });
            }
            Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
                crumbs.push(Crumb {
                    label: prefix.as_os_str().to_string_lossy().into_owned(),
                    path: acc.clone(),
                });
            }
            Component::Normal(part) => {
                acc.push(part);
                crumbs.push(Crumb {
                    label: part.to_string_lossy().into_owned(),
                    path: acc.clone(),
                });
            }
            Component::CurDir | Component::ParentDir => {
                acc.push(component.as_os_str());
            }
        }
    }

    const MAX_VISIBLE: usize = 5;
    if crumbs.len() > MAX_VISIBLE {
        let head = 1;
        let tail = MAX_VISIBLE - 2;
        let mut folded = Vec::with_capacity(MAX_VISIBLE);
        folded.extend_from_slice(&crumbs[..head]);
        folded.push(Crumb {
            label: "…".to_string(),
            path: crumbs[head].path.clone(),
        });
        folded.extend_from_slice(&crumbs[crumbs.len() - tail..]);
        return folded;
    }
    crumbs
}

/// 按上/下方向键移动高亮项；首尾循环。没有候选时返回 `None`。
fn move_active(active: Option<usize>, len: usize, down: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (active.filter(|&i| i < len), down) {
        (None, true) => 0,
        (None, false) => len - 1,
        (Some(i), true) => (i + 1) % len,
        (Some(i), false) => (i + len - 1) % len,
    })
}

pub(super) fn path_bar(
    ui: &mut Ui<'_>,
    lang: Lang,
    dir: &Path,
    input: &mut String,
) -> PathBarAction {
    let t = ui.theme();
    let display = dir.to_string_lossy();
    let mut action = PathBarAction::None;
    let mut state = ui.local("workspace-path-bar", PathBarState::default);
    if ui.shortcut_pressed(Shortcut::command('l')) {
        state.editing = true;
        state.open = true;
        state.active = None;
    }
    let crumb_limit = if ui.window_size().0 < 1100.0 && t.font_size > 16.0 {
        4
    } else {
        10
    };
    if !state.editing {
        ui.row()
            .w_fill()
            .min_w(0)
            .gap(4)
            .items_center()
            .children(|ui| {
                if ghost_icon(
                    ui,
                    IconName::FolderOpen,
                    tr(lang, "选择文件夹", "Choose folder"),
                ) {
                    action = PathBarAction::ChooseFolder;
                }
                let crumbs = split_crumbs(dir);
                ui.row()
                    .w_fill()
                    .min_w(0)
                    .gap(4)
                    .items_center()
                    .overflow_hidden()
                    .children(|ui| {
                        for (index, crumb) in crumbs.iter().enumerate() {
                            if index > 0 {
                                ui.icon(IconName::ChevronRight)
                                    .size(12)
                                    .text_color(t.muted_foreground);
                            }
                            let is_current = index + 1 == crumbs.len();
                            if is_current {
                                ui.text(crumb.label.as_str())
                                    .text_sm()
                                    .font_semibold()
                                    .w_fill()
                                    .truncate()
                                    .tooltip(&display);
                            } else if ui
                                .button(short_crumb(&crumb.label, crumb_limit))
                                .small()
                                .ghost()
                                .tooltip(crumb.path.to_string_lossy())
                                .clicked()
                            {
                                action = PathBarAction::Jump(crumb.path.clone());
                            }
                        }
                    });
                if ghost_icon(
                    ui,
                    IconName::Edit,
                    tr(lang, "编辑完整路径", "Edit full path"),
                ) {
                    state.editing = true;
                    state.open = true;
                    ui.request_repaint();
                }
            });
    } else if ui.take_key(Key::Escape) {
        state = PathBarState::default();
        action = PathBarAction::Reset;
        ui.request_repaint();
    } else {
        action = edit_path(ui, lang, dir, input, &display, &mut state);
        if matches!(
            action,
            PathBarAction::Apply | PathBarAction::Jump(_) | PathBarAction::Reset
        ) {
            state = PathBarState::default();
            ui.request_repaint();
        }
    }
    ui.local_mut("workspace-path-bar", PathBarState::default, |kept| {
        *kept = state
    });
    action
}

fn short_crumb(label: &str, limit: usize) -> String {
    let shortened: String = label.chars().take(limit).collect();
    if shortened.len() < label.len() {
        format!("{shortened}…")
    } else {
        shortened
    }
}

fn edit_path(
    ui: &mut Ui<'_>,
    lang: Lang,
    dir: &Path,
    input: &mut String,
    display: &str,
    state: &mut PathBarState,
) -> PathBarAction {
    let t = ui.theme();
    let mut action = PathBarAction::None;
    let suggestions = smart_dir_suggestions(input, dir, None, false);
    let down = state.focused && ui.take_key(Key::Down);
    if state.focused && (down || ui.take_key(Key::Up)) {
        // 输入控件之前处理方向键，避免同时移动文本光标。
        state.open = true;
        state.active = move_active(state.active, suggestions.len(), down);
    }
    if state.focused && state.open && ui.take_key(Key::Enter) {
        if let Some(path) = state.active.and_then(|index| suggestions.get(index)) {
            *input = path.to_string_lossy().into_owned();
        }
        return PathBarAction::Apply;
    }
    let response = ui
        .row()
        .w_fill()
        .min_w(0)
        .gap(4)
        .items_center()
        .children(|ui| {
            let response = ui
                .text_input(input)
                .placeholder(display)
                .aria_label(tr(lang, "工作区目录", "Workspace folder"))
                .small()
                .w_fill()
                .autofocus()
                .response();
            if response.changed() || response.clicked() {
                state.open = true;
                state.active = None;
            }
            if response.submitted()
                || ghost_icon(ui, IconName::Check, tr(lang, "应用路径", "Apply path"))
            {
                action = PathBarAction::Apply;
            }
            if ghost_icon(
                ui,
                IconName::Copy,
                tr(lang, "复制完整路径", "Copy full path"),
            ) {
                action = PathBarAction::CopyPath;
            }
            if ghost_icon(
                ui,
                IconName::ExternalLink,
                tr(lang, "在文件管理器中打开", "Open in file manager"),
            ) {
                action = PathBarAction::OpenFolder;
            }
            if ghost_icon(ui, IconName::Close, tr(lang, "取消编辑", "Cancel edit")) {
                action = PathBarAction::Reset;
            }
            response
        });
    let rect = response.rect();
    state.focused = response.focused();
    if ui.input().pressed
        && ui.input().pointer.is_some_and(|(x, y)| {
            !rect.contains(x, y) && !state.overlay.is_some_and(|panel| panel.contains(x, y))
        })
    {
        state.open = false;
        state.active = None;
    }

    if state.open
        && rect.w > 0.0
        && !suggestions.is_empty()
        && matches!(action, PathBarAction::None)
    {
        let panel = Style::column()
            .p(4)
            .gap(2)
            .w(rect.w)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius)
            .shadow(16, 4, t.shadow);
        let (chosen, panel) = ui
            .overlay_for(&response, Place::Below(rect))
            .style(panel)
            .children_with_response(|ui| {
                let mut chosen = None;
                for (index, path) in suggestions.iter().enumerate() {
                    let label = suggestion_label(path, input, dir, lang);
                    let bg = if state.active == Some(index) {
                        selected_fill(&t)
                    } else {
                        t.surface
                    };
                    let (_, row) = ui.key(index, |ui| {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .min_h(t.row_height)
                                .px(8)
                                .gap(8)
                                .items_center()
                                .rounded(t.radius_sm)
                                .bg(bg),
                        )
                        .hover(|s| s.bg(t.muted))
                        .children_with_response(|ui| {
                            ui.icon(IconName::Folder)
                                .size(14)
                                .text_color(t.muted_foreground);
                            ui.text(&label).text_sm().w_fill().truncate();
                        })
                    });
                    if row.clicked() {
                        chosen = Some(path.clone());
                    }
                }
                chosen
            });
        if panel.rect().w > 0.0 {
            state.overlay = Some(panel.rect());
        }
        if let Some(path) = chosen {
            *input = path.to_string_lossy().into_owned();
            action = PathBarAction::Apply;
        }
    }
    action
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_unix_absolute_path_into_cumulative_crumbs() {
        let crumbs = split_crumbs(Path::new("/var/folders/tt/workspace"));
        assert_eq!(crumbs.len(), 5);
        assert_eq!(crumbs[0].label, "/");
        assert_eq!(crumbs[0].path, PathBuf::from("/"));
        assert_eq!(crumbs[1].label, "var");
        assert_eq!(crumbs[1].path, PathBuf::from("/var"));
        assert_eq!(crumbs[4].label, "workspace");
        assert_eq!(crumbs[4].path, PathBuf::from("/var/folders/tt/workspace"));
    }

    #[test]
    fn folds_deep_path_keeping_jump_target() {
        let crumbs = split_crumbs(Path::new("/a/b/c/d/e/f/g"));
        assert_eq!(crumbs[0].label, "/");
        assert_eq!(crumbs[1].label, "…");
        assert_eq!(crumbs[1].path, PathBuf::from("/a"));
        assert_eq!(crumbs.last().unwrap().label, "g");
        assert_eq!(crumbs.last().unwrap().path, PathBuf::from("/a/b/c/d/e/f/g"));
    }

    #[test]
    fn short_path_is_not_folded() {
        let crumbs = split_crumbs(Path::new("/Users/me/videos"));
        assert!(crumbs.iter().all(|crumb| crumb.label != "…"));
    }

    #[test]
    fn navigation_moves_and_wraps_around_candidates() {
        assert_eq!(move_active(None, 3, true), Some(0));
        assert_eq!(move_active(None, 3, false), Some(2));
        assert_eq!(move_active(Some(0), 3, true), Some(1));
        assert_eq!(move_active(Some(2), 3, true), Some(0));
        assert_eq!(move_active(Some(0), 3, false), Some(2));
        assert_eq!(move_active(Some(1), 3, false), Some(0));
        assert_eq!(move_active(Some(9), 3, true), Some(0));
        assert_eq!(move_active(None, 0, true), None);
    }

    struct Harness {
        dir: PathBuf,
        input: String,
        action: PathBarAction,
    }

    impl cpui::App for Harness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let action = path_bar(ui, Lang::En, &self.dir, &mut self.input);
            if !matches!(action, PathBarAction::None) {
                if action == PathBarAction::Reset {
                    self.input = self.dir.to_string_lossy().into_owned();
                }
                self.action = action;
            }
        }
    }

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "batcher-gui-path-bar-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("alpha")).unwrap();
        std::fs::create_dir_all(dir.join("beta")).unwrap();
        dir
    }

    fn frame(
        ctx: &mut cpui::Context,
        target: &mut cpui::Offscreen,
        app: &mut Harness,
        time: &mut std::time::Instant,
    ) {
        *time += std::time::Duration::from_millis(16);
        ctx.input.time = Some(*time);
        ctx.frame(target, app);
    }

    fn key(
        ctx: &mut cpui::Context,
        target: &mut cpui::Offscreen,
        app: &mut Harness,
        time: &mut std::time::Instant,
        key: Key,
    ) {
        ctx.input.keys = vec![key];
        frame(ctx, target, app, time);
        ctx.input.keys.clear();
    }

    fn new_harness(name: &str) -> (Harness, cpui::Offscreen, cpui::Context, std::time::Instant) {
        let dir = temp_root(name);
        let display = dir.to_string_lossy().into_owned();
        let app = Harness {
            dir,
            input: display,
            action: PathBarAction::None,
        };
        let target = cpui::Offscreen::new(800.0, 400.0, 1.0).unwrap();
        let ctx = cpui::Context::new(cpui::Theme::light());
        (app, target, ctx, std::time::Instant::now())
    }

    fn enter_edit(
        ctx: &mut cpui::Context,
        target: &mut cpui::Offscreen,
        app: &mut Harness,
        time: &mut std::time::Instant,
    ) {
        let count = split_crumbs(&app.dir).len() + 1;
        for _ in 0..count {
            key(ctx, target, app, time, Key::Tab);
        }
        key(ctx, target, app, time, Key::Enter);
        frame(ctx, target, app, time);
        frame(ctx, target, app, time);
    }

    #[test]
    fn keyboard_navigation_opens_dropdown_and_applies_suggestion() {
        let (mut app, mut target, mut ctx, mut time) = new_harness("keyboard");
        let dir = app.dir.clone();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        frame(&mut ctx, &mut target, &mut app, &mut time);
        // Tab 到路径编辑按钮并按回车。
        enter_edit(&mut ctx, &mut target, &mut app, &mut time);
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Down);
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Down);
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Enter);
        assert_eq!(app.action, PathBarAction::Apply);
        assert_eq!(PathBuf::from(&app.input), dir.join("beta"));
    }

    #[test]
    fn typing_then_escape_restores_workspace_path() {
        let (mut app, mut target, mut ctx, mut time) = new_harness("escape");
        let display = app.input.clone();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        frame(&mut ctx, &mut target, &mut app, &mut time);
        enter_edit(&mut ctx, &mut target, &mut app, &mut time);
        ctx.input.text = "partial".into();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        ctx.input.text.clear();
        assert_ne!(app.input, display);
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Escape);
        assert_eq!(app.input, display);
        assert_eq!(app.action, PathBarAction::Reset);
    }

    #[test]
    fn keyboard_activation_on_breadcrumb_jumps_to_that_segment() {
        let (mut app, mut target, mut ctx, mut time) = new_harness("crumb");
        let dir = app.dir.clone();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        frame(&mut ctx, &mut target, &mut app, &mut time);
        // 文件夹选择之后是第一个面包屑。
        for _ in 0..2 {
            key(&mut ctx, &mut target, &mut app, &mut time, Key::Tab);
        }
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Enter);
        assert_eq!(app.action, PathBarAction::Jump(PathBuf::from("/")));
        // Sanity check that the test directory is really not the root.
        assert_ne!(dir, PathBuf::from("/"));
    }
}
