# ClueHost app nativa — Etapa 1 (canal de control + emparejar) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Emparejar la tablet desde una app nativa (Rust/GPUI, estética de Clue) que le habla al host por un named pipe local, sin tocar todavía la web.

**Architecture:** El host suma un servidor de control por named pipe (`\\.\pipe\ClueHost.Control`, JSON por líneas, versión de protocolo 1), con un despachador puro y testeable en C++ y una capa Win32 fina. Del lado Rust, un workspace `ui/` con tres crates: `cluehost-proto` (tipos y códec), `cluehost-client` (cliente del pipe en un hilo propio con tokio, más la herramienta `cluehostctl`) y `cluehost-app` (GPUI + tray).

**Tech Stack:** C++ (MSYS2 UCRT64, CMake/Ninja, nlohmann::json, GTest), Win32 named pipes con I/O overlapped; Rust stable (toolchain MSVC), `gpui` + `gpui-component`, `tokio` (named pipes), `serde`/`serde_json`, `tray-icon`.

**Spec:** `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`

Este plan cubre solo la **etapa 1** del diseño. Las etapas 2 a 6 llevan su propio plan. El diseño lista `pairing.request_otp`; acá se deja afuera porque el usuario empareja con PIN y nada lo usaría todavía.

## Global Constraints

- Solo Windows. ClueHost corre como SYSTEM en la sesión del usuario; la app corre como el usuario.
- Pipe: `\\.\pipe\ClueHost.Control`, modo byte, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_OVERLAPPED`. ACL: SYSTEM y Administradores con acceso total, y el usuario de la sesión de consola con lectura y escritura. Nada más.
- Mensajes: un objeto JSON por línea (`\n`), UTF-8. Línea máxima: 1 MiB; una línea más larga cierra esa conexión.
- Pedido `{"id": <int>, "cmd": "<str>", "args": {...}}`; respuesta `{"id": <int>, "ok": true, "result": {...}}` o `{"id": <int>, "ok": false, "error": {"code": "<str>", "message": "<str>"}}`; evento `{"event": "<str>", "data": {...}}`, sin `id`.
- `PROTOCOL_VERSION = 1`.
- Regla de frontera: el host nunca abre una ruta de archivo ni ejecuta nada que mande un cliente del pipe.
- El servidor de control no toca el camino caliente: sus hilos corren con prioridad normal y nunca toman locks del pipeline de video, audio o entrada.
- La web (`confighttp`) sigue funcionando sin cambios en esta etapa.
- Textos de la app en español (voseo, como el resto de Clue).
- Tema de la app (exacto): fondo `#0B0F14`, superficie `#151C27`, tarjeta `#1A2230`, fila blanco 8 % (`#14FFFFFF`), divisor blanco 12 % (`#1FFFFFFF`), acento `#7CC4FF`, texto `#FFFFFF`, texto tenue blanco 70 %, brillo de foco `#E8F1FF`, radio de tarjeta 14 px, filas de 52–60 px, botones píldora.
- Versión de Rust, `gpui` y `gpui-component`: fijadas exactas en `ui/rust-toolchain.toml` y `ui/Cargo.toml` (commit de `Cargo.lock`).
- Trabajo en una rama nueva `feat/native-ui-stage1` creada desde `feat/optimistic-elbakyan-ae48d6`.

## Review Focus

1. **El host no está corriendo o se reinicia con la app abierta:** la app muestra "ClueHost no está corriendo" y reintenta cada 2 s sin trabarse; al volver, se reconecta sola y refresca. Lo prueba Task 5 (`reconnects_after_server_restart`).
2. **PIN enviado sin ningún pedido pendiente:** error `no_pending_pairing` y el texto "No hay ningún dispositivo esperando. Iniciá el emparejamiento desde la tablet." Lo prueban Task 2 (`submit_pin_without_pending_is_error`) y Task 7 (`error_text_for_no_pending`).
3. **Una línea malformada o gigante de un cliente:** ese cliente recibe un error o se lo desconecta; el host sigue atendiendo a los demás. Lo prueban Task 1 (`malformed_json_returns_bad_json`) y Task 3 (`oversized_line_drops_only_that_client`).
4. **Un cliente que deja de leer mientras se emiten eventos:** el host lo suelta después de 1 s de escritura bloqueada y los demás siguen recibiendo. Lo prueba Task 3 (`stalled_client_does_not_block_broadcast`).
5. **Abrir la app dos veces:** la segunda instancia trae al frente a la primera y sale. Lo prueba Task 6 (`second_instance_signals_first`).

