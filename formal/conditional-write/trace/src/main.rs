//! Runs unchanged Engine/Local code against disposable storage. Only the
//! controller touches storage during a write, making trace ordering explicit.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Local, PutMode};
use blob_core::{Engine, Object, ObjectRef, PutOptions};
use bytes::Bytes;
use std::{
    collections::BTreeMap,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

type GetResult = blob_backend::Result<Option<(Bytes, ETag)>>;
enum Call {
    Get(String, oneshot::Sender<GetResult>),
    Put(
        String,
        Bytes,
        PutMode,
        oneshot::Sender<blob_backend::Result<ETag>>,
    ),
    Done(Box<blob_ipc::Result<Object>>),
}
struct Gated {
    backend: Arc<Local>,
    active: AtomicBool,
    calls: mpsc::UnboundedSender<Call>,
}
#[async_trait]
impl Backend for Gated {
    async fn get(&self, key: &str) -> GetResult {
        if !self.active.load(Ordering::SeqCst) {
            return self.backend.get(key).await;
        }
        let (tx, rx) = oneshot::channel();
        self.calls.send(Call::Get(key.into(), tx)).unwrap();
        rx.await.unwrap()
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        assert!(self.active.load(Ordering::SeqCst));
        let (tx, rx) = oneshot::channel();
        self.calls
            .send(Call::Put(key.into(), bytes, mode, tx))
            .unwrap();
        rx.await.unwrap()
    }
    async fn get_range(&self, _: &str, _: Range<u64>) -> blob_backend::Result<Bytes> {
        panic!("unexpected range call: extend the trace harness")
    }
    async fn size(&self, _: &str) -> blob_backend::Result<u64> {
        panic!("unexpected size call: extend the trace harness")
    }
    async fn delete(&self, _: &str) -> blob_backend::Result<()> {
        panic!("unexpected delete call: extend the trace harness")
    }
    async fn list(&self, _: &str, _: Option<String>) -> blob_backend::Result<ListPage> {
        panic!("unexpected list call: extend the trace harness")
    }
    fn describe(&self) -> BackendInfo {
        self.backend.describe()
    }
}

struct Writer {
    calls: mpsc::UnboundedReceiver<Call>,
    task: Option<tokio::task::JoinHandle<()>>,
    seen: u64,
    phase: &'static str,
}
struct Run {
    _scratch: tempfile::TempDir,
    backend: Arc<Local>,
    observer: Engine,
    writers: Vec<Writer>,
    tags: BTreeMap<ETag, u64>,
    head: u64,
    log: std::fs::File,
    commits: Vec<(usize, u64)>,
}
fn expected(p: usize) -> u64 {
    if p == 2 { 2 } else { 1 }
}
fn reference() -> ObjectRef {
    ObjectRef::named("checkpoints", "shared.json")
}
impl Run {
    async fn new(log: &Path) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let backend = Arc::new(Local::new(scratch.path().join("store")).unwrap());
        // Synthetic fixture key, never loaded from user configuration.
        let observer = Engine::init_legacy(backend.clone(), &[17; 32], Path::new(":memory:"))
            .await
            .unwrap();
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
        let files = blob_backend::all(backend.as_ref(), "ns/").await.unwrap();
        let head_key = &files.iter().find(|e| e.key.contains("/h/")).unwrap().key;
        let tag = backend.get(head_key).await.unwrap().unwrap().1;
        let mut writers = Vec::new();
        for p in 0..3 {
            let (tx, rx) = mpsc::unbounded_channel();
            let gated = Arc::new(Gated {
                backend: backend.clone(),
                active: AtomicBool::new(false),
                calls: tx.clone(),
            });
            let engine = Engine::open(gated.clone(), &[17; 32], Path::new(":memory:"))
                .await
                .unwrap();
            gated.active.store(true, Ordering::SeqCst);
            let task = tokio::spawn(async move {
                let result = engine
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
                    .await;
                tx.send(Call::Done(Box::new(result))).unwrap();
            });
            writers.push(Writer {
                calls: rx,
                task: Some(task),
                seen: 0,
                phase: "ready",
            });
        }
        Self {
            _scratch: scratch,
            backend,
            observer,
            writers,
            tags: BTreeMap::from([(tag, 1)]),
            head: 1,
            log: std::fs::File::create(log).unwrap(),
            commits: Vec::new(),
        }
    }
    fn event(&mut self, p: usize, action: &str) {
        writeln!(
            self.log,
            "[action |-> \"{action}\", writer |-> \"{}\", head |-> {}, seen |-> {}]",
            ["a", "b", "c"][p],
            self.head,
            self.writers[p].seen
        )
        .unwrap();
    }
    async fn stop(&mut self, p: usize) {
        let task = self.writers[p].task.take().unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        self.event(p, "Stop");
        self.writers[p].phase = "stopped";
    }
    // Run all metadata reads too; log them as guarded stutters, never omit calls.
    async fn step(&mut self, p: usize, wanted: &str, lose_reply: bool) {
        loop {
            let call = tokio::time::timeout(Duration::from_secs(10), self.writers[p].calls.recv())
                .await
                .expect("writer did not reach a backend gate")
                .expect("writer ended early");
            let action;
            match call {
                Call::Get(key, reply) => {
                    let result = self.backend.get(&key).await;
                    action = if key.contains("/h/") {
                        let (_, tag) = result.as_ref().unwrap().as_ref().unwrap();
                        let revision = self.tags[tag];
                        if self.writers[p].phase == "ready" {
                            self.writers[p].seen = revision;
                            self.writers[p].phase = "checked";
                            "Read"
                        } else {
                            assert_eq!(self.writers[p].phase, "conflict");
                            self.writers[p].phase = "rejected";
                            "Refresh"
                        }
                    } else {
                        "Aux"
                    };
                    self.event(p, action);
                    reply.send(result).unwrap();
                }
                Call::Put(key, bytes, mode, reply) => {
                    let before = self.head;
                    let result = self.backend.put(&key, bytes, mode).await;
                    action = if key.contains("/o/") {
                        result.as_ref().unwrap();
                        assert_eq!(self.writers[p].phase, "checked");
                        self.writers[p].phase = "uploaded";
                        "Upload"
                    } else if key.contains("/h/") {
                        assert_eq!(self.writers[p].phase, "uploaded");
                        match &result {
                            Ok(tag) => {
                                // Read/decrypt the actual persisted head; do not infer its
                                // version from what the model or request expected to write.
                                let (_, head) =
                                    self.observer.stat(&reference(), false).await.unwrap();
                                self.head = head.current.version;
                                assert_eq!(head.current.meta.written_by, format!("writer-{p}"));
                                self.tags.insert(tag.clone(), self.head);
                                self.commits.push((p, before));
                                self.writers[p].phase = "reply";
                                "Commit"
                            }
                            Err(blob_backend::Error::PreconditionFailed) => {
                                self.writers[p].phase = "conflict";
                                "Conflict"
                            }
                            Err(e) => panic!("unexpected backend error: {e}"),
                        }
                    } else {
                        panic!("unexpected metadata write: {key}")
                    };
                    self.event(p, action);
                    if lose_reply && action == wanted {
                        // The real replacement completed, but the writer never receives it.
                        self.stop(p).await;
                        drop(reply);
                    } else {
                        reply.send(result).unwrap();
                    }
                }
                Call::Done(result) => {
                    action = match *result {
                        Ok(object) => {
                            assert_eq!(self.writers[p].phase, "reply");
                            assert_eq!(object.entry.version, expected(p) + 1);
                            "Reply"
                        }
                        Err(error) => {
                            assert_eq!(error.code, "conflict");
                            match self.writers[p].phase {
                                "checked" => "Reject",
                                "rejected" => "FinishConflict",
                                phase => panic!("unexpected conflict in {phase}"),
                            }
                        }
                    };
                    self.event(p, action);
                    self.writers[p].phase = "done";
                    self.writers[p].task.take().unwrap().await.unwrap();
                }
            }
            if action != "Aux" {
                assert_eq!(action, wanted);
                break;
            }
        }
    }
    async fn normal(&mut self, p: usize) {
        for action in ["Read", "Upload", "Commit", "Reply"] {
            self.step(p, action, false).await;
        }
    }
    async fn finish(mut self) {
        assert!(
            self.writers
                .iter()
                .all(|p| ["done", "stopped"].contains(&p.phase))
        );
        for &(p, before) in &self.commits {
            assert_eq!(
                before,
                expected(p),
                "conditional write committed against wrong revision"
            );
            assert_eq!(
                self.commits
                    .iter()
                    .filter(|(q, _)| expected(*q) == expected(p))
                    .count(),
                1,
                "two commits consumed the same expected revision"
            );
        }
        let object = self.observer.get(&reference(), false, None).await.unwrap();
        assert_eq!(object.entry.version, self.head);
        let last = self.commits.last().unwrap().0;
        assert_eq!(object.content, format!("writer-{last}").as_bytes());
        self.log.flush().unwrap();
    }
}

