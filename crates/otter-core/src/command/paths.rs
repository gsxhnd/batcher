use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{PlannedJob, output_arg_index};

/// 使用真实父路径比较尚未生成的输出，已有文件另外按文件身份比较硬链接。
pub(crate) fn path_key(path: &Path) -> std::io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if let Ok(resolved) = path.canonicalize() {
        return Ok(resolved);
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => Ok(path_key(parent)?.join(name)),
        _ => Ok(path),
    }
}

pub fn check_output<'a>(
    output: &Path,
    inputs: impl IntoIterator<Item = &'a Path>,
) -> Result<(), String> {
    let output_key = path_key(output).map_err(|e| e.to_string())?;
    let exists = output.exists();
    for input in inputs {
        let input_key = path_key(input).map_err(|e| e.to_string())?;
        if input_key == output_key
            || (exists && same_file::is_same_file(input, output).unwrap_or(false))
        {
            return Err(format!("输出与输入是同一个文件：{}", output.display()));
        }
    }
    Ok(())
}

pub fn input_paths(argv: &[String]) -> impl Iterator<Item = &Path> {
    argv.windows(2)
        .filter(|pair| matches!(pair[0].as_str(), "-i" | "-attach"))
        .map(|pair| Path::new(&pair[1]))
}

pub fn finish_plan(jobs: &mut [PlannedJob]) -> Result<(), String> {
    let mut used = HashSet::new();
    for job in jobs.iter_mut() {
        let output = &job.output;
        let parent = output.parent().unwrap_or_else(|| Path::new("."));
        let stem = output.file_stem().unwrap_or_default().to_string_lossy();
        let suffix = output
            .extension()
            .map(|ext| format!(".{}", ext.to_string_lossy()))
            .unwrap_or_default();
        let mut candidate = output.clone();
        let mut count = 1;
        while !used.insert(
            path_key(&candidate)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .to_lowercase(),
        ) {
            count += 1;
            candidate = parent.join(format!("{stem}-{count}{suffix}"));
        }
        let index = output_arg_index(&job.argv);
        let Some(argument) = job.argv.get_mut(index) else {
            return Err(format!("缺少输出参数：{}", job.output.display()));
        };
        *argument = candidate.to_string_lossy().into_owned();
        job.output = candidate;
    }
    let inputs: HashSet<&Path> = jobs.iter().flat_map(|job| input_paths(&job.argv)).collect();
    let keys: HashSet<PathBuf> = inputs
        .iter()
        .map(|path| path_key(path))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    for job in jobs.iter() {
        let key = path_key(&job.output).map_err(|e| e.to_string())?;
        if keys.contains(&key) {
            return Err(format!("输出与输入是同一个文件：{}", job.output.display()));
        }
        if job.output.exists() {
            check_output(&job.output, inputs.iter().copied())?;
        }
    }
    Ok(())
}