---

### Task 1: Despachador del protocolo de control (host, puro)

**Files:**
- Create: `src/control/control_protocol.h`, `src/control/control_protocol.cpp`
- Modify: `cmake/compile_definitions/common.cmake` (sumar los dos archivos a la lista de fuentes, junto a `src/nvhttp.cpp`)
- Modify: `tests/CMakeLists.txt` (registrar `test_fast_control_protocol`, como `test_fast_thread_safe`, con `PRODUCT_SOURCES src/control/control_protocol.cpp` y `LINK_LIBRARIES GTest::gtest nlohmann_json::nlohmann_json`)
- Test: `tests/unit/test_control_protocol.cpp`

**Interfaces:**
- Produces:
  ```cpp
  namespace control {
    constexpr int PROTOCOL_VERSION = 1;
    constexpr std::size_t MAX_LINE_BYTES = 1 << 20;
    struct command_error: std::runtime_error {
      std::string code;
      command_error(std::string code, std::string message);
    };
    using handler_t = std::function<nlohmann::json(const nlohmann::json &args)>;  // throws command_error
    class dispatcher_t {
    public:
      void add(std::string cmd, handler_t handler);
      std::string handle_line(std::string_view line) const;  // always one response line, ending in '\n'
    };
    std::string event_line(std::string_view name, const nlohmann::json &data);  // ends in '\n'
  }
  ```
- Error codes que produce el despachador: `bad_json`, `bad_request` (falta `id` entero o `cmd` string, o `args` no es objeto), `unknown_command`, `internal` (el handler tiró algo que no es `command_error`). Si el JSON no se pudo leer, la respuesta lleva `"id": null`.

- [ ] **Step 1: Write the failing tests**

```cpp
TEST(ControlProtocol, dispatches_to_handler) {
  control::dispatcher_t d;
  d.add("echo", [](const nlohmann::json &a) { return nlohmann::json {{"v", a.at("v")}}; });
  auto r = nlohmann::json::parse(d.handle_line(R"({"id":7,"cmd":"echo","args":{"v":3}})"));
  EXPECT_EQ(r["id"], 7); EXPECT_EQ(r["ok"], true); EXPECT_EQ(r["result"]["v"], 3);
}
TEST(ControlProtocol, missing_args_is_empty_object) { /* {"id":1,"cmd":"echo0"} -> handler gets {} */ }
TEST(ControlProtocol, malformed_json_returns_bad_json) {
  auto r = nlohmann::json::parse(control::dispatcher_t {}.handle_line("{nope"));
  EXPECT_TRUE(r["id"].is_null()); EXPECT_EQ(r["ok"], false); EXPECT_EQ(r["error"]["code"], "bad_json");
}
TEST(ControlProtocol, missing_cmd_returns_bad_request) { /* {"id":2} -> bad_request, id 2 */ }
TEST(ControlProtocol, unknown_command) { /* {"id":3,"cmd":"x"} -> unknown_command */ }
TEST(ControlProtocol, command_error_is_reported) { /* handler throws command_error("wrong","msg") -> code "wrong", message "msg" */ }
TEST(ControlProtocol, other_exception_is_internal) { /* handler throws std::runtime_error -> code "internal" */ }
TEST(ControlProtocol, responses_end_with_newline_and_have_no_inner_newline) { /* last char '\n', only one '\n' */ }
TEST(ControlProtocol, event_line_shape) {
  auto e = nlohmann::json::parse(control::event_line("pairing.pin_required", nlohmann::json::object()));
  EXPECT_EQ(e["event"], "pairing.pin_required"); EXPECT_TRUE(e["data"].is_object()); EXPECT_FALSE(e.contains("id"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cmake -B build -G Ninja -DBUILD_TESTS=ON && cmake --build build --target test_fast_control_protocol` (desde MSYS2 UCRT64)
Expected: falla de compilación, `control_protocol.h` no existe.

- [ ] **Step 3: Implement `dispatcher_t`, `command_error` y `event_line`**

