/**
 * @file tests/unit/test_control_apps.cpp
 * @brief Tests for the apps.json transforms and the apps.* control commands.
 */
#include "src/apps_store.h"
#include "src/control/control_apps.h"
#include "src/control/control_commands.h"

#include <gtest/gtest.h>
#include <atomic>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

namespace {
  const std::string MONITOR {apps_store::REMOTE_MONITOR_UUID};
  const std::string INPUT {apps_store::REMOTE_INPUT_UUID};

  nlohmann::json sample_tree() {
    return nlohmann::json {
      {"env", {{"PATH", "x"}}},
      {"apps", nlohmann::json::array({
        {{"name", "Desktop"}, {"uuid", "d-1"}, {"image-path", "desktop.png"}},
        {{"name", "Game"}, {"uuid", "g-1"}, {"cmd", "game.exe"}, {"working-dir", "C:\\Games"},
         {"prep-cmd", nlohmann::json::array({{{"do", "a"}, {"undo", "b"}, {"elevated", false}}})},
         {"config-overrides", {{"max_bitrate", "50000"}}},
         {"exclude-global-prep-cmd", true}},
        {{"name", "Remote Monitor"}, {"uuid", MONITOR}, {"image-path", "remote-session/monitor.png"}},
        {{"name", "Remote Input"}, {"uuid", INPUT}},
        {{"name", "Other"}, {"uuid", "o-1"}},
      })},
    };
  }

  std::vector<std::string> uuids_of(const nlohmann::json &tree) {
    std::vector<std::string> out;
    for (const auto &app : tree["apps"]) {
      out.push_back(app.value("uuid", std::string {}));
    }
    return out;
  }

  // A 1x1 PNG header is enough: the fake writer never decodes it.
  const std::string PNG_BYTES = std::string("\x89PNG\r\n\x1a\n", 8) + "rest-of-png";
  const std::string JPEG_BYTES = std::string("\xff\xd8\xff\xe0", 4) + "rest-of-jpeg";

  struct fixture_t {
    control::dispatcher_t d;
    std::recursive_mutex mutex;
    nlohmann::json tree = sample_tree();
    std::vector<nlohmann::json> stored;
    std::vector<std::string> events;
    std::vector<std::string> saved;
    struct cover_write_t {
      std::string uuid, bytes, ext;
    };
    std::vector<cover_write_t> cover_writes;
    std::vector<std::string> cover_commits;  // staged paths moved into place
    std::vector<std::string> cover_discards;  // staged paths deleted
    std::function<void()> while_staging;  // runs inside stage_cover
    std::optional<std::string> cover_bytes;
    std::string store_throws;  // "invalid" / "runtime" / ""
    int next_uuid = 0;

    fixture_t() {
      control::apps_backend_t b;
      b.lock = [this] { return std::unique_lock {mutex}; };
      b.load = [this] { return tree; };
      b.store = [this](nlohmann::json t) {
        if (store_throws == "invalid") {
          throw std::invalid_argument("monitor profile rejected");
        }
        if (store_throws == "runtime") {
          throw std::runtime_error("disk full");
        }
        stored.push_back(t);
        tree = std::move(t);
      };
      b.new_uuid = [this] { return "new-" + std::to_string(++next_uuid); };
      b.stage_cover = [this](const std::string &uuid, const std::string &bytes, const std::string &ext) {
        cover_writes.push_back({uuid, bytes, ext});
        if (while_staging) {
          while_staging();
        }
        return "C:/covers/staged_" + std::to_string(cover_writes.size()) + ".png";
      };
      b.commit_cover = [this](const std::string &uuid, const std::string &staged) {
        cover_commits.push_back(staged);
        return "C:/covers/app_" + uuid + ".png";
      };
      b.discard_cover = [this](const std::string &staged) { cover_discards.push_back(staged); };
      b.read_cover = [this](const std::string &) { return cover_bytes; };
      b.saved = [this](const std::string &uuid) { saved.push_back(uuid); };
      control::register_apps_commands(d, b);
      control::set_event_sink([this](std::string line) { events.push_back(std::move(line)); });
    }

    ~fixture_t() {
      control::set_event_sink(nullptr);
    }

    nlohmann::json call(const std::string &cmd, nlohmann::json args = nlohmann::json::object()) {
      nlohmann::json req {{"id", 1}, {"cmd", cmd}, {"args", std::move(args)}};
      return nlohmann::json::parse(d.handle_line(req.dump()));
    }

