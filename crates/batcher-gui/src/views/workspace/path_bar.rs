//! 工作区顶部的路径栏。
//!
//! 输入框始终可直接编辑（内容就是当前工作区的完整路径），回车或点确定即切换目录；
//! 聚焦或输入时会在输入框下方弹出文件夹提示列表，和 CPUI 的 Combobox 一样支持
//! 鼠标点击、上下键选择、回车确认和 Esc 取消。面包屑始终显示在路径框下方，
//! 点击任意一级目录即可直接跳转。

use std::path::{Component, Path, PathBuf};

use crate::components::outline_icon;
use crate::i18n::{Lang, tr};
use crate::settings::selected_fill;
use crate::views::sheets::path::{smart_dir_suggestions, suggestion_label};
use cpui::{CursorIcon, IconName, Key, Place, Style, Ui};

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
    /// 提示列表是否展开。
    open: bool,
    /// 键盘高亮的候选项下标。
    active: Option<usize>,
    /// 上一帧输入框是否持有焦点，用来识别“刚获得焦点”和“失去焦点”。
    focused: bool,
    /// 上一帧弹层的矩形，用于判断按下是否落在弹层内。
    overlay_rect: Option<cpui::Rect>,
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

/// 渲染路径栏，返回用户触发的动作。
///
/// `input` 始终可编辑，内容与当前目录同步；有输入时在输入框下方弹出候选项。
pub(super) fn path_bar(
    ui: &mut Ui<'_>,
    lang: Lang,
    dir: &Path,
    input: &mut String,
) -> PathBarAction {
    let t = ui.theme();
    let mut action = PathBarAction::None;
    let display = dir.to_string_lossy().into_owned();
    let mut state = ui.local(("workspace-path-bar", 0), PathBarState::default);

    // 键盘处理必须放在 text_input 之前：先接管上下键、回车和 Esc，
    // 否则输入框会把它们当成编辑按键（与 CPUI Combobox 的做法一致）。
    let focused_or_open = state.open || state.focused;
    if focused_or_open {
        let suggestions = smart_dir_suggestions(input, dir, None, false);
        if (state.open || input.trim() != display.trim()) && ui.take_key(Key::Escape) {
            state.open = false;
            state.active = None;
            input.clear();
            input.push_str(&display);
        } else if !suggestions.is_empty() && ui.take_key(Key::Down) {
            if state.open {
                state.active = move_active(state.active, suggestions.len(), true);
            } else {
                state.open = true;
                state.active = Some(0);
            }
        } else if !suggestions.is_empty() && ui.take_key(Key::Up) {
            if state.open {
                state.active = move_active(state.active, suggestions.len(), false);
            } else {
                state.open = true;
                state.active = Some(suggestions.len() - 1);
            }
        } else if state.open && ui.take_key(Key::Enter) {
            if let Some(index) = state.active
                && let Some(path) = suggestions.get(index)
            {
                *input = path.to_string_lossy().into_owned();
            }
            action = PathBarAction::Apply;
            state.open = false;
            state.active = None;
        }
    }

    ui.column().w_fill().px(14).py(9).gap(6).children(|ui| {
        let dirty_before_bar = input.trim() != display.trim();
        let bar = Style::row()
            .w_fill()
            .gap(8)
            .items_center()
            .pl(12)
            .pr(8)
            .py(6)
            .rounded(t.radius)
            .bg(t.surface)
            .border(1, if dirty_before_bar { t.accent } else { t.border });
        let (input_response, _) = ui.container(bar).children_with_response(|ui| {
            ui.icon(IconName::FolderOpen).size(16).text_color(t.accent);

            // 输入框始终可编辑：直接敲路径，回车或点确定切换目录。
            let response = ui
                .text_input(input)
                .placeholder(&display)
                .aria_label(tr(lang, "工作区目录", "Workspace folder"))
                .tooltip(tr(
                    lang,
                    "直接输入完整路径，回车切换目录；可用上下键选择提示",
                    "Type a full path and press Enter; use Up/Down to pick a suggestion",
                ))
                .clearable()
                .unframed()
                .w_fill()
                .small()
                .mono()
                .response();
            if response.submitted() && matches!(action, PathBarAction::None) {
                action = PathBarAction::Apply;
            }
            if matches!(action, PathBarAction::None) {
                if response.changed() {
                    state.open = true;
                    state.active = None;
                }
                if response.clicked() {
                    state.open = true;
                    state.active = None;
                }
                if response.focused() && !state.focused {
                    let suggestions = smart_dir_suggestions(input, dir, None, false);
                    if !suggestions.is_empty() {
                        state.open = true;
                        state.active = None;
                    }
                }
            }
            let dirty = input.trim() != display.trim();
            if dirty {
                if outline_icon(ui, IconName::Check, tr(lang, "应用路径", "Apply path")) {
                    action = PathBarAction::Apply;
                }
                if outline_icon(ui, IconName::Undo, tr(lang, "还原", "Reset")) {
                    action = PathBarAction::Reset;
                }
            } else if outline_icon(
                ui,
                IconName::Copy,
                tr(lang, "复制完整路径", "Copy full path"),
            ) {
                action = PathBarAction::CopyPath;
            }
            if outline_icon(
                ui,
                IconName::ExternalLink,
                tr(lang, "在文件管理器中打开", "Open in file manager"),
            ) {
                action = PathBarAction::OpenFolder;
            }
            if ui
                .button(tr(lang, "选择文件夹", "Choose folder"))
                .small()
                .icon(IconName::FolderPlus)
                .outline()
                .clicked()
            {
                action = PathBarAction::ChooseFolder;
            }
            response
        });

        let input_focused = input_response.focused();
        let input_rect = input_response.rect();
        if state.open {
            let (pointer, pressed, down) = {
                let input = ui.input();
                (input.pointer, input.pressed, input.down)
            };
            let in_rect = |rect: cpui::Rect| {
                rect.w > 0.0 && rect.h > 0.0 && pointer.is_some_and(|(x, y)| rect.contains(x, y))
            };
            let in_input = in_rect(input_rect);
            let in_overlay = state.overlay_rect.is_some_and(in_rect);
            if pressed && !in_input && !in_overlay {
                // 按下路径栏之外的位置：收起提示。
                state.open = false;
                state.active = None;
            } else if state.focused && !input_focused && !down && !pressed && !in_overlay {
                // 焦点离开了输入框，也没有正按着弹层里的选项。
                state.open = false;
                state.active = None;
            }
        }
        state.focused = input_focused;
        if !matches!(action, PathBarAction::None) {
            state.open = false;
            state.active = None;
        }

        let suggestions = if state.open {
            smart_dir_suggestions(input, dir, None, false)
        } else {
            Vec::new()
        };
        if state.open && suggestions.is_empty() {
            state.open = false;
            state.active = None;
        }
        if let Some(index) = state.active
            && index >= suggestions.len()
        {
            state.active = suggestions.last().map(|_| suggestions.len() - 1);
        }

        let mut chosen: Option<PathBuf> = None;
        if state.open && !suggestions.is_empty() && input_rect.w > 0.0 {
            let panel = Style::column()
                .p(4.0)
                .gap(2.0)
                .w(input_rect.w)
                .bg(t.surface)
                .border(1, t.border)
                .rounded(t.radius_lg)
                .shadow(16, 4, t.shadow);
            let ((), overlay_response) = ui
                .overlay_for(&input_response, Place::Below(input_rect))
                .style(panel)
                .children_with_response(|ui| {
                    for (index, path) in suggestions.iter().enumerate() {
                        let active = state.active == Some(index);
                        let label = suggestion_label(path, input, dir, lang);
                        let bg = if active { selected_fill(&t) } else { t.surface };
                        let ((), row) = ui.key(path, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .min_h(t.row_height)
                                    .gap(8)
                                    .px(8)
                                    .py(4)
                                    .items_center()
                                    .rounded(t.radius_sm)
                                    .bg(bg),
                            )
                            .hover(|s| {
                                s.bg(if active {
                                    t.accent.alpha(0.22)
                                } else {
                                    t.muted
                                })
                            })
                            .children_with_response(|ui| {
                                ui.icon(IconName::Folder).size(14).text_color(t.accent);
                                ui.text(label.as_str()).text_sm().w_fill().truncate();
                                if active {
                                    ui.icon(IconName::ChevronRight)
                                        .size(12)
                                        .text_color(t.accent);
                                }
                            })
                        });
                        if row.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row.clicked() {
                            chosen = Some(path.clone());
                        }
                    }
                });
            let rect = overlay_response.rect();
            if rect.w > 0.0 && rect.h > 0.0 {
                state.overlay_rect = Some(rect);
            }
        } else if !state.open {
            state.overlay_rect = None;
        }

        if let Some(path) = chosen {
            *input = path.to_string_lossy().into_owned();
            action = PathBarAction::Apply;
            state.open = false;
            state.active = None;
            state.overlay_rect = None;
        }

        // 面包屑始终显示：点击任意一级目录直接跳转。
        let crumbs = split_crumbs(dir);
        let jump = ui.breadcrumb().children(|path| {
            let mut jump = None;
            for (index, crumb) in crumbs.iter().enumerate() {
                if index + 1 == crumbs.len() {
                    path.current(crumb.label.as_str());
                } else if path
                    .item(crumb.label.as_str())
                    .tooltip(crumb.path.to_string_lossy().into_owned())
                    .clicked()
                {
                    jump = Some(crumb.path.clone());
                }
            }
            jump
        });
        if let Some(path) = jump {
            if matches!(action, PathBarAction::None) {
                action = PathBarAction::Jump(path);
            }
            state.open = false;
            state.active = None;
            state.overlay_rect = None;
        }
    });

    ui.local_mut(("workspace-path-bar", 0), PathBarState::default, |kept| {
        *kept = state;
    });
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

    #[test]
    fn keyboard_navigation_opens_dropdown_and_applies_suggestion() {
        let (mut app, mut target, mut ctx, mut time) = new_harness("keyboard");
        let dir = app.dir.clone();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        frame(&mut ctx, &mut target, &mut app, &mut time);
        // The first Tab stop is the path input; focusing it opens the suggestion list.
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Tab);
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
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Tab);
        ctx.input.text = "partial".into();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        ctx.input.text.clear();
        assert_ne!(app.input, display);
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Escape);
        assert_eq!(app.input, display);
        assert_eq!(app.action, PathBarAction::None);
    }

    #[test]
    fn keyboard_activation_on_breadcrumb_jumps_to_that_segment() {
        let (mut app, mut target, mut ctx, mut time) = new_harness("crumb");
        let dir = app.dir.clone();
        frame(&mut ctx, &mut target, &mut app, &mut time);
        frame(&mut ctx, &mut target, &mut app, &mut time);
        // Tab past the input and the three icon/action buttons, onto the first crumb.
        for _ in 0..5 {
            key(&mut ctx, &mut target, &mut app, &mut time, Key::Tab);
        }
        key(&mut ctx, &mut target, &mut app, &mut time, Key::Enter);
        assert_eq!(app.action, PathBarAction::Jump(PathBuf::from("/")));
        // Sanity check that the test directory is really not the root.
        assert_ne!(dir, PathBuf::from("/"));
    }
}
