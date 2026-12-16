//! Local daemon: authentication, authorization, dispatch and lifecycle.
pub mod auth;
pub mod config;
mod service;
mod transfer;
use blob_ipc::{Error, Request, Result};
use serde_json::{Value, json};
use std::{io::Write, sync::Arc};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Notify, Semaphore},
};
pub struct State {
    pub engine: blob_core::Engine,
    pub tokens: auth::Tokens,
    pub config: config::Config,
    pub stop: Notify,
}
pub async fn run(master: Option<blob_crypto::Secret>) -> Result<()> {
    let home = blob_client::home()?;
    let cfg = config::Config::load()?;
    blob_backend::private_dir(&home.join("run")).map_err(|_| Error::internal())?;
    let lock_path = home.join("run/daemon.lock");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let lock = opts.open(lock_path).map_err(|_| Error::internal())?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let master = match master {
        Some(m) => m,
        None => config::load_master(&cfg)?,
    };
    let engine =
        blob_core::Engine::open(cfg.backend.open()?, &master, &home.join("cache.sqlite")).await?;
    if cfg.backend.kind == "s3" {
        blob_backend::probe(
            engine.backend.as_ref(),
            &format!(
                "probe/{}",
                hex::encode(
                    blob_crypto::random::<16>(&mut blob_crypto::OsEntropy)
                        .map_err(|_| Error::internal())?
                )
            ),
        )
        .await
        .map_err(blob_core::backend_error)?;
    }
    blob_backend::private_file(&home.join("cache.sqlite")).map_err(|_| Error::internal())?;
    let state = Arc::new(State {
        engine,
        tokens: auth::Tokens::open(&home.join("cache.sqlite"))?,
        config: cfg,
        stop: Notify::new(),
    });
    let socket = blob_client::socket()?;
    blob_backend::private_dir(socket.parent().ok_or_else(Error::internal)?)
        .map_err(|_| Error::internal())?;
    if socket.exists() {
        std::fs::remove_file(&socket).map_err(|_| Error::internal())?;
    }
    let listener = UnixListener::bind(&socket).map_err(|_| Error::internal())?;
    blob_backend::private_file(&socket).map_err(|_| Error::internal())?;
    config::private_write(
        &home.join("run/daemon.pid"),
        std::process::id().to_string().as_bytes(),
    )?;
    let slots = Arc::new(Semaphore::new(64));
    let mut connections = tokio::task::JoinSet::new();
    let mut gc = tokio::time::interval(std::time::Duration::from_secs(600));
    gc.tick().await;
    loop {
        tokio::select! {_ = state.stop.notified()=>break,_=tokio::signal::ctrl_c()=>break,_=gc.tick()=>{let _=state.engine.gc().await;},accepted=listener.accept()=>{let(stream,_)=accepted.map_err(|_|Error::internal())?;let Ok(permit)=slots.clone().try_acquire_owned()else{continue};let s=state.clone();connections.spawn(async move{let _permit=permit;let _=serve(stream,s).await;});},Some(_)=connections.join_next(),if !connections.is_empty()=>{}}
    }
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    let _ = std::fs::remove_file(socket);
    let _ = std::fs::remove_file(home.join("run/daemon.pid"));
    drop(lock);
    Ok(())
}
async fn send(stream: &mut BufReader<UnixStream>, id: Value, value: Result<Value>) -> Result<()> {
    let mut b =
        serde_json::to_vec(&blob_ipc::response(id, value)).map_err(|_| Error::internal())?;
    b.push(b'\n');
    stream
        .get_mut()
        .write_all(&b)
        .await
        .map_err(|_| Error::internal())
}
async fn serve(stream: UnixStream, state: Arc<State>) -> Result<()> {
    let mut stream = BufReader::new(stream);
    let first = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        blob_client::read_frame(&mut stream),
    )
    .await
    .map_err(|_| Error::new("forbidden", "Authentication required"))??
    .ok_or_else(Error::internal)?;
    let first: Request =
        serde_json::from_value(first).map_err(|_| Error::invalid("Invalid request"))?;
    if first.method != "auth.hello" || first.jsonrpc != "2.0" {
        send(
            &mut stream,
            first.id,
            Err(Error::new("forbidden", "First request must be auth.hello")),
        )
        .await?;
        return Ok(());
    }
    let identity = state
        .tokens
        .authenticate(first.params["token"].as_str().unwrap_or(""));
    let who = match identity {
        Ok(w) => w,
        Err(e) => {
            send(&mut stream, first.id, Err(e)).await?;
            return Ok(());
        }
    };
    send(
        &mut stream,
        first.id,
        Ok(json!({"authenticated":true,"name":who.name})),
    )
    .await?;
    let mut check = tokio::time::interval(std::time::Duration::from_millis(250));
    loop {
        tokio::select! {_=check.tick()=>{if !state.tokens.valid(&who.id)?{break}},frame=blob_client::read_frame(&mut stream)=>{let Some(frame)=frame?else{break};let request:Request=serde_json::from_value(frame).map_err(|_|Error::invalid("Invalid request"))?;if !state.tokens.valid(&who.id)?{send(&mut stream,request.id,Err(Error::new("forbidden","Token revoked or expired"))).await?;break}let result=if request.jsonrpc!="2.0"{Err(Error::invalid("Expected JSON-RPC 2.0"))}else{state.dispatch(&who,&request.method,request.params).await};audit(&who,&request.method,&result)?;let stopping=request.method=="admin.stop"&&result.is_ok();send(&mut stream,request.id,result).await?;if stopping{state.stop.notify_one();break}}}
    }
    Ok(())
}
fn audit(who: &auth::Identity, method: &str, result: &Result<Value>) -> Result<()> {
    let op = match method {
        "obj.put" | "obj.get" | "obj.list" | "obj.stat" | "obj.versions" | "obj.restore"
        | "obj.delete" | "ckpt.save" | "ckpt.resume" | "ns.list" | "ns.config" | "token.create"
        | "token.list" | "token.revoke" | "admin.status" | "admin.gc" | "admin.doctor"
        | "admin.import" | "admin.export" | "admin.stop" => method,
        _ => "unknown",
    };
    let line = json!({"ts":blob_core::now(),"token_id":who.id,"op":op,"version":result.as_ref().ok().and_then(|v|v.get("version")),"result":result.as_ref().map_or_else(|e|e.code.as_str(),|_|"ok")});
    let p = blob_client::home()?.join("audit.log");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(p).map_err(|_| Error::internal())?;
    writeln!(f, "{line}").map_err(|_| Error::internal())
}
pub async fn start() -> Result<()> {
    let token = blob_client::token()?;
    if blob_client::Client::connect(&token, false).await.is_ok() {
        return Ok(());
    }
    let cfg = config::Config::load()?;
    let master = config::load_master(&cfg)?;
    let binary = std::env::current_exe().map_err(|_| Error::internal())?;
    let mut child = std::process::Command::new(binary)
        .args(["daemon", "run", "--unlock-stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| Error::internal())?;
    child
        .stdin
        .take()
        .ok_or_else(Error::internal)?
        .write_all(master.as_ref())
        .map_err(|_| Error::internal())?;
    for _ in 0..30 {
        if blob_client::Client::connect(&token, false).await.is_ok() {
            return Ok(());
        }
        if child.try_wait().map_err(|_| Error::internal())?.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(Error::new("daemon_unavailable", "Daemon could not start"))
}
