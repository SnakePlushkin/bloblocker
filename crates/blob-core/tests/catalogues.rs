//! Storage protocol, migration and recovery correctness for catalogue lockers.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use blob_format::NamespaceConfig;
use bytes::Bytes;
use std::{
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use tokio::sync::Notify;

const MASTER: [u8; 32] = [84; 32];
#[derive(Default)]
struct Store {
    inner: Memory,
    omit: AtomicBool,
    age: AtomicBool,
    fail: AtomicUsize,
    pause: AtomicBool,
    pause_read: AtomicBool,
    entered: Notify,
    release: Notify,
}
#[async_trait]
impl Backend for Store {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let result = self.inner.get(key).await?;
        if key.contains("/c/r/") && self.pause_read.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        Ok(result)
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        self.inner.get_range(key, range).await
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        let stage = self.fail.load(Ordering::SeqCst);
        if (stage == 1 && key.contains("/c/h/"))
            || (stage == 2 && key.contains("/c/r/") && matches!(mode, PutMode::IfMatch(_)))
            || (stage == 4 && key == "index/namespaces")
        {
            self.fail.store(0, Ordering::SeqCst);
            return Err(blob_backend::Error::Unavailable);
        }
        let result = self.inner.put(key, bytes, mode).await?;
        if stage == 3 && key.contains("/c/r/") {
            self.fail.store(0, Ordering::SeqCst);
            return Err(blob_backend::Error::Unavailable);
        }
        if key.contains("/o/") && self.pause.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        Ok(result)
    }
    async fn delete(&self, key: &str) -> blob_backend::Result<()> {
        self.inner.delete(key).await
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> blob_backend::Result<ListPage> {
        if self.omit.load(Ordering::SeqCst) {
            return Ok(ListPage {
                entries: vec![],
                next: None,
            });
        }
        let mut page = self.inner.list(prefix, cursor).await?;
        if self.age.load(Ordering::SeqCst) {
            for entry in &mut page.entries {
                entry.modified = 0;
            }
        }
        Ok(page)
    }
    fn describe(&self) -> BackendInfo {
        self.inner.describe()
    }
}
async fn init(store: Arc<Store>) -> Engine {
    Engine::init(store, &MASTER, Path::new(":memory:"))
        .await
        .unwrap()
}
async fn put(engine: &Engine, name: &str, text: &[u8]) {
    engine
        .put("projects", name, text, PutOptions::default(), "test")
        .await
        .unwrap();
}
async fn keys(store: &Store, needle: &str) -> Vec<String> {
    blob_backend::all(&store.inner, "")
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.key.contains(needle))
        .map(|e| e.key)
        .collect()
}
#[tokio::test]
async fn listing_is_complete_without_backend_list_and_missing_heads_fail() {
    let store = Arc::new(Store::default());
    let engine = init(store.clone()).await;
    put(&engine, "one", b"first").await;
    put(&engine, "two", b"second").await;
    store.omit.store(true, Ordering::SeqCst);
    assert_eq!(engine.list("projects", false).await.unwrap().len(), 2);
    let head = keys(&store, "/c/h/").await.pop().unwrap();
    store.inner.delete(&head).await.unwrap();
    assert_eq!(
        engine.list("projects", false).await.err().unwrap().code,
        "integrity_error"
    );
}
#[tokio::test]
async fn failed_publications_and_lost_replies_have_one_commit_point() {
    let store = Arc::new(Store::default());
    let engine = init(store.clone()).await;
    put(&engine, "note", b"first").await;
    for stage in [1, 2] {
        store.fail.store(stage, Ordering::SeqCst);
        assert!(
            engine
                .put(
                    "projects",
                    "note",
                    b"unfinished",
                    PutOptions::default(),
                    "test"
                )
                .await
                .is_err()
        );
        let read = engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap();
        assert_eq!(read.content, b"first");
        assert_eq!(read.entry.version, 1);
    }
    store.fail.store(3, Ordering::SeqCst);
    assert!(
        engine
            .put(
                "projects",
                "note",
                b"committed",
                PutOptions {
                    if_version: Some(1),
                    ..Default::default()
                },
                "test"
            )
            .await
            .is_err()
    );
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"committed"
    );
    assert_eq!(
        engine
            .put(
                "projects",
                "note",
                b"duplicate",
                PutOptions {
                    if_version: Some(1),
                    ..Default::default()
                },
                "test"
            )
            .await
            .err()
            .unwrap()
            .code,
        "conflict"
    );
}
#[tokio::test]
async fn concurrent_objects_and_expected_version_writers_preserve_all_commits() {
    let store = Arc::new(Store::default());
    let engine = Arc::new(init(store).await);
    let mut tasks = Vec::new();
    for id in 0..32 {
        let engine = engine.clone();
        tasks.push(tokio::spawn(async move {
            put(&engine, &format!("note-{id}"), b"saved").await;
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(engine.list("projects", false).await.unwrap().len(), 32);
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let engine = engine.clone();
        tasks.push(tokio::spawn(async move {
            engine
                .put(
                    "projects",
                    "note-0",
                    b"next",
                    PutOptions {
                        if_version: Some(1),
                        ..Default::default()
                    },
                    "test",
                )
                .await
        }));
    }
    let mut won = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => won += 1,
            Err(e) => assert_eq!(e.code, "conflict"),
        }
    }
    assert_eq!(won, 1);
}
#[tokio::test]
async fn gc_barrier_prevents_a_paused_writer_publishing_deleted_uploads() {
    let store = Arc::new(Store::default());
    let engine = Arc::new(init(store.clone()).await);
    put(&engine, "note", b"first").await;
    store.age.store(true, Ordering::SeqCst);
    store.pause.store(true, Ordering::SeqCst);
    let writer = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .put(
                    "projects",
                    "note",
                    b"after barrier",
                    PutOptions {
                        if_version: Some(1),
                        ..Default::default()
                    },
                    "test",
                )
                .await
        })
    };
    store.entered.notified().await;
    let gc = engine.gc().await.unwrap();
    assert!(gc["pruned"].as_u64().unwrap() > 0);
    store.release.notify_one();
    let saved = writer.await.unwrap().unwrap();
    assert_eq!(saved.entry.version, 2);
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"after barrier"
    );
    engine.gc().await.unwrap();
    let mut old = ObjectRef::named("projects", "note");
    old.version = Some(1);
    assert_eq!(
        engine.get(&old, false, None).await.unwrap().content,
        b"first"
    );
}
#[tokio::test]
async fn policy_changes_conflict_with_pending_writes_and_gc_preserves_append_only() {
    let store = Arc::new(Store::default());
    let engine = Arc::new(init(store.clone()).await);
    put(&engine, "note", b"first").await;
    store.pause.store(true, Ordering::SeqCst);
    let writer = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .put(
                    "projects",
                    "note",
                    b"expires",
                    PutOptions {
                        ttl: Some("1d".into()),
                        ..Default::default()
                    },
                    "test",
                )
                .await
        })
    };
    store.entered.notified().await;
    engine
        .configure(
            "projects",
            NamespaceConfig {
                append_only: true,
                max_versions: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    store.release.notify_one();
    assert_eq!(writer.await.unwrap().err().unwrap().code, "forbidden");
    store.age.store(true, Ordering::SeqCst);
    engine.gc().await.unwrap();
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"first"
    );
    assert_eq!(
        engine
            .put("projects", "note", b"next", PutOptions::default(), "test")
            .await
            .err()
            .unwrap()
            .code,
        "retention_limit"
    );
}
#[tokio::test]
async fn index_and_catalogue_floors_survive_restart_and_shared_sqlite() {
    let store = Arc::new(Store::default());
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache.db");
    let engine = Engine::init(store.clone(), &MASTER, &cache).await.unwrap();
    let old_index = store
        .inner
        .get("index/namespaces")
        .await
        .unwrap()
        .unwrap()
        .0;
    engine
        .put(
            "projects/new",
            "note",
            b"saved",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    let fresh_index = store
        .inner
        .get("index/namespaces")
        .await
        .unwrap()
        .unwrap()
        .0;
    store
        .inner
        .put("index/namespaces", old_index, PutMode::Overwrite)
        .await
        .unwrap();
    let second = Engine::open(store.clone(), &MASTER, &cache).await.unwrap();
    assert_eq!(
        second.namespaces().await.err().unwrap().code,
        "rollback_detected"
    );
    store
        .inner
        .put("index/namespaces", fresh_index, PutMode::Overwrite)
        .await
        .unwrap();
    put(&engine, "note", b"first").await;
    let account = blob_crypto::Account::new(&MASTER);
    let ns = account.ns_id("projects");
    let root = keys(&store, &format!("ns/{}/c/r/", blob_crypto::b32(&ns)))
        .await
        .pop()
        .unwrap();
    let old = store.inner.get(&root).await.unwrap().unwrap().0;
    put(&second, "note", b"second").await;
    store
        .inner
        .put(&root, old, PutMode::Overwrite)
        .await
        .unwrap();
    assert_eq!(
        engine.list("projects", false).await.err().unwrap().code,
        "rollback_detected"
    );
}
#[tokio::test]
async fn recovery_requires_explicit_trust_and_checkpoint_rejects_older_snapshot() {
    let store = Arc::new(Store::default());
    let engine = init(store.clone()).await;
    put(&engine, "note", b"first").await;
    let account = blob_crypto::Account::new(&MASTER);
    let ns = account.ns_id("projects");
    let root = keys(&store, &format!("ns/{}/c/r/", blob_crypto::b32(&ns)))
        .await
        .pop()
        .unwrap();
    let old = store.inner.get(&root).await.unwrap().unwrap().0;
    put(&engine, "note", b"second").await;
    let latest = store.inner.get(&root).await.unwrap().unwrap().0;
    let checkpoint = engine.export_checkpoint().await.unwrap();
    let recovered = Engine::open(store.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert!(!recovered.storage_trusted().unwrap());
    assert_eq!(
        recovered
            .put("projects", "note", b"no", PutOptions::default(), "test")
            .await
            .err()
            .unwrap()
            .code,
        "freshness_unverified"
    );
    assert_eq!(
        recovered.gc().await.err().unwrap().code,
        "freshness_unverified"
    );
    store
        .inner
        .put(&root, old, PutMode::Overwrite)
        .await
        .unwrap();
    assert_eq!(
        recovered
            .import_checkpoint(&checkpoint)
            .await
            .err()
            .unwrap()
            .code,
        "rollback_detected"
    );
    assert!(!recovered.storage_trusted().unwrap());
    store
        .inner
        .put(&root, latest, PutMode::Overwrite)
        .await
        .unwrap();
    recovered.import_checkpoint(&checkpoint).await.unwrap();
    assert!(recovered.storage_trusted().unwrap());
    put(&recovered, "note", b"third").await;
}
#[tokio::test]
async fn migration_preserves_payloads_and_old_clients_reject_new_index() {
    let store = Arc::new(Store::default());
    let engine = Engine::init_legacy(store.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    put(&engine, "note", b"first").await;
    put(&engine, "note", b"second").await;
    let mut payloads = Vec::new();
    for key in keys(&store, "/o/").await {
        payloads.push((key.clone(), store.inner.get(&key).await.unwrap().unwrap().0));
    }
    engine.migrate_catalogues().await.unwrap();
    engine.migrate_catalogues().await.unwrap();
    assert_eq!(engine.storage_format().await.unwrap(), 2);
    for (key, bytes) in payloads {
        assert_eq!(store.inner.get(&key).await.unwrap().unwrap().0, bytes);
    }
    let account = blob_crypto::Account::new(&MASTER);
    let bytes = store
        .inner
        .get("index/namespaces")
        .await
        .unwrap()
        .unwrap()
        .0;
    assert!(
        blob_format::read_record::<blob_format::Index>(
            4,
            &engine.locker_id,
            &account.index,
            &bytes
        )
        .is_err()
    );
    let mut old = ObjectRef::named("projects", "note");
    old.version = Some(1);
    assert_eq!(
        engine.get(&old, false, None).await.unwrap().content,
        b"first"
    );
}
#[tokio::test]
async fn migration_rejects_missing_locally_observed_members() {
    let store = Arc::new(Store::default());
    let engine = Engine::init_legacy(store.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    put(&engine, "note", b"saved").await;
    store.omit.store(true, Ordering::SeqCst);
    assert_eq!(
        engine.migrate_catalogues().await.err().unwrap().code,
        "integrity_error"
    );
    assert_eq!(engine.storage_format().await.unwrap(), 1);
    store.omit.store(false, Ordering::SeqCst);
    engine.migrate_catalogues().await.unwrap();
}

#[tokio::test]
async fn restore_rechecks_append_only_policy_after_a_root_conflict() {
    let store = Arc::new(Store::default());
    let engine = Arc::new(init(store.clone()).await);
    put(&engine, "note", b"first").await;
    put(&engine, "note", b"second").await;
    store.pause.store(true, Ordering::SeqCst);
    let writer = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .restore(&ObjectRef::named("projects", "note"), 1, "test")
                .await
        })
    };
    store.entered.notified().await;
    engine
        .configure(
            "projects",
            NamespaceConfig {
                append_only: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    store.release.notify_one();
    assert_eq!(writer.await.unwrap().err().unwrap().code, "forbidden");
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"second"
    );
}

#[tokio::test]
async fn range_batch_restore_and_delete_use_catalogue_heads() {
    let store = Arc::new(Store::default());
    let engine = init(store).await;
    put(&engine, "note", b"first").await;
    put(&engine, "note", b"second").await;
    let r = ObjectRef::named("projects", "note");
    assert_eq!(
        engine.get(&r, false, Some(1..4)).await.unwrap().content,
        b"eco"
    );
    let refs = vec![
        r.clone(),
        ObjectRef {
            version: Some(1),
            ..r.clone()
        },
        ObjectRef::named("projects", "missing"),
        r.clone(),
    ];
    let batch = engine.stat_many(&refs, false).await.unwrap();
    assert_eq!(batch.len(), 4);
    assert!(batch[0].is_ok());
    assert!(batch[1].is_ok());
    assert_eq!(batch[2].as_ref().err().unwrap().code, "not_found");
    assert!(batch[3].is_ok());
    engine.restore(&r, 1, "test").await.unwrap();
    assert_eq!(engine.get(&r, false, None).await.unwrap().content, b"first");
    engine.delete(&r, "test").await.unwrap();
    assert!(engine.list("projects", false).await.unwrap().is_empty());
    engine.restore(&r, 2, "test").await.unwrap();
    assert_eq!(
        engine.get(&r, false, None).await.unwrap().content,
        b"second"
    );
}
#[tokio::test]
async fn delayed_catalogue_reply_reloads_after_another_engine_advances_shared_floor() {
    let store = Arc::new(Store::default());
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache.db");
    let a = Arc::new(Engine::init(store.clone(), &MASTER, &cache).await.unwrap());
    let b = Engine::open(store.clone(), &MASTER, &cache).await.unwrap();
    put(&a, "note", b"first").await;
    store.pause_read.store(true, Ordering::SeqCst);
    let read = {
        let a = a.clone();
        tokio::spawn(async move { a.list("projects", false).await })
    };
    store.entered.notified().await;
    put(&b, "note", b"second").await;
    store.release.notify_one();
    assert_eq!(read.await.unwrap().unwrap()[0].1.current.version, 2);
}
#[tokio::test]
async fn checkpoint_export_retries_when_namespace_membership_changes() {
    let store = Arc::new(Store::default());
    let engine = Arc::new(init(store.clone()).await);
    store.pause_read.store(true, Ordering::SeqCst);
    let export = {
        let engine = engine.clone();
        tokio::spawn(async move { engine.export_checkpoint().await })
    };
    store.entered.notified().await;
    engine
        .configure("projects/new", NamespaceConfig::default())
        .await
        .unwrap();
    let ns = blob_crypto::Account::new(&MASTER).ns_id("projects/new");
    let root = keys(&store, &format!("ns/{}/c/r/", blob_crypto::b32(&ns)))
        .await
        .pop()
        .unwrap();
    let old = store.inner.get(&root).await.unwrap().unwrap().0;
    engine
        .put(
            "projects/new",
            "note",
            b"saved",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    store.release.notify_one();
    let checkpoint = export.await.unwrap().unwrap();
    let recovered = Engine::open(store.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    store
        .inner
        .put(&root, old, PutMode::Overwrite)
        .await
        .unwrap();
    assert_eq!(
        recovered
            .import_checkpoint(&checkpoint)
            .await
            .err()
            .unwrap()
            .code,
        "rollback_detected"
    );
}
#[tokio::test]
async fn same_revision_requires_the_same_record_and_explicit_backup_acceptance_is_scoped() {
    let store = Arc::new(Store::default());
    let engine = init(store.clone()).await;
    let account = blob_crypto::Account::new(&MASTER);
    let (bytes, tag) = store.inner.get("index/namespaces").await.unwrap().unwrap();
    let index: blob_format::Index =
        blob_format::read_record(6, &engine.locker_id, &account.index, &bytes).unwrap();
    engine.namespaces().await.unwrap();
    let replacement = blob_format::record(
        6,
        &engine.locker_id,
        &account.index,
        &index,
        &mut blob_crypto::OsEntropy,
    )
    .unwrap();
    store
        .inner
        .put(
            "index/namespaces",
            replacement.into(),
            PutMode::IfMatch(tag),
        )
        .await
        .unwrap();
    assert_eq!(
        engine.namespaces().await.err().unwrap().code,
        "rollback_detected"
    );
    engine.accept_storage_backup().await.unwrap();
    assert!(!engine.storage_trusted().unwrap());
    engine.trust_storage().await.unwrap();
    put(&engine, "note", b"accepted backup").await;
    let other = init(Arc::new(Store::default())).await;
    assert_eq!(
        other
            .import_checkpoint(&engine.export_checkpoint().await.unwrap())
            .await
            .err()
            .unwrap()
            .code,
        "integrity_error"
    );
}

#[tokio::test]
async fn backup_acceptance_retains_incomplete_namespace_creation_receipts() {
    let store = Arc::new(Store::default());
    let cache = tempfile::tempdir().unwrap();
    let cache_path = cache.path().join("cache.db");
    let engine = Engine::init(store.clone(), &MASTER, &cache_path)
        .await
        .unwrap();
    store.fail.store(4, Ordering::SeqCst);
    assert!(
        engine
            .put(
                "projects/interrupted",
                "note",
                b"unfinished",
                PutOptions::default(),
                "test"
            )
            .await
            .is_err()
    );
    assert!(
        !engine
            .namespace_names()
            .await
            .unwrap()
            .contains(&"projects/interrupted".to_owned())
    );
    drop(engine);
    // This quiesced store is a valid backup of an interrupted creation.
    let engine = Engine::open(store, &MASTER, &cache_path).await.unwrap();
    engine.accept_storage_backup().await.unwrap();
    engine.trust_storage().await.unwrap();
    engine
        .put(
            "projects/interrupted",
            "note",
            b"resumed",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    assert_eq!(
        engine
            .get(
                &ObjectRef::named("projects/interrupted", "note"),
                false,
                None
            )
            .await
            .unwrap()
            .content,
        b"resumed"
    );
}
