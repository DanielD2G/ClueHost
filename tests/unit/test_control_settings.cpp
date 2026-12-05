/**
 * @file tests/unit/test_control_settings.cpp
 * @brief Tests for the settings schema and the settings.* / devices.* control commands.
 */
#include "src/control/control_commands.h"
#include "src/control/control_settings.h"
#include "src/control/settings_schema.h"

#include <algorithm>
#include <fstream>
#include <gtest/gtest.h>
#include <set>
#include <sstream>
#include <string>
#include <vector>

namespace {
  nlohmann::json small_schema() {
    return nlohmann::json::parse(R"({
      "version": 1,
      "sections": [
        {"id": "video", "label": "Video", "groups": [
          {"id": "codecs", "label": "Codecs", "fields": [
            {"key": "hevc_mode", "kind": "select", "label": "HEVC", "description": "", "default": "0",
             "options": [{"value": "0", "label": "Automatic"}, {"value": "1", "label": "Disabled"}],
             "restart": false},
            {"key": "max_bitrate", "kind": "int", "label": "Maximum bitrate", "default": "0",
             "min": 0, "max": 150000, "step": 1},
            {"key": "stream_audio", "kind": "bool", "label": "Stream audio", "default": "enabled"},
            {"key": "sunshine_name", "kind": "text", "label": "Name", "default": ""},
            {"key": "output_name", "kind": "display_output", "label": "Display", "default": "",
             "visible_when": {"key": "stream_audio", "equals": "enabled"}},
            {"key": "port", "kind": "int", "label": "Port", "default": "47989", "restart": true}
          ]}
        ]}
      ]
    })");
  }

  struct fixture_t {
    control::dispatcher_t d;
    std::unordered_map<std::string, std::string> file;
    std::vector<std::map<std::string, std::optional<std::string>>> applied;
    control::config_apply_t apply_result {true, false, false};
    std::vector<std::string> events;

    explicit fixture_t(nlohmann::json schema = small_schema()) {
      control::settings_backend_t b;
      b.schema_document = [schema] { return schema; };
      b.file_values = [this] { return file; };
      b.apply = [this](const std::map<std::string, std::optional<std::string>> &patch) {
        applied.push_back(patch);
        return apply_result;
      };
      b.displays = [] {
        return nlohmann::json::array({{{"id", "\\\\.\\DISPLAY1"}, {"name", "Monitor"}, {"active", true}}});
      };
      b.adapters = [] {
        return nlohmann::json::array({{{"id", "NVIDIA GeForce RTX 4090"}, {"name", "NVIDIA GeForce RTX 4090"}}});
      };
      b.audio_sinks = [] {
        return nlohmann::json::array({{{"id", "{0.0.0.00000000}.{abc}"}, {"name", "Speakers"}}});
      };
      control::register_settings_commands(d, b);
      control::set_event_sink([this](std::string line) { events.push_back(std::move(line)); });
    }

    ~fixture_t() {
      control::set_event_sink(nullptr);
    }

    nlohmann::json call(const std::string &cmd, nlohmann::json args = nlohmann::json::object()) {
      nlohmann::json req {{"id", 1}, {"cmd", cmd}, {"args", std::move(args)}};
      return nlohmann::json::parse(d.handle_line(req.dump()));
    }

    nlohmann::json set(nlohmann::json values) {
      return call("settings.set", {{"values", std::move(values)}});
    }
  };

  std::string error_code(const nlohmann::json &r) {
    return r.at("error").at("code").get<std::string>();
  }
}  // namespace

TEST(control_settings, schema_rejects_unknown_kind) {
  auto doc = small_schema();
  doc["sections"][0]["groups"][0]["fields"][0]["kind"] = "duration";
  EXPECT_THROW(control::settings_schema_t::parse(doc), std::invalid_argument);
}

