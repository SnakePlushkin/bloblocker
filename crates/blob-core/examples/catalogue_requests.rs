//! Count backend calls and transferred bytes in disposable in-memory lockers.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use bytes::Bytes;
use serde_json::{Value, json};
use std::{
    ops::Range,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Counts {
    get: usize,
    put: usize,
    list: usize,
    downloaded: usize,
    uploaded: usize,
}

#[derive(Default)]
struct Measured {
    inner: Memory,
    counts: Mutex<Counts>,
}

impl Measured {
    fn take(&self) -> Value {
        let value = std::mem::take(&mut *self.counts.lock().unwrap());
        json!({"get":value.get,"put":value.put,"list":value.list,
               "downloaded_bytes":value.downloaded,"uploaded_bytes":value.uploaded})
    }
}

#[async_trait]
impl Backend for Measured {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let result = self.inner.get(key).await?;
        let mut counts = self.counts.lock().unwrap();
        counts.get += 1;
        counts.downloaded += result.as_ref().map_or(0, |(bytes, _)| bytes.len());
        Ok(result)
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        let result = self.inner.get_range(key, range).await?;
        let mut counts = self.counts.lock().unwrap();
        counts.get += 1;
        counts.downloaded += result.len();
        Ok(result)
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        {
            let mut counts = self.counts.lock().unwrap();
            counts.put += 1;
            counts.uploaded += bytes.len();
        }
        self.inner.put(key, bytes, mode).await
    }
    async fn delete(&self, key: &str) -> blob_backend::Result<()> {
        self.inner.delete(key).await
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> blob_backend::Result<ListPage> {
        self.counts.lock().unwrap().list += 1;
        self.inner.list(prefix, cursor).await
    }
    fn describe(&self) -> BackendInfo {
        self.inner.describe()
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut results = Vec::new();
    for count in [100, 1000] {
        for catalogue in [false, true] {
            let backend = Arc::new(Measured::default());
            let engine = if catalogue {
                Engine::init(backend.clone(), &[19; 32], Path::new(":memory:")).await
            } else {
                Engine::init_legacy(backend.clone(), &[19; 32], Path::new(":memory:")).await
            }
            .unwrap();
            let data = vec![b'x'; 4096];
            for index in 0..count {
                engine
                    .put(
                        "projects",
                        &format!("fixture-{index}"),
                        &data,
                        PutOptions::default(),
                        "benchmark",
                    )
                    .await
                    .unwrap();
            }
            backend.take();
            engine
                .put(
                    "projects",
                    "fixture-0",
                    &data,
                    PutOptions {
                        if_version: Some(1),
                        ..Default::default()
                    },
                    "benchmark",
                )
                .await
                .unwrap();
            let update = backend.take();
            let object = engine
                .get(&ObjectRef::named("projects", "fixture-0"), false, None)
                .await
                .unwrap();
            assert_eq!(object.entry.version, 2);
            assert_eq!(object.content, data);
            let read = backend.take();
            assert_eq!(engine.list("projects", false).await.unwrap().len(), count);
            let list = backend.take();
            results.push(json!({"format":if catalogue {"catalogue"} else {"legacy"},
                "namespace_objects":count,"update":update,"read":read,"list":list}));
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
        "backend":"memory", "fixture_bytes":4096, "concurrency":1,
        "scope":"Engine calls, excluding daemon authentication, network retries and HTTP overhead",
        "results":results,"passed":true}))
        .unwrap()
    );
}
