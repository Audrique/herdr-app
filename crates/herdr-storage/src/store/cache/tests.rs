use super::*;
use crate::store::{MAX_STORE_BYTES, MAX_STORE_KEYS, MAX_STORE_VALUE_BYTES};

fn store() -> Cache<usize> {
    let temp = tempfile::tempdir().unwrap();
    // In-memory queue tests never execute the writes.
    Cache::open(temp.path().join("store.json"))
}

#[test]
fn each_flush_waits_for_its_revision_and_newer_mutations_coalesce() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("store.json");
    let mut store = Cache::open(path.clone());
    assert!(store.flush().unwrap().is_none());
    store.set("key".into(), Json::from(1)).unwrap();
    let first = store.begin_write().unwrap();
    store.flush().unwrap().unwrap()(1);
    store.set("key".into(), Json::from(2)).unwrap();
    store.flush().unwrap().unwrap()(2);
    store.set("key".into(), Json::from(3)).unwrap();
    store.flush().unwrap().unwrap()(3);
    assert!(store.begin_write().is_none());
    assert_eq!(store.finish_write(first.persist()), (vec![1], Ok(())));
    assert_eq!(load(&path).unwrap().unwrap()["key"], 1);
    let next = store.begin_write().unwrap();
    let completed = next.persist();
    assert!(store.begin_write().is_none());
    assert_eq!(load(&path).unwrap().unwrap()["key"], 3);
    assert_eq!(store.finish_write(completed), (vec![2, 3], Ok(())));
    assert!(store.begin_write().is_none());
    assert!(store.flush().unwrap().is_none());
}

#[test]
fn a_failed_write_parks_until_a_new_mutation_or_explicit_flush() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("store.json");
    let mut store = Cache::open(path.clone());
    std::fs::create_dir(&path).unwrap();
    store.set("key".into(), Json::from(1)).unwrap();
    for waiter in [1, 2] {
        store.flush().unwrap().unwrap()(waiter);
        let write = store.begin_write().unwrap();
        let (waiting, outcome) = store.finish_write(write.persist());
        assert_eq!(waiting, [waiter]);
        assert!(outcome.is_err());
        assert!(store.begin_write().is_none());
    }
    std::fs::remove_dir(&path).unwrap();
    store.clear().unwrap();
    let last = store.begin_write().unwrap();
    assert_eq!(store.finish_write(last.persist()), (vec![], Ok(())));
    assert_eq!(std::fs::read(path).unwrap(), b"{}");
}

#[test]
fn an_abandoned_write_allows_another_attempt() {
    let mut store = store();
    store.set("color".into(), Json::from("ochre")).unwrap();
    let write = store.begin_write().unwrap();
    assert!(store.begin_write().is_none());
    drop(write);
    assert!(store.begin_write().is_some());
}

#[test]
fn matching_revision_numbers_do_not_authorize_another_caches_completion() {
    let temp = tempfile::tempdir().unwrap();
    let create = |file: &str| {
        let mut cache = Cache::<usize>::open(temp.path().join(file));
        cache.set("key".into(), file.into()).unwrap();
        cache.flush().unwrap().unwrap()(1);
        cache
    };
    let mut left = create("left");
    let mut right = create("right");
    let pending = right.begin_write().unwrap();
    let other = left.begin_write().unwrap().persist();
    let (waiting, outcome) = right.finish_write(other);
    assert!(waiting.is_empty() && outcome.is_err());
    assert_eq!(right.finish_write(pending.persist()), (vec![1], Ok(())));
    assert!(left.begin_write().is_some());
}

#[test]
fn invalid_files_stay_read_only_until_reopened() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("store.json");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_STORE_BYTES + 1)
        .unwrap();
    let mut store = Cache::<()>::open(path.clone());
    assert!(store.values().unwrap_err().contains("limit"));
    std::fs::write(&path, "{}").unwrap();
    assert!(store.set("key".into(), Json::Null).is_err());
    assert!(store.begin_write().is_none());
    assert!(Cache::<()>::open(path).values().unwrap().is_empty());
}

#[test]
fn key_limits_apply_to_imported_and_edited_values() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("store.json");
    let mut many: Values = (0..=MAX_STORE_KEYS)
        .map(|id| (id.to_string(), Json::Bool(true)))
        .collect();
    std::fs::write(&path, serde_json::to_vec(&many).unwrap()).unwrap();
    assert!(
        Cache::<()>::open(path.clone())
            .values()
            .unwrap_err()
            .contains("key limit")
    );
    many.shift_remove("0");
    std::fs::write(&path, serde_json::to_vec(&many).unwrap()).unwrap();
    let mut store = Cache::<()>::open(path);
    let error = store.set("new".into(), Json::Null).unwrap_err();
    assert!(error.contains("key limit"), "{error}");
    assert_eq!(store.values().unwrap(), &many);
    assert!(store.begin_write().is_none());
}

#[test]
fn failed_replacement_keeps_the_old_value_and_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("store.json");
    let oversized = Json::String("x".repeat(MAX_STORE_VALUE_BYTES + 1));
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"key":oversized})).unwrap(),
    )
    .unwrap();
    assert!(
        Cache::<()>::open(path)
            .values()
            .unwrap_err()
            .contains("per-value limit")
    );
    let mut store = store();
    store.set("key".into(), Json::from("old")).unwrap();
    assert!(store.set("key".into(), oversized).is_err());
    assert_eq!(store.values().unwrap()["key"], "old");
    let write = store.begin_write().unwrap();
    assert_eq!(*write.revision, 1);
    assert_eq!(*write.stage.body, encode(store.values().unwrap()).unwrap());
}

#[test]
fn flush_waiters_have_a_limit() {
    let mut store = store();
    store.set("key".into(), Json::Null).unwrap();
    for i in 0..MAX_FLUSH_WAITERS {
        store.flush().unwrap().unwrap()(i);
    }
    assert!(
        store
            .flush()
            .is_err_and(|e| e.contains("pending-waiter limit"))
    );
}