Serializar con `dump()` sin indentación, así la respuesta nunca tiene saltos de línea internos.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_fast_control_protocol && ./build/tests/test_fast_control_protocol.exe`
Expected: todos PASS.

- [ ] **Step 5: Commit**

```bash
git add src/control/control_protocol.* tests/unit/test_control_protocol.cpp tests/CMakeLists.txt cmake/compile_definitions/common.cmake
git commit -m "feat(control): Line-delimited JSON dispatcher for the local control channel"
```

---

### Task 2: Comandos de host y emparejamiento + ganchos en nvhttp

**Files:**
- Create: `src/control/control_commands.h`, `src/control/control_commands.cpp`
- Modify: `src/nvhttp.h`, `src/nvhttp.cpp` (sumar `has_pending_pairing()`; publicar el evento junto a `system_tray::update_tray_require_pin()` en `nvhttp.cpp:4404`)
- Modify: `cmake/compile_definitions/common.cmake`, `tests/CMakeLists.txt` (`test_fast_control_commands`, fuentes `control_protocol.cpp` + `control_commands.cpp`)
- Test: `tests/unit/test_control_commands.cpp`

**Interfaces:**
- Consumes: `control::dispatcher_t`, `control::command_error` (Task 1).
- Produces:
  ```cpp
  namespace control {
    struct host_backend_t {
      std::function<std::string()> version;          // PROJECT_VERSION
      std::function<std::string()> host_name;        // config::nvhttp.sunshine_name
      std::function<bool()> streaming;               // rtsp_stream::session_count() > 0
      std::function<bool()> has_pending_pairing;     // nvhttp::has_pending_pairing
      std::function<bool(std::string pin, std::string name)> submit_pin;  // nvhttp::pin
      std::function<nlohmann::json()> list_clients;  // nvhttp::get_all_clients
      std::function<bool(std::string uuid)> unpair;  // nvhttp::unpair_client
      std::function<bool()> unpair_all;              // nvhttp::erase_all_clients
      std::function<bool(std::string uuid, std::string name)> rename;  // see Step 3
      std::function<void()> restart;                 // same path the tray "Restart" uses
    };
    void register_host_commands(dispatcher_t &d, host_backend_t backend);
    host_backend_t make_real_host_backend();         // wires the functions above
    // Event sink, set by the pipe server (Task 3). No-op until set. Thread-safe.
    void set_event_sink(std::function<void(std::string line)> sink);
    void publish_event(std::string_view name, const nlohmann::json &data = nlohmann::json::object());
  }
  namespace nvhttp { bool has_pending_pairing(); }
  ```
- Comandos y resultados (exactos):

| cmd | args | result | errores |
|---|---|---|---|
| `host.hello` | — | `{"protocol": 1, "version": str, "host_name": str}` | — |
| `host.status` | — | `{"streaming": bool, "pairing_pending": bool}` | — |
| `host.restart` | — | `{}` (responde antes de reiniciar) | — |
| `pairing.pending` | — | `{"pending": bool}` | — |
| `pairing.submit_pin` | `pin` (4 dígitos), `name` (no vacío, ≤ 64) | `{}` | `invalid_args`, `no_pending_pairing`, `pin_rejected` |
| `clients.list` | — | `{"clients": [{"uuid", "name", "connected": bool}]}` | — |
| `clients.unpair` | `uuid` | `{}` | `invalid_args`, `not_found` |
| `clients.unpair_all` | — | `{}` | `failed` |
| `clients.rename` | `uuid`, `name` (no vacío, ≤ 64) | `{}` | `invalid_args`, `not_found` |

- Eventos: `pairing.pin_required` (`{}`), `clients.changed` (`{}`, después de emparejar con éxito, desemparejar o renombrar).

- [ ] **Step 1: Write the failing tests** (backend falso armado en el test)

```cpp
TEST(ControlCommands, hello_reports_protocol_version) { /* result.protocol == 1, version/host_name from backend */ }
TEST(ControlCommands, submit_pin_without_pending_is_error) {
  // has_pending_pairing -> false; submit_pin must not be called
  // {"cmd":"pairing.submit_pin","args":{"pin":"1234","name":"Tablet"}} -> error.code "no_pending_pairing"
}
TEST(ControlCommands, submit_pin_rejects_non_four_digits) { /* "123", "12a4", "12345" -> invalid_args */ }
TEST(ControlCommands, submit_pin_rejected_by_nvhttp) { /* pending true, submit_pin false -> pin_rejected */ }
TEST(ControlCommands, submit_pin_ok_publishes_clients_changed) { /* sink receives one line with event "clients.changed" */ }
TEST(ControlCommands, list_clients_maps_fields) { /* backend json with extra fields -> only uuid,name,connected */ }
TEST(ControlCommands, unpair_unknown_is_not_found) { /* unpair -> false -> not_found */ }
TEST(ControlCommands, rename_validates_name) { /* "" and 65 chars -> invalid_args */ }
TEST(ControlCommands, publish_without_sink_is_noop) {}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cmake --build build --target test_fast_control_commands`
Expected: falla de compilación, `control_commands.h` no existe.

- [ ] **Step 3: Implement**

- `register_host_commands` y `publish_event`/`set_event_sink` (sink protegido por mutex).
- `nvhttp::has_pending_pairing()`: toma `pairing_sessions_mutex`, llama `expire_pairing_sessions_locked(now)` y devuelve `!map_id_sess.empty()`.
- En `nvhttp.cpp:4404`, junto al aviso del tray: `control::publish_event("pairing.pin_required");`.
- `make_real_host_backend().rename`: busca el cliente en `nvhttp::get_all_clients()` y llama `nvhttp::update_device_info` pasándole todos sus campos actuales sin cambios salvo `name`. Si no está, devuelve `false`.
- `restart`: usar el mismo camino que el ítem "Restart" del tray (`src/system_tray.cpp`).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_fast_control_commands && ./build/tests/test_fast_control_commands.exe`
Expected: todos PASS. Compilar también el target principal (`cmake --build build`) para verificar el gancho en `nvhttp.cpp`.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(control): Host and pairing commands, pin-required event from nvhttp"
```

---

### Task 3: Servidor del named pipe (Win32) y arranque en `main`

**Files:**
- Create: `src/platform/windows/control_pipe_server.h`, `src/platform/windows/control_pipe_server.cpp`
- Modify: `cmake/compile_definitions/windows.cmake` (junto a `ipc/pipes.cpp`)
- Modify: `src/main.cpp` (arrancar después de `nvhttp::start` en `main.cpp:1132`; parar antes de `httpThread.join()` en `main.cpp:1257`)
- Modify: `tests/CMakeLists.txt` (`test_component_control_pipe`, categoría COMPONENT, fuentes: protocolo + servidor)
- Test: `tests/unit/platform/windows/test_control_pipe_server.cpp`

**Interfaces:**
- Consumes: `control::dispatcher_t` (Task 1), `control::set_event_sink`, `register_host_commands`, `make_real_host_backend` (Task 2).
- Produces:
  ```cpp
  namespace control {
    class pipe_server_t {
    public:
      // pipe_name sin el prefijo; producción usa "ClueHost.Control". Los tests usan un nombre único.
      pipe_server_t(std::string pipe_name, const dispatcher_t &dispatcher);
      bool start();   // false si no pudo crear la primera instancia
      void stop();    // cancela todo el I/O y une los hilos; idempotente
      void broadcast(const std::string &line);  // a todas las conexiones vivas
      ~pipe_server_t();
    };
  }
  ```
- Comportamiento:
  - Un hilo acepta conexiones (`CreateNamedPipeW` + `ConnectNamedPipe` overlapped); hasta 8 conexiones simultáneas.
  - Un hilo por conexión lee con I/O overlapped, arma líneas y responde con `dispatcher.handle_line`.
  - Escrituras (respuestas y broadcast) bajo un mutex por conexión, overlapped, esperando como máximo 1 s; si vence, se cierra esa conexión.
  - Una línea de más de `MAX_LINE_BYTES` sin `\n` cierra esa conexión.
  - ACL (SDDL): `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;<SID>)`. `<SID>`: si el proceso corre como SYSTEM, el del usuario de `WTSGetActiveConsoleSessionId()` vía `WTSQueryUserToken` + `GetTokenInformation(TokenUser)`; si no (desarrollo), el usuario del proceso. Si no se puede obtener un SID, no se crea el pipe y se loguea error.
  - En `main`: `pipe_server_t` con el despachador de Task 2; `control::set_event_sink` apunta a `broadcast`. Si `start()` falla, se loguea y el host sigue (la web sigue sirviendo).

- [ ] **Step 1: Write the failing tests** (cliente del test con `CreateFileW` overlapped sobre `\\.\pipe\<nombre único>`)

```cpp
TEST(ControlPipeServer, request_response_roundtrip) { /* echo handler; send line; read one line; ok:true */ }
TEST(ControlPipeServer, two_clients_are_served_independently) {}
TEST(ControlPipeServer, broadcast_reaches_all_clients) { /* 2 clients each read the event line */ }
TEST(ControlPipeServer, oversized_line_drops_only_that_client) { /* client A sends 1 MiB+1 without '\n' -> A sees EOF; B still gets responses */ }
TEST(ControlPipeServer, stalled_client_does_not_block_broadcast) { /* A never reads; broadcast 4 MiB worth of events; B receives within 3 s */ }
TEST(ControlPipeServer, stop_is_prompt_with_connected_clients) { /* stop() returns within 2 s */ }
```

`PIPE_REJECT_REMOTE_CLIENTS` y el SDDL no se pueden verificar bien desde un test local: el revisor los chequea en el código.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cmake -B build -DSUNSHINE_TEST_ENABLE_COMPONENT=ON && cmake --build build --target test_component_control_pipe`
Expected: falla de compilación, `control_pipe_server.h` no existe.

