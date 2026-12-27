use super::*;
mod registry;

pub(super) fn test_repo() -> (tempfile::TempDir, PathBuf) {
    let scratch = crate::test_home();
    let root = scratch.path().join("repo");
    assert!(
        std::process::Command::new("git")
            .arg("init")
            .arg("-q")
            .arg(&root)
            .status()
            .unwrap()
            .success()
    );
    (scratch, root.canonicalize().unwrap())
}

// Backends may invalidate a parent rather than name every changed child.
fn invalidates(changes: &[String], path: &Path) -> bool {
    changes.iter().any(|changed| path.starts_with(changed))
}

fn install_watch(root: &Path) {
    let startup = folders()
        .entry(root.to_owned())
        .or_default()
        .startup
        .clone();
    startup
        .get_or_init(|| Worker::new(root, &startup).start())
        .as_ref()
        .unwrap();
}

fn wait_for_change(root: &Path, path: &Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let changes =
            block_on_until(next_change(root.to_string_lossy().into_owned()), deadline).unwrap();
        if invalidates(&changes, path) {
            return;
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn new_directories_and_changed_ignore_rules_update_live_watches() {
    let (_scratch, root) = test_repo();
    std::fs::create_dir_all(root.join("target/deep")).unwrap();
    std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
    install_watch(&root);
    std::fs::create_dir_all(root.join("fresh/nested")).unwrap();
    wait_for_change(&root, &root.join("fresh/nested"));
    std::fs::write(root.join("fresh/nested/file"), "one").unwrap();
    wait_for_change(&root, &root.join("fresh/nested/file"));

    // A write to a watched file marks the end of the batch containing the
    // ignored write. Check the actual paths instead of relying on a delay.
    std::fs::write(root.join("target/deep/ignored"), "ignored").unwrap();
    let marker = root.join("marker");
    std::fs::write(&marker, "ready").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let changes =
            block_on_until(next_change(root.to_string_lossy().into_owned()), deadline).unwrap();
        assert!(
            !changes
                .iter()
                .any(|path| Path::new(path).starts_with(root.join("target")))
        );
        if invalidates(&changes, &marker) {
            break;
        }
    }
    std::fs::write(root.join(".gitignore"), "").unwrap();
    wait_for_change(&root, &root.join(".gitignore"));
    std::fs::write(root.join("target/deep/now-visible"), "yes").unwrap();
    wait_for_change(&root, &root.join("target/deep/now-visible"));
    folders().remove(&root);
}

#[test]
fn cancelled_waits_release_quiet_folders_without_stopping_other_callers() {
    use std::task::{Context, Waker};
    let (_scratch, root) = test_repo();
    let path = root.to_string_lossy().into_owned();
    let mut first = Box::pin(next_change(path.clone()));
    let mut second = Box::pin(next_change(path.clone()));
    let mut context = Context::from_waker(Waker::noop());
    assert!(first.as_mut().poll(&mut context).is_pending());
    assert!(second.as_mut().poll(&mut context).is_pending());
    drop(first);
    assert_eq!(folders().get(&root).unwrap().waiters.len(), 1);
    std::fs::write(root.join("changed"), "yes").unwrap();
    assert!(invalidates(
        &block_on(second).unwrap(),
        &root.join("changed")
    ));
    folders().remove(&root);
}

#[test]
fn renamed_directory_and_descendants_keep_reporting_changes() {
    check_replaced_directory(true);
}

#[test]
fn replaced_directory_and_descendants_keep_reporting_changes() {
    check_replaced_directory(false);
}

fn check_replaced_directory(rename: bool) {
    let (_scratch, root) = test_repo();
    std::fs::create_dir_all(root.join("sub/deep")).unwrap();
    install_watch(&root);
    // The old paths survive in the selected set, but now name new inodes.
    if rename {
        std::fs::rename(root.join("sub"), root.join("moved")).unwrap();
    } else {
        std::fs::remove_dir_all(root.join("sub")).unwrap();
    }
    std::fs::create_dir_all(root.join("sub/deep")).unwrap();
    wait_for_change(&root, &root.join("sub"));
    std::fs::write(root.join("sub/deep/after"), "yes").unwrap();
    wait_for_change(&root, &root.join("sub/deep/after"));
    if rename {
        std::fs::write(root.join("moved/deep/after"), "yes").unwrap();
        wait_for_change(&root, &root.join("moved/deep/after"));
    }
    folders().remove(&root);
}

/// Drives a future to its end on this thread (the tests have no executor).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    block_on_until(
        f,
        std::time::Instant::now() + std::time::Duration::from_secs(10),
    )
}

fn block_on_until<F: std::future::Future>(f: F, deadline: std::time::Instant) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(std::sync::Arc::new(Unpark(std::thread::current())));
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(v) => return v,
            Poll::Pending => {
                assert!(
                    std::time::Instant::now() < deadline,
                    "timed out waiting for a folder invalidation"
                );
                std::thread::park_timeout(std::time::Duration::from_millis(10));
            }
        }
    }
}

#[test]
fn a_watched_folder_reports_changes_and_misses_none_between_waits() {
    let (_scratch, dir) = test_repo();
    let mut first = Box::pin(next_change(dir.to_string_lossy().into_owned()));
    assert!(
        first
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
            .is_pending()
    );
    std::fs::write(dir.join("a.md"), "one").unwrap();
    let changes = block_on(first).unwrap();
    if !invalidates(&changes, &dir.join("a.md")) {
        wait_for_change(&dir, &dir.join("a.md"));
    }
    // No waiter exists during this write. Wait for its actual delivery,
    // not a fixed sleep or an unrelated leftover batch from the first save.
    std::fs::write(dir.join("b.md"), "two").unwrap();
    wait_for_change(&dir, &dir.join("b.md"));
    folders().remove(&dir);
}
