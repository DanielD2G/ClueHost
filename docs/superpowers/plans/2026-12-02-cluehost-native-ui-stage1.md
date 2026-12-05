# ClueHost native app — Stage 1 (control channel + pairing) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pair the tablet from a native app (Rust/GPUI, Clue look) that talks to the host over a local named pipe, without touching the web yet.

**Architecture:** The host gains a control server over a named pipe (`\\.\pipe\ClueHost.Control`, line-delimited JSON, protocol version 1), with a pure, testable C++ dispatcher and a thin Win32 layer. On the Rust side, a `ui/` workspace with three crates: `cluehost-proto` (types and codec), `cluehost-client` (pipe client on its own thread with tokio, plus the `cluehostctl` tool) and `cluehost-app` (GPUI + tray).

**Tech Stack:** C++ (MSYS2 UCRT64, CMake/Ninja, nlohmann::json, GTest), Win32 named pipes with overlapped I/O; Rust stable (MSVC toolchain), `gpui` + `gpui-component`, `tokio` (named pipes), `serde`/`serde_json`, `tray-icon`.

**Spec:** `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`

This plan covers only **stage 1** of the design. Stages 2 to 6 get their own plan. The design lists `pairing.request_otp`; it is left out here because the user pairs with a PIN and nothing would use it yet.

## Global Constraints

- Windows only. ClueHost runs as SYSTEM in the user's session; the app runs as the user.
- Pipe: `\\.\pipe\ClueHost.Control`, byte mode, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_OVERLAPPED`. ACL: SYSTEM and Administrators with full access, and the console session's user with read and write. Nothing else.
- Messages: one JSON object per line (`\n`), UTF-8. Maximum line: 1 MiB; a longer line closes that connection.
- Request `{"id": <int>, "cmd": "<str>", "args": {...}}`; response `{"id": <int>, "ok": true, "result": {...}}` or `{"id": <int>, "ok": false, "error": {"code": "<str>", "message": "<str>"}}`; event `{"event": "<str>", "data": {...}}`, without `id`.
- `PROTOCOL_VERSION = 1`.
- Boundary rule: the host never opens a file path or runs anything sent by a pipe client.
- The control server doesn't touch the hot path: its threads run at normal priority and never take locks from the video, audio or input pipeline.
- The web (`confighttp`) keeps working unchanged in this stage.
- App text in Spanish (voseo, like the rest of Clue).
- App theme (exact): background `#0B0F14`, surface `#151C27`, card `#1A2230`, row white 8 % (`#14FFFFFF`), divider white 12 % (`#1FFFFFFF`), accent `#7CC4FF`, text `#FFFFFF`, dim text white 70 %, focus glow `#E8F1FF`, card radius 14 px, 52–60 px rows, pill buttons.
- Rust, `gpui` and `gpui-component` versions: pinned exactly in `ui/rust-toolchain.toml` and `ui/Cargo.toml` (`Cargo.lock` committed).
- Work on a new branch `feat/native-ui-stage1` created from `feat/optimistic-elbakyan-ae48d6`.

## Review Focus

1. **The host isn't running or restarts with the app open:** the app shows "ClueHost isn't running" and retries every 2 s without hanging; when it comes back, it reconnects on its own and refreshes. Tested by Task 5 (`reconnects_after_server_restart`).
2. **PIN sent with no pending request:** error `no_pending_pairing` and the text "No device is waiting. Start pairing from the tablet." Tested by Task 2 (`submit_pin_without_pending_is_error`) and Task 7 (`error_text_for_no_pending`).
3. **A malformed or huge line from a client:** that client gets an error or is disconnected; the host keeps serving the others. Tested by Task 1 (`malformed_json_returns_bad_json`) and Task 3 (`oversized_line_drops_only_that_client`).
4. **A client that stops reading while events are being sent:** the host drops it after 1 s of blocked writing and the others keep receiving. Tested by Task 3 (`stalled_client_does_not_block_broadcast`).
5. **Opening the app twice:** the second instance brings the first to the front and exits. Tested by Task 6 (`second_instance_signals_first`).

---

### Task 1: Control protocol dispatcher (host, pure)