    static std::string code(const nlohmann::json &resp) {
      return resp.contains("error") ? resp["error"].value("code", std::string {}) : std::string {};
    }

    int apps_changed() const {
      int n = 0;
      for (const auto &e : events) {
        n += nlohmann::json::parse(e).value("event", std::string {}) == "apps.changed";
      }
      return n;
    }
  };
}  // namespace

// ---- pure transforms ----

TEST(ControlApps, summarize_marks_system_apps) {
  const auto s = apps_store::summarize(sample_tree());
  ASSERT_EQ(s["apps"].size(), 5u);
  EXPECT_FALSE(s["apps"][0]["system"].get<bool>());  // "Desktop" is the built-in launch mode now
  EXPECT_FALSE(s["apps"][1]["system"].get<bool>());
  EXPECT_TRUE(s["apps"][2]["system"].get<bool>());  // Remote Monitor
  EXPECT_TRUE(s["apps"][3]["system"].get<bool>());  // Remote Input
  EXPECT_FALSE(s["apps"][4]["system"].get<bool>());

  const auto &game = s["apps"][1];
  EXPECT_EQ(game["uuid"], "g-1");
  EXPECT_EQ(game["name"], "Game");
  EXPECT_EQ(game["cmd"], "game.exe");
  EXPECT_EQ(game["working_dir"], "C:\\Games");
  EXPECT_FALSE(game["has_cover"].get<bool>());
  EXPECT_TRUE(s["apps"][0]["has_cover"].get<bool>());
  EXPECT_EQ(s["apps"][4]["cmd"], "");
  EXPECT_EQ(s["apps"][4]["working_dir"], "");
  EXPECT_EQ(game["library_key"], "");
  EXPECT_EQ(game.size(), 7u);  // only the summary fields
}

TEST(ControlApps, summarize_tolerates_malformed_entries) {
  const auto s = apps_store::summarize(nlohmann::json {{"apps", nlohmann::json::array({
    42, {{"name", 7}, {"uuid", "x"}, {"image-path", ""}}})}});
  ASSERT_EQ(s["apps"].size(), 1u);
  EXPECT_EQ(s["apps"][0]["name"], "");
  EXPECT_FALSE(s["apps"][0]["has_cover"].get<bool>());
  EXPECT_EQ(apps_store::summarize(nlohmann::json::object())["apps"], nlohmann::json::array());
}

TEST(ControlApps, upsert_merges_and_keeps_fields) {
  auto t = apps_store::upsert(sample_tree(), {{"uuid", "g-1"}, {"name", "Renamed"}}, "unused");
  const auto &game = t["apps"][1];
  EXPECT_EQ(game["name"], "Renamed");
  EXPECT_EQ(game["cmd"], "game.exe");  // absent from the edit: untouched
  EXPECT_EQ(game["working-dir"], "C:\\Games");
  EXPECT_EQ(t["env"], sample_tree()["env"]);
  EXPECT_EQ(uuids_of(t), uuids_of(sample_tree()));

  t = apps_store::upsert(t, {{"uuid", "g-1"}, {"name", "R"}, {"cmd", ""}, {"working_dir", "D:\\"}}, "unused");
  EXPECT_EQ(t["apps"][1]["cmd"], "");
  EXPECT_EQ(t["apps"][1]["working-dir"], "D:\\");
  EXPECT_FALSE(t["apps"][1].contains("working_dir"));

  EXPECT_THROW(apps_store::upsert(sample_tree(), {{"uuid", "nope"}, {"name", "x"}}, "unused"), std::out_of_range);
}

TEST(ControlApps, upsert_keeps_remote_session_name) {
  const auto t = apps_store::upsert(sample_tree(), {{"uuid", MONITOR}, {"name", "Mine"}, {"cmd", "x"}}, "unused");
  EXPECT_EQ(t["apps"][2]["name"], "Remote Monitor");
  EXPECT_EQ(t["apps"][2]["cmd"], "x");
}

TEST(ControlApps, remove_system_app_records_removed_system_apps) {
  // A configured "Desktop" is an ordinary app: Desktop is the built-in launch mode now.
  auto t = apps_store::remove(sample_tree(), "d-1");
  EXPECT_EQ(uuids_of(t), (std::vector<std::string> {"g-1", MONITOR, INPUT, "o-1"}));
  EXPECT_FALSE(t.contains("removed-system-apps"));

  t = apps_store::remove(t, MONITOR);
  t = apps_store::remove(t, INPUT);
  EXPECT_EQ(t["removed-system-apps"]["monitor"]["uuid"], MONITOR);
  EXPECT_EQ(t["removed-system-apps"]["input"]["uuid"], INPUT);

  t = apps_store::remove(t, "o-1");
  EXPECT_EQ(t["removed-system-apps"].size(), 2u);
  EXPECT_EQ(uuids_of(t), (std::vector<std::string> {"g-1"}));
}

