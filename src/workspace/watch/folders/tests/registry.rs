use super::*;

fn register(root: &Path) -> Worker {
    let folder = Folder::default();
    folder.startup.set(Ok(())).unwrap();
    let worker = Worker::new(root, &folder.startup);
    folders().insert(root.to_owned(), folder);
    worker
}

fn waiter(root: &Path) -> FolderWait {
    let Subscription::Waiting(wait) = subscribe(root).unwrap() else {
        panic!("expected a pending subscription")
    };
    wait
}

#[test]
fn stopping_a_worker_wakes_waiters_and_cannot_retire_a_replacement() {
    let scratch = crate::test_home();
    let root = scratch.path().canonicalize().unwrap();
    let retired = register(&root);
    let stale = waiter(&root);
    let worker = register(&root);
    assert!(stale.receiver.is_closed());
    let first = waiter(&root);
    let second = waiter(&root);
    assert!(!retired.deliver(HashSet::from([root.join("stale")])));
    drop(retired);
    assert!(first.receiver.is_empty());
    assert!(worker.deliver(HashSet::from([root.join("fresh")])));
    let batch = first.receiver.try_recv().unwrap();
    assert_eq!(&*batch, [root.join("fresh")]);
    assert!(Arc::ptr_eq(&batch, &second.receiver.try_recv().unwrap()));
    let mut watch = Box::pin(next_change(root.to_string_lossy().into_owned()));
    assert!(
        watch
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
            .is_pending()
    );
    drop(worker);
    assert_eq!(block_on(watch), Err("stopped watching".to_owned()));
    assert!(!folders().contains_key(&root));
}

#[test]
fn a_cancelled_last_waiter_releases_the_worker() {
    let scratch = crate::test_home();
    let root = scratch.path();
    for _ in 0..=MAX_FOLDERS {
        let worker = register(root);
        drop(waiter(root));
        assert_eq!(worker.owner.strong_count(), 0);
        assert!(!folders().contains_key(root));
    }
}

#[test]
fn reclaiming_idle_folders_protects_live_waiters() {
    let mut all = Registry::new();
    let mut workers = Vec::new();
    let mut live = Vec::new();
    for i in 0..MAX_FOLDERS {
        let path = PathBuf::from(i.to_string());
        let mut folder = Folder::default();
        workers.push(Arc::downgrade(&folder.startup));
        let (tx, rx) = async_channel::bounded(1);
        match i % 3 {
            0 => folder.waiters.push(tx),
            1 => {
                folder.waiters.push(tx);
                live.push(rx);
            }
            _ => {
                folder.pending.insert("waiting".into());
            }
        }
        all.insert(path, folder);
    }
    reclaim_idle(&mut all);
    assert_eq!(all.len(), live.len());
    for (i, worker) in workers.iter().enumerate() {
        assert_eq!(worker.strong_count() > 0, i % 3 == 1);
    }
    drop(live);
    reclaim_idle(&mut all);
    assert!(all.is_empty());
}

#[test]
fn buffered_changes_use_the_same_budget_as_a_single_batch() {
    let scratch = crate::test_home();
    let root = scratch.path().canonicalize().unwrap();
    let worker = register(&root);
    for i in 0..=MAX_PENDING {
        assert!(worker.deliver(HashSet::from([root.join(format!("file-{i}"))])));
    }
    assert_eq!(
        block_on(next_change(root.to_string_lossy().into_owned())).unwrap(),
        [root.to_string_lossy().into_owned()]
    );
}

#[test]
fn only_distinct_changes_consume_the_batch_budget() {
    let root = Path::new("/project");
    let mut paths = HashSet::new();
    add_pending(
        &mut paths,
        root,
        (0..MAX_PENDING).map(|i| root.join(i.to_string())),
    );
    add_pending(&mut paths, root, [root.join("0")]);
    assert_eq!(paths.len(), MAX_PENDING);
    paths.clear();
    add_pending(
        &mut paths,
        root,
        [root.join("old"), root.into(), root.join("later")],
    );
    assert_eq!(paths, HashSet::from([root.to_owned()]));
}