async fn traces(folder: PathBuf) {
    std::fs::create_dir_all(&folder).unwrap();
    for scenario in 0..8 {
        let mut run = Run::new(&folder.join(format!("schedule-{scenario}.log"))).await;
        match scenario {
            0 | 1 | 7 => {
                let winner = if scenario == 1 { 1 } else { 0 };
                let loser = 1 - winner;
                for p in [winner, loser] {
                    run.step(p, "Read", false).await;
                    run.step(p, "Upload", false).await;
                }
                run.step(winner, "Commit", scenario == 7).await;
                if scenario != 7 {
                    run.step(winner, "Reply", false).await;
                }
                for action in ["Conflict", "Refresh", "FinishConflict"] {
                    run.step(loser, action, false).await;
                }
                run.normal(2).await;
            }
            2..=4 => {
                run.step(0, "Read", false).await;
                if scenario != 4 {
                    run.step(0, "Upload", false).await;
                }
                if scenario == 3 {
                    run.step(0, "Commit", true).await;
                    run.step(1, "Read", false).await;
                    run.step(1, "Reject", false).await;
                } else {
                    run.stop(0).await;
                    run.normal(1).await;
                }
                run.normal(2).await;
            }
            5 => {
                run.stop(0).await;
                run.step(2, "Read", false).await;
                run.step(2, "Reject", false).await;
                run.normal(1).await;
            }
            6 => {
                run.normal(0).await;
                run.step(1, "Read", false).await;
                run.step(1, "Reject", false).await;
                run.normal(2).await;
            }
            _ => unreachable!(),
        }
        run.finish().await;
    }
    println!("PASS: 8 controlled schedules, actual Local backend, scratch storage only");
}
#[tokio::main]
async fn main() {
    let folder = std::env::args_os()
        .nth(1)
        .expect("usage: conditional-write-trace LOG_DIRECTORY");
    tokio::time::timeout(Duration::from_secs(120), traces(PathBuf::from(folder)))
        .await
        .expect("trace suite timed out");
}