**Files:**
- Create: `src/control/control_protocol.h`, `src/control/control_protocol.cpp`
- Modify: `cmake/compile_definitions/common.cmake` (add both files to the source list, next to `src/nvhttp.cpp`)
- Modify: `tests/CMakeLists.txt` (register `test_fast_control_protocol`, like `test_fast_thread_safe`, with `PRODUCT_SOURCES src/control/control_protocol.cpp` and `LINK_LIBRARIES GTest::gtest nlohmann_json::nlohmann_json`)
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
- Error codes produced by the dispatcher: `bad_json`, `bad_request` (missing integer `id` or string `cmd`, or `args` isn't an object), `unknown_command`, `internal` (the handler threw something that isn't a `command_error`). If the JSON couldn't be read, the response carries `"id": null`.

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

Run: `cmake -B build -G Ninja -DBUILD_TESTS=ON && cmake --build build --target test_fast_control_protocol` (from MSYS2 UCRT64)
Expected: build failure, `control_protocol.h` doesn't exist.

- [ ] **Step 3: Implement `dispatcher_t`, `command_error` and `event_line`**

Serialize with `dump()` without indentation, so the response never has inner line breaks.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_fast_control_protocol && ./build/tests/test_fast_control_protocol.exe`
Expected: all PASS.

- [ ] **Step 5: Commit**

```bash
git add src/control/control_protocol.* tests/unit/test_control_protocol.cpp tests/CMakeLists.txt cmake/compile_definitions/common.cmake
git commit -m "feat(control): Line-delimited JSON dispatcher for the local control channel"
```

---

### Task 2: Host and pairing commands + hooks in nvhttp

**Files:**
- Create: `src/control/control_commands.h`, `src/control/control_commands.cpp`
- Modify: `src/nvhttp.h`, `src/nvhttp.cpp` (add `has_pending_pairing()`; publish the event next to `system_tray::update_tray_require_pin()` at `nvhttp.cpp:4404`)
- Modify: `cmake/compile_definitions/common.cmake`, `tests/CMakeLists.txt` (`test_fast_control_commands`, sources `control_protocol.cpp` + `control_commands.cpp`)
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
- Commands and results (exact):

| cmd | args | result | errors |
|---|---|---|---|
| `host.hello` | — | `{"protocol": 1, "version": str, "host_name": str}` | — |
| `host.status` | — | `{"streaming": bool, "pairing_pending": bool}` | — |
| `host.restart` | — | `{}` (responds before restarting) | — |
| `pairing.pending` | — | `{"pending": bool}` | — |
| `pairing.submit_pin` | `pin` (4 digits), `name` (non-empty, ≤ 64) | `{}` | `invalid_args`, `no_pending_pairing`, `pin_rejected` |
| `clients.list` | — | `{"clients": [{"uuid", "name", "connected": bool}]}` | — |
| `clients.unpair` | `uuid` | `{}` | `invalid_args`, `not_found` |
| `clients.unpair_all` | — | `{}` | `failed` |
| `clients.rename` | `uuid`, `name` (non-empty, ≤ 64) | `{}` | `invalid_args`, `not_found` |

- Events: `pairing.pin_required` (`{}`), `clients.changed` (`{}`, after a successful pairing, an unpair or a rename).

- [ ] **Step 1: Write the failing tests** (fake backend built in the test)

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
Expected: build failure, `control_commands.h` doesn't exist.

- [ ] **Step 3: Implement**

- `register_host_commands` and `publish_event`/`set_event_sink` (sink guarded by a mutex).
- `nvhttp::has_pending_pairing()`: takes `pairing_sessions_mutex`, calls `expire_pairing_sessions_locked(now)` and returns `!map_id_sess.empty()`.
- At `nvhttp.cpp:4404`, next to the tray notice: `control::publish_event("pairing.pin_required");`.
- `make_real_host_backend().rename`: looks the client up in `nvhttp::get_all_clients()` and calls `nvhttp::update_device_info` passing all its current fields unchanged except `name`. If it isn't there, returns `false`.
- `restart`: use the same path as the tray's "Restart" item (`src/system_tray.cpp`).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_fast_control_commands && ./build/tests/test_fast_control_commands.exe`
Expected: all PASS. Also build the main target (`cmake --build build`) to check the hook in `nvhttp.cpp`.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(control): Host and pairing commands, pin-required event from nvhttp"
```

---

### Task 3: Named pipe server (Win32) and startup in `main`

**Files:**
- Create: `src/platform/windows/control_pipe_server.h`, `src/platform/windows/control_pipe_server.cpp`
- Modify: `cmake/compile_definitions/windows.cmake` (next to `ipc/pipes.cpp`)
- Modify: `src/main.cpp` (start after `nvhttp::start` at `main.cpp:1132`; stop before `httpThread.join()` at `main.cpp:1257`)
- Modify: `tests/CMakeLists.txt` (`test_component_control_pipe`, COMPONENT category, sources: protocol + server)
- Test: `tests/unit/platform/windows/test_control_pipe_server.cpp`

**Interfaces:**
- Consumes: `control::dispatcher_t` (Task 1), `control::set_event_sink`, `register_host_commands`, `make_real_host_backend` (Task 2).
- Produces:
  ```cpp
  namespace control {
    class pipe_server_t {
    public:
      // pipe_name without the prefix; production uses "ClueHost.Control". Tests use a unique name.
      pipe_server_t(std::string pipe_name, const dispatcher_t &dispatcher);
      bool start();   // false if it couldn't create the first instance
      void stop();    // cancels all I/O and joins the threads; idempotent
      void broadcast(const std::string &line);  // to all live connections
      ~pipe_server_t();
    };
  }
  ```
- Behavior:
  - One thread accepts connections (`CreateNamedPipeW` + overlapped `ConnectNamedPipe`); up to 8 simultaneous connections.
  - One thread per connection reads with overlapped I/O, assembles lines and responds with `dispatcher.handle_line`.
  - Writes (responses and broadcast) under a per-connection mutex, overlapped, waiting at most 1 s; if it times out, that connection is closed.
  - A line longer than `MAX_LINE_BYTES` without `\n` closes that connection.
  - ACL (SDDL): `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;<SID>)`. `<SID>`: if the process runs as SYSTEM, the one of the `WTSGetActiveConsoleSessionId()` user via `WTSQueryUserToken` + `GetTokenInformation(TokenUser)`; otherwise (development), the process's user. If no SID can be obtained, the pipe isn't created and an error is logged.
  - In `main`: `pipe_server_t` with the Task 2 dispatcher; `control::set_event_sink` points to `broadcast`. If `start()` fails, it's logged and the host carries on (the web keeps serving).

- [ ] **Step 1: Write the failing tests** (test client with overlapped `CreateFileW` on `\\.\pipe\<unique name>`)

```cpp
TEST(ControlPipeServer, request_response_roundtrip) { /* echo handler; send line; read one line; ok:true */ }
TEST(ControlPipeServer, two_clients_are_served_independently) {}
TEST(ControlPipeServer, broadcast_reaches_all_clients) { /* 2 clients each read the event line */ }
TEST(ControlPipeServer, oversized_line_drops_only_that_client) { /* client A sends 1 MiB+1 without '\n' -> A sees EOF; B still gets responses */ }
TEST(ControlPipeServer, stalled_client_does_not_block_broadcast) { /* A never reads; broadcast 4 MiB worth of events; B receives within 3 s */ }
TEST(ControlPipeServer, stop_is_prompt_with_connected_clients) { /* stop() returns within 2 s */ }
```

`PIPE_REJECT_REMOTE_CLIENTS` and the SDDL can't be properly verified from a local test: the reviewer checks them in the code.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cmake -B build -DSUNSHINE_TEST_ENABLE_COMPONENT=ON && cmake --build build --target test_component_control_pipe`
Expected: build failure, `control_pipe_server.h` doesn't exist.

