# ClueHost native app — Stages 2–4 (Settings, Apps, Logs, Maintenance) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the 8 dimmed nav sections of the native app (Apps, Video, Display, Input, Audio, Advanced, Logs, Maintenance) into working pages backed by new control-pipe commands, without breaking the web UI or the stream.

**Architecture:** The host gains three small modules: `config_store` (the config merge/apply logic extracted from `confighttp.cpp`, shared by HTTP and pipe), `settings_schema` (a JSON schema shipped as an asset and served over the pipe), and `apps_store` (apps.json operations for the pipe). They are exposed through new `register_*_commands` functions, each behind a `std::function` backend struct as in `control_commands.cpp`. The app renders all five settings pages from the schema with shared form widgets, plus dedicated Apps, Logs and Maintenance pages.

**Tech Stack:** C++ (MSYS2 UCRT64, CMake/Ninja, nlohmann::json, GTest); Rust 1.100.1 MSVC, `gpui` (gpui-pre 0.3.15, renamed) + `gpui-component` 0.12, `serde_json`, plus `ureq` (new, exact pin) for the release check.

**Spec:** `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md` (sections "Control channel", "Settings", "Apps", "Update", stages 2–4). Stage-1 plan for conventions: `docs/superpowers/plans/2026-12-02-cluehost-native-ui-stage1.md`.

## Rulings made while planning (the user asked to run without stopping)

- **English UI** (user, 2026-12-03) overrides the spec's "the app is in Spanish". Schema labels are English, taken from the web's English locale.
- **No parser deletions in this plan.** The spec puts "removal of keys for things that no longer exist" in stage 2. It touches encoder code, and `steam_enabled`/`playnite_enabled` are in the installed `sunshine.conf`, so it moves to stage 5 together with the web removal. Excluded keys are simply absent from the schema. If that's wrong, the cost is that dead keys stay parsed a little longer.
- **The schema is a JSON asset**, `src_assets/common/assets/clue/settings_schema.json`, installed to `C:\ClueHost\assets\clue\`. The host reads it and serves it. It "lives in the host" as the spec asks, without hand-writing about 130 entries in C++.
- **All five settings pages are rendered from the schema.** A schema section is the "hand-built" curation of keys. Display and Audio get device pickers through special field kinds.
- **Live logs are polled by byte offset** (`logs.read`), not pushed by a new Boost.Log sink. A sink would run inside the logging path of the streaming process. If that's wrong, the cost is about 1 s of log latency.
- **Updates: the check only.** The app checks GitHub's latest release and links to it. Download, SHA-256 and UAC install wait for stage 5, which defines the release asset and the CI pipeline. Until then: "No releases published yet."
- **`MAX_LINE_BYTES` goes from 1 MiB to 4 MiB** on both sides, so a cover of up to 2 MiB fits in base64. `PROTOCOL_VERSION` stays 1, because new commands are additive.

## Global Constraints

- Windows only. The host runs as SYSTEM and the app runs as the user. Pipe `\\.\pipe\ClueHost.Control`, one JSON object per line, request `{"id","cmd","args"}`, response `{"id","ok","result"|"error":{"code","message"}}`, event `{"event","data"}`.
- Boundary rule: the host never opens a file path and never executes anything a pipe client sends. Covers cross as base64 bytes, and the host picks the file name. The log export is written by the app.
- Control handlers run on pipe connection threads at normal priority. They never take video, audio or input pipeline locks. Long work is detached. Event sinks never block.
- The web UI (`confighttp`) keeps working. Shared logic is extracted and called by both the HTTP handlers and the pipe.
- Never write `sunshine.conf` in a way that loses unrelated lines. Comments, unknown keys and key order are preserved.
- Fixed defaults (spec, "Pasan a defaults"): `capture=ddx`, `nvenc_split_encode=enabled`, `nvenc_twopass=disabled`, `frame_limiter_enable=disabled`, `dd_use_sunshine_virtual_display_driver=enabled`. They are code defaults, are not shown in the app, and `sunshine.conf` can still override them.
- Excluded from the schema: AMD (`amd_*`), QSV (`qsv_*`), VideoToolbox (`vt_*`), Linux (`vaapi_*`, `vk_*`, `wayland_*`, `lutris_*`, `mangohud_*`), Steam/Playnite/app-focus (`steam_*`, `playnite_*`, `app_focus_*`), web login (`origin_web_ui_allowed`, `csrf_allowed_origins`, `session_token_ttl_seconds`, `remember_me_refresh_token_ttl_seconds`, `credentials_file`), `locale`, `system_tray`, `hide_tray_controls`, `notify_pre_releases`, `update_check_interval`, the fixed defaults above, and every complex kind (`textarea`, `command-preparations`, `server-commands`, `mode-remapping`, `display-recovery`, `integration-path`).
- App copy is English, in short, plain US English and sentence case, matching the Clue client. No exclamation marks.
- Identity: Theme tokens only. Use white alphas, use `OK #3DDC97` only for online/success, and add no error color. Errors use `Icon::Warning` plus white text. Reuse `widgets.rs` and `theme.rs`.
- Rust 1.100.1 and the gpui/gpui-component pins stay. The only new crate is `ureq` with an exact pin (`=x.y.z`, rustls, no default features beyond `tls` and `json`).
- Agents never send keyboard or mouse input to the desktop and never capture the full screen. Visual checks use a fake host on `CLUEHOST_PIPE` (scratchpad `fakehost.ps1`/`fake-host.ps1`) plus `capture.ps1 -ProcessId <pid> -Out <png>` on the app window only.
- Never stage `third-party/build-deps` or `src_assets/common/assets/web/generated/*`.
- Host build: `export PATH=/c/msys64/ucrt64/bin:$PATH; ninja -C build <target>`. Rust: `export PATH=~/.cargo/bin:$PATH; cargo test` / `cargo clippy --all-targets -- -D warnings` in `ui/`.