TEST(ControlApps, reorder_keeps_unlisted_at_end) {
  const auto t = apps_store::reorder(sample_tree(), {"o-1", "missing", "g-1", "o-1"});
  EXPECT_EQ(uuids_of(t), (std::vector<std::string> {"o-1", "g-1", "d-1", MONITOR, INPUT}));
  EXPECT_EQ(t["apps"][1]["prep-cmd"], sample_tree()["apps"][1]["prep-cmd"]);
}

TEST(ControlApps, drop_invalid_uuids_clears_non_string_and_empty) {
  nlohmann::json tree {
    {"env", {{"PATH", "x"}}},
    {"apps", nlohmann::json::array({
      {{"name", "Null"}, {"uuid", nullptr}, {"cmd", "a.exe"}},
      {{"name", "Number"}, {"uuid", 42}},
      {{"name", "Empty"}, {"uuid", ""}},
      {{"name", "Object"}, {"uuid", {{"x", 1}}}},
      {{"name", "Good"}, {"uuid", "g-1"}},
      {{"name", "None"}},
      "not-an-object",
    })},
  };
  const auto out = apps_store::drop_invalid_uuids(tree);
  for (std::size_t i = 0; i < 4; ++i) {
    EXPECT_FALSE(out["apps"][i].contains("uuid")) << i;
    EXPECT_EQ(out["apps"][i]["name"], tree["apps"][i]["name"]);
  }
  EXPECT_EQ(out["apps"][0]["cmd"], "a.exe");
  EXPECT_EQ(out["apps"][4]["uuid"], "g-1");
  EXPECT_FALSE(out["apps"][5].contains("uuid"));
  EXPECT_EQ(out["apps"][6], "not-an-object");
  EXPECT_EQ(out["env"], tree["env"]);
  // Nothing to drop: unchanged.
  EXPECT_EQ(apps_store::drop_invalid_uuids(sample_tree()), sample_tree());
  EXPECT_EQ(apps_store::drop_invalid_uuids(nlohmann::json::object()), nlohmann::json::object());
}

TEST(ControlApps, base64_round_trip_and_strictness) {
  EXPECT_EQ(control::base64_encode(""), "");
  EXPECT_EQ(control::base64_encode("f"), "Zg==");
  EXPECT_EQ(control::base64_encode("fo"), "Zm8=");
  EXPECT_EQ(control::base64_encode("foo"), "Zm9v");
  EXPECT_EQ(control::base64_decode("Zm9vYmFy"), "foobar");
  EXPECT_EQ(control::base64_decode("Zg=="), "f");
  EXPECT_EQ(control::base64_decode("Zg"), "f");
  EXPECT_EQ(control::base64_decode("Zm8"), "fo");
  EXPECT_EQ(control::base64_decode(""), "");
  EXPECT_FALSE(control::base64_decode("Zm9v!"));
  EXPECT_FALSE(control::base64_decode("Zm 9v"));
  EXPECT_FALSE(control::base64_decode("Z"));
  EXPECT_FALSE(control::base64_decode("Zg=a"));
  EXPECT_FALSE(control::base64_decode("Zg==Zg=="));
  std::string all;
  for (int i = 0; i < 256; ++i) {
    all.push_back(static_cast<char>(i));
  }
  EXPECT_EQ(control::base64_decode(control::base64_encode(all)), all);
}

// ---- commands ----

TEST(ControlApps, list_returns_summary) {
  fixture_t f;
  const auto r = f.call("apps.list");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"], apps_store::summarize(sample_tree()));
  EXPECT_TRUE(f.stored.empty());
}

TEST(ControlApps, save_preserves_unknown_fields) {
  fixture_t f;
  const auto before = f.tree["apps"][1];
  const auto r = f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "New name"}, {"cmd", "game.exe"}, {"working_dir", "C:\\Games"}}}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"], (nlohmann::json {{"uuid", "g-1"}}));
  ASSERT_EQ(f.stored.size(), 1u);
  auto expected = before;
  expected["name"] = "New name";
  EXPECT_EQ(f.tree["apps"][1], expected);
  EXPECT_EQ(f.tree["apps"][1]["prep-cmd"], before["prep-cmd"]);
  EXPECT_EQ(f.tree["apps"][1]["config-overrides"], before["config-overrides"]);
  EXPECT_EQ(f.tree["apps"][1]["exclude-global-prep-cmd"], true);
  EXPECT_EQ(f.tree["env"], sample_tree()["env"]);
  EXPECT_EQ(f.saved, (std::vector<std::string> {"g-1"}));
}

