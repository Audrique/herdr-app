use super::git;
use crate::tests::TempTree;
use std::path::{Path, PathBuf};

pub(crate) struct GitFixture {
    _tree: TempTree,
    pub(crate) remote: PathBuf,
    pub(crate) cache: PathBuf,
}

impl GitFixture {
    pub(crate) fn new() -> Self {
        let tree = TempTree::new("git-dependency");
        let root = tree.path();
        let remote = root.join("remote");
        let cache = root.join("cache");
        std::fs::create_dir_all(&remote).expect("fixture directory");
        git(&remote, &["init", "--initial-branch=main"]);
        git(&remote, &["config", "user.name", "gpui-shell test"]);
        git(
            &remote,
            &["config", "user.email", "gpui-shell@example.invalid"],
        );
        Self {
            _tree: tree,
            remote,
            cache,
        }
    }

    pub(super) fn commit(&self, source: &str, message: &str) {
        self.write("index.js", source);
        self.commit_all(message);
    }

    pub(crate) fn write(&self, path: &str, source: &str) {
        let path = self.remote.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("dependency source parent");
        }
        std::fs::write(path, source).expect("dependency source");
    }

    pub(crate) fn commit_all(&self, message: &str) {
        git(&self.remote, &["add", "."]);
        git(&self.remote, &["commit", "-m", message]);
    }

    pub(super) fn head(&self) -> String {
        git(&self.remote, &["rev-parse", "HEAD"])
    }
}

pub(super) fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = git::run(
        "fixture",
        &arguments.join(" "),
        git::git_command().args(arguments).current_dir(directory),
    )
    .unwrap();
    String::from_utf8(output).unwrap().trim().to_owned()
}