TEST(control_settings, schema_rejects_duplicate_keys_and_bad_shapes) {
  auto dup = small_schema();
  dup["sections"][0]["groups"][0]["fields"].push_back(dup["sections"][0]["groups"][0]["fields"][1]);
  EXPECT_THROW(control::settings_schema_t::parse(dup), std::invalid_argument);

  auto no_options = small_schema();
  no_options["sections"][0]["groups"][0]["fields"][0]["options"] = nlohmann::json::array();
  EXPECT_THROW(control::settings_schema_t::parse(no_options), std::invalid_argument);

  auto numeric_default = small_schema();
  numeric_default["sections"][0]["groups"][0]["fields"][1]["default"] = 0;
  EXPECT_THROW(control::settings_schema_t::parse(numeric_default), std::invalid_argument);

  auto fractional_min = small_schema();
  fractional_min["sections"][0]["groups"][0]["fields"][1]["min"] = 0.5;
  EXPECT_THROW(control::settings_schema_t::parse(fractional_min), std::invalid_argument);

  EXPECT_THROW(control::settings_schema_t::parse(nlohmann::json::array()), std::invalid_argument);
}

TEST(control_settings, schema_command_returns_document) {
  fixture_t f;
  const auto r = f.call("settings.schema");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"], small_schema());
}

TEST(control_settings, schema_unavailable_is_retried_on_the_next_call) {
  control::dispatcher_t d;
  int calls = 0;
  control::settings_backend_t b;
  b.schema_document = [&calls]() -> nlohmann::json {
    if (++calls == 1) {
      throw std::runtime_error("parse error");
    }
    return small_schema();
  };
  b.file_values = [] { return std::unordered_map<std::string, std::string> {}; };
  control::register_settings_commands(d, b);
  nlohmann::json req {{"id", 1}, {"cmd", "settings.schema"}};
  auto first = nlohmann::json::parse(d.handle_line(req.dump()));
  EXPECT_EQ(error_code(first), "schema_unavailable");
  auto second = nlohmann::json::parse(d.handle_line(req.dump()));
  EXPECT_TRUE(second["ok"].get<bool>()) << second.dump();
  nlohmann::json get {{"id", 2}, {"cmd", "settings.get"}};
  EXPECT_TRUE(nlohmann::json::parse(d.handle_line(get.dump()))["ok"].get<bool>());
  EXPECT_EQ(calls, 2);  // parsed once, then cached
}

TEST(control_settings, get_merges_file_over_defaults) {
  fixture_t f;
  f.file = {{"max_bitrate", "50000"}, {"unrelated_key", "x"}, {"stream_audio", "true"}};
  const auto r = f.call("settings.get");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  const auto &values = r["result"]["values"];
  EXPECT_EQ(values.size(), 6u);
  EXPECT_EQ(values["max_bitrate"], "50000");
  EXPECT_EQ(values["hevc_mode"], "0");
  EXPECT_EQ(values["port"], "47989");
  EXPECT_EQ(values["sunshine_name"], "");
  // A bool the parser reads as true is reported in the schema's form.
  EXPECT_EQ(values["stream_audio"], "enabled");
  EXPECT_FALSE(values.contains("unrelated_key"));
  EXPECT_EQ(r["result"]["in_file"], nlohmann::json::array({"max_bitrate", "stream_audio"}));
}

TEST(control_settings, get_reports_bools_as_the_parser_reads_them) {
  fixture_t f;
  for (const auto &[raw, expected] : std::vector<std::pair<std::string, std::string>> {
         {"enabled", "enabled"},
         {"on", "enabled"},
         {"yes", "enabled"},
         {"1", "enabled"},
         {"disabled", "disabled"},
         {"false", "disabled"},
         {"off", "disabled"},
         {"0", "disabled"},
       }) {
    f.file = {{"stream_audio", raw}};
    EXPECT_EQ(f.call("settings.get")["result"]["values"]["stream_audio"], expected) << raw;
  }
}