## Review Focus

1. **Saving a setting during a stream.** The host defers the change until the stream ends, and the page says "Saved. Applies when the stream ends." Pinned by Task 1 (`decide_apply_defers_while_streaming`) and Task 4 (`save_result_text_deferred`).
2. **A hand-edited `sunshine.conf` with comments, unknown keys and duplicate keys survives a save.** Only the touched keys change. Pinned by Task 1 (`merge_preserves_comments_order_and_unknown_keys`, `merge_updates_last_duplicate`).
3. **A value out of range or outside a select's options.** The host rejects it with `invalid_value` and writes nothing. Pinned by Task 2 (`set_rejects_out_of_range_without_writing`).
4. **The host goes away while settings are being edited.** Unsaved edits stay, and Save is disabled until the host reconnects. Pinned by Task 4 (`edits_survive_disconnect`).
5. **Editing an app made by the web, with `prep-cmd` and `config-overrides`.** Saving from the app keeps every field it doesn't show. Pinned by Task 6 (`save_preserves_unknown_fields`).

---

### Task 1: Extract the config store (host)

**Files:**
- Create: `src/config_store.h`, `src/config_store.cpp`
- Modify: `src/confighttp.cpp` (`patchConfig` ~3630 and `saveConfig` ~3545 call the store. Move `persist_config`, `can_hot_apply_during_session`, `has_active_stream_sessions`, `normalize_adapter_config_patch`/`_pair` and `config_write_mutex` into the store, leaving thin calls.)
- Modify: `cmake/compile_definitions/common.cmake` (sources), `tests/CMakeLists.txt` (`test_fast_config_store`, product source `src/config_store_text.cpp` only)
- Create: `src/config_store_text.cpp` (the pure text and decision functions, so the fast test links without the host)
- Test: `tests/unit/test_config_store.cpp`

**Interfaces:**
- Produces (pure, in `config_store_text.cpp`):
  ```cpp
  namespace config_store {
    using patch_t = std::map<std::string, std::optional<std::string>>;  // nullopt = remove key
    std::string merge_config_text(std::string_view original, const patch_t &patch);
    struct apply_result { bool applied_now = false; bool deferred = false; bool restart_required = false; };
    apply_result decide_apply(const std::set<std::string> &changed, bool streaming);  // pure decision only
    inline const std::set<std::string> restart_required_keys {"port","address_family","upnp","pkey","cert"};
  }
  ```
- Produces (host, in `config_store.cpp`):
  ```cpp
  namespace config_store {
    std::unordered_map<std::string, std::string> read_file_values();  // parse_config(read_file(config file))
    apply_result patch(const nlohmann::json &patch);  // normalize adapter, merge under config_write_mutex, persist, apply/defer
  }
  ```

- [ ] **Step 1: Write the failing tests** in `tests/unit/test_config_store.cpp`:
  - `merge_preserves_comments_order_and_unknown_keys`: original `"# head\nb = 2\nzz_unknown = x\na = 1\n"`, patch `{a:"5"}` → `"# head\nb = 2\nzz_unknown = x\na = 5\n"`.
  - `merge_appends_new_keys_at_end`: patch `{c:"3"}` → original plus `"c = 3\n"`.
  - `merge_removes_key_on_nullopt`: patch `{b:nullopt}` drops the line `b = 2` only.
  - `merge_updates_last_duplicate`: `"a = 1\na = 2\n"`, patch `{a:"9"}` → `"a = 1\na = 9\n"`. The parser keeps the last value, so the last line is the one that changes.
  - `merge_handles_crlf_and_missing_trailing_newline`: CRLF input keeps CRLF, and a missing final newline gets one.
  - `merge_matches_normalized_key`: line `"  sunshine_name=Old"` with patch `{sunshine_name:"New"}` is replaced by `"sunshine_name = New"`. Key matching uses `normalize_config_key` from `src/config_key.h`.
  - `decide_apply_now_when_idle`: `{max_bitrate}`, streaming=false → `{applied_now:true}`.
  - `decide_apply_defers_while_streaming`: `{max_bitrate}`, streaming=true → `{deferred:true}`.
  - `decide_restart_required_wins`: `{port, max_bitrate}`, any streaming → `{restart_required:true}`, nothing applied.
  - `decide_hot_apply_keys_apply_during_stream`: `{hardware_metrics_enabled}`, streaming=true → `{applied_now:true}`. This keeps today's `can_hot_apply_during_session` families.
