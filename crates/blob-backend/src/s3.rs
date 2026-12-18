use super::*;
use aws_sdk_s3::{Client, config::Region, primitives::ByteStream};
use tokio::sync::OnceCell;

pub struct S3 {
    client: OnceCell<Client>,
    prefix: String,
    bucket: String,
    endpoint: Option<String>,
    region: Option<String>,
}
impl S3 {
    pub fn new(
        bucket: &str,
        prefix: &str,
        endpoint: Option<&str>,
        region: Option<&str>,
    ) -> Result<Self> {
        if bucket.is_empty() {
            return Err(Error::Other);
        }
        let prefix = prefix.trim_matches('/');
        if !prefix.is_empty() {
            validate(prefix)?;
        }
        Ok(Self {
            client: OnceCell::new(),
            prefix: prefix.into(),
            bucket: bucket.into(),
            endpoint: endpoint.map(str::to_owned),
            region: region.map(str::to_owned),
        })
    }
    /// Use a configured SDK client, for example to set request timeouts or a
    /// custom HTTP transport. Bucket and prefix validation match `new`.
    pub fn with_client(bucket: &str, prefix: &str, client: Client) -> Result<Self> {
        let mut backend = Self::new(bucket, prefix, None, None)?;
        backend.client = OnceCell::new_with(Some(client));
        Ok(backend)
    }
    async fn client(&self) -> &Client {
        self.client
            .get_or_init(|| async {
                let region = aws_config::meta::region::RegionProviderChain::first_try(
                    self.region.clone().map(Region::new),
                )
                .or_default_provider()
                .or_else(Region::new("us-east-1"));
                let shared = aws_config::defaults(aws_config::BehaviorVersion::latest())
                    .region(region)
                    .load()
                    .await;
                let mut config = aws_sdk_s3::config::Builder::from(&shared).force_path_style(true);
                if let Some(endpoint) = &self.endpoint {
                    config = config.endpoint_url(endpoint);
                }
                Client::from_conf(config.build())
            })
            .await
    }
    fn key(&self, key: &str) -> Result<String> {
        validate(key)?;
        Ok(self.prefix_key(key))
    }
    fn prefix_key(&self, key: &str) -> String {
        if self.prefix.is_empty() {
            key.into()
        } else {
            format!("{}/{key}", self.prefix)
        }
    }
}
fn s3_error<E>(err: aws_sdk_s3::error::SdkError<E>) -> Error {
    match err
        .raw_response()
        .map(|response| response.status().as_u16())
    {
        Some(404) => Error::NotFound,
        Some(409 | 412) => Error::PreconditionFailed,
        Some(401 | 403) => Error::Permission,
        _ => Error::Unavailable,
    }
}
#[async_trait]
impl Backend for S3 {
    async fn get(&self, key: &str) -> Result<Option<(Bytes, ETag)>> {
        match self
            .client()
            .await
            .get_object()
            .bucket(&self.bucket)
            .key(self.key(key)?)
            .send()
            .await
        {
            Ok(result) => {
                let tag = result.e_tag.ok_or(Error::Other)?;
                let bytes = result
                    .body
                    .collect()
                    .await
                    .map_err(|_| Error::Unavailable)?
                    .into_bytes();
                Ok(Some((bytes, tag)))
            }
            Err(err) => match s3_error(err) {
                Error::NotFound => Ok(None),
                err => Err(err),
            },
        }
    }
    async fn size(&self, key: &str) -> Result<u64> {
        let result = self
            .client()
            .await
            .head_object()
            .bucket(&self.bucket)
            .key(self.key(key)?)
            .send()
            .await
            .map_err(s3_error)?;
        result
            .content_length
            .and_then(|n| n.try_into().ok())
            .ok_or(Error::Other)
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> Result<Bytes> {
        if range.start > range.end {
            return Err(Error::Other);
        }
        if range.is_empty() {
            return if range.end <= self.size(key).await? {
                Ok(Bytes::new())
            } else {
                Err(Error::Other)
            };
        }
        let result = self
            .client()
            .await
            .get_object()
            .bucket(&self.bucket)
            .key(self.key(key)?)
            .range(format!("bytes={}-{}", range.start, range.end - 1))
            .send()
            .await
            .map_err(s3_error)?;
        let bytes = result
            .body
            .collect()
            .await
            .map_err(|_| Error::Unavailable)?
            .into_bytes();
        if bytes.len() as u64 != range.end - range.start {
            return Err(Error::Other);
        }
        Ok(bytes)
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> Result<ETag> {
        let request = self
            .client()
            .await
            .put_object()
            .bucket(&self.bucket)
            .key(self.key(key)?)
            .body(ByteStream::from(bytes));
        let request = match mode {
            PutMode::Overwrite => request,
            PutMode::IfAbsent => request.if_none_match("*"),
            PutMode::IfMatch(tag) => request.if_match(tag),
        };
        request
            .send()
            .await
            .map_err(s3_error)?
            .e_tag
            .ok_or(Error::Other)
    }
    async fn delete(&self, key: &str) -> Result<()> {
        self.client()
            .await
            .delete_object()
            .bucket(&self.bucket)
            .key(self.key(key)?)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> Result<ListPage> {
        let result = self
            .client()
            .await
            .list_objects_v2()
            .bucket(&self.bucket)
            .prefix(self.prefix_key(prefix))
            .set_continuation_token(cursor)
            .max_keys(1000)
            .send()
            .await
            .map_err(s3_error)?;
        let strip = if self.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", self.prefix)
        };
        let mut entries = Vec::new();
        for object in result.contents.unwrap_or_default() {
            let key = object.key.ok_or(Error::Other)?;
            entries.push(ListEntry {
                key: key.strip_prefix(&strip).ok_or(Error::Other)?.into(),
                size: object
                    .size
                    .and_then(|n| n.try_into().ok())
                    .ok_or(Error::Other)?,
                etag: object.e_tag.ok_or(Error::Other)?,
                modified: object.last_modified.ok_or(Error::Other)?.secs().max(0) as u64,
            });
        }
        let next = if result.is_truncated.unwrap_or(false) {
            Some(result.next_continuation_token.ok_or(Error::Other)?)
        } else {
            None
        };
        Ok(ListPage { entries, next })
    }
    fn describe(&self) -> BackendInfo {
        BackendInfo {
            kind: "s3".into(),
            root: format!("s3://{}/{}", self.bucket, self.prefix),
            supports_cas: true,
        }
    }
}