- [ ] **Step 3: Implement `pipe_server_t` y el arranque en `main.cpp`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_component_control_pipe && ./build/tests/test_component_control_pipe.exe`
Expected: todos PASS. Después `cmake --build build` y arrancar el host a mano; en el log aparece la creación de `\\.\pipe\ClueHost.Control`.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(control): Named pipe server for the control channel, started with the host"
```

---

### Task 4: Toolchain de Rust y crate `cluehost-proto`

**Files:**
- Create: `ui/Cargo.toml` (workspace: `cluehost-proto`, `cluehost-client`, `cluehost-app`), `ui/rust-toolchain.toml`, `ui/.gitignore` (`target/`)
- Create: `ui/cluehost-proto/Cargo.toml`, `ui/cluehost-proto/src/lib.rs`
- Modify: `.gitignore` de la raíz si ignora `ui/` o `*.lock`

**Interfaces:**
- Produces:
  ```rust
  pub const PROTOCOL_VERSION: u32 = 1;
  pub const PIPE_NAME: &str = r"\\.\pipe\ClueHost.Control";
  pub const MAX_LINE_BYTES: usize = 1 << 20;
  #[derive(Serialize)] pub struct Request { pub id: u64, pub cmd: String, pub args: serde_json::Value }
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct ErrorBody { pub code: String, pub message: String }
  #[derive(Debug, Clone, PartialEq)] pub enum Incoming {
      Response { id: Option<u64>, result: Result<serde_json::Value, ErrorBody> },
      Event { name: String, data: serde_json::Value },
  }
  pub fn encode_request(req: &Request) -> String;          // termina en '\n'
  pub fn decode_line(line: &str) -> Result<Incoming, DecodeError>;
  // Tipos de resultado usados por la app:
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Hello { pub protocol: u32, pub version: String, pub host_name: String }
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Status { pub streaming: bool, pub pairing_pending: bool }
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Client { pub uuid: String, pub name: String, pub connected: bool }
  ```