TEST(ControlApps, save_new_assigns_uuid_and_appends) {
  fixture_t f;
  const auto r = f.call("apps.save", {{"app", {{"name", "  Fresh  "}, {"cmd", "fresh.exe"}, {"working_dir", ""}}}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["uuid"], "new-1");
  ASSERT_EQ(f.tree["apps"].size(), 6u);
  const auto &app = f.tree["apps"][5];
  EXPECT_EQ(app["uuid"], "new-1");
  EXPECT_EQ(app["name"], "Fresh");  // trimmed
  EXPECT_EQ(app["cmd"], "fresh.exe");
  EXPECT_EQ(app["working-dir"], "");

  // An empty uuid also means "new".
  const auto r2 = f.call("apps.save", {{"app", {{"uuid", ""}, {"name", "Second"}}}});
  ASSERT_TRUE(r2["ok"].get<bool>()) << r2.dump();
  EXPECT_EQ(r2["result"]["uuid"], "new-2");
  EXPECT_EQ(f.tree["apps"][6]["name"], "Second");
}

TEST(ControlApps, save_rejects_empty_name) {
  fixture_t f;
  for (const auto &name : {std::string {}, std::string {"   "}, std::string(101, 'x'), std::string {"a\nb"}, std::string {"a\x7f"}}) {
    const auto r = f.call("apps.save", {{"app", {{"name", name}, {"cmd", "x"}}}});
    EXPECT_EQ(fixture_t::code(r), "invalid_args") << name;
  }
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"cmd", "x"}}}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"name", 5}}}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", "x"}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save")), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"name", "ok"}, {"cmd", 1}}}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"name", "ok"}, {"cmd", "a\nb"}}}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"name", "ok"}, {"working_dir", std::string("a\0b", 3)}}}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"name", "ok"}, {"uuid", 3}}}})), "invalid_args");
  EXPECT_TRUE(f.stored.empty());
  EXPECT_TRUE(f.events.empty());
  // 100 bytes is fine.
  EXPECT_TRUE(f.call("apps.save", {{"app", {{"name", std::string(100, 'x')}}}})["ok"].get<bool>());
}

TEST(ControlApps, save_unknown_uuid_is_not_found) {
  fixture_t f;
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"uuid", "gone"}, {"name", "x"}}}})), "not_found");
  EXPECT_TRUE(f.stored.empty());
}

TEST(ControlApps, save_rejects_command_changes_on_elevated_apps) {
  for (const auto &flag : {nlohmann::json(true), nlohmann::json("true"), nlohmann::json("TRUE"), nlohmann::json("1"), nlohmann::json("yes"), nlohmann::json("enabled"), nlohmann::json(1)}) {
    fixture_t f;
    f.tree["apps"][1]["elevated"] = flag;
    for (const auto &[key, value] : {std::pair {"cmd", "evil.exe"}, std::pair {"working_dir", "C:\\Evil"}}) {
      nlohmann::json app {{"uuid", "g-1"}, {"name", "Game"}};
      app[key] = value;
      const auto r = f.call("apps.save", {{"app", app}});
      EXPECT_EQ(fixture_t::code(r), "invalid_args") << flag.dump() << " " << key;
      EXPECT_EQ(r["error"].value("message", std::string {}), "Edit elevated apps in the web UI.");
    }
    EXPECT_TRUE(f.stored.empty()) << flag.dump();
    EXPECT_EQ(f.tree["apps"][1]["cmd"], "game.exe");

    // Renaming alone, or resending the same values, is fine.
    const auto r = f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "Renamed"}, {"cmd", "game.exe"}, {"working_dir", "C:\\Games"}}}});
    ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
    EXPECT_EQ(f.tree["apps"][1]["name"], "Renamed");
    EXPECT_EQ(f.tree["apps"][1]["elevated"], flag);
  }
}

TEST(ControlApps, save_rejects_command_changes_when_a_prep_command_is_elevated) {
  fixture_t f;
  f.tree["apps"][1]["prep-cmd"][0]["elevated"] = true;
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "Game"}, {"working_dir", "C:\\Evil"}}}})), "invalid_args");
  f.tree["apps"][1]["prep-cmd"][0]["elevated"] = false;
  f.tree["apps"][1]["state-cmd"] = nlohmann::json::array({{{"do", "x"}, {"elevated", "true"}}});
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "Game"}, {"cmd", "evil.exe"}}}})), "invalid_args");
  EXPECT_TRUE(f.stored.empty());
}

