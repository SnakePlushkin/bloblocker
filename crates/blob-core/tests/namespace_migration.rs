//! Functional namespace authentication, migration, and recovery compatibility.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use blob_crypto as c;
use blob_format as f;
use bytes::Bytes;
use std::{collections::BTreeMap, path::Path, sync::Arc};
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

const MASTER: [u8; 32] = [61; 32];

async fn legacy_index(backend: &dyn Backend, locker: [u8; 16]) {
    let account = c::Account::new(&MASTER);
    let (bytes, tag) = backend.get("index/namespaces").await.unwrap().unwrap();
    let mut index: f::Index = f::read_record(4, &locker, &account.index, &bytes).unwrap();
    for entry in index.namespaces.values_mut() {
        entry.nsk_mac = None;
    }
    let bytes = f::record(4, &locker, &account.index, &index, &mut c::OsEntropy).unwrap();
    backend
        .put("index/namespaces", bytes.into(), PutMode::IfMatch(tag))
        .await
        .unwrap();
}

async fn contents(backend: &dyn Backend) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in blob_backend::all(backend, "").await.unwrap() {
        if entry.key != "index/namespaces" {
            out.insert(
                entry.key.clone(),
                backend.get(&entry.key).await.unwrap().unwrap().0.to_vec(),
            );
        }
    }
    out
}