- [ ] **Step 1: Instalar el toolchain**

Pedirle confirmación al usuario antes de instalar. Instalar Visual Studio 2022 Build Tools con el workload "Desarrollo de escritorio con C++" y el Windows SDK (`winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`), y `rustup` (`winget install Rustlang.Rustup`). Fijar en `ui/rust-toolchain.toml` la versión estable vigente (`channel = "<x.y.z>"`, `targets = ["x86_64-pc-windows-msvc"]`).
Run: `cargo --version` en `ui/` → muestra la versión fijada.

- [ ] **Step 2: Write the failing tests** (`ui/cluehost-proto/src/lib.rs`, `#[cfg(test)]`)

```rust
#[test] fn encodes_request_as_single_line() { /* encode_request -> ends_with('\n'), one '\n', parses back with id/cmd/args */ }
#[test] fn decodes_ok_response() { /* {"id":1,"ok":true,"result":{"a":1}} -> Response{id:Some(1), result:Ok(..)} */ }
#[test] fn decodes_error_response() { /* ok:false -> Err(ErrorBody{code,message}) */ }
#[test] fn decodes_null_id_error() { /* id:null bad_json -> id None */ }
#[test] fn decodes_event() { /* {"event":"pairing.pin_required","data":{}} */ }
#[test] fn rejects_garbage() { /* "nope" -> Err */ }
```

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test -p cluehost-proto` (en `ui/`)
Expected: FAIL, funciones sin definir.

- [ ] **Step 4: Implement**

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p cluehost-proto`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add ui/
git commit -m "feat(ui): Rust workspace and control protocol types"
```

---

### Task 5: Crate `cluehost-client` y herramienta `cluehostctl`

**Files:**
- Create: `ui/cluehost-client/Cargo.toml`, `ui/cluehost-client/src/lib.rs`, `ui/cluehost-client/src/bin/cluehostctl.rs`
- Test: `ui/cluehost-client/tests/fake_server.rs`

**Interfaces:**
- Consumes: todo `cluehost-proto` (Task 4).
- Produces:
  ```rust
  pub enum ConnectionState { Connecting, Connected(Hello), Disconnected }
  pub enum ClientEvent { State(ConnectionState), HostEvent { name: String, data: serde_json::Value } }
  pub struct ClientHandle { /* clonable */ }
  impl ClientHandle {
      /// Arranca un hilo propio con un runtime tokio de un hilo. Conecta a `pipe_name`,
      /// manda `host.hello` al conectar y reintenta cada `retry` si no hay servidor o se corta.
      pub fn spawn(pipe_name: &str, retry: std::time::Duration) -> (ClientHandle, async_channel::Receiver<ClientEvent>);
      /// Error code "disconnected" si no hay conexión; timeout de 5 s → code "timeout".
      pub async fn call(&self, cmd: &str, args: serde_json::Value) -> Result<serde_json::Value, ErrorBody>;
  }
  ```
- La app usa `retry = 2 s`. Si `Hello.protocol != PROTOCOL_VERSION`, igual queda `Connected` (la app muestra el aviso).
- `cluehostctl`: `cluehostctl status`, `cluehostctl pin <PIN> [--name <N>]`, `cluehostctl clients`, `cluehostctl unpair <uuid>`, `cluehostctl watch` (imprime eventos). Imprime JSON; código de salida 1 si la respuesta es error.

- [ ] **Step 1: Write the failing tests** (servidor falso con `tokio::net::windows::named_pipe::ServerOptions` y nombre único por test)

```rust
#[tokio::test] async fn hello_on_connect_yields_connected() {}
#[tokio::test] async fn call_roundtrip_matches_ids() { /* two concurrent calls answered out of order */ }
#[tokio::test] async fn error_response_maps_to_err() {}
#[tokio::test] async fn events_are_forwarded() {}
#[tokio::test] async fn call_while_disconnected_is_error() { /* code "disconnected" */ }
#[tokio::test] async fn reconnects_after_server_restart() { /* drop server, expect Disconnected, start again, expect Connected within 3 s */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p cluehost-client`
Expected: FAIL, `ClientHandle` sin definir.