- [ ] **Step 2: Run** `ninja -C build test_fast_config_store && build/tests/test_fast_config_store.exe`. Expected: it fails to build or link, because the functions don't exist yet.
- [ ] **Step 3: Implement** `merge_config_text` and `decide_apply` in `config_store_text.cpp`, and the host part in `config_store.cpp`. `patch()` keeps today's PATCH semantics: null or empty string removes the key, a string is stored raw, anything else is stored as `dump()`. It now writes through `merge_config_text`. Make `patchConfig` and `saveConfig` call the store. `saveConfig` keeps its replace-all semantics by building the full text itself and calling the shared `persist_config`. The HTTP response fields (`appliedNow`, `deferred`, `restartRequired`) stay the same.
- [ ] **Step 4: Run** the test (it passes), then `ninja -C build sunshine` (it builds) and the existing `test_fast_control_commands` (it passes).
- [ ] **Step 5: Commit** `refactor(config): Share the config merge and apply logic; keep comments and order`.

### Task 2: Settings schema, settings and device commands, fixed defaults (host)

**Files:**
- Create: `src_assets/common/assets/clue/settings_schema.json`, plus `tools/clue/gen_settings_schema.py` if you generate it (optional, but commit it if used)
- Create: `src/control/settings_schema.h`, `src/control/settings_schema.cpp` (pure: load, validate, defaults)
- Create: `src/control/control_settings.h`, `src/control/control_settings.cpp` (`register_settings_commands`)
- Modify: `src/control/control_host_backend.cpp` (the real settings backend), `src/main.cpp:~1142` (register), `src/config.cpp` (the fixed defaults in the `default_*` structs)
- Create: `src/platform/windows/audio_devices.h/.cpp` with `std::vector<audio_device_t> platf::enumerate_audio_sinks()`
- Modify: `cmake/compile_definitions/common.cmake`, `windows.cmake`, `tests/CMakeLists.txt` (`test_fast_control_settings` with `control_protocol.cpp`, `settings_schema.cpp`, `control_settings.cpp`)
- Test: `tests/unit/test_control_settings.cpp`

