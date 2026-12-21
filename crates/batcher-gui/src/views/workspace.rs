//! 文件工作区页：左侧按目录树展示真实扫描到的文件，右侧 ffprobe 探测结果。

mod files;
mod info;
mod tree;

use crate::app::Shell;
use crate::components::{divider, outline_icon, page_header};
use crate::i18n::tr;
use crate::model::FileEntry;
use crate::tf;
use cpui::{IconName, Ui};
use files::files_panel;
use info::info_panel;

impl Shell {
    pub fn workspace_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        if let Some(paths) = ui.file_dialog_result("workspace-folder-dialog")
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
                if ui
                    .button(tr(lang, "提取任务", "Extract Task"))
                    .icon(IconName::Scissors)
                    .small()
                    .outline()
                    .clicked()
                {
                    open_extract = true;
                }
                if ui
                    .button(tr(lang, "新建任务", "New Task"))
                    .icon(IconName::Plus)
                    .small()
                    .primary()
                    .clicked()
                {
                    open_new = true;
                }
            },
        );
        if refresh {
            self.engine.rescan_workspace();
            self.sync_files();
            ui.toast(tr(lang, "已重新扫描目录", "Folder rescanned"))
                .success();
        }
        let muted_fg = ui.theme().muted_foreground;
        let mut choose_folder = false;
        let switch_folder = ui
            .row()
            .w_fill()
            .px(14)
            .py(7)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.icon(IconName::FolderOpen).size(15).text_color(muted_fg);
                let submitted = ui
                    .text_input(&mut self.ws_dir_input)
                    .placeholder(&workspace_display)
                    .aria_label(tr(lang, "工作区目录", "Workspace folder"))
                    .tooltip(&workspace_display)
                    .w_fill()
                    .small()
                    .submitted();
                let picked = ui
                    .button(tr(lang, "选择文件夹", "Choose folder"))
                    .icon(IconName::FolderOpen)
                    .outline()
                    .small()
                    .clicked();
                if picked {
                    choose_folder = true;
                }
                let clicked = ui
                    .button(tr(lang, "切换目录", "Switch folder"))
                    .outline()
                    .small()
                    .clicked();
                submitted || clicked
            });
        if choose_folder {
            ui.show_file_dialog(
                "workspace-folder-dialog",
                cpui::FileDialog::open_folder()
                    .title(tr(lang, "选择工作区文件夹", "Choose workspace folder"))
                    .directory(self.engine.workspace_dir.clone()),
            );
        }
        if switch_folder {
            self.apply_workspace_dir(ui);
        }
        divider(ui);
        if open_new {
            self.open_new_task(ui);
        }
        if open_extract {
            self.open_extract_task(ui);
        }

        let mut dirty = false;
        {
            let Shell {
                engine,
                files,
                ws_cursor,
                ws_query,
                ws_collapsed,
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
                        files_panel(
                            ui,
                            lang,
                            &engine.workspace_dir,
                            files_ref,
                            probes,
                            ws_query,
                            show_products,
                            ws_collapsed,
                            cursor_now,
                            &mut cursor_edit,
                            &mut toggles,
                        );
                    })
                    .second(|ui| {
                        info_panel(
                            ui,
                            lang,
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