- [ ] **Step 3: Implement `ClientHandle` y `cluehostctl`**

Lectura con `BufReader::lines` sobre la mitad de lectura y escritura por un canal hacia la mitad de escritura (`tokio::io::split`), así leer y escribir no se bloquean entre sí.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p cluehost-client`
Expected: PASS.

- [ ] **Step 5: Verificar contra el host real**

Con ClueHost (build de Task 3) corriendo: `cargo run -p cluehost-client --bin cluehostctl -- status`
Expected: `{"streaming":false,"pairing_pending":false}`. `cluehostctl clients` lista la tablet emparejada.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): Control pipe client with reconnect, and the cluehostctl tool"
```

---

### Task 6: Esqueleto de la app (ventana, tema, tray, instancia única)

**Files:**
- Create: `ui/cluehost-app/Cargo.toml`, `ui/cluehost-app/build.rs` (ícono en el .exe), `ui/cluehost-app/assets/clue.ico` (el ícono de Clue, `ClueClient/app/src/main/res/drawable/ic_clue_foreground.xml` convertido a .ico)
- Create: `ui/cluehost-app/src/main.rs`, `src/theme.rs`, `src/shell.rs`, `src/tray.rs`, `src/single_instance.rs`

**Interfaces:**
- Consumes: `ClientHandle::spawn`, `ClientEvent`, `ConnectionState` (Task 5).
- Produces:
  ```rust
  // theme.rs: los tokens de Global Constraints como constantes gpui::Rgba/Hsla
  pub struct Theme; impl Theme { pub const BG: ...; pub const SURFACE: ...; pub const CARD: ...; pub const ROW: ...;
      pub const DIVIDER: ...; pub const ACCENT: ...; pub const TEXT: ...; pub const TEXT_DIM: ...; pub const FOCUS_GLOW: ...;
      pub const CARD_RADIUS: Pixels = px(14.); }
  // shell.rs
  pub enum Section { Pairing }   // las demás secciones llegan en etapas siguientes
  pub struct Shell { /* nav + contenido + pie de estado */ }
  impl Shell { pub fn show_section(&mut self, s: Section, window: &mut Window, cx: &mut Context<Self>); }
  // single_instance.rs
  pub enum Instance { Primary(ShowSignal), Secondary }
  pub fn acquire(name: &str) -> Instance;   // mutex "Local\\ClueHost.App" + evento "Local\\ClueHost.App.Show"
  impl ShowSignal { pub fn wait_blocking(&self); }  // vuelve cada vez que otra instancia pide mostrar
  ```