**Schema format (binding):**
```json
{"version":1,"sections":[
  {"id":"video","label":"Video","groups":[{"id":"codecs","label":"Codecs","fields":[
    {"key":"hevc_mode","kind":"select","label":"HEVC support","description":"…","default":"0",
     "options":[{"value":"0","label":"Automatic"}],"restart":false,
     "visible_when":{"key":"…","equals":"…"}}]}]}]}
```
- `kind` is one of: `bool` (values `"enabled"`/`"disabled"`; also accept the parser's truthy forms on read), `int` (with `min`, `max`, `step`), `select`, `text`, `display_output`, `display_adapter`, `audio_sink`. The last three are selects that the app fills from `devices.*`, plus "Default/Automatic" = empty.
- `default` is always a string, the value the host uses when the key is absent. Take it from `settingsDefaults`/`extendedDefaults` in `src_assets/common/assets/web/configs/` and cross-check against the `default_*` structs in `config.cpp`. The config.cpp default wins if they disagree.
- Labels and descriptions come from `src_assets/common/assets/web/public/assets/locale/ui/en.json` (`ui.settings.fields.<key>.label|description`), falling back to `locale/en.json` (`config.<key>`, `config.<key>_desc_windows`, then `config.<key>_desc`). Option labels come from `config.<key>_<value>` or `ui.settings.options.*`. Replace "Vibepollo", "Apollo" and "Sunshine" with "ClueHost" in the text.
- **Sections (binding key lists, from the spec):**
  - `video`: `hevc_mode`, `av1_mode`, `max_bitrate`.
  - `display`: `dd_configuration_option`, `output_name` (kind `display_output`), `adapter_name` (kind `display_adapter`), `dd_resolution_option`, `dd_manual_resolution` (visible when `dd_resolution_option=manual`), `dd_refresh_rate_option`, `dd_manual_refresh_rate` (visible when `dd_refresh_rate_option=manual`), `dd_hdr_option`, `dd_config_revert_on_disconnect`.
  - `input`: `keyboard`, `mouse`, `controller`, `gamepad`, `forward_rumble`, `dualsense_haptics_gain`, `native_pen_touch`, `high_resolution_scrolling`.
  - `audio`: `stream_audio`, `audio_sink` (kind `audio_sink`), `virtual_sink` (kind `audio_sink`), `keep_sink_default`, `high_quality_audio`.
  - `advanced`: every other key of the web's `settingsCategories` (display, pacing, input, audio, video, network, host, files), plus the generated `nvenc_*` and `sw_*` groups. Group them like the web, minus the Global Constraints exclusions. Only simple kinds are allowed; a `duration` becomes an `int` in its unit.
- `restart: true` for `port`, `address_family`, `upnp`, `pkey`, `cert`.

**Interfaces:**
- Produces (pure):
  ```cpp
  namespace control {
    class settings_schema_t {
    public:
      static settings_schema_t parse(const nlohmann::json &doc);   // throws std::invalid_argument on a malformed schema
      const nlohmann::json &document() const;
      bool has_key(const std::string &key) const;
      std::optional<std::string> validate(const std::string &key, const std::string &value) const;  // error message or nullopt
      std::map<std::string, std::string> defaults() const;
    };
    struct settings_backend_t {
      std::function<nlohmann::json()> schema_document;                      // the parsed JSON
      std::function<std::unordered_map<std::string,std::string>()> file_values;
      std::function<config_apply_t(const std::map<std::string, std::optional<std::string>> &)> apply;  // wraps config_store::patch
      std::function<nlohmann::json()> displays;    // [{id,name,active}]
      std::function<nlohmann::json()> adapters;    // [{id,name}]  id = pnp_id or description
      std::function<nlohmann::json()> audio_sinks; // [{id,name}]
    };
    struct config_apply_t { bool applied_now, deferred, restart_required; };
    void register_settings_commands(dispatcher_t &, settings_backend_t);
  }
  ```
- Commands:
  - `settings.schema` → the schema document.
  - `settings.get` → `{"values":{key:string}, "in_file":[keys]}` for every schema key. A file value wins over the default.
  - `settings.set {values:{key: string|null}}` → `{"applied_now","deferred","restart_required"}`. `null` removes the key, so it returns to its default. An unknown key gives `invalid_args`. A failed validation gives `invalid_value`, with the key in the message, and nothing is written. On success it publishes `settings.changed {"keys":[...]}`.
  - `devices.displays` → `{"displays":[...],"adapters":[...]}`.
  - `devices.audio_sinks` → `{"sinks":[...]}`.
- `audio_sink`/`virtual_sink` ids are whatever `audio_sink` accepts today. Check `src/platform/windows/audio.cpp`'s `set_sink`/`find_device_id` and use the same identifier, with the friendly name as `name`.

- [ ] **Step 1: Write the failing tests** (`test_control_settings.cpp`, with a small inline schema and a fake backend):
  - `schema_rejects_unknown_kind`.
  - `get_merges_file_over_defaults`.
  - `set_rejects_unknown_key` (`invalid_args`).
  - `set_rejects_out_of_range_without_writing` (`invalid_value`, fake `apply` never called).
  - `set_rejects_option_not_in_select`.
  - `set_accepts_null_to_reset`.
  - `set_publishes_settings_changed`.
  - `bool_accepts_enabled_disabled_only_on_write`.
  - `shipped_schema_is_valid`: parse the real `settings_schema.json` via the `CLUEHOST_SCHEMA_PATH` compile definition. Every section exists, no key appears twice, no excluded prefix appears, and the binding section key lists match exactly.
- [ ] **Step 2: Run** `ninja -C build test_fast_control_settings` and confirm it fails.
- [ ] **Step 3: Implement** the schema file, `settings_schema_t`, the commands, the real backend (schema read once from `SUNSHINE_ASSETS_DIR "/clue/settings_schema.json"`, re-read on parse error at the next call), `enumerate_audio_sinks` (MMDevice active render endpoints), and the fixed defaults in `config.cpp`.
- [ ] **Step 4: Run** the tests and they pass. `ninja -C build sunshine` builds. Run `cmake --install build --prefix <scratch> --component assets` and check that `assets/clue/settings_schema.json` is installed.
- [ ] **Step 5: Commit** `feat(control): Settings schema, settings.* and devices.* over the pipe`.

### Task 3: Rust settings client types and form widgets (app)

**Files:**
- Modify: `ui/cluehost-proto/src/lib.rs` (`MAX_LINE_BYTES` = 4 MiB. Also change it on the host in `src/control/control_protocol.h:22`, with a test that a 3 MiB line round-trips in `tests/unit/test_control_protocol.cpp`.)
- Create: `ui/cluehost-app/src/settings/schema.rs` (typed schema plus parsing), `ui/cluehost-app/src/settings/model.rs` (pure page model), `ui/cluehost-app/src/form.rs` (form row widgets)
- Modify: `ui/cluehost-app/src/widgets.rs` and `theme.rs` (only if a token is missing, reusing the existing ones)

**Interfaces:**
- Produces:
  ```rust
  pub struct Schema { pub sections: Vec<SchemaSection> }
  pub struct SchemaSection { pub id: String, pub label: String, pub groups: Vec<SchemaGroup> }
  pub struct SchemaGroup { pub id: String, pub label: String, pub fields: Vec<Field> }
  pub struct Field { pub key: String, pub kind: FieldKind, pub label: String, pub description: String,
                     pub default: String, pub restart: bool, pub visible_when: Option<(String, String)> }
  pub enum FieldKind { Bool, Int { min: Option<i64>, max: Option<i64>, step: Option<i64> },
                       Select(Vec<(String, String)>), Text, DisplayOutput, DisplayAdapter, AudioSink }
  pub fn parse_schema(v: &serde_json::Value) -> Result<Schema, String>;

  pub struct SettingsModel { /* values, edits, connected, saving, last_result */ }
  impl SettingsModel {
    pub fn load(&mut self, values: HashMap<String,String>);
    pub fn edit(&mut self, key: &str, value: String);
    pub fn value(&self, key: &str) -> &str;             // edit, else loaded, else default
    pub fn is_dirty(&self) -> bool;
    pub fn patch(&self) -> serde_json::Value;          // {values:{key: value or null when equal to default and not in file}}
    pub fn can_save(&self) -> bool;                    // dirty && connected && !saving && all edits valid
    pub fn visible(&self, field: &Field) -> bool;      // visible_when against current values
    pub fn validate(field: &Field, value: &str) -> Option<&'static str>;
    pub fn set_connected(&mut self, connected: bool);
    pub fn on_saved(&mut self, result: &serde_json::Value);  // clears edits, stores the result text
    pub fn result_text(&self) -> Option<&'static str>;
  }
  ```
- Result copy (exact): applied now → "Saved."; deferred → "Saved. Applies when the stream ends."; restart → "Saved. Restart the host to apply." The error `invalid_value` shows the host's message.
- Form widgets in `form.rs`, each a 56 px `pref_row` with a label, a dim description underneath, and the control on the right:
  - `toggle_row` (gpui-component `Switch` styled with Theme)
  - `select_row` (gpui-component `Select` or a `Popover` list in the 7b menu style)
  - `number_row` (`Input` with digit filtering and an inline invalid hint)
  - `text_row`
  - A "Requires restart" chip when `restart`.

- [ ] **Step 1: Write the failing tests** in `settings/schema.rs` and `settings/model.rs`:
  - `parses_all_kinds`.
  - `rejects_unknown_kind`.
  - `value_falls_back_to_default`.
  - `edit_makes_dirty_and_back_to_loaded_is_clean`.
  - `patch_sends_null_when_reset_to_default`.
  - `int_out_of_range_blocks_save`.
  - `visible_when_follows_edits`.
  - `edits_survive_disconnect` (disconnect keeps edits and `can_save` is false, then reconnect makes it true).
  - `save_result_text_deferred` (and the applied and restart variants).
- [ ] **Step 2: Run** `cargo test -p cluehost-app settings` and confirm it fails.
- [ ] **Step 3: Implement** the code. Also bump `MAX_LINE_BYTES` on both sides, with the host test.
- [ ] **Step 4: Run** `cargo test`, `cargo clippy --all-targets -- -D warnings` and the host `test_fast_control_protocol`. All pass.
- [ ] **Step 5: Commit** `feat(ui): Settings schema types, page model and form rows`.

### Task 4: Video, Display, Input, Audio and Advanced pages (app)

**Files:**
- Create: `ui/cluehost-app/src/settings/mod.rs` (`SettingsView`, one entity per section id)
- Modify: `ui/cluehost-app/src/shell.rs` (`Section` gains `Video, Display, Input, Audio, Advanced`; remove them from `UPCOMING`; route `settings.changed` and connection state into the views)

**Interfaces:**
- Consumes: Task 3 types; commands `settings.schema`, `settings.get`, `settings.set`, `devices.displays`, `devices.audio_sinks`.
- Produces: `SettingsView::new(client: ClientHandle, section_id: &'static str, cx)`, `on_host_event(&mut self, name, data, cx)`, `set_connected(&mut self, bool, cx)`.

**Behavior (binding):**
- Each page has the section title, then one card per group with a `section_label` and rows.
- A sticky bottom bar appears only when something is dirty, with "Discard" (Secondary) and "Save" (Primary, disabled unless `can_save`). After a save, the result text shows in the bar for 4 s.
- Advanced adds a search field that filters rows by label or key, and groups start collapsed except the first.
- Device kinds load their lists when the page opens. If the list fails, show the current value as free text with the hint "Couldn't list devices."
- On `settings.changed` from another client: reload the values but keep this page's unsaved edits.
- The schema loads once per connection. While it loads, the page shows "Loading…". If the host is too old (`unknown_command`), show "This host doesn't support settings yet. Update ClueHost."

- [ ] **Step 1: Write the failing tests:** `shell.rs` `nav_has_settings_sections_active` (the five sections are routable and none of them are in `UPCOMING`), plus `settings/mod.rs` pure helpers if any (for example `filter_fields("bitr")`).
- [ ] **Step 2: Run** the tests and confirm they fail.
- [ ] **Step 3: Implement** the pages. Extend the fake host (scratchpad `fakehost.ps1` or a Rust test fake) with `settings.*` and `devices.*` from the real `settings_schema.json`.
- [ ] **Step 4: Run** tests and clippy. Capture `stage2-shot-video.png`, `-display.png`, `-advanced.png` and `-dirty.png` (driven by the fake host only, no input) into the SDD workspace.
- [ ] **Step 5: Commit** `feat(ui): Video, Display, Input, Audio and Advanced pages`.

### Task 5: Apps store and apps.* commands (host)

**Files:**
- Create: `src/apps_store.h`, `src/apps_store.cpp` (host), `src/apps_store_json.cpp` (pure JSON transforms)
- Create: `src/control/control_apps.h/.cpp` (`register_apps_commands`, `apps_backend_t`)
- Modify: `src/confighttp.cpp` (expose `refresh_client_apps_cache` in `confighttp.h` if it isn't already), `src/control/control_host_backend.cpp`, `src/main.cpp`, cmake files, `tests/CMakeLists.txt` (`test_fast_control_apps`)
- Test: `tests/unit/test_control_apps.cpp`

**Interfaces:**
- Pure (`apps_store_json.cpp`):
  ```cpp
  namespace apps_store {
    nlohmann::json summarize(const nlohmann::json &file_tree);  // {"apps":[{uuid,name,cmd,working_dir,has_cover,system}]}
    nlohmann::json upsert(nlohmann::json file_tree, const nlohmann::json &edit, const std::string &new_uuid);  // merge edit into the existing app by uuid; never drops other fields
    nlohmann::json remove(nlohmann::json file_tree, const std::string &uuid);  // system apps go to removed-system-apps like deleteApp
    nlohmann::json reorder(nlohmann::json file_tree, const std::vector<std::string> &uuids);  // unlisted keep relative order at the end
  }
  ```
- Commands:
  - `apps.list` → `summarize`. `system` = Desktop / Remote Input / Remote Monitor.
  - `apps.save {app:{uuid?, name, cmd, working_dir}}` → `{"uuid"}`. `name` is required, 1–100 bytes. `working_dir` maps to `working-dir`.
  - `apps.delete {uuid}`.
  - `apps.reorder {uuids}`.
  - `apps.set_cover {uuid, png_or_jpeg_base64}`: at most 2 MiB decoded. Check the magic bytes (PNG or JPEG). Write to `platf::appdata()/"covers"/"app_<uuid>_src.<ext>"`, convert with `platf::img::convert_to_png_96dpi` to `app_<uuid>.png`, and set `image-path`.
  - `apps.get_cover {uuid}` → `{"png_base64"}` via `proc::read_validated_app_image` (empty when there is none).
  - Every mutation runs under `confighttp::apps_file_mutex()`, writes through `refresh_client_apps_cache`, and publishes `apps.changed`.
  - Errors: `not_found`, `invalid_args`, `invalid_image`, `too_large`.

- [ ] **Step 1: Write the failing tests:**
  - `summarize_marks_system_apps`.
  - `save_preserves_unknown_fields` (an app with `prep-cmd`, `config-overrides` and `exclude-global-prep-cmd` keeps them after editing the name).
  - `save_new_assigns_uuid_and_appends`.
  - `remove_system_app_records_removed_system_apps`.
  - `reorder_keeps_unlisted_at_end`.
  - `set_cover_rejects_non_image` (`invalid_image`, the backend writer is not called).
  - `set_cover_rejects_over_2mib` (`too_large`).
  - `save_rejects_empty_name`.
  - `mutations_publish_apps_changed`.
- [ ] **Step 2: Run** the tests and confirm they fail.
- [ ] **Step 3: Implement** the code.
- [ ] **Step 4: Run** the tests and `ninja -C build sunshine`.
- [ ] **Step 5: Commit** `feat(control): apps.* commands over the pipe`.

### Task 6: Apps page (app)

**Files:**
- Create: `ui/cluehost-app/src/apps/mod.rs` (view), `ui/cluehost-app/src/apps/model.rs` (pure)
- Modify: `shell.rs` (`Section::Apps`), `widgets.rs` (an icon or two if needed, using the existing `make_assets.py` pipeline)

**Behavior (binding):**
- A list of rows, each with the cover thumbnail (48 px, radius 8, a placeholder glyph if there is none), the name, the command (dim, truncated) and a "⋯" menu (Edit, Move up, Move down, Delete). System apps show a "System" chip and have no Edit.
- "Add app" (Primary) at the top right of the page.
- The edit panel is inline, in the 7b dialog style (SURFACE_95, DIALOG_BORDER), with Name, Command, Working folder, and Cover with "Choose image…".
  - "Browse…" next to Command and Working folder uses `cx.prompt_for_paths` (file or folder) and just fills the text, because the path is the user's own and the host stores it.
  - The cover uses `cx.prompt_for_paths`. The app reads the file, and over 2 MiB or not PNG/JPEG shows "Use a PNG or JPEG under 2 MB." without sending anything.
  - The panel has Save (Primary) and Cancel.
- Deleting asks for confirmation inline ("Delete {name}?", with Delete as Secondary, never Primary).
- An empty list shows "No apps yet."
- `apps.changed` reloads the list.

- [ ] **Step 1: Write the failing tests** (`apps/model.rs`):
  - `edit_form_validates_name`.
  - `cover_rejects_large_or_non_image_bytes`.
  - `move_up_down_builds_uuid_order`.
  - `system_apps_cannot_be_edited`.
  - `nav_has_apps_active` in `shell.rs`.
- [ ] **Step 2: Run** the tests and confirm they fail.
- [ ] **Step 3: Implement** the code. Extend the fake host with `apps.*`.
- [ ] **Step 4: Run** tests and clippy. Capture `stage3-shot-list.png` and `stage3-shot-edit.png` (put the edit state through a test-only env var if needed, with no input automation).
- [ ] **Step 5: Commit** `feat(ui): Apps page`.

### Task 7: Logs and maintenance commands (host)

**Files:**
- Create: `src/control/control_maintenance.h/.cpp` (`register_maintenance_commands`, `maintenance_backend_t`), `src/control/log_reader.h/.cpp` (pure)
- Modify: `control_host_backend.cpp`, `main.cpp`, cmake, `tests/CMakeLists.txt` (`test_fast_control_maintenance`)
- Test: `tests/unit/test_control_maintenance.cpp`

**Interfaces:**
- Pure:
  ```cpp
  namespace control {
    struct log_chunk { std::uint64_t next_offset; std::string file_id; std::vector<nlohmann::json> lines; bool reset; };
    // Reads from `offset` (or the last `initial_bytes` when offset is nullopt or the file changed/shrank) up to `max_bytes`,
    // only whole lines, BOM stripped, each line parsed to {level, text} from "[ts]: Level: msg"; unparsable lines continue the previous entry's level.
    log_chunk read_log_chunk(std::istream &file, std::uint64_t file_size, const std::string &file_id,
                             std::optional<std::uint64_t> offset, const std::string &client_file_id,
                             std::size_t initial_bytes, std::size_t max_bytes);
  }
  ```
- Commands:
  - `logs.read {offset?, file_id?}` → `{next_offset, file_id, reset, lines:[{level,text}]}`. `initial_bytes` is 256 KiB and `max_bytes` is 512 KiB. `file_id` is the current log file name (`logging::current_log_file()`), so a new session file resets the view.
  - `maintenance.status` → `{"version", "vdd":{"status":"ready|failed|version_incompatible|watchdog_failed|unknown","selection":"..."}, "warp":{"driver_host_found","software_rendering","handle_count","problem":string|null}, "vigem":{"installed","version","required"}}`. Sources: `proc::vDisplayDriverStatusSnapshot()`, `clue::vdd_health::query()` + `problem_message`, `platf::is_vigem_installed` + the same rule as `is_vigem_required` in confighttp (extract it into a shared function).
  - `host.restart` already exists.

- [ ] **Step 1: Write the failing tests:**
  - `initial_read_returns_tail_whole_lines`.
  - `incremental_read_from_offset`.
  - `shrunk_or_new_file_resets`.
  - `parses_levels_and_continuations`.
  - `strips_bom`.
  - `caps_at_max_bytes_on_line_boundary`.
  - `status_maps_vdd_codes` (0→ready, -1→failed, -2→version_incompatible, -3→watchdog_failed, 1→unknown).
  - `status_includes_warp_problem`.
- [ ] **Step 2: Run** the tests and confirm they fail.
- [ ] **Step 3: Implement** the code.
- [ ] **Step 4: Run** the tests and `ninja -C build sunshine`.
- [ ] **Step 5: Commit** `feat(control): logs.read and maintenance.status over the pipe`.

### Task 8: Logs and Maintenance pages (app)

**Files:**
- Create: `ui/cluehost-app/src/logs/{mod.rs,model.rs}`, `ui/cluehost-app/src/maintenance/{mod.rs,model.rs,releases.rs}`
- Modify: `shell.rs` (`Section::Logs`, `Section::Maintenance`; `UPCOMING` becomes empty, so remove it), `ui/cluehost-app/Cargo.toml` (`ureq = { version = "=<latest 2.x or 3.x>", default-features = false, features = ["rustls","json"] }`), `Cargo.lock`

**Behavior (binding):**
- **Logs:**
  - Polls `logs.read` every 1 s, only while the Logs page is visible, the window is visible and the host is connected.
  - Keeps the last 5000 lines.
  - Level filter chips: All, Info, Warnings, Errors (Warnings = warning+error+fatal).
  - Search field (case-insensitive substring).
  - Auto-scrolls to the bottom unless the user scrolled up, in which case it shows a "Jump to latest" chip.
  - Monospace text, levels as a dim prefix. No colors except white alphas; warning and error lines get `Icon::Warning`.
  - "Export…" uses `cx.prompt_for_new_path` and writes the filtered lines with `std::fs` in the app process.
  - Uses a virtualized list (`gpui::uniform_list`) so 5000 rows stay smooth.
- **Maintenance:** one card per item.
  - "Version" shows the host version.
  - "Virtual display driver" shows the status chip: Ready uses `Dot::Ok`, anything else gets the warning glyph and text.
  - "Software rendering": when `warp.software_rendering`, show the `problem` text plus "Restart the PC to fix it."; otherwise "Not detected".
  - "Gamepad driver (ViGEm)" shows Installed vX, or "Not installed" with "Needed for gamepads" when required.
  - "Restart host" (Secondary) has an inline confirm "Restart the host? Any stream will end."
  - "Updates": a "Check for updates" button runs the release check off the UI thread. The results:
    - "You're up to date ({version})."
    - "Version {tag} is available." with an "Open release page" button (`cx.open_url`).
    - "No releases published yet."
    - "Couldn't check for updates."
  - Status refreshes when the page opens and every 5 s while it's visible.
- `releases.rs` (pure plus one thin fetch):
  ```rust
  pub enum ReleaseCheck { UpToDate(String), Available { tag: String, url: String }, NoReleases, Failed }
  pub fn classify(host_version: &str, status: u16, body: Option<&serde_json::Value>) -> ReleaseCheck;
  ```
  It calls `GET https://api.github.com/repos/DanielD2G/ClueHost/releases/latest` with a `User-Agent: ClueHost-App` header and a 10 s timeout. 404 → `NoReleases`. Versions are compared by numeric components after stripping a leading `v`.

- [ ] **Step 1: Write the failing tests:**
  - `logs/model.rs`: `appends_and_caps_5000`, `reset_clears_lines`, `filter_by_level_groups`, `search_is_case_insensitive`, `export_text_joins_filtered`.
  - `maintenance/model.rs`: `vdd_status_text`, `warp_message_when_software_rendering`.
  - `releases.rs`: `classify_404_is_no_releases`, `classify_newer_tag_is_available`, `classify_same_or_older_is_up_to_date`, `classify_garbage_is_failed`.
  - `shell.rs`: `all_sections_active`.
- [ ] **Step 2: Run** the tests and confirm they fail.
- [ ] **Step 3: Implement** the code. Extend the fake host with `logs.read` and `maintenance.status`.
- [ ] **Step 4: Run** tests and clippy. Capture `stage4-shot-logs.png` and `stage4-shot-maintenance.png`.
- [ ] **Step 5: Commit** `feat(ui): Logs and Maintenance pages`.

### Task 9: Install, real-host check, docs

**Files:**
- Modify: `docs/clue/ROADMAP.md` (the "Native app" row: stages 2–4 done), `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md` (a short "Changes" note: English UI, parser cleanup moved to stage 5, polling logs, update check only)

- [ ] **Step 1:** Build the host (`ninja -C build sunshine sunshinesvc`), then run `tools/clue/install.sh`. The user approved installs in this session, but **check first that no stream is active** (`/c/ClueHost/cluehostctl.exe status` → `"streaming":false`). If one is active, wait and re-check every 2 minutes. Start the service, then start `C:\ClueHost\cluehost-app.exe`.
- [ ] **Step 2:** Against the real host, run the CLI to check `settings.schema`, `settings.get`, `devices.displays`, `devices.audio_sinks`, `apps.list`, `logs.read` and `maintenance.status` (extend `cluehostctl` with a generic `call <cmd> [json-args]` subcommand and a test for it). Capture each page of the real app window. No input automation.
- [ ] **Step 3:** Run a settings round-trip on the real host through the CLI. `settings.set {"values":{"max_bitrate":"<current or default>"}}` should return `applied_now` true while idle. Check that `C:\ClueHost\config\sunshine.conf` still has its comment header and its original key order.
- [ ] **Step 4:** Update the docs and commit `docs(clue): Native app stages 2–4`.
