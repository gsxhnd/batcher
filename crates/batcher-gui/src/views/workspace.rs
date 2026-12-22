//! 文件工作区页：左侧按目录树展示真实扫描到的文件，右侧 ffprobe 探测结果。

mod files;
mod info;
mod path_bar;
mod tree;

use crate::app::{DELETE_FILE, Shell};
use crate::components::{ghost_icon, primary_icon, search_input};
use crate::i18n::tr;
use crate::tf;
use cpui::{IconName, Ui};
use files::{FileAction, files_panel, workspace_footer};
use info::info_panel;
use path_bar::{PathBarAction, path_bar};

const FOLDER_DIALOG: &str = "workspace-folder-dialog";

/// 用系统文件管理器打开目录：macOS `open`、Windows `explorer`、Linux `xdg-open`。
pub(super) fn open_in_file_manager(
    dir: &std::path::Path,
    ui: &mut Ui<'_>,
    lang: crate::i18n::Lang,
) {
    let (program, args): (&str, Vec<std::ffi::OsString>) = {
        #[cfg(target_os = "macos")]
        {
            ("open", vec![dir.as_os_str().to_owned()])
        }
        #[cfg(target_os = "windows")]
        {
            ("explorer", vec![dir.as_os_str().to_owned()])
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            ("xdg-open", vec![dir.as_os_str().to_owned()])
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
        {
            ("", Vec::new())
        }
    };
    let result = if program.is_empty() {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "unsupported platform",
        ))
    } else {
        std::process::Command::new(program)
            .args(&args)
            .spawn()
            .map(|_| ())
    };
    match result {
        Ok(()) => {
            ui.toast(tr(lang, "已在文件管理器中打开", "Opened in file manager"))
                .success();
        }
        Err(_) => {
            ui.toast(tr(
                lang,
                "打开文件管理器失败",
                "Could not open file manager",
            ))
            .danger();
        }
    }
}

impl Shell {
    pub fn workspace_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        if let Some(paths) = ui.file_dialog_result(FOLDER_DIALOG)
            && let Some(path) = paths.first()
        {
            self.apply_workspace_path(ui, path.clone());
        }
        let workspace = &self.engine.workspace_dir;
        let workspace_display = workspace.to_string_lossy().into_owned();
        if self.ws_dir_synced != *workspace {
            self.ws_dir_synced.clone_from(workspace);
            self.ws_dir_input.clone_from(&workspace_display);
        }
        let checked = self
            .files
            .iter()
            .filter(|file| file.selected && !file.product)
            .count();
        let new_label = if checked > 0 {
            tf!(
                lang,
                "用 {checked} 个勾选文件新建任务",
                "New task for {checked} selected files"
            )
        } else {
            tr(lang, "从当前目录新建任务", "New task from this folder").into()
        };
        let (width, _) = ui.window_size();
        let mut path_action = PathBarAction::None;
        let mut refresh = false;
        let mut extract = false;
        let mut create = false;
        let can_extract = self
            .ws_cursor
            .and_then(|index| self.files.get(index))
            .is_some_and(|file| !file.product);
        super::chrome::toolbar(ui, lang, |ui| {
            ui.row().w_fill().min_w(140).children(|ui| {
                path_action = path_bar(ui, lang, workspace, &mut self.ws_dir_input);
            });
            ui.row()
                .w(if width < 1100.0 { 145.0 } else { 176.0 })
                .children(|ui| {
                    search_input(
                        ui,
                        &mut self.ws_query,
                        tr(lang, "筛选文件…", "Filter files…"),
                    );
                });
            refresh = ghost_icon(
                ui,
                IconName::Refresh,
                tr(lang, "重新扫描目录", "Rescan folder"),
            );
            let (icon, label) = if self.ws_show_info {
                (
                    IconName::PanelRight,
                    tr(lang, "收起文件信息", "Hide file information"),
                )
            } else {
                (
                    IconName::PanelRightCollapsed,
                    tr(lang, "展开文件信息", "Show file information"),
                )
            };
            if ghost_icon(ui, icon, label) {
                self.ws_show_info = !self.ws_show_info;
            }
            let label = tr(lang, "提取当前文件", "Extract from current file");
            extract = ui
                .button(label)
                .icon(IconName::Scissors)
                .small()
                .icon_only()
                .ghost()
                .disabled(!can_extract)
                .tooltip(label)
                .clicked();
            create = primary_icon(ui, IconName::Plus, &new_label);
        });
        match path_action {
            PathBarAction::None => {}
            PathBarAction::Jump(path) => {
                self.apply_workspace_path(ui, path);
            }
            PathBarAction::Apply => {
                self.apply_workspace_dir(ui);
            }
            PathBarAction::Reset => self.ws_dir_input = workspace_display.clone(),
            PathBarAction::ChooseFolder => ui.show_file_dialog(
                FOLDER_DIALOG,
                cpui::FileDialog::open_folder()
                    .title(tr(lang, "选择工作区文件夹", "Choose workspace folder"))
                    .directory(self.engine.workspace_dir.clone()),
            ),
            PathBarAction::OpenFolder => open_in_file_manager(&self.engine.workspace_dir, ui, lang),
            PathBarAction::CopyPath => {
                ui.copy_text(workspace_display);
                ui.toast(tr(lang, "已复制工作区路径", "Workspace path copied"))
                    .success();
            }
        }
        if refresh {
            self.engine.rescan_workspace();
            self.ws_expanded.clear();
            self.sync_files();
            ui.request_repaint();
        }

