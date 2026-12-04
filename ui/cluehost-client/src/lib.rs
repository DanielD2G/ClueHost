//! Cliente del canal de control local de ClueHost (named pipe, un JSON por linea).
//!
//! `ClientHandle::spawn` arranca un hilo con su propio runtime tokio, conecta al pipe,
//! manda `host.hello`, reenvia eventos y reconecta solo. Las llamadas (`call`) son
//! independientes del ejecutor del llamador: solo usan canales y no necesitan tokio.

use cluehost_proto::{
    decode_line, encode_request, ErrorBody, Hello, Incoming, Request, MAX_LINE_BYTES,
};
use serde_json::Value;
use std::collections::HashMap;
use std::io;
use std::os::windows::io::RawHandle;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, GENERIC_READ, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_WRITE_DATA, OPEN_EXISTING,
};

/// Plazo de una llamada sin respuesta.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Plazo para llamadas que escriben a disco o convierten imagenes (`settings.set`,
/// `apps.set_cover`), con `call_with_timeout`.
pub const SLOW_CALL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionState {
    Connecting,
    /// Conectado y con `host.hello` respondido (aunque `protocol` no coincida con
    /// `PROTOCOL_VERSION`: la app decide si avisa).
    Connected(Hello),
    Disconnected,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    State(ConnectionState),
    HostEvent { name: String, data: Value },
}

struct CallMsg {
    cmd: String,
    args: Value,
    /// `None`: el plazo del cliente.
    timeout: Option<Duration>,
    reply: oneshot::Sender<Result<Value, ErrorBody>>,
}

/// Asa clonable hacia el hilo del cliente. Al soltar todas las copias el hilo termina.
#[derive(Clone)]
pub struct ClientHandle {
    tx: mpsc::UnboundedSender<CallMsg>,
}

