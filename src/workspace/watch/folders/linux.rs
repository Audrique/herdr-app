//! Linux needs one inotify watch per directory. Ask Git to prune ignored
//! trees and include worktree metadata, even when it lives outside the root.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MAX_DIRECTORIES: usize = 4096;

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = herdr_shell::capture_host_output(
        Command::new("git").arg("-C").arg(root).args(args),
        Duration::from_secs(5),
    )
    .ok()?;
    output.status.success().then_some(output.stdout)
}

fn ignored_directories(root: &Path) -> HashSet<PathBuf> {
    let paths = git(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    )
    .unwrap_or_default();
    paths
        .split_inclusive(|b| *b == 0)
        .filter_map(|path| path.strip_suffix(&[0]))
        .filter(|p| p.ends_with(b"/"))
        .map(|p| root.join(path_from_bytes(p)))
        .collect()
}

fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

pub(super) fn watch_directories(root: &Path) -> Result<HashSet<PathBuf>, String> {
    let metadata = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ],
    )
    .unwrap_or_default();
    let git_roots: HashSet<_> = metadata
        .split_inclusive(|b| *b == b'\n')
        .filter_map(|path| path.strip_suffix(b"\n"))
        .filter(|path| !path.is_empty())
        .map(path_from_bytes)
        .collect();
    let ignored = if git_roots.is_empty() {
        HashSet::new()
    } else {
        ignored_directories(root)
    };
    let mut paths = HashSet::from([root.to_owned()]);
    let mut todo = vec![root.to_path_buf()];
    for dir in &git_roots {
        if paths.insert(dir.clone()) {
            todo.push(dir.clone());
        }
    }
    while let Some(dir) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) || ignored.contains(&entry.path()) {
                continue;
            }
            // Git's object database can dwarf the working tree. HEAD/index and refs
            // still invalidate git panels; objects themselves cannot change status.
            if (git_roots.contains(&dir) || dir.file_name().is_some_and(|n| n == ".git"))
                && entry.file_name() != "refs"
                && entry.file_name() != "info"
            {
                continue;
            }
            if paths.insert(entry.path()) {
                if paths.len() > MAX_DIRECTORIES {
                    return Err(format!(
                        "{} exceeds {MAX_DIRECTORIES} watch directories; live folder updates unavailable, use periodic refresh",
                        root.display()
                    ));
                }
                todo.push(entry.path());
            }
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::super::tests::test_repo;
    use super::*;
    #[test]
    fn git_ignored_directories_are_pruned_but_tracked_files_and_refs_stay_watched() {
        let (_scratch, root) = test_repo();
        std::fs::create_dir_all(root.join("target/deep")).unwrap();
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::create_dir_all(root.join("tracked")).unwrap();
        std::fs::write(root.join("tracked/keep"), "tracked").unwrap();
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["add", "tracked/keep"])
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(root.join(".gitignore"), "target/\ntracked/\n").unwrap();
        let paths = watch_directories(&root).unwrap();
        assert!(!paths.contains(&root.join("target")));
        assert!(paths.contains(&root.join("src/nested")));
        assert!(paths.contains(&root.join("tracked")));
        assert!(paths.contains(&root.join(".git/refs/heads")));
        assert!(!paths.contains(&root.join(".git/objects")));
        assert!(paths.contains(&root.join(".git/info")));
        // Starting directly in an ignored folder still watches what was requested.
        assert!(
            watch_directories(&root.join("target"))
                .unwrap()
                .contains(&root.join("target/deep"))
        );
    }

    #[test]
    fn separate_git_metadata_is_watched_without_its_object_tree() {
        let (_scratch, root) = test_repo();
        let git = root.with_extension("metadata");
        assert!(
            std::process::Command::new("git")
                .arg("init")
                .arg("-q")
                .arg("--separate-git-dir")
                .arg(&git)
                .arg(&root)
                .status()
                .unwrap()
                .success()
        );
        let paths = watch_directories(&root).unwrap();
        assert!(paths.contains(&git));
        assert!(paths.contains(&git.join("refs/heads")));
        assert!(!paths.contains(&git.join("objects")));
    }

    #[test]
    fn oversized_trees_reject_instead_of_silently_missing_nested_changes() {
        let scratch = crate::test_home();
        let root = scratch.path();
        for i in 0..MAX_DIRECTORIES {
            std::fs::create_dir_all(root.join(i.to_string())).unwrap();
        }
        assert!(
            watch_directories(root)
                .unwrap_err()
                .contains("live folder updates unavailable")
        );
    }

    #[test]
    fn exact_cap_counts_each_git_directory_once() {
        let (_scratch, root) = test_repo();
        let count = watch_directories(&root).unwrap().len();
        for i in count..MAX_DIRECTORIES {
            std::fs::create_dir(root.join(format!("dir-{i}"))).unwrap();
        }
        assert_eq!(watch_directories(&root).unwrap().len(), MAX_DIRECTORIES);
    }
}
