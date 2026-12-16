use async_trait::async_trait;
use blob_backend::*;
use bytes::Bytes;
use std::ops::Range;
struct Broken(Memory);
#[async_trait]
impl Backend for Broken {
    async fn get(&self, k: &str) -> Result<Option<(Bytes, ETag)>> {
        self.0.get(k).await
    }
    async fn get_range(&self, k: &str, r: Range<u64>) -> Result<Bytes> {
        self.0.get_range(k, r).await
    }
    async fn size(&self, k: &str) -> Result<u64> {
        self.0.size(k).await
    }
    async fn put(&self, k: &str, b: Bytes, m: PutMode) -> Result<ETag> {
        self.0
            .put(
                k,
                b,
                match m {
                    PutMode::IfMatch(_) => PutMode::Overwrite,
                    m => m,
                },
            )
            .await
    }
    async fn delete(&self, k: &str) -> Result<()> {
        self.0.delete(k).await
    }
    async fn list(&self, p: &str, c: Option<String>) -> Result<ListPage> {
        self.0.list(p, c).await
    }
    fn describe(&self) -> BackendInfo {
        self.0.describe()
    }
}
#[tokio::test]
async fn ignores_if_match_is_rejected() {
    let b = Broken(Memory::default());
    assert!(probe(&b, "probe").await.is_err());
    assert!(b.get("probe").await.unwrap().is_none());
}