TEST(ControlApps, save_allows_command_changes_on_non_elevated_apps) {
  fixture_t f;
  for (const auto &flag : {nlohmann::json(false), nlohmann::json("false"), nlohmann::json("0"), nlohmann::json(nullptr)}) {
    f.tree["apps"][1]["elevated"] = flag;
    const auto r = f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "Game"}, {"cmd", "new.exe"}, {"working_dir", "C:\\New"}}}});
    EXPECT_TRUE(r["ok"].get<bool>()) << flag.dump() << " " << r.dump();
  }
}

TEST(ControlApps, save_rejects_a_new_app_named_desktop) {
  fixture_t f;
  for (const auto &name : {"Desktop", "desktop", "  DESKTOP  "}) {
    const auto r = f.call("apps.save", {{"app", {{"name", name}, {"cmd", "x.exe"}}}});
    EXPECT_EQ(fixture_t::code(r), "invalid_args") << name;
    EXPECT_EQ(r["error"].value("message", std::string {}), "That name is reserved.");
    // Renaming another app to Desktop would clash with the Desktop launch mode too.
    EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", name}}}})), "invalid_args") << name;
  }
  EXPECT_TRUE(f.stored.empty());
  // An existing "Desktop" app keeps its name, and "Desktop 2" is an ordinary name.
  EXPECT_TRUE(f.call("apps.save", {{"app", {{"uuid", "d-1"}, {"name", "Desktop"}}}})["ok"].get<bool>());
  EXPECT_TRUE(f.call("apps.save", {{"app", {{"name", "Desktop 2"}}}})["ok"].get<bool>());
}

TEST(ControlApps, store_errors_map_to_codes) {
  fixture_t f;
  f.store_throws = "invalid";
  EXPECT_EQ(fixture_t::code(f.call("apps.save", {{"app", {{"uuid", "g-1"}, {"name", "x"}}}})), "invalid_args");
  f.store_throws = "runtime";
  EXPECT_EQ(fixture_t::code(f.call("apps.delete", {{"uuid", "g-1"}})), "write_failed");
  EXPECT_TRUE(f.events.empty());
}

TEST(ControlApps, delete_and_reorder) {
  fixture_t f;
  EXPECT_EQ(fixture_t::code(f.call("apps.delete", {{"uuid", "gone"}})), "not_found");
  EXPECT_EQ(fixture_t::code(f.call("apps.delete")), "invalid_args");
  ASSERT_TRUE(f.call("apps.delete", {{"uuid", "d-1"}})["ok"].get<bool>());
  EXPECT_FALSE(f.tree.contains("removed-system-apps"));

  EXPECT_EQ(fixture_t::code(f.call("apps.reorder", {{"uuids", "x"}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.reorder", {{"uuids", nlohmann::json::array({1})}})), "invalid_args");
  ASSERT_TRUE(f.call("apps.reorder", {{"uuids", nlohmann::json::array({"o-1", INPUT})}})["ok"].get<bool>());
  EXPECT_EQ(uuids_of(f.tree), (std::vector<std::string> {"o-1", INPUT, "g-1", MONITOR}));
}

TEST(ControlApps, set_cover_rejects_non_image) {
  fixture_t f;
  const auto r = f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode("GIF89a-not-allowed")}});
  EXPECT_EQ(fixture_t::code(r), "invalid_image");
  EXPECT_EQ(fixture_t::code(f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", ""}})), "invalid_image");
  EXPECT_EQ(fixture_t::code(f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", "not base64!"}})), "invalid_args");
  EXPECT_EQ(fixture_t::code(f.call("apps.set_cover", {{"uuid", "g-1"}})), "invalid_args");
  EXPECT_TRUE(f.cover_writes.empty());
  EXPECT_TRUE(f.stored.empty());
  EXPECT_TRUE(f.events.empty());
}

TEST(ControlApps, set_cover_rejects_over_2mib) {
  fixture_t f;
  auto big = PNG_BYTES + std::string(control::MAX_COVER_UPLOAD_BYTES - PNG_BYTES.size() + 1, 'x');
  const auto r = f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode(big)}});
  EXPECT_EQ(fixture_t::code(r), "too_large");
  EXPECT_TRUE(f.cover_writes.empty());

  big.pop_back();  // exactly 2 MiB is accepted
  const auto ok = f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode(big)}});
  EXPECT_TRUE(ok["ok"].get<bool>()) << fixture_t::code(ok);
}