- [ ] **Step 3: Implement `pipe_server_t` and the startup in `main.cpp`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cmake --build build --target test_component_control_pipe && ./build/tests/test_component_control_pipe.exe`
Expected: all PASS. Then `cmake --build build` and start the host by hand; the log shows the creation of `\\.\pipe\ClueHost.Control`.

- [ ] **Step 5: Commit**

```bash
git commit -am "feat(control): Named pipe server for the control channel, started with the host"
```

---

### Task 4: Rust toolchain and `cluehost-proto` crate

**Files:**
- Create: `ui/Cargo.toml` (workspace: `cluehost-proto`, `cluehost-client`, `cluehost-app`), `ui/rust-toolchain.toml`, `ui/.gitignore` (`target/`)
- Create: `ui/cluehost-proto/Cargo.toml`, `ui/cluehost-proto/src/lib.rs`
- Modify: the root `.gitignore` if it ignores `ui/` or `*.lock`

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
  pub fn encode_request(req: &Request) -> String;          // ends in '\n'
  pub fn decode_line(line: &str) -> Result<Incoming, DecodeError>;
  // Result types used by the app:
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Hello { pub protocol: u32, pub version: String, pub host_name: String }
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Status { pub streaming: bool, pub pairing_pending: bool }
  #[derive(Deserialize, Debug, Clone, PartialEq)] pub struct Client { pub uuid: String, pub name: String, pub connected: bool }
  ```

