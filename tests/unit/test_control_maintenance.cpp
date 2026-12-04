/**
 * @file tests/unit/test_control_maintenance.cpp
 * @brief Tests for the log reader and the logs.read / maintenance.status control commands.
 */
#include "src/control/control_maintenance.h"
#include "src/control/log_reader.h"

#include <filesystem>
#include <fstream>
#include <gtest/gtest.h>
#include <sstream>
#include <string>
#include <vector>

namespace {
  control::log_chunk read(const std::string &content, std::optional<std::uint64_t> offset, const std::string &client_id,
                          std::size_t initial = 256 << 10, std::size_t max = 512 << 10, const std::string &id = "a.log") {
    std::istringstream in(content);
    return control::read_log_chunk(in, content.size(), id, offset, client_id, initial, max);
  }

  std::vector<std::string> texts(const control::log_chunk &c) {
    std::vector<std::string> out;
    for (const auto &l : c.lines) {
      out.push_back(l.value("text", std::string {}));
    }
    return out;
  }

  std::string line(const std::string &level, const std::string &msg) {
    return "[2026-12-03 01:18:08.883]: " + level + ": " + msg + "\n";
  }

  struct fixture_t {
    control::dispatcher_t d;
    int vdd_status = 0;
    int vdd_selection = 1;
    control::warp_status_t warp;
    control::vigem_status_t vigem;
    std::filesystem::path log_path;
    std::uint64_t generation = 0;
    std::vector<std::uint64_t> generation_reads;  // when set, consumed one per read instead of `generation`
    std::string instance;  // log_instance(); empty keeps the "<name>#<generation>" ids below

    fixture_t() {
      control::maintenance_backend_t b;
      b.version = [] { return std::string {"1.2.3"}; };
      b.vdd = [this] { return control::vdd_status_t {vdd_status, vdd_selection}; };
      b.warp = [this] { return warp; };
      b.vigem = [this] { return vigem; };
      b.log_file = [this] { return log_path; };
      b.log_generation = [this] {
        if (generation_reads.empty()) {
          return generation;
        }
        const auto g = generation_reads.front();
        generation_reads.erase(generation_reads.begin());
        return g;
      };
      b.log_instance = [this] { return instance; };
      control::register_maintenance_commands(d, b);
    }

    nlohmann::json call(const std::string &cmd, nlohmann::json args = nlohmann::json::object()) {
      nlohmann::json req {{"id", 1}, {"cmd", cmd}, {"args", std::move(args)}};
      return nlohmann::json::parse(d.handle_line(req.dump()));
    }
  };
}  // namespace

// ---- read_log_chunk ----

TEST(LogReader, initial_read_returns_tail_whole_lines) {
  std::string content;
  for (int i = 0; i < 100; ++i) {
    content += line("Info", "line " + std::to_string(i));
  }
  content += "[2026-12-03 01:18:08.883]: Info: partial";  // still being written
  const auto c = read(content, std::nullopt, "", 200);
  EXPECT_TRUE(c.reset);
  EXPECT_EQ(c.file_id, "a.log");
  ASSERT_FALSE(c.lines.empty());
  // Only whole lines from the tail: the first one starts at a line boundary, the partial is left.
  const auto t = texts(c);
  EXPECT_EQ(t.back(), "[2026-12-03 01:18:08.883] line 99");
  EXPECT_EQ(t.front().rfind("[2026-12-03 01:18:08.883] line ", 0), 0u);
  EXPECT_LE(t.size(), 4u);
  EXPECT_EQ(c.next_offset, content.size() - std::string("[2026-12-03 01:18:08.883]: Info: partial").size());
}

TEST(LogReader, initial_read_of_small_file_returns_everything) {
  const auto content = line("Info", "a") + line("Warning", "b");
  const auto c = read(content, std::nullopt, "");
  EXPECT_TRUE(c.reset);
  EXPECT_EQ(c.lines.size(), 2u);
  EXPECT_EQ(c.next_offset, content.size());
}

