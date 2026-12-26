use std::collections::HashSet;
use std::path::{Path, PathBuf};

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "webm", "m4v", "ts", "m2ts", "mpg", "mpeg",
];

/// 扫描工作区时直接跳过的依赖/构建目录，避免扫描大型工程把大量无关文件带进列表。
const SKIPPED_DIR_NAMES: &[&str] = &["node_modules", "target"];

/// TypeScript 声明文件（`.d.ts`）不是 MPEG-TS 视频，避免被 `.ts` 扩展名误收。
fn is_typescript_declaration(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".d.ts"))
}

/// 解析一次任务的输入文件。
///
/// 源是目录时递归扫描，并**排除输出目录下的产物**，否则上一批的输出会被当成下一批的输入再转一遍。
/// 源是单个文件时原样返回。输出是相对路径时按源目录解析。
pub fn scan_inputs(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
) -> std::io::Result<Vec<PathBuf>> {
    scan_inputs_with(source, output, true, "")
}

/// 按表单选项扫描输入：
/// - 源是单个文件时直接返回；
/// - 目录默认只扫描第一层，`recursive` 为真时递归子目录；
/// - `input_format` 非空时只保留该后缀（忽略大小写与前面的点）；
/// - 始终排除输出目录下的产物。
pub fn scan_inputs_with(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
    recursive: bool,
    input_format: &str,
) -> std::io::Result<Vec<PathBuf>> {
    let source = source.as_ref();
    let output = output.as_ref();
    if !source.is_dir() {
        return Ok(vec![source.to_path_buf()]);
    }
    let output_dir = if output.is_absolute() {
        output.to_path_buf()
    } else {
        source.join(output)
    };
    let wanted = input_format.trim().trim_start_matches('.');
    let root = source.canonicalize()?;
    let output = crate::command::scan_path_key(&output_dir)?;
    // 输出就设在源目录时，仍然扫描；后续逐条检查输出是否与输入重合。
    let exclude = (output != root).then_some(output.as_path());
    scan_tree(source, recursive, wanted, exclude)
}

fn scan_tree(
    dir: &Path,
    recursive: bool,
    wanted: &str,
    exclude: Option<&Path>,
) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let key = dir.canonicalize()?;
        if exclude.is_some_and(|output| key.starts_with(output)) || !visited.insert(key) {
            continue;
        }
        let mut subdirs = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            if path.is_dir() {
                let skipped = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| SKIPPED_DIR_NAMES.contains(&name));
                if recursive && !skipped {
                    subdirs.push(path);
                }
            } else if path.is_file()
                && !(wanted.is_empty() && is_typescript_declaration(&path))
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        if wanted.is_empty() {
                            VIDEO_EXTENSIONS
                                .iter()
                                .any(|video| video.eq_ignore_ascii_case(ext))
                        } else {
                            ext.eq_ignore_ascii_case(wanted)
                        }
                    })
                && !exclude.is_some_and(|output| {
                    path.canonicalize()
                        .is_ok_and(|real| real.starts_with(output))
                })
            {
                files.push(path);
            }
        }
        subdirs.sort_by(|a, b| b.cmp(a));
        dirs.extend(subdirs);
    }
    files.sort();
    Ok(files)
}

/// 扫描目录下的字体文件（ttf/otf/ttc），按路径排序。
pub fn scan_fonts(dir: impl AsRef<Path>) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// 递归扫描目录下已知扩展名的视频文件，按路径排序。
pub fn scan_videos(dir: impl AsRef<Path>) -> std::io::Result<Vec<PathBuf>> {
    scan_tree(dir.as_ref(), true, "", None)
}

/// 单层目录内容：直接子目录与直接子视频文件，按名称排序。
#[derive(Debug, Default)]
pub struct DirListing {
    pub dirs: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
}

fn sort_by_file_name(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        let name = |path: &Path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        name(a).cmp(&name(b)).then_with(|| a.cmp(b))
    });
}

/// 只读取目录的一层：返回直接子目录与直接子视频文件，不进入子目录。
///
/// 工作区按需展开目录时使用，避免一次性递归扫描大型目录。
pub fn scan_dir(dir: impl AsRef<Path>) -> std::io::Result<DirListing> {
    let mut listing = DirListing::default();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if SKIPPED_DIR_NAMES.contains(&name.as_ref()) {
                continue;
            }
            listing.dirs.push(path);
        } else if path.is_file()
            && !is_typescript_declaration(&path)
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    VIDEO_EXTENSIONS
                        .iter()
                        .any(|video| video.eq_ignore_ascii_case(ext))
                })
        {
            listing.files.push(path);
        }
    }
    sort_by_file_name(&mut listing.dirs);
    sort_by_file_name(&mut listing.files);
    Ok(listing)
}

#[cfg(test)]
mod scan_input_tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    #[test]
    fn directory_inputs_skip_the_output_folder() {
        let dir = crate::test_support::temp_dir("scan-inputs");
        touch(&dir.join("a.mp4"));
        touch(&dir.join("nested/b.mkv"));
        touch(&dir.join("result/a.mp4"));

        let inputs = scan_inputs(&dir, "result").unwrap();
        let names: Vec<String> = inputs
            .iter()
            .map(|path| {
                path.strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["a.mp4".to_string(), "nested/b.mkv".to_string()]);

        let absolute = scan_inputs(&dir, dir.join("result")).unwrap();
        assert_eq!(absolute.len(), 2);

        let single = scan_inputs(dir.join("a.mp4"), "result").unwrap();
        assert_eq!(single, vec![dir.join("a.mp4")]);
    }
}