- [ ] **Step 1: Install the toolchain**

Ask the user for confirmation before installing. Install Visual Studio 2022 Build Tools with the "Desktop development with C++" workload and the Windows SDK (`winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`), and `rustup` (`winget install Rustlang.Rustup`). Pin the current stable version in `ui/rust-toolchain.toml` (`channel = "<x.y.z>"`, `targets = ["x86_64-pc-windows-msvc"]`).
Run: `cargo --version` in `ui/` → shows the pinned version.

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

Run: `cargo test -p cluehost-proto` (in `ui/`)
Expected: FAIL, undefined functions.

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

### Task 5: `cluehost-client` crate and `cluehostctl` tool

**Files:**
- Create: `ui/cluehost-client/Cargo.toml`, `ui/cluehost-client/src/lib.rs`, `ui/cluehost-client/src/bin/cluehostctl.rs`
- Test: `ui/cluehost-client/tests/fake_server.rs`

**Interfaces:**
- Consumes: all of `cluehost-proto` (Task 4).
- Produces:
  ```rust
  pub enum ConnectionState { Connecting, Connected(Hello), Disconnected }
  pub enum ClientEvent { State(ConnectionState), HostEvent { name: String, data: serde_json::Value } }
  pub struct ClientHandle { /* cloneable */ }
  impl ClientHandle {
      /// Starts its own thread with a single-threaded tokio runtime. Connects to `pipe_name`,
      /// sends `host.hello` on connect and retries every `retry` if there is no server or the connection drops.
      pub fn spawn(pipe_name: &str, retry: std::time::Duration) -> (ClientHandle, async_channel::Receiver<ClientEvent>);
      /// Error code "disconnected" if there is no connection; 5 s timeout → code "timeout".
      pub async fn call(&self, cmd: &str, args: serde_json::Value) -> Result<serde_json::Value, ErrorBody>;
  }
  ```
- The app uses `retry = 2 s`. If `Hello.protocol != PROTOCOL_VERSION`, it still ends up `Connected` (the app shows the warning).
- `cluehostctl`: `cluehostctl status`, `cluehostctl pin <PIN> [--name <N>]`, `cluehostctl clients`, `cluehostctl unpair <uuid>`, `cluehostctl watch` (prints events). Prints JSON; exit code 1 if the response is an error.

- [ ] **Step 1: Write the failing tests** (fake server with `tokio::net::windows::named_pipe::ServerOptions` and a unique name per test)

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
Expected: FAIL, `ClientHandle` undefined.

- [ ] **Step 3: Implement `ClientHandle` and `cluehostctl`**

Read with `BufReader::lines` on the read half and write through a channel to the write half (`tokio::io::split`), so reading and writing don't block each other.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p cluehost-client`
Expected: PASS.

- [ ] **Step 5: Verify against the real host**

