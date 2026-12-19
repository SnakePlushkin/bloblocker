//! Daemon-local coordination must avoid redundant uploads without blocking reads or other namespaces.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use bytes::Bytes;
use std::{
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Barrier, Notify};

#[derive(Default)]
struct Store {
    inner: Memory,
    payloads: AtomicUsize,
    heads: AtomicUsize,
    roots: AtomicUsize,
    conflicts: AtomicUsize,
    pause: AtomicBool,
    entered: Notify,
    release: Notify,
}
#[async_trait]
impl Backend for Store {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let value = self.inner.get(key).await?;
        // Make pending snapshots overlap, as they would with real storage I/O.
        tokio::task::yield_now().await;
        Ok(value)
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        self.inner.get_range(key, range).await
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        if key.contains("/o/") {
            self.payloads.fetch_add(1, Ordering::SeqCst);
        }
        if key.contains("/c/h/") {
            self.heads.fetch_add(1, Ordering::SeqCst);
        }
        if key.contains("/c/r/") {
            self.roots.fetch_add(1, Ordering::SeqCst);
        }
        tokio::task::yield_now().await;
        let result = self.inner.put(key, bytes, mode).await;
        if matches!(result, Err(blob_backend::Error::PreconditionFailed)) {
            self.conflicts.fetch_add(1, Ordering::SeqCst);
        }
        if key.contains("/o/") && self.pause.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
        result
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
async fn fixture() -> (Arc<Store>, Arc<Engine>) {
    let store = Arc::new(Store::default());
    let engine = Arc::new(
        Engine::init(store.clone(), &[42; 32], Path::new(":memory:"))
            .await
            .unwrap(),
    );
    (store, engine)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_local_writers_upload_once_per_update() {
    let (store, engine) = fixture().await;
    for i in 0..32 {
        engine
            .put(
                "projects",
                &format!("note-{i}"),
                b"first",
                PutOptions::default(),
                "test",
            )
            .await
            .unwrap();
    }
    for count in [
        &store.payloads,
        &store.heads,
        &store.roots,
        &store.conflicts,
    ] {
        count.store(0, Ordering::SeqCst);
    }
    let start = Arc::new(Barrier::new(32));
    let mut tasks = Vec::new();
    for i in 0..32 {
        let (engine, start) = (engine.clone(), start.clone());
        tasks.push(tokio::spawn(async move {
            start.wait().await;
            engine
                .put(
                    "projects",
                    &format!("note-{i}"),
                    b"second",
                    PutOptions {
                        if_version: Some(1),
                        ..Default::default()
                    },
                    "test",
                )
                .await
                .unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(
        store.conflicts.load(Ordering::SeqCst),
        0,
        "local writers must not invalidate each other's snapshots"
    );
    for count in [&store.payloads, &store.heads, &store.roots] {
        assert_eq!(
            count.load(Ordering::SeqCst),
            32,
            "each update needs exactly one payload, head and root publication"
        );
    }
    for i in 0..32 {
        let object = engine
            .get(
                &ObjectRef::named("projects", &format!("note-{i}")),
                false,
                None,
            )
            .await
            .unwrap();
        assert_eq!(object.entry.version, 2);
        assert_eq!(object.content, b"second");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_writer_releases_queue_and_other_namespaces_and_reads_progress() {
    let (store, engine) = fixture().await;
    engine
        .put("projects", "note", b"first", PutOptions::default(), "test")
        .await
        .unwrap();
    store.pause.store(true, Ordering::SeqCst);
    let blocked = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .put(
                    "projects",
                    "note",
                    b"cancelled",
                    PutOptions::default(),
                    "test",
                )
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), store.entered.notified())
        .await
        .unwrap();
    let queued = {
        let engine = engine.clone();
        tokio::spawn(async move {
            engine
                .put(
                    "projects",
                    "note",
                    b"next",
                    PutOptions {
                        if_version: Some(1),
                        ..Default::default()
                    },
                    "test",
                )
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        engine
            .put(
                "other",
                "note",
                b"independent",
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
            b"first"
        );
    })
    .await
    .unwrap();
    blocked.abort();
    assert!(matches!(blocked.await, Err(e) if e.is_cancelled()));
    let result = tokio::time::timeout(Duration::from_secs(5), queued)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(result.entry.version, 2);
    assert_eq!(
        engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"next"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn independent_engines_still_retry_and_preserve_expected_versions() {
    for competing_name in ["note", "peer"] {
        let (store, engine) = fixture().await;
        for name in ["note", "peer"] {
            engine
                .put("projects", name, b"first", PutOptions::default(), "test")
                .await
                .unwrap();
        }
        let peer = Engine::open(store.clone(), &[42; 32], Path::new(":memory:"))
            .await
            .unwrap();
        peer.import_checkpoint(&engine.export_checkpoint().await.unwrap())
            .await
            .unwrap();
        store.pause.store(true, Ordering::SeqCst);
        let pending = {
            let engine = engine.clone();
            tokio::spawn(async move {
                engine
                    .put(
                        "projects",
                        "note",
                        b"local",
                        PutOptions {
                            if_version: Some(1),
                            ..Default::default()
                        },
                        "test",
                    )
                    .await
            })
        };
        tokio::time::timeout(Duration::from_secs(5), store.entered.notified())
            .await
            .unwrap();
        peer.put(
            "projects",
            competing_name,
            b"remote",
            PutOptions {
                if_version: Some(1),
                ..Default::default()
            },
            "test",
        )
        .await
        .unwrap();
        store.release.notify_one();
        let result = tokio::time::timeout(Duration::from_secs(5), pending)
            .await
            .unwrap()
            .unwrap();
        if competing_name == "note" {
            assert_eq!(result.err().unwrap().code, "conflict");
        } else {
            assert_eq!(result.unwrap().entry.version, 2);
        }
        assert!(store.conflicts.load(Ordering::SeqCst) > 0);
        let note = engine
            .get(&ObjectRef::named("projects", "note"), false, None)
            .await
            .unwrap();
        assert_eq!(note.entry.version, 2);
        assert_eq!(
            note.content,
            if competing_name == "note" {
                b"remote".as_slice()
            } else {
                b"local".as_slice()
            }
        );
        assert_eq!(
            engine
                .get(&ObjectRef::named("projects", competing_name), false, None)
                .await
                .unwrap()
                .content,
            b"remote"
        );
    }
}
