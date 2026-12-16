use blob_backend::{Backend, Local, PutMode};
use std::process::Command;
#[tokio::test]
#[ignore = "only launched by four_processes"]
async fn worker() {
    let root = std::env::var("BLOB_TEST_PROCESS_DIR").unwrap();
    let b = Local::new(root).unwrap();
    for _ in 0..200 {
        loop {
            let (v, t) = b.get("counter").await.unwrap().unwrap();
            let n = std::str::from_utf8(&v).unwrap().parse::<usize>().unwrap() + 1;
            match b
                .put("counter", n.to_string().into(), PutMode::IfMatch(t))
                .await
            {
                Ok(_) => break,
                Err(blob_backend::Error::PreconditionFailed) => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
}
#[tokio::test]
async fn four_processes() {
    let dir = tempfile::tempdir().unwrap();
    let b = Local::new(dir.path()).unwrap();
    b.put("counter", "0".into(), PutMode::IfAbsent)
        .await
        .unwrap();
    let mut processes = Vec::new();
    for _ in 0..4 {
        processes.push(
            Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "worker"])
                .env("BLOB_TEST_PROCESS_DIR", dir.path())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut p in processes {
        assert!(p.wait().unwrap().success())
    }
    assert_eq!(b.get("counter").await.unwrap().unwrap().0.as_ref(), b"800");
}