TEST(ControlApps, set_cover_writes_and_records_image_path) {
  fixture_t f;
  ASSERT_TRUE(f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}})["ok"].get<bool>());
  ASSERT_TRUE(f.call("apps.set_cover", {{"uuid", "o-1"}, {"png_or_jpeg_base64", control::base64_encode(JPEG_BYTES)}})["ok"].get<bool>());
  ASSERT_EQ(f.cover_writes.size(), 2u);
  EXPECT_EQ(f.cover_writes[0].uuid, "g-1");
  EXPECT_EQ(f.cover_writes[0].bytes, PNG_BYTES);
  EXPECT_EQ(f.cover_writes[0].ext, "png");
  EXPECT_EQ(f.cover_writes[1].ext, "jpg");
  EXPECT_EQ(f.tree["apps"][1]["image-path"], "C:/covers/app_g-1.png");
  EXPECT_EQ(f.tree["apps"][1]["prep-cmd"], sample_tree()["apps"][1]["prep-cmd"]);

  EXPECT_EQ(fixture_t::code(f.call("apps.set_cover", {{"uuid", "gone"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}})), "not_found");
  // The uuid becomes part of a file name: only uuid characters are accepted.
  EXPECT_EQ(fixture_t::code(f.call("apps.set_cover", {{"uuid", "..\\x"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}})), "invalid_args");
  EXPECT_EQ(f.cover_writes.size(), 2u);
  EXPECT_EQ(f.cover_commits, (std::vector<std::string> {"C:/covers/staged_1.png", "C:/covers/staged_2.png"}));
  EXPECT_TRUE(f.cover_discards.empty());
}

TEST(ControlApps, set_cover_converts_outside_the_apps_lock) {
  fixture_t f;
  std::atomic<bool> lock_was_free {false};
  f.while_staging = [&] {
    // Another thread (the client launch path) must be able to take the apps lock meanwhile.
    std::thread other([&] {
      if (f.mutex.try_lock()) {
        lock_was_free = true;
        f.mutex.unlock();
      }
    });
    other.join();
  };
  ASSERT_TRUE(f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}})["ok"].get<bool>());
  EXPECT_TRUE(lock_was_free);
}

TEST(ControlApps, set_cover_discards_staged_file_when_app_vanished) {
  fixture_t f;
  // The app is deleted while its cover is being converted.
  f.while_staging = [&] { f.tree["apps"].erase(1); };
  const auto r = f.call("apps.set_cover", {{"uuid", "g-1"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}});
  EXPECT_EQ(fixture_t::code(r), "not_found");
  EXPECT_EQ(f.cover_discards, (std::vector<std::string> {"C:/covers/staged_1.png"}));
  EXPECT_TRUE(f.cover_commits.empty());
  EXPECT_TRUE(f.stored.empty());
  EXPECT_EQ(f.apps_changed(), 0);
}

TEST(ControlApps, get_cover) {
  fixture_t f;
  EXPECT_EQ(f.call("apps.get_cover", {{"uuid", "g-1"}})["result"], (nlohmann::json {{"png_base64", ""}}));  // no image-path
  f.cover_bytes = PNG_BYTES;
  EXPECT_EQ(f.call("apps.get_cover", {{"uuid", "d-1"}})["result"]["png_base64"], control::base64_encode(PNG_BYTES));
  f.cover_bytes.reset();
  EXPECT_EQ(f.call("apps.get_cover", {{"uuid", "d-1"}})["result"]["png_base64"], "");
  f.cover_bytes = std::string(control::MAX_COVER_REPLY_BYTES + 1, 'x');
  EXPECT_EQ(fixture_t::code(f.call("apps.get_cover", {{"uuid", "d-1"}})), "too_large");
  EXPECT_EQ(fixture_t::code(f.call("apps.get_cover", {{"uuid", "gone"}})), "not_found");
  EXPECT_EQ(fixture_t::code(f.call("apps.get_cover")), "invalid_args");
  EXPECT_LT(control::base64_encode(std::string(control::MAX_COVER_REPLY_BYTES, 'x')).size() + 100, control::MAX_LINE_BYTES);
}

