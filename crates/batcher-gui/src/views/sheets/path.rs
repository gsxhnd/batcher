use crate::i18n::{Lang, tr};
use crate::model::TaskDraft;
use cpui::{FileDialog, IconName, Ui};
use std::path::{Path, PathBuf};

pub(crate) fn expand_home(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn child_dir_suggestions(dir: &Path, prefix: &str, limit: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let needle = prefix.to_lowercase();
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for path in dirs {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.starts_with('.') && !needle.starts_with('.') {
            continue;
        }
        if needle.is_empty() || name.starts_with(&needle) {
            out.push(path);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

pub(crate) fn smart_dir_suggestions(
    input: &str,
    workspace_dir: &Path,
    source_hint: Option<&Path>,
    is_output: bool,
) -> Vec<PathBuf> {
    let raw = input.trim();
    let expanded = expand_home(raw);
    let mut out = Vec::new();
    let mut push = |path: PathBuf| {
        if !out.contains(&path) {
            out.push(path);
        }
    };
    if !raw.is_empty() {
        if expanded.is_dir() {
            for child in child_dir_suggestions(&expanded, "", 4) {
                push(child);
            }
            if let Some(parent) = expanded
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir())
            {
                push(parent.to_path_buf());
            }
        } else {
            let parent = expanded
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let prefix = expanded
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            for child in child_dir_suggestions(&parent, &prefix, 4) {
                push(child);
            }
            if parent.is_dir() {
                push(parent);
            }
        }
    }
    if is_output {
        if let Some(source) = source_hint {
            for name in ["result", "output"] {
                let candidate = source.join(name);
                if candidate.is_dir() {
                    push(candidate);
                }
            }
        }
        let workspace_result = workspace_dir.join("result");
        if workspace_result.is_dir() {
            push(workspace_result);
        }
    } else if workspace_dir.is_dir() {
        for child in child_dir_suggestions(workspace_dir, "", 3) {
            push(child);
        }
        push(workspace_dir.to_path_buf());
    }
    out.truncate(6);
    out
}

pub(crate) fn suggestion_label(
    path: &Path,
    current_input: &str,
    workspace_dir: &Path,
    lang: Lang,
) -> String {
    if path == workspace_dir {
        return tr(lang, "工作区根目录", "Workspace").to_string();
    }
    if let Ok(relative) = path.strip_prefix(workspace_dir)
        && !relative.as_os_str().is_empty()
    {
        return relative.to_string_lossy().into_owned();
    }
    let expanded = expand_home(current_input);
    if expanded.parent() == Some(path) {
        return tr(lang, "上级目录", "Parent folder").to_string();
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(crate) fn dir_suggestion_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    suggestions: &[PathBuf],
    current_input: &str,
    workspace_dir: &Path,
) -> Option<PathBuf> {
    if suggestions.is_empty() {
        return None;
    }
    let mut chosen = None;
    let muted = ui.theme().muted_foreground;
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        ui.icon(IconName::Info).size(12).text_color(muted);
        ui.text(tr(lang, "智能提示", "Suggestions"))
            .text_sm()
            .muted();
        for path in suggestions.iter().take(4) {
            let label = suggestion_label(path, current_input, workspace_dir, lang);
            if ui
                .button(label)
                .icon(IconName::Folder)
                .small()
                .ghost()
                .tooltip(path.to_string_lossy().into_owned())
                .clicked()
            {
                chosen = Some(path.clone());
            }
        }
    });
    chosen
}

/// 源对应的默认输出目录：目录源是 `<源>/result`，单个文件是 `<文件所在目录>/result`。
pub(super) fn default_output_for(source: &str) -> PathBuf {
    let path = expand_home(source);
    let is_file_like = path.is_file()
        || (!path.is_dir()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| !ext.is_empty()));
    let base = if is_file_like {
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        path
    };
    base.join("result")
}

pub(super) fn sync_output_with_source(draft: &mut TaskDraft, old_source: &str) {
    let old_auto = default_output_for(old_source);
    let current_output = expand_home(&draft.output);
    if draft.output.trim().is_empty() || current_output == old_auto {
        draft.output = default_output_for(&draft.source)
            .to_string_lossy()
            .into_owned();
    }
}

pub(super) fn dialog_start(path: &Path, fallback: &Path) -> PathBuf {
    if path.is_dir() {
        return path.to_path_buf();
    }
    if let Some(parent) = path.parent()
        && parent.is_dir()
    {
        return parent.to_path_buf();
    }
    if fallback.is_dir() {
        return fallback.to_path_buf();
    }
    PathBuf::from(".")
}

pub(super) fn folder_dialog(title: impl Into<String>, start: &Path) -> FileDialog {
    FileDialog::open_folder()
        .title(title.into())
        .directory(start.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-gui-sheets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn smart_suggestions_complete_prefix_and_workspace_children() {
        let root = temp_dir("suggest");
        std::fs::create_dir_all(root.join("clips")).unwrap();
        std::fs::create_dir_all(root.join("result")).unwrap();
        let suggestions = smart_dir_suggestions("", &root, None, false);
        assert!(suggestions.contains(&root.join("clips")));
        assert!(suggestions.contains(&root));

        let partial = format!("{}/cl", root.display());
        let completed = smart_dir_suggestions(&partial, &root, None, false);
        assert!(completed.contains(&root.join("clips")));

        let source = root.join("clips");
        let outputs = smart_dir_suggestions("", &root, Some(&source), true);
        assert!(outputs.contains(&root.join("result")));
    }

    #[test]
    fn output_follows_source_only_when_not_customized() {
        let mut draft = TaskDraft::new("/videos/old", "/videos/old/result");
        draft.source = "/videos/new".into();
        sync_output_with_source(&mut draft, "/videos/old");
        assert_eq!(draft.output, "/videos/new/result");

        let mut custom = TaskDraft::new("/videos/old", "/custom/out");
        custom.source = "/videos/new".into();
        sync_output_with_source(&mut custom, "/videos/old");
        assert_eq!(custom.output, "/custom/out");
    }

    #[test]
    fn single_file_source_outputs_under_its_folder() {
        let mut draft = TaskDraft::new("/videos/clip.mp4", "/videos/result");
        draft.source = "/videos/clips/clip.mp4".into();
        sync_output_with_source(&mut draft, "/videos/clip.mp4");
        assert_eq!(draft.output, "/videos/clips/result");
    }

    #[test]
    fn folder_dialog_uses_existing_directory_as_start() {
        let root = temp_dir("dialog");
        let dialog = folder_dialog("Choose", &root);
        assert_eq!(dialog.directory.as_deref(), Some(root.as_path()));
    }
}