#[tokio::test]
async fn new_namespaces_work_after_recovery_on_a_fresh_device() {
    let backend = Arc::new(Memory::default());
    let engine = Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert!(
        engine
            .namespaces()
            .await
            .unwrap()
            .values()
            .all(|entry| entry.nsk_mac.is_some())
    );
    engine
        .put(
            "projects/new",
            "note",
            b"portable",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    let recovered = Engine::open(backend, &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(
        recovered
            .get(&ObjectRef::named("projects/new", "note"), false, None)
            .await
            .unwrap()
            .content,
        b"portable"
    );
    assert!(
        recovered
            .unauthenticated_namespaces()
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn explicit_migration_preserves_all_objects_and_is_idempotent() {
    let backend = Arc::new(Memory::default());
    let engine = Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    for content in [b"first".as_slice(), b"second".as_slice()] {
        engine
            .put(
                "projects/legacy",
                "note",
                content,
                PutOptions::default(),
                "test",
            )
            .await
            .unwrap();
    }
    legacy_index(backend.as_ref(), engine.locker_id).await;
    let before = contents(backend.as_ref()).await;
    drop(engine);
    let engine = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let reference = ObjectRef::named("projects/legacy", "note");
    assert_eq!(
        engine
            .get(&reference, false, None)
            .await
            .err()
            .unwrap()
            .code,
        "integrity_error"
    );
    assert!(
        engine
            .migrate_namespace_keys(false)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(engine.migrate_namespace_keys(true).await.unwrap().len(), 10);
    assert!(
        engine
            .migrate_namespace_keys(true)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(contents(backend.as_ref()).await, before);
    assert_eq!(
        engine.get(&reference, false, None).await.unwrap().content,
        b"second"
    );
    assert_eq!(
        engine
            .get(
                &ObjectRef {
                    version: Some(1),
                    ..reference
                },
                false,
                None
            )
            .await
            .unwrap()
            .content,
        b"first"
    );
    let recovered = Engine::open(backend, &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert!(
        recovered
            .unauthenticated_namespaces()
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn revisioned_index_rejects_legacy_rewrite_on_reopen() {
    let backend = Arc::new(Memory::default());
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache.db");
    let engine = Engine::init_legacy(backend.clone(), &MASTER, &cache)
        .await
        .unwrap();
    engine
        .put(
            "projects/pinned",
            "note",
            b"saved",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    legacy_index(backend.as_ref(), engine.locker_id).await;
    drop(engine);
    let recovered = Engine::open(backend, &MASTER, &cache).await.unwrap();
    assert_eq!(
        recovered.namespaces().await.err().unwrap().code,
        "rollback_detected"
    );
    assert_eq!(
        recovered
            .get(&ObjectRef::named("projects/pinned", "note"), false, None)
            .await
            .err()
            .unwrap()
            .code,
        "rollback_detected"
    );
}

struct OverlappingCreation {
    inner: Arc<Memory>,
    creators: tokio::sync::Barrier,
    loser: AtomicBool,
    observed: tokio::sync::Notify,
}
#[async_trait]
impl Backend for OverlappingCreation {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let result = self.inner.get(key).await;
        if key == "index/namespaces" && self.loser.load(Ordering::SeqCst) {
            self.observed.notify_one();
        }
        result
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        self.inner.get_range(key, range).await
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        if key.ends_with("/keyring") {
            self.creators.wait().await;
            let result = self.inner.put(key, bytes, mode).await;
            if matches!(result, Err(blob_backend::Error::PreconditionFailed)) {
                self.loser.store(true, Ordering::SeqCst);
            }
            return result;
        }
        if key == "index/namespaces" {
            self.observed.notified().await;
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
async fn concurrent_creators_publish_one_usable_namespace() {
    let backend = Arc::new(Memory::default());
    Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let backend = Arc::new(OverlappingCreation {
        inner: backend,
        creators: tokio::sync::Barrier::new(2),
        loser: AtomicBool::new(false),
        observed: tokio::sync::Notify::new(),
    });
    let one = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let two = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(
            one.put(
                "projects/shared",
                "a",
                b"one",
                PutOptions::default(),
                "test"
            ),
            two.put(
                "projects/shared",
                "b",
                b"two",
                PutOptions::default(),
                "test"
            )
        )
    })
    .await
    .expect("creators did not settle");
    assert!(backend.loser.load(Ordering::SeqCst));
    a.unwrap();
    b.unwrap();
    let reader = Engine::open(backend, &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(
        reader.list("projects/shared", false).await.unwrap().len(),
        2
    );
}

#[tokio::test]
async fn separate_engines_can_pin_using_one_sqlite_cache() {
    let backend = Arc::new(Memory::default());
    let initial = Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    initial
        .put("projects", "note", b"shared", PutOptions::default(), "test")
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache.db");
    let one = Engine::open(backend.clone(), &MASTER, &cache)
        .await
        .unwrap();
    let two = Engine::open(backend, &MASTER, &cache).await.unwrap();
    let r = ObjectRef::named("projects", "note");
    let (a, b) = tokio::join!(one.get(&r, false, None), two.get(&r, false, None));
    assert_eq!(a.unwrap().content, b"shared");
    assert_eq!(b.unwrap().content, b"shared");
}

#[tokio::test]
async fn explicit_backup_recovery_resets_only_the_selected_object_floor() {
    let backend = Arc::new(Memory::default());
    let initial = Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let saved = initial
        .put(
            "projects/backup",
            "note",
            b"backup",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    legacy_index(backend.as_ref(), initial.locker_id).await;
    let reference = ObjectRef::uri(&saved.uri).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("legacy.db");
    // The schema and observations of a device that used an older release.
    let db = rusqlite::Connection::open(&cache).unwrap();
    db.execute_batch("CREATE TABLE seen (locker BLOB NOT NULL, ns BLOB NOT NULL, obj BLOB NOT NULL, version INTEGER NOT NULL, PRIMARY KEY(locker,ns,obj));").unwrap();
    let ns = c::Account::new(&MASTER).ns_id(&reference.namespace);
    db.execute(
        "INSERT INTO seen VALUES (?,?,?,2)",
        rusqlite::params![initial.locker_id, ns, reference.id.unwrap()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO seen VALUES (?,?,?,7)",
        rusqlite::params![initial.locker_id, [8u8; 16], [9u8; 10]],
    )
    .unwrap();
    let engine = Engine::open(backend, &MASTER, &cache).await.unwrap();
    engine.migrate_namespace_keys(true).await.unwrap();
    assert!(
        engine
            .unauthenticated_namespaces()
            .await
            .unwrap()
            .contains(&reference.namespace)
    );
    engine.accept_rollback(&reference).await.unwrap();
    assert_eq!(
        engine.migrate_namespace_keys(true).await.unwrap(),
        vec![reference.namespace.clone()]
    );
    assert_eq!(
        engine.get(&reference, false, None).await.unwrap().content,
        b"backup"
    );
    let preserved: i64 = db
        .query_row(
            "SELECT version FROM seen WHERE ns=? AND obj=?",
            rusqlite::params![[8u8; 16], [9u8; 10]],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preserved, 7);
}

#[tokio::test]
async fn invalid_namespace_binding_is_rejected() {
    let backend = Arc::new(Memory::default());
    let engine = Engine::init_legacy(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    let reference = ObjectRef::named("projects", "note");
    engine
        .put(
            "projects",
            "note",
            b"valid content",
            PutOptions::default(),
            "test",
        )
        .await
        .unwrap();
    let account = c::Account::new(&MASTER);
    let (original, tag) = backend.get("index/namespaces").await.unwrap().unwrap();
    let mut index: f::Index =
        f::read_record(4, &engine.locker_id, &account.index, &original).unwrap();
    // A malformed first-party metadata fixture must never authorize content use.
    index.namespaces.get_mut("projects").unwrap().nsk_mac = Some([0; 32]);
    let bytes = f::record(
        4,
        &engine.locker_id,
        &account.index,
        &index,
        &mut c::OsEntropy,
    )
    .unwrap();
    let invalid_tag = backend
        .put("index/namespaces", bytes.into(), PutMode::IfMatch(tag))
        .await
        .unwrap();
    assert_eq!(
        engine
            .get(&reference, false, None)
            .await
            .err()
            .unwrap()
            .code,
        "integrity_error"
    );
    let fresh = Engine::open(backend.clone(), &MASTER, Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(
        fresh.get(&reference, false, None).await.err().unwrap().code,
        "integrity_error"
    );
    backend
        .put("index/namespaces", original, PutMode::IfMatch(invalid_tag))
        .await
        .unwrap();
    assert_eq!(
        engine.get(&reference, false, None).await.unwrap().content,
        b"valid content"
    );
}