TEST(control_settings, get_reports_log_level_names_as_option_values) {
  auto doc = small_schema();
  doc["sections"][0]["groups"][0]["fields"].push_back(nlohmann::json::parse(R"(
    {"key": "min_log_level", "kind": "select", "label": "Log level", "default": "2",
     "options": [{"value": "0", "label": "Verbose"}, {"value": "1", "label": "Debug"},
                 {"value": "2", "label": "Info"}, {"value": "3", "label": "Warning"},
                 {"value": "4", "label": "Error"}, {"value": "5", "label": "Fatal only"},
                 {"value": "6", "label": "None"}]})"));
  fixture_t f(doc);
  // The parser (config.cpp) accepts these names as well as the digits.
  for (const auto &[raw, expected] : std::vector<std::pair<std::string, std::string>> {
         {"verbose", "0"},
         {"debug", "1"},
         {"info", "2"},
         {"warning", "3"},
         {"error", "4"},
         {"fatal", "5"},
         {"none", "6"},
         {"3", "3"},
       }) {
    f.file = {{"min_log_level", raw}};
    const auto value = f.call("settings.get")["result"]["values"]["min_log_level"];
    EXPECT_EQ(value, expected) << raw;
    // What get reports must be accepted back by set.
    EXPECT_TRUE(f.set({{"min_log_level", value}})["ok"].get<bool>()) << raw;
  }
}

TEST(control_settings, set_rejects_unknown_key) {
  fixture_t f;
  const auto r = f.set({{"max_bitrate", "100"}, {"nope", "1"}});
  EXPECT_FALSE(r["ok"].get<bool>());
  EXPECT_EQ(error_code(r), "invalid_args");
  EXPECT_NE(r["error"]["message"].get<std::string>().find("nope"), std::string::npos);
  EXPECT_TRUE(f.applied.empty());
}

TEST(control_settings, set_rejects_bad_args_shape) {
  fixture_t f;
  EXPECT_EQ(error_code(f.call("settings.set")), "invalid_args");
  EXPECT_EQ(error_code(f.call("settings.set", {{"values", "x"}})), "invalid_args");
  EXPECT_EQ(error_code(f.set(nlohmann::json::object())), "invalid_args");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", 100}})), "invalid_args");
  EXPECT_TRUE(f.applied.empty());
}

TEST(control_settings, set_rejects_out_of_range_without_writing) {
  fixture_t f;
  const auto r = f.set({{"hevc_mode", "1"}, {"max_bitrate", "150001"}});
  EXPECT_FALSE(r["ok"].get<bool>());
  EXPECT_EQ(error_code(r), "invalid_value");
  EXPECT_NE(r["error"]["message"].get<std::string>().find("max_bitrate"), std::string::npos);
  EXPECT_TRUE(f.applied.empty());
  EXPECT_TRUE(f.events.empty());

  EXPECT_EQ(error_code(f.set({{"max_bitrate", "-1"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", "1.5"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", "007"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", "+5"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", ""}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"max_bitrate", "99999999999999999999"}})), "invalid_value");
  EXPECT_TRUE(f.applied.empty());
}

TEST(control_settings, set_rejects_option_not_in_select) {
  fixture_t f;
  const auto r = f.set({{"hevc_mode", "3"}});
  EXPECT_EQ(error_code(r), "invalid_value");
  EXPECT_NE(r["error"]["message"].get<std::string>().find("hevc_mode"), std::string::npos);
  EXPECT_TRUE(f.applied.empty());
}

