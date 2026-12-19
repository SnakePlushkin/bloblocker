//! Controlled real Engine/Memory schedules: publish, GC interleaving and lost reply.
use async_trait::async_trait;
use blob_backend::{Backend, BackendInfo, ETag, ListPage, Memory, PutMode};
use blob_core::{Engine, ObjectRef, PutOptions};
use bytes::Bytes;
use std::{
    collections::BTreeMap,
    io::Write,
    ops::Range,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::Notify;

struct Journal {
    log: std::fs::File,
    root: u64,
    head: [u64; 2],
    seen: u64,
    round: u64,
    phase: &'static str,
    tags: BTreeMap<ETag, u64>,
    files: BTreeMap<String, String>,
    gc_reads: usize,
    gc_lists: usize,
}
impl Journal {
    fn event(&mut self, action: &str, file: Option<&str>) {
        writeln!(self.log,"[action |-> \"{action}\", root |-> {}, x |-> {}, y |-> {}, seen |-> {}, round |-> {}, file |-> {}]",self.root,self.head[0],self.head[1],self.seen,self.round,file.unwrap_or("\"none\"")).unwrap();
        self.log.flush().unwrap();
    }
}
struct Traced {
    inner: Arc<Memory>,
    observer: Engine,
    root_key: String,
    base: String,
    journal: Mutex<Journal>,
    active: AtomicBool,
    gc: AtomicBool,
    pause: AtomicBool,
    lose_reply: AtomicBool,
    entered: Notify,
    release: Notify,
}
#[async_trait]
impl Backend for Traced {
    async fn get(&self, key: &str) -> blob_backend::Result<Option<(Bytes, ETag)>> {
        let value = self.inner.get(key).await?;
        if self.active.load(Ordering::SeqCst) {
            let gc = self.gc.load(Ordering::SeqCst);
            let mut j = self.journal.lock().unwrap();
            if key == self.root_key {
                let tag = &value.as_ref().unwrap().1;
                assert_eq!(j.tags[tag], j.root);
                if gc {
                    j.gc_reads += 1;
                    if j.gc_reads == 2 {
                        j.event("GcRead", None);
                    } else {
                        j.event("GcAux", None);
                    }
                } else {
                    if j.phase == "conflict" {
                        j.round += 1;
                        j.phase = "ready";
                        j.event("ApplicationRetry", None);
                    }
                    assert_eq!(j.phase, "ready");
                    j.seen = j.head[0];
                    j.phase = "checked";
                    j.event("Read", None);
                }
            } else {
                j.event(if gc { "GcAux" } else { "Aux" }, None);
            }
        }
        Ok(value)
    }
    async fn put(&self, key: &str, bytes: Bytes, mode: PutMode) -> blob_backend::Result<ETag> {
        let result = self.inner.put(key, bytes, mode).await;
        if !self.active.load(Ordering::SeqCst) {
            return result;
        }
        let gc = self.gc.load(Ordering::SeqCst);
        if key == self.root_key {
            let actual = if result.is_ok() {
                Some([
                    self.observer
                        .stat(&ObjectRef::named("projects", "note"), false)
                        .await
                        .unwrap()
                        .1
                        .current
                        .version,
                    self.observer
                        .stat(&ObjectRef::named("projects", "peer"), false)
                        .await
                        .unwrap()
                        .1
                        .current
                        .version,
                ])
            } else {
                None
            };
            let mut j = self.journal.lock().unwrap();
            match &result {
                Ok(tag) => {
                    j.root += 1;
                    let root = j.root;
                    j.tags.insert(tag.clone(), root);
                    j.head = actual.unwrap();
                    if gc {
                        j.event("GcBarrier", None);
                    } else {
                        j.phase = "reply";
                        j.event("Commit", None);
                    }
                }
                Err(blob_backend::Error::PreconditionFailed) => {
                    if gc {
                        panic!("this controlled schedule expects a successful GC barrier");
                    }
                    j.phase = "conflict";
                    j.event("Conflict", None);
                }
                Err(e) => panic!("unexpected fixture error: {e}"),
            }
            if !gc && result.is_ok() && self.lose_reply.swap(false, Ordering::SeqCst) {
                return Err(blob_backend::Error::Unavailable);
            }
        } else if key.starts_with(&format!("{}/o/", self.base)) {
            result.as_ref().unwrap();
            assert!(!gc);
            {
                let mut j = self.journal.lock().unwrap();
                assert_eq!(j.phase, "checked");
                let token = format!("<<\"a\",{},\"data\">>", j.round);
                j.files.insert(key.into(), token);
                j.phase = "payload";
                j.event("Upload", None);
            }
            if self.pause.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                self.release.notified().await;
            }
        } else if key.starts_with(&format!("{}/c/h/", self.base)) {
            result.as_ref().unwrap();
            assert!(!gc);
            let mut j = self.journal.lock().unwrap();
            assert_eq!(j.phase, "payload");
            let token = format!("<<\"a\",{},\"head\">>", j.round);
            j.files.insert(key.into(), token);
            j.phase = "uploaded";
            j.event("HeadUpload", None);
        } else {
            self.journal
                .lock()
                .unwrap()
                .event(if gc { "GcAux" } else { "Aux" }, None);
        }
        result
    }
    async fn delete(&self, key: &str) -> blob_backend::Result<()> {
        self.inner.delete(key).await?;
        if self.active.load(Ordering::SeqCst) {
            assert!(self.gc.load(Ordering::SeqCst));
            let mut j = self.journal.lock().unwrap();
            if let Some(file) = j.files.get(key).cloned() {
                j.event("GcDelete", Some(&file));
            } else {
                j.event("GcAux", None);
            }
        }
        Ok(())
    }
    async fn list(&self, prefix: &str, cursor: Option<String>) -> blob_backend::Result<ListPage> {
        let mut result = self.inner.list(prefix, cursor).await?;
        if self.active.load(Ordering::SeqCst) {
            assert!(self.gc.load(Ordering::SeqCst));
            let mut j = self.journal.lock().unwrap();
            if prefix == format!("{}/o/", self.base) || prefix == format!("{}/c/h/", self.base) {
                for file in &mut result.entries {
                    file.modified = 0;
                }
                j.gc_lists += 1;
                if j.gc_lists == 2 {
                    j.event("GcList", None);
                } else {
                    j.event("GcAux", None);
                }
            } else {
                j.event("GcAux", None);
            }
        }
        Ok(result)
    }
    async fn size(&self, key: &str) -> blob_backend::Result<u64> {
        self.inner.size(key).await
    }
    async fn get_range(&self, key: &str, range: Range<u64>) -> blob_backend::Result<Bytes> {
        self.inner.get_range(key, range).await
    }
    fn describe(&self) -> BackendInfo {
        self.inner.describe()
    }
}
async fn fixture(path: &Path) -> (Arc<Traced>, Arc<Engine>) {
    let inner = Arc::new(Memory::default());
    let observer = Engine::init(inner.clone(), &[17; 32], Path::new(":memory:"))
        .await
        .unwrap();
    let mut files = BTreeMap::new();
    let mut base = String::new();
    for (name, object) in [("note", "x"), ("peer", "y")] {
        let saved = observer
            .put("projects", name, b"seed", PutOptions::default(), "fixture")
            .await
            .unwrap();
        base = saved.entry.file.split("/o/").next().unwrap().into();
        files.insert(saved.entry.file, format!("<<\"{object}\",0,\"data\">>"));
        let id = saved.uri.rsplit("/blb_").next().unwrap();
        let heads = blob_backend::all(inner.as_ref(), &format!("{base}/c/h/{id}/"))
            .await
            .unwrap();
        assert_eq!(heads.len(), 1);
        files.insert(heads[0].key.clone(), format!("<<\"{object}\",0,\"head\">>"));
    }
    let roots = blob_backend::all(inner.as_ref(), &format!("{base}/c/r/"))
        .await
        .unwrap();
    assert_eq!(roots.len(), 1);
    let root_key = roots[0].key.clone();
    let tag = inner.get(&root_key).await.unwrap().unwrap().1;
    let checkpoint = observer.export_checkpoint().await.unwrap();
    let store = Arc::new(Traced {
        inner,
        observer,
        root_key,
        base,
        journal: Mutex::new(Journal {
            log: std::fs::File::create(path).unwrap(),
            root: 1,
            head: [1, 1],
            seen: 0,
            round: 1,
            phase: "ready",
            tags: BTreeMap::from([(tag, 1)]),
            files,
            gc_reads: 0,
            gc_lists: 0,
        }),
        active: AtomicBool::new(false),
        gc: AtomicBool::new(false),
        pause: AtomicBool::new(false),
        lose_reply: AtomicBool::new(false),
        entered: Notify::new(),
        release: Notify::new(),
    });
    let engine = Arc::new(
        Engine::open(store.clone(), &[17; 32], Path::new(":memory:"))
            .await
            .unwrap(),
    );
    engine.import_checkpoint(&checkpoint).await.unwrap();
    store.active.store(true, Ordering::SeqCst);
    (store, engine)
}
async fn collect(store: &Traced, engine: &Engine) {
    store.gc.store(true, Ordering::SeqCst);
    engine.gc().await.unwrap();
    assert_eq!(store.journal.lock().unwrap().gc_reads, 2);
    assert_eq!(store.journal.lock().unwrap().gc_lists, 2);
    store.journal.lock().unwrap().event("GcFinish", None);
    store.gc.store(false, Ordering::SeqCst);
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let folder = std::env::args_os().nth(1).expect("trace output folder");
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    for scenario in ["publish", "barrier", "lost-reply"] {
        let (store, engine) = fixture(&folder.join(format!("{scenario}.log"))).await;
        store.pause.store(scenario == "barrier", Ordering::SeqCst);
        store
            .lose_reply
            .store(scenario == "lost-reply", Ordering::SeqCst);
        let writer = {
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
                        "writer",
                    )
                    .await
            })
        };
        if scenario == "barrier" {
            store.entered.notified().await;
            collect(&store, &engine).await;
            store.release.notify_one();
        }
        let result = writer.await.unwrap();
        if scenario == "lost-reply" {
            assert_eq!(result.err().unwrap().code, "backend_unavailable");
            store.journal.lock().unwrap().event("Stop", None);
        } else {
            assert_eq!(result.unwrap().entry.version, 2);
            store.journal.lock().unwrap().event("Reply", None);
        }
        if scenario != "barrier" {
            collect(&store, &engine).await;
        }
        assert_eq!(
            store
                .observer
                .get(&ObjectRef::named("projects", "note"), false, None)
                .await
                .unwrap()
                .content,
            b"next"
        );
        assert_eq!(
            store
                .observer
                .get(&ObjectRef::named("projects", "peer"), false, None)
                .await
                .unwrap()
                .content,
            b"seed"
        );
        println!("PASS: catalogue {scenario}");
    }
}