TEST(LogReader, incremental_read_from_offset) {
  const auto first = line("Info", "a");
  const auto content = first + line("Info", "b") + line("Error", "c");
  const auto c = read(content, first.size(), "a.log");
  EXPECT_FALSE(c.reset);
  EXPECT_EQ(texts(c), (std::vector<std::string> {"[2026-12-03 01:18:08.883] b", "[2026-12-03 01:18:08.883] c"}));
  EXPECT_EQ(c.next_offset, content.size());

  // Nothing new: no lines, same offset.
  const auto again = read(content, content.size(), "a.log");
  EXPECT_FALSE(again.reset);
  EXPECT_TRUE(again.lines.empty());
  EXPECT_EQ(again.next_offset, content.size());
}

TEST(LogReader, shrunk_or_new_file_resets) {
  const auto content = line("Info", "a") + line("Info", "b");
  // The file shrank below the client's offset.
  const auto shrunk = read(content, content.size() + 100, "a.log");
  EXPECT_TRUE(shrunk.reset);
  EXPECT_EQ(shrunk.lines.size(), 2u);
  EXPECT_EQ(shrunk.next_offset, content.size());

  // A new session file: the client's offset belongs to another file.
  const auto renamed = read(content, 5, "old.log");
  EXPECT_TRUE(renamed.reset);
  EXPECT_EQ(renamed.lines.size(), 2u);
  EXPECT_EQ(renamed.file_id, "a.log");
}

TEST(LogReader, parses_levels_and_continuations) {
  const auto content = line("Debug", "d") + line("Warning", "w") + "====== ADAPTER =====\r\n" +
                       "Device Name : GPU\n" + line("Error", "e") + line("Fatal", "f") + line("Verbose", "v") +
                       line("Info", "i") + "\n";
  const auto c = read(content, std::nullopt, "");
  ASSERT_EQ(c.lines.size(), 8u);  // the empty line is dropped
  EXPECT_EQ(c.lines[0], (nlohmann::json {{"level", "debug"}, {"text", "[2026-12-03 01:18:08.883] d"}}));
  EXPECT_EQ(c.lines[1]["level"], "warning");
  EXPECT_EQ(c.lines[2], (nlohmann::json {{"level", "warning"}, {"text", "====== ADAPTER ====="}}));
  EXPECT_EQ(c.lines[3], (nlohmann::json {{"level", "warning"}, {"text", "Device Name : GPU"}}));
  EXPECT_EQ(c.lines[4]["level"], "error");
  EXPECT_EQ(c.lines[5]["level"], "fatal");
  EXPECT_EQ(c.lines[6]["level"], "verbose");
  EXPECT_EQ(c.lines[7]["level"], "info");

  // A continuation with no entry before it reads as info.
  const auto orphan = read("loose text\n", std::nullopt, "");
  ASSERT_EQ(orphan.lines.size(), 1u);
  EXPECT_EQ(orphan.lines[0]["level"], "info");
  EXPECT_EQ(orphan.lines[0]["text"], "loose text");
}

TEST(LogReader, continuation_at_chunk_start_keeps_previous_level) {
  const auto first = line("Info", "i") + line("Error", "adapter:");
  const auto content = first + "Device Name : GPU\n" + line("Info", "after");
  const auto c = read(content, first.size(), "a.log");
  ASSERT_EQ(c.lines.size(), 2u);
  EXPECT_EQ(c.lines[0], (nlohmann::json {{"level", "error"}, {"text", "Device Name : GPU"}}));
  EXPECT_EQ(c.lines[1]["level"], "info");

  // Further back than the lookback window: falls back to info.
  const auto far = line("Error", "e") + std::string(5000, 'x') + "\n";
  const auto content2 = far + "tail\n";
  const auto c2 = read(content2, far.size(), "a.log");
  ASSERT_EQ(c2.lines.size(), 1u);
  EXPECT_EQ(c2.lines[0]["level"], "info");
}