TEST(control_settings, set_rejects_text_that_would_break_the_file) {
  fixture_t f;
  EXPECT_EQ(error_code(f.set({{"sunshine_name", "a\nb=c"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"sunshine_name", "a\rb"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"sunshine_name", "[unclosed"}})), "invalid_value");
  // Any leading '[' is read as a list; "[[x]" has a closing ']' but still breaks the file.
  for (const auto *bracketed : {"[[x]", "[x]", "[]", "[a]]"}) {
    const auto r = f.set({{"sunshine_name", bracketed}});
    EXPECT_EQ(error_code(r), "invalid_value") << bracketed;
    EXPECT_NE(r["error"]["message"].get<std::string>().find("can't start with ["), std::string::npos) << bracketed;
  }
  EXPECT_EQ(error_code(f.set({{"output_name", std::string("a\0b", 3)}})), "invalid_value");
  // '#' starts a comment and surrounding whitespace is trimmed when the file is read back.
  const auto hash = f.set({{"sunshine_name", "PC #2"}});
  EXPECT_EQ(error_code(hash), "invalid_value");
  EXPECT_NE(hash["error"]["message"].get<std::string>().find("#"), std::string::npos);
  EXPECT_EQ(error_code(f.set({{"sunshine_name", " PC"}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"sunshine_name", "PC "}})), "invalid_value");
  EXPECT_EQ(error_code(f.set({{"sunshine_name", "PC\t"}})), "invalid_value");
  EXPECT_TRUE(f.applied.empty());

  ASSERT_TRUE(f.set({{"sunshine_name", "Living room PC"}})["ok"].get<bool>());
  ASSERT_TRUE(f.set({{"sunshine_name", "PC [2]"}})["ok"].get<bool>());
  ASSERT_TRUE(f.set({{"output_name", "\\\\.\\DISPLAY1"}})["ok"].get<bool>());
}