With ClueHost (Task 3 build) running: `cargo run -p cluehost-client --bin cluehostctl -- status`
Expected: `{"streaming":false,"pairing_pending":false}`. `cluehostctl clients` lists the paired tablet.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): Control pipe client with reconnect, and the cluehostctl tool"
```

---

### Task 6: App skeleton (window, theme, tray, single instance)

**Files:**
- Create: `ui/cluehost-app/Cargo.toml`, `ui/cluehost-app/build.rs` (icon in the .exe), `ui/cluehost-app/assets/clue.ico` (the Clue icon, `ClueClient/app/src/main/res/drawable/ic_clue_foreground.xml` converted to .ico)
- Create: `ui/cluehost-app/src/main.rs`, `src/theme.rs`, `src/shell.rs`, `src/tray.rs`, `src/single_instance.rs`

**Interfaces:**
- Consumes: `ClientHandle::spawn`, `ClientEvent`, `ConnectionState` (Task 5).
- Produces:
  ```rust
  // theme.rs: the Global Constraints tokens as gpui::Rgba/Hsla constants
  pub struct Theme; impl Theme { pub const BG: ...; pub const SURFACE: ...; pub const CARD: ...; pub const ROW: ...;
      pub const DIVIDER: ...; pub const ACCENT: ...; pub const TEXT: ...; pub const TEXT_DIM: ...; pub const FOCUS_GLOW: ...;
      pub const CARD_RADIUS: Pixels = px(14.); }
  // shell.rs
  pub enum Section { Pairing }   // the other sections arrive in later stages
  pub struct Shell { /* nav + content + status footer */ }
  impl Shell { pub fn show_section(&mut self, s: Section, window: &mut Window, cx: &mut Context<Self>); }
  // single_instance.rs
  pub enum Instance { Primary(ShowSignal), Secondary }
  pub fn acquire(name: &str) -> Instance;   // mutex "Local\\ClueHost.App" + event "Local\\ClueHost.App.Show"
  impl ShowSignal { pub fn wait_blocking(&self); }  // returns every time another instance asks to show
  ```
- Window: 960×640, minimum 800×560, title "ClueHost". Nav on the left with a single item, "Pair". Status footer: "Connected to <host_name> · <version>", "Connecting…" or "ClueHost isn't running", and "This app is newer/older than the host" if the protocol doesn't match.
- Closing the window hides it. "Quit" in the tray ends the app.
- Tray (`tray-icon`, created on the GPUI main thread): Clue icon, tooltip "ClueHost", menu "Open", "Restart host" (`host.restart`), "Quit". Menu events are read from the `tray-icon` channel with a 100 ms GPUI timer.

- [ ] **Step 1: Write the failing test**

```rust
#[test] fn second_instance_signals_first() {
    // acquire("Local\\ClueHost.App.Test.<pid>") -> Primary; a second acquire in the same test -> Secondary;
    // Primary's ShowSignal::wait_blocking returns within 1 s after the Secondary call.
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cluehost-app second_instance_signals_first`
Expected: FAIL, `acquire` undefined.

- [ ] **Step 3: Implement `single_instance`, `theme`, `shell`, `tray` and `main`**

`main`: `acquire`; if it's `Secondary`, exit. If it's `Primary`, start GPUI, `ClientHandle::spawn(PIPE_NAME, 2 s)`, and a thread that waits on `ShowSignal` and asks GPUI to show and focus the window.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cluehost-app`
Expected: PASS.

- [ ] **Step 5: Visual check**

