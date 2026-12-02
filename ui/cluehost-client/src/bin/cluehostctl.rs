//! Herramienta de linea de comandos para el canal de control de ClueHost.

use cluehost_client::{ClientEvent, ClientHandle, ConnectionState};
use cluehost_proto::PIPE_NAME;
use serde_json::{json, Value};
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "Usage: cluehostctl [--pipe <name>] <command>

Commands:
  status                      Host status
  pin <PIN> [--name <NAME>]   Submit the pairing PIN
  clients                     List paired clients
  unpair <uuid>               Unpair a client
  watch                       Print connection state and host events
  --help                      Show this help";

const CONNECT_WAIT: Duration = Duration::from_secs(3);

enum Cmd {
    Call(&'static str, Value),
    Watch,
}

fn parse(args: &[String]) -> Result<Cmd, String> {
    let mut it = args.iter().map(String::as_str);
    let name = it.next().ok_or("missing command")?;
    let rest: Vec<&str> = it.collect();
    match (name, rest.as_slice()) {
        ("status", []) => Ok(Cmd::Call("host.status", json!({}))),
        ("clients", []) => Ok(Cmd::Call("clients.list", json!({}))),
        ("watch", []) => Ok(Cmd::Watch),
        ("unpair", [uuid]) => Ok(Cmd::Call("clients.unpair", json!({ "uuid": uuid }))),
        ("pin", [pin]) => Ok(Cmd::Call("pairing.submit_pin", json!({ "pin": pin }))),
        ("pin", [pin, "--name", n]) => {
            Ok(Cmd::Call("pairing.submit_pin", json!({ "pin": pin, "name": n })))
        }
        _ => Err(format!("invalid arguments for '{name}'")),
    }
}

fn state_json(s: &ConnectionState) -> Value {
    match s {
        ConnectionState::Connecting => json!({"state": "connecting"}),
        ConnectionState::Disconnected => json!({"state": "disconnected"}),
        ConnectionState::Connected(h) => json!({
            "state": "connected",
            "protocol": h.protocol,
            "version": h.version,
            "host_name": h.host_name,
        }),
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut pipe = PIPE_NAME.to_owned();
    if args.first().map(String::as_str) == Some("--pipe") {
        if args.len() < 2 {
            eprintln!("--pipe needs a value\n\n{USAGE}");
            return ExitCode::from(2);
        }
        pipe = args[1].clone();
        args.drain(..2);
    }
    let cmd = match parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(run(&pipe, cmd))
}

async fn run(pipe: &str, cmd: Cmd) -> ExitCode {
    let (handle, events) = ClientHandle::spawn(pipe, Duration::from_secs(1));
    match cmd {
        Cmd::Watch => {
            while let Ok(ev) = events.recv().await {
                let v = match ev {
                    ClientEvent::State(s) => state_json(&s),
                    ClientEvent::HostEvent { name, data } => json!({"event": name, "data": data}),
                };
                println!("{v}");
            }
            ExitCode::SUCCESS
        }
        Cmd::Call(name, args) => {
            let connected = tokio::time::timeout(CONNECT_WAIT, async {
                while let Ok(ev) = events.recv().await {
                    if matches!(ev, ClientEvent::State(ConnectionState::Connected(_))) {
                        return true;
                    }
                }
                false
            })
            .await
            .unwrap_or(false);
            if !connected {
                eprintln!("cannot reach the ClueHost control pipe ({pipe})");
                return ExitCode::from(2);
            }
            match handle.call(name, args).await {
                Ok(v) => {
                    println!("{v}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("{}", json!({"error": {"code": e.code, "message": e.message}}));
                    ExitCode::from(1)
                }
            }
        }
    }
}