TEST(LogReader, strips_bom) {
  const auto content = "\xEF\xBB\xBF" + line("Info", "first");
  const auto c = read(content, std::nullopt, "");
  ASSERT_EQ(c.lines.size(), 1u);
  EXPECT_EQ(c.lines[0]["level"], "info");
  EXPECT_EQ(c.lines[0]["text"], "[2026-12-03 01:18:08.883] first");

  const auto from_zero = read(content, 0, "a.log");
  ASSERT_EQ(from_zero.lines.size(), 1u);
  EXPECT_EQ(from_zero.lines[0]["text"], "[2026-12-03 01:18:08.883] first");
}

TEST(LogReader, caps_at_max_bytes_on_line_boundary) {
  std::string content;
  for (int i = 0; i < 50; ++i) {
    content += line("Info", "line " + std::to_string(i));
  }
  const auto one = line("Info", "line 0").size();
  // From the start, a budget of 3.5 lines returns 3 whole lines.
  const auto c = read(content, 0, "a.log", 256 << 10, one * 3 + one / 2);
  EXPECT_FALSE(c.reset);
  EXPECT_EQ(c.lines.size(), 3u);
  EXPECT_EQ(c.next_offset, one * 3);
  // The next read carries on where it stopped.
  const auto next = read(content, c.next_offset, "a.log", 256 << 10, one * 3 + one / 2);
  EXPECT_EQ(texts(next).front(), "[2026-12-03 01:18:08.883] line 3");

  // A single line longer than the budget is still consumed, so the reader never stalls.
  const std::string huge = std::string(100, 'x') + "\n" + line("Info", "after");
  const auto h = read(huge, 0, "a.log", 256 << 10, 40);
  ASSERT_EQ(h.lines.size(), 1u);
  EXPECT_EQ(h.lines[0]["text"], std::string(40, 'x'));
  EXPECT_EQ(h.next_offset, 40u);
}

TEST(LogReader, caps_reply_size_for_many_short_lines) {
  // 512 KiB of one-character lines would serialize far past the pipe's line limit.
  std::string content;
  for (int i = 0; i < 400000; ++i) {
    content += "x\n";
  }
  const auto c = read(content, 0, "a.log");
  nlohmann::json reply {{"lines", c.lines}};
  EXPECT_LT(reply.dump().size(), control::MAX_LOG_REPLY_BYTES + 1024);
  EXPECT_EQ(c.next_offset, c.lines.size() * 2);
}

// ---- commands ----

TEST(ControlMaintenance, status_maps_vdd_codes) {
  fixture_t f;
  const std::vector<std::pair<int, std::string>> cases {
    {0, "ready"}, {-1, "failed"}, {-2, "version_incompatible"}, {-3, "watchdog_failed"}, {1, "unknown"}, {7, "unknown"}};
  for (const auto &[code, name] : cases) {
    f.vdd_status = code;
    const auto r = f.call("maintenance.status");
    ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
    EXPECT_EQ(r["result"]["vdd"]["status"], name) << code;
  }
  const auto r = f.call("maintenance.status");
  EXPECT_EQ(r["result"]["version"], "1.2.3");
  EXPECT_EQ(r["result"]["vdd"]["selection"], "vibeshine");
  f.vdd_selection = 2;
  EXPECT_EQ(f.call("maintenance.status")["result"]["vdd"]["selection"], "sudovda");
  f.vdd_selection = 0;
  EXPECT_EQ(f.call("maintenance.status")["result"]["vdd"]["selection"], "unknown");
}

TEST(ControlMaintenance, status_includes_warp_problem) {
  fixture_t f;
  auto r = f.call("maintenance.status")["result"];
  EXPECT_TRUE(r["warp"]["problem"].is_null());
  EXPECT_FALSE(r["warp"]["software_rendering"].get<bool>());

  f.warp = {true, true, 512, std::string {"Restart the host PC."}};
  f.vigem = {false, "", true};
  r = f.call("maintenance.status")["result"];
  EXPECT_TRUE(r["warp"]["driver_host_found"].get<bool>());
  EXPECT_TRUE(r["warp"]["software_rendering"].get<bool>());
  EXPECT_EQ(r["warp"]["handle_count"], 512);
  EXPECT_EQ(r["warp"]["problem"], "Restart the host PC.");
  EXPECT_EQ(r["vigem"], (nlohmann::json {{"installed", false}, {"version", ""}, {"required", true}}));
}

