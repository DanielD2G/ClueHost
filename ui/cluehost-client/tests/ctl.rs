//! Prueba de `cluehostctl` contra un servidor falso.

use serde_json::{json, Value};
use std::process::Command;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(5);

async fn run_ctl(name: String, args: Vec<&'static str>) -> std::process::Output {
    tokio::task::spawn_blocking(move || {
        Command::new(env!("CARGO_BIN_EXE_cluehostctl"))
            .arg("--pipe")
            .arg(name)
            .args(args)
            .output()
            .unwrap()
    })
    .await
    .unwrap()
}

async fn serve(name: &str, ok: bool) -> tokio::task::JoinHandle<Vec<Value>> {
    let server = ServerOptions::new().first_pipe_instance(true).create(name).unwrap();
    tokio::spawn(async move {
        timeout(WAIT, server.connect()).await.unwrap().unwrap();
        let (rd, mut wr) = tokio::io::split(server);
        let mut rd = BufReader::new(rd);
        let mut seen = Vec::new();
        loop {
            let mut line = String::new();
            if rd.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let req: Value = serde_json::from_str(&line).unwrap();
            let reply = match req["cmd"].as_str().unwrap() {
                "host.hello" => json!({"id": req["id"], "ok": true,
                    "result": {"protocol": 1, "version": "v", "host_name": "h"}}),
                _ if ok => json!({"id": req["id"], "ok": true,
                    "result": {"streaming": false, "pairing_pending": false}}),
                _ => json!({"id": req["id"], "ok": false,
                    "error": {"code": "not_found", "message": "nope"}}),
            };
            seen.push(req);
            wr.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
        }
        seen
    })
}

#[tokio::test]
async fn status_prints_json_and_exits_zero() {
    let name = format!(r"\\.\pipe\ClueHost.Test.ctl.{}.a", std::process::id());
    let srv = serve(&name, true).await;
    let out = run_ctl(name, vec!["status"]).await;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v, json!({"streaming": false, "pairing_pending": false}));
    let seen = srv.await.unwrap();
    assert_eq!(seen[1]["cmd"], "host.status");
}

#[tokio::test]
async fn error_response_exits_one() {
    let name = format!(r"\\.\pipe\ClueHost.Test.ctl.{}.b", std::process::id());
    let srv = serve(&name, false).await;
    let out = run_ctl(name, vec!["unpair", "abc"]).await;
    assert_eq!(out.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"]["code"], "not_found");
    let seen = srv.await.unwrap();
    assert_eq!(seen[1]["cmd"], "clients.unpair");
    assert_eq!(seen[1]["args"], json!({"uuid": "abc"}));
}

#[test]
fn help_exits_zero() {
    let out = Command::new(env!("CARGO_BIN_EXE_cluehostctl")).arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage"));
}