TEST(control_settings, set_accepts_null_to_reset) {
  fixture_t f;
  const auto r = f.set({{"max_bitrate", nullptr}, {"hevc_mode", "1"}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  ASSERT_EQ(f.applied.size(), 1u);
  const auto &patch = f.applied[0];
  ASSERT_EQ(patch.size(), 2u);
  EXPECT_FALSE(patch.at("max_bitrate").has_value());
  EXPECT_EQ(patch.at("hevc_mode"), std::optional<std::string> {"1"});
}

TEST(control_settings, set_returns_apply_result) {
  fixture_t f;
  f.apply_result = {false, true, false};
  auto r = f.set({{"max_bitrate", "20000"}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"], (nlohmann::json {{"applied_now", false}, {"deferred", true}, {"restart_required", false}}));

  f.apply_result = {false, false, true};
  r = f.set({{"port", "48000"}});
  EXPECT_EQ(r["result"]["restart_required"], true);
}

TEST(control_settings, set_reports_write_failure) {
  control::dispatcher_t d;
  control::settings_backend_t b;
  b.schema_document = [] { return small_schema(); };
  b.file_values = [] { return std::unordered_map<std::string, std::string> {}; };
  b.apply = [](const auto &) -> control::config_apply_t {
    throw std::runtime_error("Could not save the configuration file.");
  };
  control::register_settings_commands(d, b);
  nlohmann::json req {{"id", 1}, {"cmd", "settings.set"}, {"args", {{"values", {{"max_bitrate", "1"}}}}}};
  const auto r = nlohmann::json::parse(d.handle_line(req.dump()));
  EXPECT_EQ(error_code(r), "write_failed");
}

TEST(control_settings, set_publishes_settings_changed) {
  fixture_t f;
  ASSERT_TRUE(f.set({{"max_bitrate", "1000"}, {"hevc_mode", nullptr}})["ok"].get<bool>());
  ASSERT_EQ(f.events.size(), 1u);
  const auto ev = nlohmann::json::parse(f.events[0]);
  EXPECT_EQ(ev["event"], "settings.changed");
  EXPECT_EQ(ev["data"]["keys"], nlohmann::json::array({"hevc_mode", "max_bitrate"}));
}

TEST(control_settings, bool_accepts_enabled_disabled_only_on_write) {
  fixture_t f;
  for (const char *bad : {"true", "false", "1", "0", "on", "Enabled", "yes", ""}) {
    EXPECT_EQ(error_code(f.set({{"stream_audio", bad}})), "invalid_value") << bad;
  }
  EXPECT_TRUE(f.applied.empty());
  EXPECT_TRUE(f.set({{"stream_audio", "enabled"}})["ok"].get<bool>());
  EXPECT_TRUE(f.set({{"stream_audio", "disabled"}})["ok"].get<bool>());
  EXPECT_EQ(f.applied.size(), 2u);
}

TEST(control_settings, devices_commands) {
  fixture_t f;
  auto r = f.call("devices.displays");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["displays"][0]["name"], "Monitor");
  EXPECT_EQ(r["result"]["adapters"][0]["id"], "NVIDIA GeForce RTX 4090");
  r = f.call("devices.audio_sinks");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["sinks"][0]["name"], "Speakers");
}

TEST(control_settings, validate_and_defaults_are_pure) {
  const auto schema = control::settings_schema_t::parse(small_schema());
  EXPECT_TRUE(schema.has_key("port"));
  EXPECT_FALSE(schema.has_key("nope"));
  EXPECT_FALSE(schema.validate("port", "47989").has_value());
  EXPECT_TRUE(schema.validate("nope", "1").has_value());
  const auto defaults = schema.defaults();
  EXPECT_EQ(defaults.size(), 6u);
  EXPECT_EQ(defaults.at("stream_audio"), "enabled");
  EXPECT_EQ(defaults.at("port"), "47989");
}

#ifdef CLUEHOST_SCHEMA_PATH
TEST(control_settings, shipped_schema_is_valid) {
  std::ifstream in(CLUEHOST_SCHEMA_PATH, std::ios::binary);
  ASSERT_TRUE(in.good()) << CLUEHOST_SCHEMA_PATH;
  std::stringstream ss;
  ss << in.rdbuf();
  const auto doc = nlohmann::json::parse(ss.str());
  const auto schema = control::settings_schema_t::parse(doc);  // throws on any malformed entry

  std::map<std::string, std::vector<std::string>> keys_by_section;
  std::vector<std::string> section_order;
  std::set<std::string> seen;
  std::map<std::string, nlohmann::json> fields;
  for (const auto &section : doc["sections"]) {
    const auto id = section["id"].get<std::string>();
    section_order.push_back(id);
    for (const auto &group : section["groups"]) {
      for (const auto &field : group["fields"]) {
        const auto key = field["key"].get<std::string>();
        EXPECT_TRUE(seen.insert(key).second) << "duplicate key " << key;
        keys_by_section[id].push_back(key);
        fields[key] = field;
      }
    }
  }
  EXPECT_EQ(section_order, (std::vector<std::string> {"video", "display", "input", "audio", "advanced"}));

  EXPECT_EQ(keys_by_section["video"], (std::vector<std::string> {"hevc_mode", "av1_mode", "max_bitrate"}));
  EXPECT_EQ(
    keys_by_section["display"],
    (std::vector<std::string> {
      "dd_configuration_option",
      "output_name",
      "adapter_name",
      "dd_resolution_option",
      "dd_manual_resolution",
      "dd_refresh_rate_option",
      "dd_manual_refresh_rate",
      "dd_hdr_option",
      "rtx_hdr_peak_brightness",
      "dd_config_revert_on_disconnect",
    })
  );
  EXPECT_EQ(
    keys_by_section["input"],
    (std::vector<std::string> {
      "keyboard",
      "mouse",
      "controller",
      "gamepad",
      "forward_rumble",
      "native_pen_touch",
      "high_resolution_scrolling",
    })
  );
  EXPECT_EQ(
    keys_by_section["audio"],
    (std::vector<std::string> {"stream_audio", "audio_sink", "virtual_sink", "keep_sink_default"})
  );
  EXPECT_FALSE(keys_by_section["advanced"].empty());

  EXPECT_EQ(fields["output_name"]["kind"], "display_output");
  EXPECT_EQ(fields["adapter_name"]["kind"], "display_adapter");
  EXPECT_EQ(fields["audio_sink"]["kind"], "audio_sink");
  EXPECT_EQ(fields["virtual_sink"]["kind"], "audio_sink");
  EXPECT_EQ(fields["dd_manual_resolution"]["visible_when"], (nlohmann::json {{"key", "dd_resolution_option"}, {"equals", "manual"}}));
  EXPECT_EQ(fields["dd_manual_refresh_rate"]["visible_when"], (nlohmann::json {{"key", "dd_refresh_rate_option"}, {"equals", "manual"}}));

  const std::vector<std::string> excluded_prefixes {
    "amd_", "qsv_", "vt_", "vaapi_", "vk_", "wayland_", "lutris_", "mangohud_", "steam_", "playnite_", "app_focus_",
  };
  const std::set<std::string> excluded_keys {
    "origin_web_ui_allowed",
    "csrf_allowed_origins",
    "session_token_ttl_seconds",
    "remember_me_refresh_token_ttl_seconds",
    "credentials_file",
    "locale",
    "system_tray",
    "hide_tray_controls",
    "notify_pre_releases",
    "update_check_interval",
    // fixed defaults
    "capture",
    "nvenc_split_encode",
    "nvenc_twopass",
    "frame_limiter_enable",
    "dd_use_sunshine_virtual_display_driver",
    "encoder",
    "pyrowave",
    // no effect in ClueHost (read by nobody, or web UI preferences)
    "qp",
    "ignore_encoder_probe_failure",
    "nvenc_intra_refresh",
    "external_ip",
    "rtx_hdr_force_sdr",
    "realtime_stats_history_retention_seconds",
    "realtime_stats_max_history_points",
    "realtime_stats_pause_when_hidden",
    "realtime_stats_show_active_sessions",
    "realtime_stats_show_host_stats",
    "realtime_stats_show_host_charts",
    "realtime_stats_show_session_history",
    // paths ClueHost doesn't take: WGC capture, software encoding, PyroWave, Dolby audio,
    // PCM haptics, hardware metrics, physical dummy plugs, the client-less fallback mode,
    // Lossless Scaling and RTX HDR (both per-app only)
    "wgc_direct_encoder_input",
    "sw_preset",
    "sw_tune",
    "min_threads",
    "pyrowave_critical_fec_percentage",
    "audio_format",
    "high_quality_audio",
    "dualsense_haptics_gain",
    "hardware_metrics",
    "hardware_metrics_interval",
    "dd_wa_dummy_plug_hdr10",
    "dd_activate_virtual_display",
    "fallback_mode",
    "lossless_scaling_legacy_auto_detect",
    "rtx_hdr",
    "rtx_hdr_sdr_brightness",
    "rtx_hdr_middle_gray",
    "rtx_hdr_contrast",
    "rtx_hdr_saturation",
    // complex kinds
    "global_prep_cmd",
    "global_state_cmd",
    "server_cmd",
    "keybindings",
    "dd_mode_remapping",
    "dd_snapshot_exclude_devices",
    "rtss_install_path",
    "lossless_scaling_path",
    // file paths the host would open: a pipe client must never choose them
    "file_apps",
    "file_state",
    "vibeshine_file_state",
    "log_path",
    "pkey",
    "cert",
  };
  for (const auto &key : seen) {
    for (const auto &prefix : excluded_prefixes) {
      EXPECT_NE(key.rfind(prefix, 0), 0u) << key;
    }
    EXPECT_FALSE(excluded_keys.contains(key)) << key;
    const auto &field = fields[key];
    EXPECT_FALSE(field["label"].get<std::string>().empty()) << key;
    // The default must pass the field's own validation.
    EXPECT_FALSE(schema.validate(key, field["default"].get<std::string>()).has_value()) << key;
    const bool restart = field.value("restart", false);
    const std::set<std::string> restart_keys {"port", "address_family", "upnp", "pkey", "cert"};
    EXPECT_EQ(restart, restart_keys.contains(key)) << key;
    if (field.contains("visible_when")) {
      EXPECT_TRUE(seen.contains(field["visible_when"]["key"].get<std::string>())) << key;
    }
  }
}
#endif