TEST(ControlMaintenance, logs_read_reads_the_host_log) {
  fixture_t f;
  const auto dir = std::filesystem::temp_directory_path() / "cluehost_test_logs";
  std::filesystem::create_directories(dir);
  f.log_path = dir / "sunshine-1.log";
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    out << "\xEF\xBB\xBF" << line("Info", "a") << line("Error", "b");
  }
  auto r = f.call("logs.read");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["file_id"], "sunshine-1.log#0");
  EXPECT_TRUE(r["result"]["reset"].get<bool>());
  EXPECT_EQ(r["result"]["lines"].size(), 2u);
  const auto offset = r["result"]["next_offset"].get<std::uint64_t>();

  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::app);
    out << line("Warning", "c");
  }
  r = f.call("logs.read", {{"offset", offset}, {"file_id", "sunshine-1.log#0"}});
  EXPECT_FALSE(r["result"]["reset"].get<bool>());
  ASSERT_EQ(r["result"]["lines"].size(), 1u);
  EXPECT_EQ(r["result"]["lines"][0]["level"], "warning");

  EXPECT_EQ(f.call("logs.read", {{"offset", -1}})["error"]["code"], "invalid_args");
  EXPECT_EQ(f.call("logs.read", {{"offset", "x"}})["error"]["code"], "invalid_args");
  EXPECT_EQ(f.call("logs.read", {{"file_id", 3}})["error"]["code"], "invalid_args");
  std::filesystem::remove_all(dir);
}

TEST(ControlMaintenance, logs_read_resets_when_the_log_rotates) {
  fixture_t f;
  const auto dir = std::filesystem::temp_directory_path() / "cluehost_test_logs_rotate";
  std::filesystem::create_directories(dir);
  f.log_path = dir / "sunshine-1.log";
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    out << line("Info", "a") << line("Info", "b");
  }
  auto r = f.call("logs.read")["result"];
  const auto offset = r["next_offset"].get<std::uint64_t>();
  const auto file_id = r["file_id"].get<std::string>();

  // Rotation: same name, reopened truncated, and it grows past the client's offset before the next poll.
  f.generation = 2;
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    for (int i = 0; i < 10; ++i) {
      out << line("Warning", "new " + std::to_string(i));
    }
  }
  r = f.call("logs.read", {{"offset", offset}, {"file_id", file_id}})["result"];
  EXPECT_TRUE(r["reset"].get<bool>());
  EXPECT_EQ(r["file_id"], "sunshine-1.log#2");
  ASSERT_EQ(r["lines"].size(), 10u);
  EXPECT_EQ(r["lines"][0]["text"], "[2026-12-03 01:18:08.883] new 0");
  std::filesystem::remove_all(dir);
}

TEST(ControlMaintenance, logs_read_resets_after_a_host_restart) {
  fixture_t f;
  const auto dir = std::filesystem::temp_directory_path() / "cluehost_test_logs_restart";
  std::filesystem::create_directories(dir);
  f.log_path = dir / "sunshine.log";  // single-file mode: the name survives a restart
  f.instance = "100.1000";
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    out << line("Info", "a") << line("Info", "b");
  }
  auto r = f.call("logs.read")["result"];
  const auto offset = r["next_offset"].get<std::uint64_t>();
  const auto file_id = r["file_id"].get<std::string>();
  EXPECT_EQ(file_id, "sunshine.log#100.1000-0");
  r = f.call("logs.read", {{"offset", offset}, {"file_id", file_id}})["result"];
  EXPECT_FALSE(r["reset"].get<bool>());

  // The host restarts: the generation is 0 again, the file is rewritten and has grown past
  // the offset by the next poll. Only the instance tells the files apart.
  f.instance = "200.2000";
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    for (int i = 0; i < 10; ++i) {
      out << line("Warning", "new " + std::to_string(i));
    }
  }
  r = f.call("logs.read", {{"offset", offset}, {"file_id", file_id}})["result"];
  EXPECT_TRUE(r["reset"].get<bool>());
  EXPECT_EQ(r["file_id"], "sunshine.log#200.2000-0");
  ASSERT_EQ(r["lines"].size(), 10u);
  EXPECT_EQ(r["lines"][0]["text"], "[2026-12-03 01:18:08.883] new 0");
  std::filesystem::remove_all(dir);
}