- Ventana: 960×640, mínimo 800×560, título "ClueHost". Nav a la izquierda con un solo ítem, "Emparejar". Pie de estado: "Conectado a <host_name> · <version>", "Conectando…" o "ClueHost no está corriendo", y "Esta app es más nueva/vieja que el host" si el protocolo no coincide.
- Cerrar la ventana la oculta. "Salir" del tray termina la app.
- Tray (`tray-icon`, creado en el hilo principal de GPUI): ícono de Clue, tooltip "ClueHost", menú "Abrir", "Reiniciar host" (`host.restart`), "Salir". Los eventos del menú se leen del canal de `tray-icon` con un timer de GPUI de 100 ms.

- [ ] **Step 1: Write the failing test**

```rust
#[test] fn second_instance_signals_first() {
    // acquire("Local\\ClueHost.App.Test.<pid>") -> Primary; a second acquire in the same test -> Secondary;
    // Primary's ShowSignal::wait_blocking returns within 1 s after the Secondary call.
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cluehost-app second_instance_signals_first`
Expected: FAIL, `acquire` sin definir.

- [ ] **Step 3: Implement `single_instance`, `theme`, `shell`, `tray` y `main`**

`main`: `acquire`; si es `Secondary`, sale. Si es `Primary`, arranca GPUI, `ClientHandle::spawn(PIPE_NAME, 2 s)`, un hilo que espera `ShowSignal` y le pide a GPUI mostrar y enfocar la ventana.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cluehost-app`
Expected: PASS.

- [ ] **Step 5: Verificación visual**

Run: `cargo run -p cluehost-app` con el host corriendo, y otra vez con el host parado.
Expected: ventana con el fondo `#0B0F14`, la nav y el pie con el estado correcto; el tray aparece; una segunda `cargo run` trae la ventana al frente. Sacar una captura y compararla con el launcher de Clue.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): App shell with the Clue theme, tray and single instance"
```

---

### Task 7: Sección Emparejar

**Files:**
- Create: `ui/cluehost-app/src/pairing/mod.rs` (vista), `ui/cluehost-app/src/pairing/model.rs` (lógica pura)
- Modify: `ui/cluehost-app/src/shell.rs`, `src/main.rs`

**Interfaces:**
- Consumes: `ClientHandle::call`, `ClientEvent` (Task 5); `Shell::show_section`, `Theme` (Task 6); comandos y eventos de Task 2.
- Produces (`model.rs`):
  ```rust
  pub fn pin_is_valid(pin: &str) -> bool;                 // exactamente 4 dígitos ASCII
  pub fn name_is_valid(name: &str) -> bool;               // 1..=64 caracteres tras trim
  pub fn error_text(code: &str) -> &'static str;          // textos exactos de la tabla de abajo
  pub struct PairingModel { pub pending: bool, pub clients: Vec<Client>, pub busy: bool, pub message: Option<Message> }
  pub enum Message { Ok(&'static str), Error(&'static str) }
  ```
- Textos (exactos):

| Situación | Texto |
|---|---|
| Título de la sección | "Emparejar" |
| Banner con pedido pendiente | "Un dispositivo quiere emparejarse. Ingresá el PIN que muestra la tablet." |
| Campo PIN | "PIN" |
| Campo nombre (default "Tablet") | "Nombre del dispositivo" |
| Botón | "Emparejar" |
| Éxito | "Listo, dispositivo emparejado." |
| `no_pending_pairing` | "No hay ningún dispositivo esperando. Iniciá el emparejamiento desde la tablet." |
| `pin_rejected` | "El PIN no coincide. Probá de nuevo desde la tablet." |
| `invalid_args` | "Revisá el PIN (4 números) y el nombre." |
| `disconnected` / `timeout` | "No se pudo hablar con ClueHost." |
| Otro código | "Algo salió mal. Mirá el log de ClueHost." |
| Lista vacía | "Todavía no hay dispositivos emparejados." |
| Fila conectada | insignia "Conectado" con el acento |
| Desemparejar | botón "Desemparejar" por fila; "Desemparejar todos" con confirmación "¿Desemparejar todos los dispositivos? Van a tener que volver a emparejarse." |

- Comportamiento:
  - Al conectar: `pairing.pending` y `clients.list`. Si hay pedido pendiente, se muestra la ventana en Emparejar con el PIN enfocado.
  - Evento `pairing.pin_required`: lo mismo (mostrar, enfocar, banner).
  - Evento `clients.changed`: vuelve a pedir `clients.list`.
  - El botón Emparejar queda deshabilitado hasta que `pin_is_valid && name_is_valid` y mientras `busy`.
  - Renombrar: clic en el nombre de la fila → campo editable, Enter guarda (`clients.rename`), Esc cancela.

- [ ] **Step 1: Write the failing tests** (`model.rs`)

```rust
#[test] fn pin_validation() { assert!(pin_is_valid("0123")); for p in ["", "123", "12345", "12a4", "١٢٣٤"] { assert!(!pin_is_valid(p)); } }
#[test] fn name_validation() { assert!(name_is_valid("Tablet")); assert!(!name_is_valid("   ")); assert!(!name_is_valid(&"x".repeat(65))); }
#[test] fn error_text_for_no_pending() { assert_eq!(error_text("no_pending_pairing"), "No hay ningún dispositivo esperando. Iniciá el emparejamiento desde la tablet."); }
#[test] fn error_text_fallback() { assert_eq!(error_text("whatever"), "Algo salió mal. Mirá el log de ClueHost."); }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p cluehost-app pairing`
Expected: FAIL.

