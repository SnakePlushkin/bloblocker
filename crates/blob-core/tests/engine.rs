use blob_backend::{Backend, Memory, PutMode};
use blob_core::*;
use std::sync::Arc;

async fn put_with_conflict_retry(e: &Engine, ns: &str, name: &str, content: &[u8], writer: &str) {
    // Section 9.3 permits Conflict after the engine exhausts five retries.
    // The concurrency workload must retry that result, but never wait forever.
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            match e
                .put(ns, name, content, PutOptions::default(), writer)
                .await
            {
                Ok(_) => return,
                Err(error) if error.code == "conflict" => tokio::task::yield_now().await,
                Err(error) => panic!("{error}"),
            }
        }
    })
    .await
    .expect("concurrent write did not complete within 30 seconds");
}
#[tokio::test]
async fn lifecycle_recovery_rollback() {
    let b: Arc<dyn Backend> = Arc::new(Memory::default());
    let e = Engine::init(b.clone(), &[1; 32], std::path::Path::new(":memory:"))
        .await
        .unwrap();
    let p = PutOptions::default();
    let r = ObjectRef::named("projects/demo", "note.md");
    let a = e
        .put(
            &r.namespace,
            r.name.as_deref().unwrap(),
            b"one",
            p.clone(),
            "claude-code",
        )
        .await
        .unwrap();
    assert_eq!(a.entry.version, 1);
    let heads = blob_backend::all(b.as_ref(), "ns/").await.unwrap();
    let hk = heads
        .iter()
        .find(|v| v.key.contains("/h/"))
        .unwrap()
        .key
        .clone();
    let old = b.get(&hk).await.unwrap().unwrap().0;
    let a = e
        .put(
            &r.namespace,
            r.name.as_deref().unwrap(),
            b"two",
            p.clone(),
            "codex",
        )
        .await
        .unwrap();
    assert_eq!(a.entry.version, 2);
    assert_eq!(e.get(&r, false, None).await.unwrap().content, b"two");
    assert_eq!(e.get(&r, false, Some(1..3)).await.unwrap().content, b"wo");
    let conflict = e
        .put(
            &r.namespace,
            "note.md",
            b"stale",
            PutOptions {
                if_version: Some(1),
                ..p.clone()
            },
            "agent",
        )
        .await
        .err()
        .unwrap();
    assert_eq!(conflict.code, "conflict");
    e.restore(&r, 1, "codex").await.unwrap();
    assert_eq!(e.get(&r, false, None).await.unwrap().content, b"one");
    e.delete(&r, "codex").await.unwrap();
    assert_eq!(
        e.get(&r, false, None).await.err().unwrap().code,
        "not_found"
    );
    e.restore(&r, 2, "codex").await.unwrap();
    let recovered = Engine::open(b.clone(), &[1; 32], std::path::Path::new(":memory:"))
        .await
        .unwrap();
    assert_eq!(
        recovered.get(&r, false, None).await.unwrap().content,
        b"two"
    );
    assert!(
        Engine::open(b.clone(), &[2; 32], std::path::Path::new(":memory:"))
            .await
            .is_err()
    );
    b.put(&hk, old, PutMode::Overwrite).await.unwrap();
    assert_eq!(
        e.get(&r, false, None).await.err().unwrap().code,
        "rollback_detected"
    );
}
#[tokio::test]
async fn ttl_append_only_and_canary() {
    let b: Arc<dyn Backend> = Arc::new(Memory::default());
    let e = Engine::init(b.clone(), &[3; 32], std::path::Path::new(":memory:"))
        .await
        .unwrap();
    let ns = "projects/canary-7f3a";
    let p = PutOptions {
        ttl: Some("2000-01-01T00:00:00Z".into()),
        tags: vec!["CANARY-7f3a".into()],
        meta: std::collections::BTreeMap::from([("secret".into(), "CANARY-7f3a".into())]),
        ..Default::default()
    };
    e.put(ns, "CANARY-7f3a", b"CANARY-7f3a", p, "agent")
        .await
        .unwrap();
    assert!(e.list(ns, false).await.unwrap().is_empty());
    e.gc().await.unwrap();
    assert!(e.list(ns, true).await.unwrap()[0].1.current.meta.deleted);
    for file in blob_backend::all(b.as_ref(), "").await.unwrap() {
        let bytes = b.get(&file.key).await.unwrap().unwrap().0;
        for needle in [b"CANARY-7f3a".as_slice(), b"canary-7f3a"] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle));
            assert!(
                !file
                    .key
                    .as_bytes()
                    .windows(needle.len())
                    .any(|w| w == needle)
            );
        }
    }
    e.configure(
        ns,
        blob_format::NamespaceConfig {
            append_only: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        e.delete(&ObjectRef::named(ns, "CANARY-7f3a"), "a")
            .await
            .err()
            .unwrap()
            .code,
        "forbidden"
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_engines_200_versions() {
    let b: Arc<dyn Backend> = Arc::new(Memory::default());
    let a = Arc::new(
        Engine::init(b.clone(), &[7; 32], std::path::Path::new(":memory:"))
            .await
            .unwrap(),
    );
    a.configure(
        "projects/shared",
        blob_format::NamespaceConfig {
            max_versions: 1000,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let b = Arc::new(
        Engine::open(b, &[7; 32], std::path::Path::new(":memory:"))
            .await
            .unwrap(),
    );
    let mut handles = vec![];
    for (e, who) in [(a.clone(), "a"), (b, "b")] {
        handles.push(tokio::spawn(async move {
            for i in 0..100 {
                put_with_conflict_retry(
                    &e,
                    "projects/shared",
                    "counter",
                    i.to_string().as_bytes(),
                    who,
                )
                .await;
            }
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    let (_, h) = a
        .stat(&ObjectRef::named("projects/shared", "counter"), false)
        .await
        .unwrap();
    assert_eq!(h.current.version, 200);
    assert_eq!(
        h.versions.iter().map(|e| e.version).collect::<Vec<_>>(),
        (1..=200).rev().collect::<Vec<_>>()
    );
    for writer in ["a", "b"] {
        assert_eq!(
            h.versions
                .iter()
                .filter(|entry| entry.meta.written_by == writer)
                .count(),
            100
        );
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_engine_many_clients() {
    let b: Arc<dyn Backend> = Arc::new(Memory::default());
    let e = Arc::new(
        Engine::init(b, &[8; 32], std::path::Path::new(":memory:"))
            .await
            .unwrap(),
    );
    e.configure(
        "projects/busy",
        blob_format::NamespaceConfig {
            max_versions: 1000,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let e = e.clone();
        tasks.push(tokio::spawn(async move {
            for _ in 0..10 {
                put_with_conflict_retry(&e, "projects/busy", "same", b"x", "writer").await;
            }
        }));
    }
    for t in tasks {
        t.await.unwrap()
    }
    let (_, h) = e
        .stat(&ObjectRef::named("projects/busy", "same"), false)
        .await
        .unwrap();
    assert_eq!(h.current.version, 80);
}
