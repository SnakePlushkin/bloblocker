//! Actual Engine + S3 + SDK calls, with failures at the HTTP boundary.
//! Only disposable buckets/prefixes and a synthetic fixture key are permitted.
use async_trait::async_trait;
use aws_sdk_s3::{
    Client,
    config::{Region, retry::RetryConfig},
};
use aws_smithy_http_client::{Builder as HttpBuilder, tls};
use aws_smithy_runtime_api::client::{
    http::{HttpClient, HttpConnector, HttpConnectorFuture, SharedHttpConnector, http_client_fn},
    orchestrator::{HttpRequest, HttpResponse},
    result::ConnectorError,
};
use aws_smithy_types::{body::SdkBody, timeout::TimeoutConfig};
use blob_backend::{Backend, BackendInfo, ETag, ListPage, PutMode, S3};
use blob_core::{Engine, ObjectRef, PutOptions};
use bytes::Bytes;
use http_body_util::BodyExt;
use std::{
    collections::BTreeMap,
    io::Write,
    ops::Range,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scenario {
    BeforeTimeout,
    Before503,
    LostReply,
    LostReplyNewer,
    ExhaustBefore,
    ExhaustAfter,
    Conflict,
    Service409,
}
impl Scenario {
    fn name(self) -> &'static str {
        match self {
            Self::BeforeTimeout => "before-timeout",
            Self::Before503 => "before-503",
            Self::LostReply => "lost-reply",
            Self::LostReplyNewer => "lost-reply-newer",
            Self::ExhaustBefore => "exhaust-before",
            Self::ExhaustAfter => "exhaust-after",
            Self::Conflict => "conflict",
            Self::Service409 => "service-409",
        }
    }
}
fn reference() -> ObjectRef {
    ObjectRef::named("checkpoints", "shared.json")
}
fn expected(p: usize) -> u64 {
    if p == 2 { 2 } else { 1 }
}
struct Journal {
    head: u64,
    seen: [u64; 3],
    attempts: [usize; 3],
    phase: [&'static str; 3],
    tags: BTreeMap<ETag, u64>,
    commits: Vec<(usize, u64)>,
    log: std::fs::File,
}
impl Journal {
    fn event(&mut self, p: usize, action: &str, phase: &'static str) {
        self.phase[p] = phase;
        writeln!(self.log,
            "[action |-> \"{action}\", writer |-> \"{}\", head |-> {}, seen |-> {}, attempt |-> {}]",
            ["a","b","c"][p], self.head, self.seen[p], self.attempts[p].max(1)).unwrap();
        self.log.flush().unwrap();
    }
}
type SharedJournal = Arc<Mutex<Journal>>;
struct Pause {
    writer: usize,
    resume: oneshot::Sender<()>,
}
#[derive(Default)]
struct WireState {
    calls: usize,
    fingerprint: Option<(String, String, Vec<u8>)>,
}
struct FaultConnector {
    inner: SharedHttpConnector,
    journal: SharedJournal,
    observer: Arc<Engine>,
    scenario: Scenario,
    writer: usize,
    wire: Arc<Mutex<WireState>>,
    pauses: mpsc::UnboundedSender<Pause>,
}
impl std::fmt::Debug for FaultConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FaultConnector")
    }
}
fn timeout_error() -> ConnectorError {
    ConnectorError::timeout(
        std::io::Error::new(std::io::ErrorKind::TimedOut, "injected response loss").into(),
    )
}
fn service_error(status: u16, code: &str) -> HttpResponse {
    let mut response = HttpResponse::new(
        status.try_into().unwrap(),
        SdkBody::from(format!(
            "<Error><Code>{code}</Code><Message>injected</Message></Error>"
        )),
    );
    response
        .headers_mut()
        .insert("content-type", "application/xml");
    response
}
impl HttpConnector for FaultConnector {
    fn call(&self, mut request: HttpRequest) -> HttpConnectorFuture {
        if request.method() != "PUT" || !request.uri().contains("/h/") {
            return self.inner.call(request);
        }
        let inner = self.inner.clone();
        let journal = self.journal.clone();
        let observer = self.observer.clone();
        let scenario = self.scenario;
        let p = self.writer;
        let wire = self.wire.clone();
        let pauses = self.pauses.clone();
        HttpConnectorFuture::new(async move {
            // Small fixture heads only. Buffer without changing the signed bytes,
            // so even streaming bodies can be compared across SDK retries.
            let body = std::mem::replace(request.body_mut(), SdkBody::empty())
                .collect()
                .await
                .map_err(ConnectorError::io)?
                .to_bytes();
            assert!(body.len() < 64 * 1024, "fixture head unexpectedly large");
            let guard = request
                .headers()
                .get("if-match")
                .expect("conditional header missing")
                .to_owned();
            let fingerprint = (request.uri().to_owned(), guard, body.to_vec());
            let call = {
                let mut state = wire.lock().unwrap();
                if let Some(first) = &state.fingerprint {
                    assert!(
                        first == &fingerprint,
                        "SDK retry changed URI, If-Match or body"
                    );
                } else {
                    state.fingerprint = Some(fingerprint);
                }
                state.calls += 1;
                state.calls
            };
            *request.body_mut() = SdkBody::from(body);
            {
                let mut j = journal.lock().unwrap();
                j.attempts[p] = call;
                if call > 1 {
                    j.event(p, "Retry", "uploaded");
                }
            }
            if p == 0 && call == 1 && scenario == Scenario::Conflict {
                let (tx, rx) = oneshot::channel();
                pauses
                    .send(Pause {
                        writer: 1,
                        resume: tx,
                    })
                    .unwrap();
                rx.await.unwrap();
            }
            let before_failure = p == 0
                && (scenario == Scenario::ExhaustBefore
                    || scenario == Scenario::ExhaustAfter && call > 1
                    || scenario == Scenario::BeforeTimeout && call == 1
                    || scenario == Scenario::Before503 && call == 1);
            if before_failure {
                journal.lock().unwrap().event(p, "BeforeFailure", "retry");
                return if scenario == Scenario::Before503 {
                    Ok(service_error(503, "SlowDown"))
                } else {
                    Err(timeout_error())
                };
            }
            if p == 0 && scenario == Scenario::Service409 {
                journal
                    .lock()
                    .unwrap()
                    .event(p, "ServiceConflict", "conflict");
                return Ok(service_error(409, "ConditionalRequestConflict"));
            }
            let response = inner.call(request).await?;
            match response.status().as_u16() {
                200 => {
                    let (_, head) = observer.stat(&reference(), false).await.unwrap();
                    let tag = response.headers().get("etag").unwrap().to_owned();
                    {
                        let mut j = journal.lock().unwrap();
                        let before = j.head;
                        j.head = head.current.version;
                        j.tags.insert(tag, head.current.version);
                        j.commits.push((p, before));
                        j.event(p, "Commit", "reply");
                    }
                    if p == 0
                        && call == 1
                        && matches!(
                            scenario,
                            Scenario::LostReply | Scenario::LostReplyNewer | Scenario::ExhaustAfter
                        )
                    {
                        journal.lock().unwrap().event(p, "LoseReply", "retry");
                        if scenario == Scenario::LostReplyNewer {
                            let (tx, rx) = oneshot::channel();
                            pauses
                                .send(Pause {
                                    writer: 2,
                                    resume: tx,
                                })
                                .unwrap();
                            rx.await.unwrap();
                        }
                        return Err(timeout_error());
                    }
                }
                412 => {
                    journal.lock().unwrap().event(p, "Conflict", "conflict");
                }
                other => panic!("unexpected live provider status: {other}"),
            }
            Ok(response)
        })
    }
}
struct Traced {
    backend: Arc<S3>,
    journal: SharedJournal,
    writer: usize,
    active: std::sync::atomic::AtomicBool,
}
#[async_trait]
impl Backend for Traced {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let result = self.backend.get(key).await;
        if self.active.load(std::sync::atomic::Ordering::SeqCst) {
            let mut j = self.journal.lock().unwrap();
            let p = self.writer;
            if key.contains("/h/") {
                let (_, tag) = result.as_ref().unwrap().as_ref().unwrap();
                if j.phase[p] == "ready" {
                    j.seen[p] = j.tags[tag];
                    j.event(p, "Read", "checked");
                } else {
                    assert_eq!(j.phase[p], "conflict");
                    j.event(p, "Refresh", "rejected");
                }
            } else {
                let phase = j.phase[p];
                j.event(p, "Aux", phase);
            }
        }
        result
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        let result = self.backend.put(key, bytes, mode).await;
        if key.contains("/o/") {
            result.as_ref().unwrap();
            self.journal
                .lock()
                .unwrap()
                .event(self.writer, "Upload", "uploaded");
        } else {
            assert!(key.contains("/h/"), "unexpected metadata write");
        }
        result
    }
    async fn size(&self, _: &str) -> blob_backend::Result<u64> {
        panic!("unexpected size")
    }
    async fn get_range(&self, _: &str, _: Range<u64>) -> blob_backend::Result<Bytes> {
        panic!("unexpected range")
    }
    async fn delete(&self, _: &str) -> blob_backend::Result<()> {
        panic!("unexpected delete")
    }
    async fn list(&self, _: &str, _: Option<String>) -> blob_backend::Result<ListPage> {
        panic!("unexpected list")
    }
    fn describe(&self) -> BackendInfo {
        self.backend.describe()
    }
}
async fn write(engine: &Engine, p: usize) -> blob_ipc::Result<blob_core::Object> {
    engine
        .put(
            "checkpoints",
            "shared.json",
            format!("writer-{p}").as_bytes(),
            PutOptions {
                if_version: Some(expected(p)),
                ..Default::default()
            },
            &format!("writer-{p}"),
        )
        .await
}
fn finish(journal: &SharedJournal, p: usize, result: &blob_ipc::Result<blob_core::Object>) {
    let mut j = journal.lock().unwrap();
    let action = match result {
        Ok(object) => {
            assert_eq!(object.entry.version, expected(p) + 1);
            "Reply"
        }
        Err(e) if e.code == "conflict" => match j.phase[p] {
            "checked" => "Reject",
            "rejected" => "FinishConflict",
            phase => panic!("conflict in {phase}"),
        },
        Err(e) if e.code == "backend_unavailable" || e.code == "unavailable" => "Exhausted",
        Err(e) => panic!("unexpected engine error: {}", e.code),
    };
    j.event(p, action, "done");
}
async fn scenario(
    kind: Scenario,
    config: &aws_sdk_s3::Config,
    bucket: &str,
    prefix: &str,
    folder: &Path,
) {
    let prefix = format!("{prefix}/{}", kind.name());
    let clean =
        Arc::new(S3::with_client(bucket, &prefix, Client::from_conf(config.clone())).unwrap());
    let observer = Arc::new(
        Engine::init_legacy(clean.clone(), &[17; 32], Path::new(":memory:"))
            .await
            .unwrap(),
    );
    observer
        .put(
            "checkpoints",
            "shared.json",
            b"initial",
            PutOptions::default(),
            "seed",
        )
        .await
        .unwrap();
    let files = blob_backend::all(clean.as_ref(), "ns/").await.unwrap();
    let key = &files.iter().find(|e| e.key.contains("/h/")).unwrap().key;
    let tag = clean.get(key).await.unwrap().unwrap().1;
    let journal = Arc::new(Mutex::new(Journal {
        head: 1,
        seen: [0; 3],
        attempts: [0; 3],
        phase: ["ready"; 3],
        tags: BTreeMap::from([(tag, 1)]),
        commits: Vec::new(),
        log: std::fs::File::create(folder.join(format!("{}.log", kind.name()))).unwrap(),
    }));
    let (pauses, mut receiver) = mpsc::unbounded_channel();
    let mut engines = Vec::new();
    let mut wires = Vec::new();
    for p in 0..3 {
        let http = HttpBuilder::new()
            .tls_provider(tls::Provider::Rustls(
                tls::rustls_provider::CryptoMode::AwsLc,
            ))
            .build_https();
        let wire = Arc::new(Mutex::new(WireState::default()));
        wires.push(wire.clone());
        let j = journal.clone();
        let o = observer.clone();
        let sender = pauses.clone();
        let wrapped = http_client_fn(move |settings, components| {
            SharedHttpConnector::new(FaultConnector {
                inner: http.http_connector(settings, components),
                journal: j.clone(),
                observer: o.clone(),
                scenario: kind,
                writer: p,
                wire: wire.clone(),
                pauses: sender.clone(),
            })
        });
        let client = Client::from_conf(config.to_builder().http_client(wrapped).build());
        let backend = Arc::new(Traced {
            backend: Arc::new(S3::with_client(bucket, &prefix, client).unwrap()),
            journal: journal.clone(),
            writer: p,
            active: false.into(),
        });
        let engine = Arc::new(
            Engine::open(backend.clone(), &[17; 32], Path::new(":memory:"))
                .await
                .unwrap(),
        );
        backend
            .active
            .store(true, std::sync::atomic::Ordering::SeqCst);
        engines.push(engine);
    }
    let engine = engines[0].clone();
    let mut task = tokio::spawn(async move { write(&engine, 0).await });
    let result = loop {
        tokio::select! {
            result = &mut task => break result.unwrap(),
            Some(pause) = receiver.recv() => {
                let other = write(&engines[pause.writer], pause.writer).await;
                other.as_ref().unwrap();
                finish(&journal, pause.writer, &other);
                pause.resume.send(()).unwrap();
            }
        }
    };
    finish(&journal, 0, &result);
    let (want_version, want_content, want_attempts, want_code) = match kind {
        Scenario::BeforeTimeout | Scenario::Before503 => (2, "writer-0", 2, None),
        Scenario::LostReply => (2, "writer-0", 2, Some("conflict")),
        Scenario::LostReplyNewer => (3, "writer-2", 2, Some("conflict")),
        Scenario::ExhaustBefore => (1, "initial", 3, Some("backend_unavailable")),
        Scenario::ExhaustAfter => (2, "writer-0", 3, Some("backend_unavailable")),
        Scenario::Conflict => (2, "writer-1", 1, Some("conflict")),
        Scenario::Service409 => (1, "initial", 1, Some("conflict")),
    };
    assert_eq!(result.as_ref().err().map(|e| e.code.as_str()), want_code);
    assert_eq!(wires[0].lock().unwrap().calls, want_attempts);
    let object = observer.get(&reference(), false, None).await.unwrap();
    assert_eq!(object.entry.version, want_version);
    assert_eq!(object.content, want_content.as_bytes());
    let j = journal.lock().unwrap();
    for &(p, before) in &j.commits {
        assert_eq!(
            before,
            expected(p),
            "committed against an unexpected revision"
        );
        assert_eq!(
            j.commits
                .iter()
                .filter(|(q, _)| expected(*q) == expected(p))
                .count(),
            1
        );
    }
    println!(
        "PASS {}: attempts={want_attempts}, final_version={want_version}, result={}",
        kind.name(),
        want_code.unwrap_or("success")
    );
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let folder = std::env::args_os()
        .nth(1)
        .expect("usage: s3_retry LOG_DIRECTORY");
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let bucket =
        std::env::var("BLOB_TEST_S3_BUCKET").expect("disposable BLOB_TEST_S3_BUCKET required");
    let endpoint = std::env::var("AWS_ENDPOINT_URL").ok();
    assert!(
        bucket.starts_with("blob-retry-")
            || endpoint
                .as_ref()
                .is_some_and(|e| e.starts_with("http://127.0.0.1:")),
        "live tests require a disposable blob-retry-* bucket"
    );
    let prefix = format!(
        "verification-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let shared = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .region(Region::new(
            std::env::var("AWS_DEFAULT_REGION").unwrap_or("us-east-1".into()),
        ))
        .load()
        .await;
    let mut config = aws_sdk_s3::config::Builder::from(&shared)
        .force_path_style(true)
        .retry_config(RetryConfig::standard().with_max_attempts(3))
        .timeout_config(
            TimeoutConfig::builder()
                .operation_timeout(Duration::from_secs(30))
                .build(),
        );
    if let Some(endpoint) = endpoint {
        config = config.endpoint_url(endpoint);
    }
    let config = config.build();
    for kind in [
        Scenario::BeforeTimeout,
        Scenario::Before503,
        Scenario::LostReply,
        Scenario::LostReplyNewer,
        Scenario::ExhaustBefore,
        Scenario::ExhaustAfter,
        Scenario::Conflict,
        Scenario::Service409,
    ] {
        tokio::time::timeout(
            Duration::from_secs(120),
            scenario(kind, &config, &bucket, &prefix, &folder),
        )
        .await
        .expect("scenario timed out");
    }
    println!("PASS: 8 S3 retry scenarios; original conditional headers and payloads preserved");
}