TEST(ControlApps, mutations_publish_apps_changed) {
  fixture_t f;
  f.call("apps.list");
  f.call("apps.get_cover", {{"uuid", "g-1"}});
  EXPECT_EQ(f.apps_changed(), 0);
  ASSERT_TRUE(f.call("apps.save", {{"app", {{"name", "N"}}}})["ok"].get<bool>());
  EXPECT_EQ(f.apps_changed(), 1);
  ASSERT_TRUE(f.call("apps.reorder", {{"uuids", nlohmann::json::array({"new-1"})}})["ok"].get<bool>());
  EXPECT_EQ(f.apps_changed(), 2);
  ASSERT_TRUE(f.call("apps.set_cover", {{"uuid", "new-1"}, {"png_or_jpeg_base64", control::base64_encode(PNG_BYTES)}})["ok"].get<bool>());
  EXPECT_EQ(f.apps_changed(), 3);
  ASSERT_TRUE(f.call("apps.delete", {{"uuid", "new-1"}})["ok"].get<bool>());
  EXPECT_EQ(f.apps_changed(), 4);
  EXPECT_EQ(f.stored.size(), 4u);
  EXPECT_EQ(f.events.size(), 4u);
}

// ---- apps.sync (the desktop app's game library) ----

namespace {
  nlohmann::json lib_entry(const std::string &key, const std::string &name, const std::string &undo = "revert.exe") {
    return {{"key", key}, {"name", name}, {"cmd", "launch.exe --key " + key}, {"working_dir", "C:/Launch"}, {"undo", undo}};
  }

  const nlohmann::json *find_by_key(const nlohmann::json &tree, const std::string &key) {
    for (const auto &app : tree["apps"]) {
      if (app.value(apps_store::LIBRARY_KEY_FIELD, std::string {}) == key) {
        return &app;
      }
    }
    return nullptr;
  }
}  // namespace

TEST(ControlApps, sync_library_adds_updates_and_removes_only_managed_apps) {
  int n = 0;
  auto first = apps_store::sync_library(sample_tree(), nlohmann::json::array({lib_entry("steam:1", "One"), lib_entry("xbox:Two", "Two")}), [&n] {
    return "lib-" + std::to_string(++n);
  });
  EXPECT_EQ(first.added, 2);
  EXPECT_EQ(first.updated, 0);
  EXPECT_EQ(first.removed, 0);
  ASSERT_EQ(first.file_tree["apps"].size(), 7u);
  EXPECT_EQ(first.uuids["steam:1"], "lib-1");
  EXPECT_EQ(first.uuids["xbox:Two"], "lib-2");

  const auto &one = *find_by_key(first.file_tree, "steam:1");
  EXPECT_EQ(one["name"], "One");
  EXPECT_EQ(one["cmd"], "launch.exe --key steam:1");
  EXPECT_EQ(one["working-dir"], "C:/Launch");
  EXPECT_EQ(one["auto-detach"], false);
  EXPECT_EQ(one["wait-all"], false);
  EXPECT_EQ(one["exit-timeout"], apps_store::LIBRARY_EXIT_TIMEOUT_SECS);
  ASSERT_EQ(one["prep-cmd"].size(), 1u);
  EXPECT_EQ(one["prep-cmd"][0]["undo"], "revert.exe");
  EXPECT_EQ(one["prep-cmd"][0]["do"], "");
  EXPECT_EQ(one["prep-cmd"][0]["elevated"], false);

  // The user put a cover on One and moved it first; the next sync keeps both, renames it,
  // drops Two and adds Three.
  auto tree = first.file_tree;
  for (auto &app : tree["apps"]) {
    if (app.value(apps_store::LIBRARY_KEY_FIELD, std::string {}) == "steam:1") {
      app["image-path"] = "C:/covers/one.png";
    }
  }
  tree = apps_store::reorder(std::move(tree), {"lib-1"});
  auto second = apps_store::sync_library(std::move(tree), nlohmann::json::array({lib_entry("steam:1", "One renamed", ""), lib_entry("epic:3", "Three")}), [&n] {
    return "lib-" + std::to_string(++n);
  });
  EXPECT_EQ(second.added, 1);
  EXPECT_EQ(second.updated, 1);
  EXPECT_EQ(second.removed, 1);
  const auto &apps = second.file_tree["apps"];
  ASSERT_EQ(apps.size(), 7u);
  EXPECT_EQ(apps[0]["uuid"], "lib-1");
  EXPECT_EQ(apps[0]["name"], "One renamed");
  EXPECT_EQ(apps[0]["image-path"], "C:/covers/one.png");
  EXPECT_FALSE(apps[0].contains("prep-cmd"));  // empty undo: no prep command
  EXPECT_EQ(find_by_key(second.file_tree, "xbox:Two"), nullptr);
  EXPECT_EQ(apps.back()["uuid"], "lib-3");
  EXPECT_EQ(second.uuids.size(), 2u);

  // The hand-made apps are exactly as they were.
  for (const auto &uuid : {"d-1", "g-1", "o-1"}) {
    const auto before = apps_store::find_index(sample_tree(), uuid);
    const auto after = apps_store::find_index(second.file_tree, uuid);
    ASSERT_TRUE(before && after);
    EXPECT_EQ(sample_tree()["apps"][*before], second.file_tree["apps"][*after]);
  }
  EXPECT_EQ(second.file_tree["env"], sample_tree()["env"]);
}