TEST(ControlMaintenance, logs_read_resets_when_the_log_rotates_while_opening) {
  fixture_t f;
  const auto dir = std::filesystem::temp_directory_path() / "cluehost_test_logs_race";
  std::filesystem::create_directories(dir);
  f.log_path = dir / "sunshine-1.log";
  std::string content;
  for (int i = 0; i < 10; ++i) {
    content += line("Info", std::to_string(i));
  }
  {
    std::ofstream out(f.log_path, std::ios::binary | std::ios::trunc);
    out << content;
  }
  const auto first = line("Info", "0").size();

  // A whole rotation lands between the two reads: same label as the client, but reset.
  f.generation_reads = {0, 2};
  auto r = f.call("logs.read", {{"offset", first}, {"file_id", "sunshine-1.log#0"}})["result"];
  EXPECT_TRUE(r["reset"].get<bool>());
  EXPECT_EQ(r["file_id"], "sunshine-1.log#0");  // the next poll sees #2 and resets again
  EXPECT_EQ(r["lines"].size(), 10u);
  EXPECT_EQ(r["next_offset"], content.size());

  // Read mid-rotation (odd, unchanged): reset with a label no stable generation matches.
  f.generation_reads = {1, 1};
  r = f.call("logs.read", {{"offset", first}, {"file_id", "sunshine-1.log#0"}})["result"];
  EXPECT_TRUE(r["reset"].get<bool>());
  EXPECT_EQ(r["file_id"], "sunshine-1.log#1");

  // Stable: the offset is honoured.
  f.generation = 2;
  r = f.call("logs.read", {{"offset", first}, {"file_id", "sunshine-1.log#2"}})["result"];
  EXPECT_FALSE(r["reset"].get<bool>());
  EXPECT_EQ(r["lines"].size(), 9u);
  std::filesystem::remove_all(dir);
}

TEST(ControlMaintenance, logs_read_keeps_the_client_offset_when_the_log_cannot_be_opened) {
  fixture_t f;
  f.log_path = std::filesystem::temp_directory_path() / "cluehost_test_logs_missing" / "sunshine-1.log";
  auto r = f.call("logs.read", {{"offset", 1234}, {"file_id", "sunshine-1.log#0"}});
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["next_offset"], 1234);
  EXPECT_EQ(r["result"]["file_id"], "sunshine-1.log#0");
  EXPECT_FALSE(r["result"]["reset"].get<bool>());
  EXPECT_EQ(r["result"]["lines"], nlohmann::json::array());

  r = f.call("logs.read");
  EXPECT_EQ(r["result"]["next_offset"], 0);
  EXPECT_EQ(r["result"]["file_id"], "sunshine-1.log#0");
  EXPECT_TRUE(r["result"]["reset"].get<bool>());
}

TEST(ControlMaintenance, logs_read_without_a_log_file_is_empty) {
  fixture_t f;
  const auto r = f.call("logs.read");
  ASSERT_TRUE(r["ok"].get<bool>()) << r.dump();
  EXPECT_EQ(r["result"]["lines"], nlohmann::json::array());
  EXPECT_EQ(r["result"]["next_offset"], 0);
  EXPECT_EQ(r["result"]["file_id"], "");
}