Run: `cargo run -p cluehost-app` with the host running, and again with the host stopped.
Expected: window with the `#0B0F14` background, the nav and the footer with the right status; the tray appears; a second `cargo run` brings the window to the front. Take a screenshot and compare it with the Clue launcher.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): App shell with the Clue theme, tray and single instance"
```

---

### Task 7: Pair section

**Files:**
- Create: `ui/cluehost-app/src/pairing/mod.rs` (view), `ui/cluehost-app/src/pairing/model.rs` (pure logic)
- Modify: `ui/cluehost-app/src/shell.rs`, `src/main.rs`

**Interfaces:**
- Consumes: `ClientHandle::call`, `ClientEvent` (Task 5); `Shell::show_section`, `Theme` (Task 6); commands and events from Task 2.
- Produces (`model.rs`):
  ```rust
  pub fn pin_is_valid(pin: &str) -> bool;                 // exactly 4 ASCII digits
  pub fn name_is_valid(name: &str) -> bool;               // 1..=64 characters after trim
  pub fn error_text(code: &str) -> &'static str;          // exact texts from the table below
  pub struct PairingModel { pub pending: bool, pub clients: Vec<Client>, pub busy: bool, pub message: Option<Message> }
  pub enum Message { Ok(&'static str), Error(&'static str) }
  ```
- Texts (exact):

| Situation | Text |
|---|---|
| Section title | "Pair" |
| Banner with a pending request | "A device wants to pair. Enter the PIN the tablet shows." |
| PIN field | "PIN" |
| Name field (default "Tablet") | "Device name" |
| Button | "Pair" |
| Success | "Done, device paired." |
| `no_pending_pairing` | "No device is waiting. Start pairing from the tablet." |
| `pin_rejected` | "The PIN doesn't match. Try again from the tablet." |
| `invalid_args` | "Check the PIN (4 digits) and the name." |
| `disconnected` / `timeout` | "Couldn't talk to ClueHost." |
| Other code | "Something went wrong. Check the ClueHost log." |
| Empty list | "No paired devices yet." |
| Connected row | "Connected" badge with the accent |
| Unpair | "Unpair" button per row; "Unpair all" with the confirmation "Unpair all devices? They will have to pair again." |

- Behavior:
  - On connect: `pairing.pending` and `clients.list`. If there is a pending request, the window is shown on Pair with the PIN focused.
  - `pairing.pin_required` event: the same (show, focus, banner).
  - `clients.changed` event: requests `clients.list` again.
  - The Pair button stays disabled until `pin_is_valid && name_is_valid` and while `busy`.
  - Rename: click the row's name → editable field, Enter saves (`clients.rename`), Esc cancels.

- [ ] **Step 1: Write the failing tests** (`model.rs`)

```rust
#[test] fn pin_validation() { assert!(pin_is_valid("0123")); for p in ["", "123", "12345", "12a4", "١٢٣٤"] { assert!(!pin_is_valid(p)); } }
#[test] fn name_validation() { assert!(name_is_valid("Tablet")); assert!(!name_is_valid("   ")); assert!(!name_is_valid(&"x".repeat(65))); }
#[test] fn error_text_for_no_pending() { assert_eq!(error_text("no_pending_pairing"), "No device is waiting. Start pairing from the tablet."); }
#[test] fn error_text_fallback() { assert_eq!(error_text("whatever"), "Something went wrong. Check the ClueHost log."); }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p cluehost-app pairing`
Expected: FAIL.

- [ ] **Step 3: Implement `model.rs` and the view**

PIN as four single-digit boxes with the focus glow on the active one; 56 px rows on `Theme::ROW`, card on `Theme::CARD` with radius 14.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p cluehost-app`
Expected: PASS.

- [ ] **Step 5: End-to-end test with the tablet**

With ClueHost running and the app open: unpair the tablet from the app; in Clue, pair again with ClueHost; the app comes to the front on its own with the banner; enter the PIN; Clue ends up paired and the list shows it. Repeat with the app closed: open it during the request and check that it goes straight to Pair.

- [ ] **Step 6: Commit**

```bash
git commit -am "feat(ui): Pairing section with PIN entry and paired devices"
```

---

### Task 8: Installation and measurement

**Files:**
- Modify: `tools/clue/install.sh` (build `ui/` with `cargo build --release` and copy `cluehost-app.exe` and `cluehostctl.exe` to `C:/ClueHost`)
- Modify: `docs/clue/ROADMAP.md` (status: native app, stage 1)
- Create: `docs/clue/measurements/<date>-native-ui-stage1.md`

- [ ] **Step 1: Add the app build to `install.sh`**

Stop `cluehost-app.exe` if it's running before copying, same as is done with the host executables.
Run: `tools/clue/install.sh`
Expected: `C:/ClueHost/cluehost-app.exe` and `C:/ClueHost/cluehostctl.exe` exist; the app opens and connects to the service.

- [ ] **Step 2: A/B measurement**

Run (from the Clue repo, with the tablet connected over `adb`): `C:\Users\Daniel\Documents\Clue\ClueClient\tools\sweep.sh 120 "forceh265 150000 165"`, four alternating runs: previous build (`feat/optimistic-elbakyan-ae48d6`), this branch, previous, this branch. With the app open and connected during this branch's runs.
Expected: `hostLatency` p50/p99, capture→complete and SurfaceFlinger repeats within run-to-run noise (±0.1 ms on the host). If the tablet isn't connected, ask the user for it.

- [ ] **Step 3: Record results and status**

Table of the four runs in the measurement report; one line in the ROADMAP with stage 1 done and the link to the report.

- [ ] **Step 4: Commit**

```bash
git add tools/clue/install.sh docs/clue/
git commit -m "build(clue): Install the native app; record the stage 1 A/B"
```
