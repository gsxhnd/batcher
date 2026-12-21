use crate::model::FileEntry;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct DirNode {
    name: String,
    path: PathBuf,
    dirs: BTreeMap<String, DirNode>,
    files: Vec<usize>,
}

pub(super) enum TreeRow {
    Dir {
        path: PathBuf,
        name: String,
        depth: usize,
        open: bool,
        count: usize,
    },
    File {
        index: usize,
        depth: usize,
    },
}

pub(super) fn build_tree(files: &[FileEntry], visible: &[usize], root: &Path) -> DirNode {
    let mut node = DirNode {
        name: String::new(),
        path: root.to_path_buf(),
        ..Default::default()
    };
    for &index in visible {
        let file = &files[index];
        let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
        let components: Vec<String> = relative
            .components()
            .filter_map(|component| match component {
                std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        if components.is_empty() {
            continue;
        }
        let mut cursor = &mut node;
        for part in &components[..components.len().saturating_sub(1)] {
            let dir_path = cursor.path.join(part);
            cursor = cursor.dirs.entry(part.clone()).or_insert_with(|| DirNode {
                name: part.clone(),
                path: dir_path,
                dirs: BTreeMap::new(),
                files: Vec::new(),
            });
        }
        cursor.files.push(index);
    }
    fn sort_node(node: &mut DirNode, files: &[FileEntry]) {
        node.files.sort_by(|&a, &b| {
            files[a]
                .name
                .to_lowercase()
                .cmp(&files[b].name.to_lowercase())
        });
        for child in node.dirs.values_mut() {
            sort_node(child, files);
        }
    }
    sort_node(&mut node, files);
    node
}

fn count_tree_files(node: &DirNode) -> usize {
    node.files.len() + node.dirs.values().map(count_tree_files).sum::<usize>()
}

pub(super) fn flatten_tree(
    node: &DirNode,
    depth: usize,
    collapsed: &HashSet<PathBuf>,
    force_open: bool,
    rows: &mut Vec<TreeRow>,
) {
    for dir in node.dirs.values() {
        let open = force_open || !collapsed.contains(&dir.path);
        rows.push(TreeRow::Dir {
            path: dir.path.clone(),
            name: dir.name.clone(),
            depth,
            open,
            count: count_tree_files(dir),
        });
        if open {
            flatten_tree(dir, depth + 1, collapsed, force_open, rows);
        }
    }
    for &index in &node.files {
        rows.push(TreeRow::File { index, depth });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(root: &Path, rel: &str) -> FileEntry {
        let path = root.join(rel);
        FileEntry::from_path(&path, &root.join("result"))
    }

    #[test]
    fn directory_tree_nests_files_and_respects_collapse() {
        let root = PathBuf::from("/workspace");
        let files = vec![
            entry(&root, "a.mp4"),
            entry(&root, "clips/b.mp4"),
            entry(&root, "clips/nested/c.mp4"),
            entry(&root, "result/out.mp4"),
        ];
        let visible: Vec<usize> = (0..files.len()).collect();
        let tree = build_tree(&files, &visible, &root);
        let mut rows = Vec::new();
        let mut collapsed = HashSet::new();
        flatten_tree(&tree, 0, &collapsed, false, &mut rows);
        assert!(
            matches!(&rows[0], TreeRow::Dir { name, depth: 0, open: true, count: 2, .. } if name == "clips")
        );
        assert!(
            matches!(&rows[1], TreeRow::Dir { name, depth: 1, open: true, count: 1, .. } if name == "nested")
        );
        assert!(matches!(&rows[2], TreeRow::File { depth: 2, .. }));
        assert!(
            rows.iter()
                .any(|row| matches!(row, TreeRow::File { index: 0, depth: 0 }))
        );

        collapsed.insert(root.join("clips"));
        rows.clear();
        flatten_tree(&tree, 0, &collapsed, false, &mut rows);
        assert!(
            matches!(&rows[0], TreeRow::Dir { name, open: false, count: 2, .. } if name == "clips")
        );
        assert!(
            !rows.iter().any(
                |row| matches!(row, TreeRow::File { index, .. } if *index == 1 || *index == 2)
            ),
            "折叠后子目录里的文件不应显示"
        );

        rows.clear();
        flatten_tree(&tree, 0, &collapsed, true, &mut rows);
        assert!(
            rows.iter()
                .any(|row| matches!(row, TreeRow::File { index: 2, depth: 2 }))
        );
    }
}
