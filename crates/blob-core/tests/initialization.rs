use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use blob_crypto::Account;
use blob_format::{Index, inspect, read_record};
use bytes::Bytes;
use std::{
    ops::Range,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const MASTER: [u8; 32] = [42; 32];

#[derive(Default)]
struct InitialStore {
    inner: Memory,
    reads: AtomicUsize,
    lists: AtomicUsize,
    writes: AtomicUsize,
    indexes: Mutex<Vec<Bytes>>,
    fail: AtomicUsize,
    pause: AtomicBool,
    ready: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[async_trait]
impl Backend for InitialStore {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.get(key).await
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        self.inner.get_range(key, range).await
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        let fail = self.fail.load(Ordering::SeqCst);
        if (fail == 1 && key.ends_with("/keyring")) || (fail == 2 && key.contains("/c/r/")) {
            return Err(blob_backend::Error::Unavailable);
        }
        if key == "index/namespaces" && matches!(mode, PutMode::IfMatch(_)) {
            if fail == 3 {
                return Err(blob_backend::Error::PreconditionFailed);
            }
            if self.pause.swap(false, Ordering::SeqCst) {
                self.ready.notify_one();
                self.release.notified().await;
            }
        }
        let tag = self.inner.put(key, bytes.clone(), mode).await?;
        if key == "index/namespaces" {
            self.indexes.lock().unwrap().push(bytes);
        }
        Ok(tag)
    }
    async fn delete(&self, key: &str) -> blob_backend::Result<()> {
        self.inner.delete(key).await
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> blob_backend::Result<ListPage> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        self.inner.list(prefix, cursor).await
    }
    fn describe(&self) -> BackendInfo {
        self.inner.describe()
    }
}

#[tokio::test]
async fn fresh_catalogue_initialization_publishes_only_complete_format_two_indexes() {
    let backend = Arc::new(InitialStore::default());
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache.db");
    let engine = Engine::init(backend.clone(), &MASTER, &cache)
        .await
        .unwrap();
    assert_eq!(backend.writes.load(Ordering::SeqCst), 21);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    assert_eq!(backend.lists.load(Ordering::SeqCst), 0);
    assert!(engine.catalogue_format());
    assert!(engine.storage_trusted().unwrap());
    let indexes = backend.indexes.lock().unwrap().clone();
    assert_eq!(indexes.len(), 2);
    let account = Account::new(&MASTER);
    for (position, bytes) in indexes.iter().enumerate() {
        assert_eq!(inspect(bytes).unwrap().0, 6);
        let index: Index = read_record(6, &engine.locker_id, &account.index, bytes).unwrap();
        assert!(index.catalogues);
        assert_eq!(index.revision, position as u64 + 1);
        assert_eq!(index.namespaces.len(), if position == 0 { 0 } else { 9 });
        for entry in index.namespaces.values() {
            assert!(entry.nsk_mac.is_some());
            assert!(
                backend
                    .inner
                    .get(entry.catalogue.as_ref().unwrap())
                    .await
                    .unwrap()
                    .is_some()
            );
        }
    }
    let db = rusqlite::Connection::open(&cache).unwrap();
    for table in ["ns_pins", "ns_creations"] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            9
        );
    }
    let namespaces = engine.namespaces().await.unwrap();
    assert_eq!(
        namespaces["temporary"].config.default_ttl.as_deref(),
        Some("7d")
    );
    let checkpoint = engine.export_checkpoint().await.unwrap();
    let recovered = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert!(!recovered.storage_trusted().unwrap());
    recovered.import_checkpoint(&checkpoint).await.unwrap();
    for path in namespaces.keys() {
        recovered
            .put(
                path,
                "fixture",
                b"recoverable",
                PutOptions::default(),
                "test",
            )
            .await
            .unwrap();
        assert_eq!(
            engine
                .get(&ObjectRef::named(path, "fixture"), false, None)
                .await
                .unwrap()
                .content,
            b"recoverable"
        );
    }
    // The creating device must reject replacement of its completed index by the
    // earlier, valid empty index, including after reopening its local database.
    backend
        .inner
        .put("index/namespaces", indexes[0].clone(), PutMode::Overwrite)
        .await
        .unwrap();
    let reopened = Engine::open(backend, &MASTER, &cache).await.unwrap();
    assert_eq!(
        reopened.namespaces().await.unwrap_err().code,
        "rollback_detected"
    );
}

