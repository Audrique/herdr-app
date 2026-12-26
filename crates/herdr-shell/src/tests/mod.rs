//! In-crate tests can inspect private script values, snapshots and host state.

use std::path::{Path, PathBuf};

mod benchmark;
mod dock;
mod fs;
mod host_api;
mod http_request;
mod network;
pub(crate) mod network_fixture;
mod process;
mod reload_tasks;
mod render;
mod snapshot;
mod standard_runtime;
mod structure;
mod template;

pub(crate) struct TempTree(tempfile::TempDir);

impl TempTree {
    pub(crate) fn new(label: &str) -> Self {
        let scratch = std::env::var_os("HERDR_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if cfg!(target_os = "linux") {
                    PathBuf::from("/var/tmp")
                } else {
                    std::env::temp_dir()
                }
            });
        let directory = tempfile::Builder::new()
            .prefix(&format!("herdr-shell-{label}-"))
            .tempdir_in(&scratch)
            .unwrap_or_else(|error| {
                panic!(
                    "cannot create test tree under {}: {error}",
                    scratch.display()
                )
            });
        Self(directory)
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    pub(crate) fn write(&self, name: impl AsRef<Path>, content: impl AsRef<[u8]>) {
        let path = self.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

#[test]
fn same_label_fixtures_own_distinct_directories() {
    let first = TempTree::new("source");
    let second = TempTree::new("source");
    first.write("lib/main.js", "first");
    second.write("lib/main.js", "second");
    let retired = first.path().to_owned();
    drop(first);
    assert!(!retired.exists());
    assert_eq!(
        std::fs::read_to_string(second.path().join("lib/main.js")).unwrap(),
        "second"
    );
}