fn err(code: &str, message: &str) -> ErrorBody {
    ErrorBody {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

impl ClientHandle {
    /// Arranca un hilo propio con un runtime tokio de un hilo. Conecta a `pipe_name`,
    /// manda `host.hello` al conectar y reintenta cada `retry` si no hay servidor o se corta.
    pub fn spawn(
        pipe_name: &str,
        retry: Duration,
    ) -> (ClientHandle, async_channel::Receiver<ClientEvent>) {
        Self::spawn_with_timeout(pipe_name, retry, CALL_TIMEOUT)
    }

    /// Como `spawn`, con plazo de llamada configurable (para pruebas).
    pub fn spawn_with_timeout(
        pipe_name: &str,
        retry: Duration,
        call_timeout: Duration,
    ) -> (ClientHandle, async_channel::Receiver<ClientEvent>) {
        let (tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = async_channel::unbounded();
        let worker = Worker {
            name: pipe_name.to_owned(),
            retry,
            call_timeout,
            cmd_rx,
            events: ev_tx,
            emitted_disconnected: false,
        };
        std::thread::Builder::new()
            .name("cluehost-client".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(worker.run());
            })
            .expect("spawn client thread");
        (ClientHandle { tx }, ev_rx)
    }

    /// Error code "disconnected" si no hay conexion; sin respuesta a tiempo, "timeout".
    pub async fn call(&self, cmd: &str, args: Value) -> Result<Value, ErrorBody> {
        self.send_call(cmd, args, None).await
    }

    /// Como `call`, con plazo propio para esta llamada.
    pub async fn call_with_timeout(
        &self,
        cmd: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, ErrorBody> {
        self.send_call(cmd, args, Some(timeout)).await
    }

    async fn send_call(
        &self,
        cmd: &str,
        args: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, ErrorBody> {
        let (reply, rx) = oneshot::channel();
        let msg = CallMsg {
            cmd: cmd.to_owned(),
            args,
            timeout,
            reply,
        };
        if self.tx.send(msg).is_err() {
            return Err(err("disconnected", "client stopped"));
        }
        rx.await
            .unwrap_or_else(|_| Err(err("disconnected", "client stopped")))
    }
}

enum Reply {
    User(oneshot::Sender<Result<Value, ErrorBody>>),
    Hello,
}

struct Pending {
    reply: Reply,
    deadline: Instant,
}

enum ReadMsg {
    Line(String),
    Closed,
}

enum SessionEnd {
    Lost,
    HandlesGone,
}

struct Worker {
    name: String,
    retry: Duration,
    call_timeout: Duration,
    cmd_rx: mpsc::UnboundedReceiver<CallMsg>,
    events: async_channel::Sender<ClientEvent>,
    emitted_disconnected: bool,
}

impl Worker {
    fn emit(&self, ev: ClientEvent) {
        // Si la app soltó el receptor no hay a quien avisar; seguimos sirviendo llamadas.
        let _ = self.events.try_send(ev);
    }

    fn set_disconnected(&mut self) {
        if !self.emitted_disconnected {
            self.emitted_disconnected = true;
            self.emit(ClientEvent::State(ConnectionState::Disconnected));
        }
    }

    async fn run(mut self) {
        self.emit(ClientEvent::State(ConnectionState::Connecting));
        loop {
            if let Ok(pipe) = open_pipe(&self.name).await {
                if let SessionEnd::HandlesGone = self.session(pipe).await {
                    return;
                }
            }
            self.set_disconnected();
            if !self.wait_retry().await {
                return;
            }
        }
    }

    /// Espera `retry` contestando "disconnected" a las llamadas que lleguen.
    /// Devuelve false si ya no quedan asas.
    async fn wait_retry(&mut self) -> bool {
        let sleep = tokio::time::sleep(self.retry);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => return true,
                msg = self.cmd_rx.recv() => match msg {
                    None => return false,
                    Some(m) => {
                        let _ = m.reply.send(Err(err("disconnected", "not connected to the host")));
                    }
                },
            }
        }
    }

    async fn session(&mut self, pipe: NamedPipeClient) -> SessionEnd {
        let (rd, wr) = tokio::io::split(pipe);
        let (line_tx, mut line_rx) = mpsc::channel::<ReadMsg>(64);
        let reader = tokio::spawn(read_loop(rd, line_tx));
        let (out_tx, out_rx) = mpsc::unbounded_channel::<String>();
        let mut writer = tokio::spawn(write_loop(wr, out_rx));

        let mut pending: HashMap<u64, Pending> = HashMap::new();
        let mut next_id: u64 = 1;

        let hello = Request {
            id: next_id,
            cmd: "host.hello".into(),
            args: Value::Object(Default::default()),
        };
        pending.insert(
            next_id,
            Pending {
                reply: Reply::Hello,
                deadline: Instant::now() + self.call_timeout,
            },
        );
        next_id += 1;
        let mut end = SessionEnd::Lost;
        if out_tx.send(encode_request(&hello)).is_ok() {
            loop {
                let next_deadline = pending.values().map(|p| p.deadline).min();
                tokio::select! {
                    msg = line_rx.recv() => match msg {
                        Some(ReadMsg::Line(l)) => {
                            if !self.on_line(&l, &mut pending) { break; }
                        }
                        Some(ReadMsg::Closed) | None => break,
                    },
                    msg = self.cmd_rx.recv() => match msg {
                        None => { end = SessionEnd::HandlesGone; break; }
                        Some(m) => {
                            let id = next_id;
                            next_id += 1;
                            let line = encode_request(&Request { id, cmd: m.cmd, args: m.args });
                            if out_tx.send(line).is_err() {
                                let _ = m.reply.send(Err(err("disconnected", "connection lost")));
                                break;
                            }
                            pending.insert(id, Pending {
                                reply: Reply::User(m.reply),
                                deadline: Instant::now() + m.timeout.unwrap_or(self.call_timeout),
                            });
                        }
                    },
                    _ = &mut writer => break,
                    _ = sleep_until_opt(next_deadline) => {
                        if !expire(&mut pending) { break; }
                    }
                }
            }
        }

        reader.abort();
        writer.abort();
        for (_, p) in pending.drain() {
            if let Reply::User(tx) = p.reply {
                let _ = tx.send(Err(err("disconnected", "connection lost")));
            }
        }
        end
    }

    /// Procesa una linea del host. Devuelve false si hay que cortar la conexion.
    fn on_line(&mut self, line: &str, pending: &mut HashMap<u64, Pending>) -> bool {
        // Lineas ilegibles o de forma desconocida se ignoran: un host mas nuevo puede
        // agregar mensajes que este cliente no entiende.
        match decode_line(line) {
            Ok(Incoming::Response {
                id: Some(id),
                result,
            }) => match pending.remove(&id) {
                Some(Pending {
                    reply: Reply::User(tx),
                    ..
                }) => {
                    let _ = tx.send(result);
                    true
                }
                Some(Pending {
                    reply: Reply::Hello,
                    ..
                }) => {
                    match result
                        .ok()
                        .and_then(|v| serde_json::from_value::<Hello>(v).ok())
                    {
                        Some(h) => {
                            self.emitted_disconnected = false;
                            self.emit(ClientEvent::State(ConnectionState::Connected(h)));
                            true
                        }
                        None => false,
                    }
                }
                None => true,
            },
            Ok(Incoming::Response { id: None, .. }) | Err(_) => true,
            Ok(Incoming::Event { name, data }) => {
                self.emit(ClientEvent::HostEvent { name, data });
                true
            }
        }
    }
}

/// Vence las llamadas con plazo cumplido. Devuelve false si venció el hello.
fn expire(pending: &mut HashMap<u64, Pending>) -> bool {
    let now = Instant::now();
    let expired: Vec<u64> = pending
        .iter()
        .filter(|(_, p)| p.deadline <= now)
        .map(|(id, _)| *id)
        .collect();
    let mut ok = true;
    for id in expired {
        match pending.remove(&id).map(|p| p.reply) {
            Some(Reply::User(tx)) => {
                let _ = tx.send(Err(err("timeout", "the host did not answer in time")));
            }
            Some(Reply::Hello) => ok = false,
            None => {}
        }
    }
    ok
}

async fn sleep_until_opt(deadline: Option<Instant>) {
    match deadline {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

/// Lee lineas con tope `MAX_LINE_BYTES`; una linea mas larga corta la conexion.
async fn read_loop<R: AsyncRead + Unpin>(rd: R, tx: mpsc::Sender<ReadMsg>) {
    let mut rd = BufReader::new(rd);
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let avail = match rd.fill_buf().await {
            Ok(b) if !b.is_empty() => b,
            _ => break,
        };
        match avail.iter().position(|&b| b == b'\n') {
            Some(i) => {
                buf.extend_from_slice(&avail[..i]);
                rd.consume(i + 1);
                if buf.len() > MAX_LINE_BYTES {
                    break;
                }
                let line = String::from_utf8_lossy(&buf).into_owned();
                buf.clear();
                if tx.send(ReadMsg::Line(line)).await.is_err() {
                    return;
                }
            }
            None => {
                let n = avail.len();
                buf.extend_from_slice(avail);
                rd.consume(n);
                if buf.len() > MAX_LINE_BYTES {
                    break;
                }
            }
        }
    }
    let _ = tx.send(ReadMsg::Closed).await;
}

async fn write_loop<W: AsyncWrite + Unpin>(mut wr: W, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = rx.recv().await {
        if wr.write_all(line.as_bytes()).await.is_err() || wr.flush().await.is_err() {
            return;
        }
    }
}

/// Abre el pipe pidiendo solo `GENERIC_READ | FILE_WRITE_DATA`.
///
/// El host da al usuario de la consola `0x0012019B`, sin `FILE_CREATE_PIPE_INSTANCE`;
/// `ClientOptions::open` de tokio pide `GENERIC_WRITE`, que incluye ese derecho y
/// seria denegado, asi que se usa `CreateFileW` directamente.
async fn open_pipe(name: &str) -> io::Result<NamedPipeClient> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut attempts = 0;
    loop {
        // SAFETY: `wide` es una cadena UTF-16 terminada en cero y viva durante la llamada;
        // los punteros opcionales son nulos.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | FILE_WRITE_DATA,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            // SAFETY: `handle` es un HANDLE de pipe valido, recien abierto con
            // FILE_FLAG_OVERLAPPED y que nadie mas posee; `NamedPipeClient` toma
            // la propiedad y lo cierra al soltarse. Estamos dentro de un runtime tokio.
            return unsafe { NamedPipeClient::from_raw_handle(handle as RawHandle) };
        }
        let e = io::Error::last_os_error();
        attempts += 1;
        // Todas las instancias ocupadas: reintento breve antes de rendirse.
        if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && attempts < 20 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        }
        return Err(e);
    }
}