        let mut events = files::FileEvents::default();
        let content_width = self.content_width(ui);
        let maximum = (content_width - 360.0).clamp(248.0, 430.0);
        let default_width = if width < 1100.0 {
            272.0
        } else if width >= 1380.0 {
            332.0
        } else {
            300.0
        };
        let mut info_width = self.ws_info_width.unwrap_or(default_width).min(maximum);
        let list_width = content_width - if self.ws_show_info { info_width } else { 0.0 };
        let show_info = self.ws_show_info;
        let render_list = |ui: &mut Ui<'_>, expanded: &mut _| {
            files_panel(
                ui,
                lang,
                &self.engine.workspace_dir,
                &self.engine.workspace_dirs,
                &self.files,
                &self.engine.probes,
                &self.ws_query,
                self.settings.show_products,
                expanded,
                self.ws_cursor,
                list_width,
                self.settings.compact,
            )
        };
        super::chrome::content_pane(ui, |ui| {
            if show_info {
                let before = info_width;
                ui.row().fill().min_h(0).children(|ui| {
                    let cursor = std::cell::Cell::new(self.ws_cursor);
                    ui.resizable(&mut info_width)
                        .size_second()
                        .min(248.0)
                        .max(maximum)
                        .min_rest(360.0)
                        .first(|ui| {
                            events = render_list(ui, &mut self.ws_expanded);
                            cursor.set(events.cursor);
                        })
                        .second(|ui| {
                            info_panel(
                                ui,
                                lang,
                                cursor.get().and_then(|index| self.files.get(index)),
                                &self.engine,
                            )
                        });
                });
                if (before - info_width).abs() > f32::EPSILON {
                    self.ws_info_width = Some(info_width);
                }
            } else {
                events = render_list(ui, &mut self.ws_expanded);
            }
            workspace_footer(ui, lang, events.file_count, &self.files);
        });
        if events.tree_changed || self.ws_cursor != events.cursor || !events.toggles.is_empty() {
            self.ws_cursor = events.cursor;
            for (index, checked) in events.toggles {
                self.files[index].selected = checked;
            }
            ui.request_repaint();
        }
        if let Some(path) = events.enter {
            self.apply_workspace_path(ui, path);
            return;
        }
        if let Some(path) = events.expand {
            if self.engine.load_workspace_dir(&path) {
                self.sync_files();
            }
            ui.request_repaint();
            return;
        }
        if let Some((index, action)) = events.menu
            && let Some(path) = self.files.get(index).map(|file| file.path.clone())
        {
            match action {
                FileAction::CreateTask => self.open_new_task_for(ui, &path),
                FileAction::ExtractTask => self.open_extract_task_for(ui, &path),
                FileAction::Delete => {
                    self.ws_delete_target = Some(path);
                    ui.open_dialog(DELETE_FILE);
                }
            }
        }
        if create {
            self.open_new_task(ui);
        }
        if extract {
            self.open_extract_task(ui);
        }
        if let Some(file) = self.ws_cursor.and_then(|index| self.files.get(index)) {
            self.engine.request_probe(&file.path);
            if show_info {
                self.engine.request_preview(&file.path);
            }
        }
        for index in events.visible {
            if let Some(file) = self.files.get(index) {
                self.engine.request_probe(&file.path);
            }
        }
        if self.engine.background_pending() {
            ui.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}