- [ ] **Step 3: Implement `model.rs` y la vista**

PIN como cuatro casillas de un dígito con el brillo de foco en la activa; filas de 56 px sobre `Theme::ROW`, tarjeta sobre `Theme::CARD` con radio 14.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p cluehost-app`
Expected: PASS.

- [ ] **Step 5: Prueba de punta a punta con la tablet**

Con ClueHost corriendo y la app abierta: desemparejar la tablet desde la app; en Clue, emparejar de nuevo contra ClueHost; la app se trae al frente sola con el banner; ingresar el PIN; Clue queda emparejado y la lista lo muestra. Repetir con la app cerrada: abrirla durante el pedido y verificar que entra directo a Emparejar.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): Pairing section with PIN entry and paired devices"
```

---

### Task 8: Instalación y medición

**Files:**
- Modify: `tools/clue/install.sh` (compilar `ui/` con `cargo build --release` y copiar `cluehost-app.exe` y `cluehostctl.exe` a `C:/ClueHost`)
- Modify: `docs/clue/ROADMAP.md` (estado: app nativa, etapa 1)
- Create: `docs/clue/measurements/<fecha>-native-ui-stage1.md`

- [ ] **Step 1: Sumar la compilación de la app a `install.sh`**

Detener `cluehost-app.exe` si está corriendo antes de copiar, igual que se hace con los ejecutables del host.
Run: `tools/clue/install.sh`
Expected: `C:/ClueHost/cluehost-app.exe` y `C:/ClueHost/cluehostctl.exe` existen; la app abre y se conecta al servicio.

- [ ] **Step 2: Medición A/B**

Run (desde el repo de Clue, con la tablet conectada por `adb`): `C:\Users\Daniel\Documents\Clue\ClueClient\tools\sweep.sh 120 "forceh265 150000 165"`, cuatro corridas alternadas: build anterior (`feat/optimistic-elbakyan-ae48d6`), esta rama, anterior, esta rama. Con la app abierta y conectada durante las corridas de esta rama.
Expected: `hostLatency` p50/p99, captura→completo y repeticiones de SurfaceFlinger dentro del ruido entre corridas (±0.1 ms en el host). Si la tablet no está conectada, pedírsela al usuario.

- [ ] **Step 3: Registrar resultados y estado**

Tabla de las cuatro corridas en el informe de medición; una línea en el ROADMAP con la etapa 1 hecha y el link al informe.

- [ ] **Step 4: Commit**

```bash
git add tools/clue/install.sh docs/clue/
git commit -m "build(clue): Install the native app; record the stage 1 A/B"
```
