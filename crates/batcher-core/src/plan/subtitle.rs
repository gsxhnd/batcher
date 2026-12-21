use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::SubtitleGroup;

pub struct SubtitlePattern {
    pub suffix: String,
    pub language: String,
    pub title: String,
    pub default_track: bool,
}

#[derive(Default)]
pub struct SubtitleLookup {
    names: Vec<String>,
    stems: HashSet<String>,
}

pub fn subtitle_lookups(inputs: &[PathBuf]) -> HashMap<PathBuf, SubtitleLookup> {
    let mut dirs = HashMap::new();
    for input in inputs {
        let dir = input.parent().unwrap_or_else(|| Path::new("."));
        let lookup = dirs
            .entry(dir.to_path_buf())
            .or_insert_with(|| SubtitleLookup {
                names: std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().is_file())
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect(),
                stems: HashSet::new(),
            });
        if let Some(stem) = input.file_stem() {
            lookup.stems.insert(stem.to_string_lossy().to_lowercase());
        }
    }
    dirs
}

/// 优先使用精确文件名。带标记的候选不能占用更长文件名的视频的字幕。
pub fn resolve_subtitles_for_video(
    video: &Path,
    groups: &[SubtitlePattern],
    lookup: &SubtitleLookup,
) -> (Vec<SubtitleGroup>, Vec<String>) {
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let Some(stem) = video.file_stem().map(|stem| stem.to_string_lossy()) else {
        return (Vec::new(), Vec::new());
    };
    let prefix = format!("{}.", stem.to_lowercase());
    let mut resolved = Vec::new();
    let mut notes = Vec::new();
    for group in groups {
        let suffix = &group.suffix;
        let exact = format!("{stem}.{suffix}");
        let tail = format!(".{suffix}");
        let chosen = if let Some(file) = lookup.names.iter().find(|name| **name == exact) {
            Some(file)
        } else {
            let mut candidates = lookup.names.iter().filter(|name| {
                if name.eq_ignore_ascii_case(&exact) {
                    return true;
                }
                let lower = name.to_lowercase();
                let Some(marker) = lower
                    .strip_prefix(&prefix)
                    .and_then(|name| name.strip_suffix(&tail))
                else {
                    return false;
                };
                if marker.is_empty() {
                    return false;
                }
                !marker
                    .match_indices('.')
                    .map(|(index, _)| index)
                    .chain([marker.len()])
                    .any(|index| {
                        lookup
                            .stems
                            .contains(&format!("{prefix}{}", &marker[..index]))
                    })
            });
            let first = candidates.next();
            if candidates.next().is_some() {
                notes.push(format!("{stem} 的字幕 {suffix} 匹配到多个文件，已跳过"));
                continue;
            }
            first
        };
        if let Some(file) = chosen {
            resolved.push(SubtitleGroup {
                subtitle: dir.join(file),
                font: PathBuf::new(),
                language: group.language.clone(),
                default_track: group.default_track,
                title: group.title.clone(),
            });
        } else {
            notes.push(format!("未找到 {exact}，已跳过该字幕"));
        }
    }
    (resolved, notes)
}
