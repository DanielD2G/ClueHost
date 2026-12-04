//! Tests del cliente contra un servidor falso sobre un named pipe unico por test.

use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::MAX_LINE_BYTES;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::time::timeout;

static COUNTER: AtomicUsize = AtomicUsize::new(0);
const WAIT: Duration = Duration::from_secs(3);

fn unique_pipe() -> String {
    format!(
        r"\\.\pipe\ClueHost.Test.{}.{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

fn new_server(name: &str) -> NamedPipeServer {
    ServerOptions::new()
        .first_pipe_instance(true)
        .create(name)
        .unwrap()
}

struct Srv {
    rd: BufReader<ReadHalf<NamedPipeServer>>,
    wr: WriteHalf<NamedPipeServer>,
}

impl Srv {
    async fn accept(server: NamedPipeServer) -> Srv {
        timeout(WAIT, server.connect())
            .await
            .expect("client connects")
            .unwrap();
        let (rd, wr) = tokio::io::split(server);
        Srv {
            rd: BufReader::new(rd),
            wr,
        }
    }

    async fn read_req(&mut self) -> Value {
        let mut line = String::new();
        let n = timeout(WAIT, self.rd.read_line(&mut line))
            .await
            .expect("request arrives")
            .unwrap();
        assert!(n > 0, "client closed the pipe");
        serde_json::from_str(&line).unwrap()
    }

    async fn send(&mut self, v: Value) {
        self.wr
            .write_all(format!("{v}\n").as_bytes())
            .await
            .unwrap();
    }

    async fn reply_ok(&mut self, id: &Value, result: Value) {
        self.send(json!({"id": id, "ok": true, "result": result}))
            .await;
    }

    /// Accepts the client and answers `host.hello`.
    async fn handshake(server: NamedPipeServer) -> Srv {
        let mut s = Srv::accept(server).await;
        let req = s.read_req().await;
        assert_eq!(req["cmd"], "host.hello");
        s.reply_ok(&req["id"], hello_json()).await;
        s
    }
}

fn hello_json() -> Value {
    json!({"protocol": 1, "version": "9.9", "host_name": "fake"})
}

async fn next_event(rx: &async_channel::Receiver<ClientEvent>) -> ClientEvent {
    timeout(WAIT, rx.recv())
        .await
        .expect("event arrives")
        .unwrap()
}

async fn wait_state(
    rx: &async_channel::Receiver<ClientEvent>,
    want: impl Fn(&ConnectionState) -> bool,
) -> ConnectionState {
    loop {
        if let ClientEvent::State(s) = next_event(rx).await {
            if want(&s) {
                return s;
            }
        }
    }
}

fn is_connected(s: &ConnectionState) -> bool {
    matches!(s, ConnectionState::Connected(_))
}

fn is_disconnected(s: &ConnectionState) -> bool {
    matches!(s, ConnectionState::Disconnected)
}

#[tokio::test]
async fn hello_on_connect_yields_connected() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (_h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    assert!(matches!(
        next_event(&rx).await,
        ClientEvent::State(ConnectionState::Connecting)
    ));
    let _srv = Srv::handshake(server).await;
    match wait_state(&rx, is_connected).await {
        ConnectionState::Connected(h) => {
            assert_eq!(h.protocol, 1);
            assert_eq!(h.version, "9.9");
            assert_eq!(h.host_name, "fake");
        }
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn protocol_mismatch_still_connected() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (_h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut s = Srv::accept(server).await;
    let req = s.read_req().await;
    s.reply_ok(
        &req["id"],
        json!({"protocol": 99, "version": "x", "host_name": "h"}),
    )
    .await;
    match wait_state(&rx, is_connected).await {
        ConnectionState::Connected(h) => assert_eq!(h.protocol, 99),
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn call_roundtrip_matches_ids() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let server_task = tokio::spawn(async move {
        let a = srv.read_req().await;
        let b = srv.read_req().await;
        // Answer out of order.
        for req in [&b, &a] {
            let cmd = req["cmd"].clone();
            srv.reply_ok(&req["id"], json!({"echo": cmd})).await;
        }
        srv
    });

    let (ra, rb) = tokio::join!(
        h.call("first", json!({})),
        h.call("second", json!({"x": 1}))
    );
    assert_eq!(ra.unwrap(), json!({"echo": "first"}));
    assert_eq!(rb.unwrap(), json!({"echo": "second"}));
    let _srv = server_task.await.unwrap();
}

#[tokio::test]
async fn error_response_maps_to_err() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let t = tokio::spawn(async move {
        let req = srv.read_req().await;
        assert_eq!(req["cmd"], "clients.unpair");
        assert_eq!(req["args"], json!({"uuid": "u"}));
        srv.send(json!({"id": req["id"], "ok": false, "error": {"code": "not_found", "message": "nope"}}))
            .await;
        srv
    });
    let err = h
        .call("clients.unpair", json!({"uuid": "u"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, "not_found");
    assert_eq!(err.message, "nope");
    let _ = t.await.unwrap();
}

#[tokio::test]
async fn events_are_forwarded() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (_h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;
    srv.send(json!({"event": "pairing.pin_required", "data": {"a": 1}}))
        .await;
    match next_event(&rx).await {
        ClientEvent::HostEvent { name, data } => {
            assert_eq!(name, "pairing.pin_required");
            assert_eq!(data, json!({"a": 1}));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn call_while_disconnected_is_error() {
    let name = unique_pipe(); // nobody serves it
    let (h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    wait_state(&rx, is_disconnected).await;
    let err = timeout(WAIT, h.call("host.status", json!({})))
        .await
        .expect("prompt")
        .unwrap_err();
    assert_eq!(err.code, "disconnected");
}

#[tokio::test]
async fn reconnects_after_server_restart() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (_h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    drop(srv);
    wait_state(&rx, is_disconnected).await;

    let server2 = new_server(&name);
    let _srv2 = Srv::handshake(server2).await;
    wait_state(&rx, is_connected).await;
}

#[tokio::test]
async fn pending_call_fails_promptly_on_disconnect() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let dropper = tokio::spawn(async move {
        let _req = srv.read_req().await;
        drop(srv); // never answers
    });
    let started = std::time::Instant::now();
    let err = timeout(Duration::from_secs(2), h.call("host.status", json!({})))
        .await
        .expect("must not wait for the 5 s timeout")
        .unwrap_err();
    assert_eq!(err.code, "disconnected");
    assert!(started.elapsed() < Duration::from_secs(2));
    dropper.await.unwrap();
}

#[tokio::test]
async fn unanswered_call_times_out() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn_with_timeout(
        &name,
        Duration::from_millis(100),
        Duration::from_millis(200),
    );
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;
    let err = h.call("host.status", json!({})).await.unwrap_err();
    assert_eq!(err.code, "timeout");
    // The request did reach the server.
    assert_eq!(srv.read_req().await["cmd"], "host.status");
}

#[tokio::test]
async fn call_with_timeout_outlives_the_client_timeout() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn_with_timeout(
        &name,
        Duration::from_millis(100),
        Duration::from_millis(200),
    );
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let server_task = tokio::spawn(async move {
        let req = srv.read_req().await;
        // Past the client's 200 ms, within the call's own 2 s.
        tokio::time::sleep(Duration::from_millis(600)).await;
        srv.reply_ok(&req["id"], json!({"saved": true})).await;
        srv
    });
    let result = h
        .call_with_timeout("settings.set", json!({}), Duration::from_secs(2))
        .await;
    assert_eq!(result.unwrap(), json!({"saved": true}));
    let mut srv = server_task.await.unwrap();

    // A short per-call timeout still expires.
    let err = h
        .call_with_timeout("apps.set_cover", json!({}), Duration::from_millis(100))
        .await
        .unwrap_err();
    assert_eq!(err.code, "timeout");
    assert_eq!(srv.read_req().await["cmd"], "apps.set_cover");
}

#[tokio::test]
async fn oversized_line_drops_connection() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (_h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let junk = vec![b'a'; MAX_LINE_BYTES + 1024];
    let writer = tokio::spawn(async move {
        // The client may close mid-write; ignore the error.
        let _ = srv.wr.write_all(&junk).await;
        let _ = srv.wr.write_all(b"\n").await;
        srv
    });
    wait_state(&rx, is_disconnected).await;
    let _ = writer.await;
}

#[tokio::test]
async fn three_mib_response_round_trips() {
    let name = unique_pipe();
    let server = new_server(&name);
    let (h, rx) = ClientHandle::spawn(&name, Duration::from_millis(100));
    let mut srv = Srv::handshake(server).await;
    wait_state(&rx, is_connected).await;

    let big = "A".repeat(3 * 1024 * 1024);
    let sent = big.clone();
    let t = tokio::spawn(async move {
        let req = srv.read_req().await;
        srv.reply_ok(&req["id"], json!({"png_base64": sent})).await;
        srv
    });
    let got = h
        .call("apps.get_cover", json!({"uuid": "u"}))
        .await
        .unwrap();
    assert_eq!(got["png_base64"].as_str().map(str::len), Some(big.len()));
    let _srv = t.await.unwrap();
}
