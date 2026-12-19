use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use bytes::Bytes;
use std::{
    ops::Range,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Default)]
struct MeasuredBackend {
    inner: Memory,
    reads: AtomicUsize,
    writes: AtomicUsize,
    keyrings: AtomicUsize,
    fail_keyring: AtomicBool,
    index_keyring_counts: Mutex<Vec<usize>>,
    keyring_miss_once: AtomicBool,
    reject_index_commit_once: AtomicBool,
}
#[async_trait]
impl Backend for MeasuredBackend {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if key.ends_with("/keyring") && self.keyring_miss_once.swap(false, Ordering::SeqCst) {
            return Ok(None);
        }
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
        if key.ends_with("/keyring") {
            if self.fail_keyring.load(Ordering::SeqCst) {
                return Err(blob_backend::Error::Unavailable);
            }
            let tag = self.inner.put(key, bytes, mode).await?;
            self.keyrings.fetch_add(1, Ordering::SeqCst);
            return Ok(tag);
        }
        if key == "index/namespaces" {
            if matches!(mode, PutMode::IfMatch(_))
                && self.reject_index_commit_once.swap(false, Ordering::SeqCst)
            {
                return Err(blob_backend::Error::PreconditionFailed);
            }
            self.index_keyring_counts
                .lock()
                .unwrap()
                .push(self.keyrings.load(Ordering::SeqCst));
        }
        self.inner.put(key, bytes, mode).await
    }
    async fn delete(&self, key: &str) -> blob_backend::Result<()> {
        self.inner.delete(key).await
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> blob_backend::Result<ListPage> {
        self.inner.list(prefix, cursor).await
    }
    fn describe(&self) -> BackendInfo {
        self.inner.describe()
    }
}

#[tokio::test]
async fn initialization_publishes_complete_defaults_with_twelve_writes() {
    let backend = Arc::new(MeasuredBackend::default());
    let engine = Engine::init_legacy(backend.clone(), &[27; 32], Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(backend.writes.load(Ordering::SeqCst), 12);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    assert_eq!(*backend.index_keyring_counts.lock().unwrap(), vec![0, 9]);
    let namespaces = engine.namespaces().await.unwrap();
    assert_eq!(namespaces.len(), 9);
    assert_eq!(
        namespaces["temporary"].config.default_ttl.as_deref(),
        Some("7d")
    );
    let recovered = Engine::open(backend.clone(), &[27; 32], Path::new(":memory:"))
        .await
        .unwrap();
    for namespace in namespaces.keys() {
        recovered
            .put(
                namespace,
                "first",
                b"round trip",
                PutOptions::default(),
                "test",
            )
            .await
            .unwrap();
        assert_eq!(
            recovered
                .get(&ObjectRef::named(namespace, "first"), false, None)
                .await
                .unwrap()
                .content,
            b"round trip"
        );
    }
    let locker = backend.inner.get("locker.json").await.unwrap().unwrap().0;
    let index = backend
        .inner
        .get("index/namespaces")
        .await
        .unwrap()
        .unwrap()
        .0;
    assert!(
        Engine::init_legacy(backend.clone(), &[28; 32], Path::new(":memory:"))
            .await
            .is_err()
    );
    assert_eq!(
        backend.inner.get("locker.json").await.unwrap().unwrap().0,
        locker
    );
    assert_eq!(
        backend
            .inner
            .get("index/namespaces")
            .await
            .unwrap()
            .unwrap()
            .0,
        index
    );
}

#[tokio::test]
async fn failed_keyring_write_leaves_a_recoverable_empty_index() {
    let backend = Arc::new(MeasuredBackend {
        fail_keyring: AtomicBool::new(true),
        ..Default::default()
    });
    assert!(
        Engine::init_legacy(backend.clone(), &[29; 32], Path::new(":memory:"))
            .await
            .is_err()
    );
    backend.fail_keyring.store(false, Ordering::SeqCst);
    let recovered = Engine::open(backend.clone(), &[29; 32], Path::new(":memory:"))
        .await
        .unwrap();
    assert!(recovered.namespaces().await.unwrap().is_empty());
    recovered
        .put(
            "projects",
            "note",
            b"recovered",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    assert_eq!(
        recovered
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"recovered"
    );
}

#[tokio::test]
async fn namespace_read_retries_a_keyring_miss_from_before_index_publication() {
    let backend = Arc::new(MeasuredBackend::default());
    let engine = Engine::init_legacy(backend.clone(), &[32; 32], Path::new(":memory:"))
        .await
        .unwrap();
    backend.keyring_miss_once.store(true, Ordering::SeqCst);
    engine
        .put(
            "projects",
            "note",
            b"created",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"created"
    );
}

#[tokio::test]
async fn initialization_commit_conflict_does_not_overwrite_index_and_is_recoverable() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache.db");
    let backend = Arc::new(MeasuredBackend::default());
    backend
        .reject_index_commit_once
        .store(true, Ordering::SeqCst);
    assert_eq!(
        Engine::init_legacy(backend.clone(), &[33; 32], &cache)
            .await
            .err()
            .unwrap()
            .code,
        "conflict"
    );
    let recovered = Engine::open(backend.clone(), &[33; 32], &cache)
        .await
        .unwrap();
    assert!(recovered.namespaces().await.unwrap().is_empty());
    recovered
        .put(
            "projects",
            "note",
            b"recovered",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    assert_eq!(
        recovered
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"recovered"
    );
}

#[tokio::test]
async fn parallel_namespace_reads_keep_policy_and_keyring_checks_fresh() {
    let backend = Arc::new(Memory::default());
    let first = Engine::init_legacy(backend.clone(), &[30; 32], Path::new(":memory:"))
        .await
        .unwrap();
    let second = Engine::open(backend.clone(), &[30; 32], Path::new(":memory:"))
        .await
        .unwrap();
    first
        .put(
            "projects",
            "note",
            b"original",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    second
        .configure(
            "projects",
            blob_format::NamespaceConfig {
                max_object_size: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        first
            .put("projects", "note", b"larger", PutOptions::default(), "test")
            .await
            .err()
            .unwrap()
            .code,
        "too_large"
    );
    let ns = blob_crypto::Account::new(&[30; 32]).ns_id("projects");
    let key = format!("ns/{}/keyring", blob_crypto::b32(&ns));
    let mut bytes = backend.get(&key).await.unwrap().unwrap().0.to_vec();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    backend
        .put(&key, bytes.into(), PutMode::Overwrite)
        .await
        .unwrap();
    assert_eq!(
        first
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .err()
            .unwrap()
            .code,
        "integrity_error"
    );
}

#[tokio::test]
async fn content_and_history_share_one_authenticated_head_read() {
    let backend = Arc::new(MeasuredBackend::default());
    let engine = Engine::init_legacy(backend.clone(), &[31; 32], Path::new(":memory:"))
        .await
        .unwrap();
    for content in [b"first".as_slice(), b"second"] {
        engine
            .put("projects", "note", content, PutOptions::default(), "test")
            .await
            .unwrap();
    }
    backend.reads.store(0, Ordering::SeqCst);
    let (object, head) = engine
        .get_with_head(&ObjectRef::named("projects", "note"), false, None)
        .await
        .unwrap();
    assert_eq!(object.content, b"second");
    assert_eq!(object.entry.version, head.current.version);
    assert_eq!(head.versions.len(), 2);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 4);
}