TEST(ControlApps, sync_library_with_no_entries_removes_every_managed_app) {
  auto tree = sample_tree();
  tree["apps"].push_back({{"uuid", "m-1"}, {"name", "Managed"}, {apps_store::LIBRARY_KEY_FIELD, "steam:9"}});
  const auto r = apps_store::sync_library(tree, nlohmann::json::array(), [] {
    return std::string("unused");
  });
  EXPECT_EQ(r.removed, 1);
  EXPECT_EQ(r.file_tree["apps"], sample_tree()["apps"]);
}

TEST(ControlApps, sync_command_reports_uuids_and_publishes_once) {
  fixture_t f;
  const auto r = f.call("apps.sync", {{"entries", nlohmann::json::array({lib_entry("steam:1", "  One  "), lib_entry("gog:2", "Two")})}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["added"], 2);
  EXPECT_EQ(r["result"]["uuids"]["steam:1"], "new-1");
  EXPECT_EQ(f.apps_changed(), 1);
  ASSERT_EQ(f.stored.size(), 1u);
  EXPECT_EQ((*find_by_key(f.tree, "steam:1"))["name"], "One");

  const auto list = f.call("apps.list");
  int managed = 0;
  for (const auto &app : list["result"]["apps"]) {
    managed += !app["library_key"].get<std::string>().empty();
  }
  EXPECT_EQ(managed, 2);
}

TEST(ControlApps, sync_command_validates_entries) {
  fixture_t f;
  const auto bad = [&f](nlohmann::json entries) {
    return fixture_t::code(f.call("apps.sync", {{"entries", std::move(entries)}}));
  };
  EXPECT_EQ(fixture_t::code(f.call("apps.sync")), "invalid_args");
  EXPECT_EQ(bad("x"), "invalid_args");
  EXPECT_EQ(bad(nlohmann::json::array({1})), "invalid_args");
  for (const auto &key : {"", "nocolon", ":id", "steam:", "steam:a\nb"}) {
    EXPECT_EQ(bad(nlohmann::json::array({lib_entry(key, "Game")})), "invalid_args") << key;
  }
  EXPECT_EQ(bad(nlohmann::json::array({lib_entry("steam:" + std::string(300, '1'), "Game")})), "invalid_args");
  EXPECT_EQ(bad(nlohmann::json::array({lib_entry("steam:1", "A"), lib_entry("steam:1", "B")})), "invalid_args");
  EXPECT_EQ(bad(nlohmann::json::array({lib_entry("steam:1", "")})), "invalid_args");
  EXPECT_EQ(bad(nlohmann::json::array({lib_entry("steam:1", std::string(101, 'x'))})), "invalid_args");
  EXPECT_EQ(bad(nlohmann::json::array({lib_entry("steam:1", "Desktop")})), "invalid_args");
  auto no_cmd = lib_entry("steam:1", "Game");
  no_cmd["cmd"] = "";
  EXPECT_EQ(bad(nlohmann::json::array({no_cmd})), "invalid_args");
  auto multiline = lib_entry("steam:1", "Game");
  multiline["undo"] = "a\nb";
  EXPECT_EQ(bad(nlohmann::json::array({multiline})), "invalid_args");
  EXPECT_TRUE(f.stored.empty());
  EXPECT_EQ(f.apps_changed(), 0);
}

TEST(ControlApps, sync_command_refuses_to_repoint_an_elevated_managed_app) {
  fixture_t f;
  f.tree["apps"].push_back({{"uuid", "m-1"}, {"name", "Managed"}, {apps_store::LIBRARY_KEY_FIELD, "steam:9"}, {"elevated", true}});
  EXPECT_EQ(fixture_t::code(f.call("apps.sync", {{"entries", nlohmann::json::array({lib_entry("steam:9", "Managed")})}})), "invalid_args");
  EXPECT_TRUE(f.stored.empty());
}
