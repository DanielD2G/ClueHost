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
  call <command> [json-args]  Send any control command; args must be a JSON object
  watch                       Print connection state and host events
  --help                      Show this help";

const CONNECT_WAIT: Duration = Duration::from_secs(3);

enum Cmd {
    Call(&'static str, Value),
    /// Generic `call`: host errors go to stderr as `error: <code>: <message>`.
    Generic(String, Value),
    Watch,
}

const ARGS_NOT_OBJECT: &str = "args must be a JSON object";

/// Parses the optional JSON args of `call`: absent means `{}`, anything but an object is rejected.
fn parse_call_args(raw: Option<&str>) -> Result<Value, &'static str> {
    match raw {
        None => Ok(json!({})),
        Some(text) => match serde_json::from_str::<Value>(text) {
            Ok(v) if v.is_object() => Ok(v),
            _ => Err(ARGS_NOT_OBJECT),
        },
    }
}

fn parse(args: &[String]) -> Result<Cmd, String> {
    let mut it = args.iter().map(String::as_str);
    let name = it.next().ok_or("missing command")?;
    let rest: Vec<&str> = it.collect();
    match (name, rest.as_slice()) {
        ("status", []) => Ok(Cmd::Call("host.status", json!({}))),
        ("clients", []) => Ok(Cmd::Call("clients.list", json!({}))),
        ("watch", []) => Ok(Cmd::Watch),
        ("call", [cmd]) => Ok(Cmd::Generic((*cmd).to_owned(), parse_call_args(None)?)),
        ("call", [cmd, json_args]) => Ok(Cmd::Generic(
            (*cmd).to_owned(),
            parse_call_args(Some(json_args))?,
        )),
        ("unpair", [uuid]) => Ok(Cmd::Call("clients.unpair", json!({ "uuid": uuid }))),
        ("pin", [pin]) => Ok(Cmd::Call("pairing.submit_pin", json!({ "pin": pin }))),
        ("pin", [pin, "--name", n]) => Ok(Cmd::Call(
            "pairing.submit_pin",
            json!({ "pin": pin, "name": n }),
        )),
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
        Err(e) if e == ARGS_NOT_OBJECT => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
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
        Cmd::Call(..) | Cmd::Generic(..) => {
            let (generic, name, args) = match cmd {
                Cmd::Call(n, a) => (false, n.to_owned(), a),
                Cmd::Generic(n, a) => (true, n, a),
                Cmd::Watch => unreachable!(),
            };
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
            match handle.call(&name, args).await {
                Ok(v) if generic => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())
                    );
                    ExitCode::SUCCESS
                }
                Ok(v) => {
                    println!("{v}");
                    ExitCode::SUCCESS
                }
                Err(e) if generic => {
                    eprintln!("error: {}: {}", e.code, e.message);
                    ExitCode::from(1)
                }
                Err(e) => {
                    println!(
                        "{}",
                        json!({"error": {"code": e.code, "message": e.message}})
                    );
                    ExitCode::from(1)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_args_default_to_empty_object() {
        assert_eq!(parse_call_args(None), Ok(json!({})));
    }

    #[test]
    fn call_args_accept_objects() {
        assert_eq!(parse_call_args(Some(r#"{"a":1}"#)), Ok(json!({"a": 1})));
        assert_eq!(parse_call_args(Some("{}")), Ok(json!({})));
    }

    #[test]
    fn call_args_reject_non_objects_and_garbage() {
        for bad in ["[1]", "3", "\"x\"", "null", "{oops", ""] {
            assert_eq!(parse_call_args(Some(bad)), Err(ARGS_NOT_OBJECT), "{bad}");
        }
    }
}
