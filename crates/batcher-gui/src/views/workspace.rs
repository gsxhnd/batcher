//! 文件工作区页：左侧按目录树展示真实扫描到的文件，右侧 ffprobe 探测结果。

mod files;
mod info;
mod path_bar;
mod tree;

use crate::app::{DELETE_FILE, Shell};
use crate::components::{divider, outline_icon, page_header, primary_icon};
use crate::i18n::tr;
use crate::model::FileEntry;
use crate::tf;
use cpui::{IconName, Ui};
use files::{FileAction, files_panel};
use info::info_panel;
use path_bar::{PathBarAction, path_bar};

const FOLDER_DIALOG: &str = "workspace-folder-dialog";

/// 用系统文件管理器打开目录：macOS `open`、Windows `explorer`、Linux `xdg-open`。
fn open_in_file_manager(dir: &std::path::Path, ui: &mut Ui<'_>, lang: crate::i18n::Lang) {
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
            && let Some(path) = paths.first().cloned()
        {
            let text = path.to_string_lossy().into_owned();
            self.ws_dir_input = text;
            self.apply_workspace_dir(ui);
        }
        let selected_count = self
            .files
            .iter()
            .filter(|file| file.selected && !file.product)
            .count();
        let show_products = self.settings.show_products;
        let visible_count = self
            .files
            .iter()
            .filter(|file| show_products || !file.product)
            .count();
        let workspace_display = self.engine.workspace_dir.to_string_lossy().into_owned();
        let mut open_new = false;
        let mut open_extract = false;
        let mut refresh = false;
        page_header(
            ui,
            tr(lang, "文件工作区", "File Workspace"),
            tf!(
                lang,
                "{visible_count} 个文件 · 已选 {selected_count}",
                "{visible_count} files · {selected_count} selected"
            ),
            |ui| {
                if outline_icon(
                    ui,
                    IconName::Refresh,
                    tr(lang, "重新扫描目录", "Rescan folder"),
                ) {
                    refresh = true;
                }
                if outline_icon(ui, IconName::Scissors, tr(lang, "提取任务", "Extract Task")) {
                    open_extract = true;
                }
                if primary_icon(ui, IconName::Plus, tr(lang, "新建任务", "New Task")) {
                    open_new = true;
                }
            },
        );
        if refresh {
            self.engine.rescan_workspace();
            self.ws_expanded.clear();
            self.sync_files();
            ui.request_repaint();
            ui.toast(tr(lang, "已重新扫描目录", "Folder rescanned"))
                .success();
        }

        // 输入框始终显示当前目录；只有工作区目录真的变了（面包屑/双击/对话框/回车）
        // 才回填，避免每帧覆盖用户正在输入的内容。
        if self.ws_dir_synced != self.engine.workspace_dir {
            self.ws_dir_synced = self.engine.workspace_dir.clone();
            self.ws_dir_input = workspace_display.clone();
        }
        let action = path_bar(ui, lang, &self.engine.workspace_dir, &mut self.ws_dir_input);
        match action {
            PathBarAction::None => {}
            PathBarAction::Jump(path) => {
                self.apply_workspace_path(ui, path);
            }
            PathBarAction::Apply => {
                self.apply_workspace_dir(ui);
            }
            PathBarAction::Reset => {
                self.ws_dir_input = workspace_display.clone();
            }
            PathBarAction::ChooseFolder => {
                ui.show_file_dialog(
                    FOLDER_DIALOG,
                    cpui::FileDialog::open_folder()
                        .title(tr(lang, "选择工作区文件夹", "Choose workspace folder"))
                        .directory(self.engine.workspace_dir.clone()),
                );
            }
            PathBarAction::OpenFolder => {
                open_in_file_manager(&self.engine.workspace_dir, ui, lang);
            }
            PathBarAction::CopyPath => {
                ui.copy_text(&workspace_display);
                ui.toast(tr(lang, "已复制工作区路径", "Workspace path copied"))
                    .success();
            }
        }
        divider(ui);
        if open_new {
            self.open_new_task(ui);
        }
        if open_extract {
            self.open_extract_task(ui);
        }

        let mut dirty = false;
        let mut file_action: Option<(usize, FileAction)> = None;
        let mut expand_request: Option<std::path::PathBuf> = None;
        let mut enter_request: Option<std::path::PathBuf> = None;
        {
            let Shell {
                engine,
                files,
                ws_cursor,
                ws_query,
                ws_expanded,
                ws_info_width,
                ..
            } = self;
            let cursor_now = files
                .get(*ws_cursor)
                .filter(|file| show_products || !file.product)
                .map(|_| *ws_cursor)
                .or_else(|| files.iter().position(|file| show_products || !file.product));
            let mut cursor_edit = cursor_now.unwrap_or(*ws_cursor);
            let mut info_w = *ws_info_width;
            let mut toggles: Vec<(usize, bool)> = Vec::new();
            let files_ref: &[FileEntry] = files.as_slice();
            let probes = &engine.probes;
            let probe_errors = &engine.probe_errors;
            let workspace_dir = &engine.workspace_dir;
            let listings = &engine.workspace_dirs;
            let probing: Vec<&std::path::PathBuf> = engine
                .files
                .iter()
                .filter(|path| engine.is_probing(path))
                .collect();
            ui.row().fill().min_h(0).children(|ui| {
                ui.resizable(&mut info_w)
                    .size_second()
                    .min(250.0)
                    .max(430.0)
                    .min_rest(360.0)
                    .first(|ui| {
                        file_action = files_panel(
                            ui,
                            lang,
                            workspace_dir,
                            listings,
                            files_ref,
                            probes,
                            ws_query,
                            show_products,
                            ws_expanded,
                            cursor_now,
                            &mut cursor_edit,
                            &mut toggles,
                            &mut expand_request,
                            &mut enter_request,
                        );
                    })
                    .second(|ui| {
                        info_panel(
                            ui,
                            lang,
                            workspace_dir,
                            files_ref,
                            cursor_now,
                            probes,
                            probe_errors,
                            &probing,
                        );
                    });
            });
            *ws_info_width = info_w;
            if cursor_edit != *ws_cursor {
                *ws_cursor = cursor_edit;
                dirty = true;
            }
            for (i, selected) in toggles {
                if let Some(file) = files.get_mut(i) {
                    file.selected = selected;
                }
                dirty = true;
            }
            if dirty {
                ui.request_repaint();
            }
        }

        // 双击目录：进入该目录并把它作为新的工作区根目录。
        // 双击的第一下已经触发过展开/折叠，这里直接切目录，丢弃那次展开请求。
        if let Some(path) = enter_request {
            self.apply_workspace_path(ui, path);
        } else if let Some(path) = expand_request {
            // 展开目录时只读取该目录的一层内容。
            if self.engine.load_workspace_dir(&path) {
                self.sync_files();
            }
            ui.request_repaint();
        }

        // 右键菜单操作：在借用块结束后再改 Shell 状态。
        if let Some((index, action)) = file_action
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

        // 光标或勾选变化后，为要展示的文件请求探测（命中缓存时不会重复起进程）。
        let targets: Vec<std::path::PathBuf> = {
            let selected: Vec<std::path::PathBuf> = self
                .files
                .iter()
                .filter(|file| file.selected && !file.product)
                .take(2)
                .map(|file| file.path.clone())
                .collect();
            if !selected.is_empty() {
                selected
            } else {
                self.files
                    .get(self.ws_cursor)
                    .filter(|file| show_products || !file.product)
                    .map(|file| file.path.clone())
                    .into_iter()
                    .collect()
            }
        };
        for path in targets {
            self.engine.request_probe(&path);
        }
    }
}