#[tokio::test]
async fn interrupted_initialization_keeps_empty_format_two_state_recoverable() {
    for failure in 1..=3 {
        let backend = Arc::new(InitialStore::default());
        backend.fail.store(failure, Ordering::SeqCst);
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache.db");
        assert!(
            Engine::init(backend.clone(), &MASTER, &cache)
                .await
                .is_err()
        );
        backend.fail.store(0, Ordering::SeqCst);
        let recovered = Engine::open(backend.clone(), &MASTER, &cache)
            .await
            .unwrap();
        assert_eq!(recovered.storage_format().await.unwrap(), 2);
        assert!(recovered.namespaces().await.unwrap().is_empty());
        assert!(!recovered.storage_trusted().unwrap());
        recovered.trust_storage().await.unwrap();
        recovered
            .put(
                "projects",
                "fixture",
                b"recovered",
                PutOptions::default(),
                "test",
            )
            .await
            .unwrap();
        assert_eq!(
            recovered
                .get(&ObjectRef::named("projects", "fixture"), false, None)
                .await
                .unwrap()
                .content,
            b"recovered"
        );
    }
}

#[tokio::test]
async fn initialization_does_not_overwrite_concurrent_recovery_publication() {
    let backend = Arc::new(InitialStore::default());
    backend.pause.store(true, Ordering::SeqCst);
    let task_backend = backend.clone();
    let initialization =
        tokio::spawn(
            async move { Engine::init(task_backend, &MASTER, Path::new(":memory:")).await },
        );
    tokio::time::timeout(std::time::Duration::from_secs(10), backend.ready.notified())
        .await
        .unwrap();
    let recovered = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(recovered.storage_format().await.unwrap(), 2);
    recovered.trust_storage().await.unwrap();
    recovered
        .put(
            "projects/recovery",
            "fixture",
            b"survives",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    backend.release.notify_one();
    assert_eq!(
        initialization.await.unwrap().err().unwrap().code,
        "conflict"
    );
    assert_eq!(
        recovered
            .get(
                &ObjectRef::named("projects/recovery", "fixture"),
                false,
                None
            )
            .await
            .unwrap()
            .content,
        b"survives"
    );
    assert_eq!(
        recovered.namespace_names().await.unwrap(),
        vec!["projects/recovery"]
    );
}

#[tokio::test]
async fn initialization_preserves_existing_pins_if_a_locker_id_is_reused() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache.db");
    let original = Engine::init_with_id(Arc::new(Memory::default()), &MASTER, &cache, [17; 16])
        .await
        .unwrap();
    let db = rusqlite::Connection::open(&cache).unwrap();
    let pins = || {
        db.prepare("SELECT ns,mac FROM ns_pins ORDER BY ns")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let before = pins();
    assert_eq!(before.len(), 9);
    let backend = Arc::new(InitialStore::default());
    assert_eq!(
        Engine::init_with_id(backend.clone(), &MASTER, &cache, original.locker_id)
            .await
            .err()
            .unwrap()
            .code,
        "integrity_error"
    );
    assert_eq!(pins(), before);
    assert_eq!(backend.writes.load(Ordering::SeqCst), 2);
    // Empty metadata contains no key bindings from the failed attempt.
    let bytes = backend
        .inner
        .get("index/namespaces")
        .await
        .unwrap()
        .unwrap()
        .0;
    let index: Index =
        read_record(6, &original.locker_id, &Account::new(&MASTER).index, &bytes).unwrap();
    assert!(index.namespaces.is_empty());
}
