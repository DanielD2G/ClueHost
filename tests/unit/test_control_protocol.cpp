/**
 * @file tests/unit/test_control_protocol.cpp
 * @brief Tests for the local control channel dispatcher.
 */
#include "src/control/control_protocol.h"

#include <gtest/gtest.h>
#include <stdexcept>

namespace {
  nlohmann::json
  call(const control::dispatcher_t &d, std::string_view line) {
    return nlohmann::json::parse(d.handle_line(line));
  }
}  // namespace

TEST(ControlProtocol, dispatches_to_handler) {
  control::dispatcher_t d;
  d.add("echo", [](const nlohmann::json &a) { return nlohmann::json {{"v", a.at("v")}}; });
  auto r = call(d, R"({"id":7,"cmd":"echo","args":{"v":3}})");
  EXPECT_EQ(r["id"], 7);
  EXPECT_EQ(r["ok"], true);
  EXPECT_EQ(r["result"]["v"], 3);
}

TEST(ControlProtocol, missing_args_is_empty_object) {
  control::dispatcher_t d;
  nlohmann::json seen;
  d.add("echo0", [&](const nlohmann::json &a) {
    seen = a;
    return nlohmann::json::object();
  });
  auto r = call(d, R"({"id":1,"cmd":"echo0"})");
  EXPECT_EQ(r["ok"], true);
  EXPECT_TRUE(seen.is_object());
  EXPECT_TRUE(seen.empty());
}

TEST(ControlProtocol, malformed_json_returns_bad_json) {
  auto r = call(control::dispatcher_t {}, "{nope");
  EXPECT_TRUE(r["id"].is_null());
  EXPECT_EQ(r["ok"], false);
  EXPECT_EQ(r["error"]["code"], "bad_json");
}

TEST(ControlProtocol, missing_cmd_returns_bad_request) {
  auto r = call(control::dispatcher_t {}, R"({"id":2})");
  EXPECT_EQ(r["id"], 2);
  EXPECT_EQ(r["ok"], false);
  EXPECT_EQ(r["error"]["code"], "bad_request");
}

TEST(ControlProtocol, missing_id_returns_bad_request) {
  auto r = call(control::dispatcher_t {}, R"({"cmd":"x"})");
  EXPECT_TRUE(r["id"].is_null());
  EXPECT_EQ(r["error"]["code"], "bad_request");
}

TEST(ControlProtocol, non_object_args_returns_bad_request) {
  control::dispatcher_t d;
  d.add("x", [](const nlohmann::json &) { return nlohmann::json::object(); });
  auto r = call(d, R"({"id":4,"cmd":"x","args":[1]})");
  EXPECT_EQ(r["id"], 4);
  EXPECT_EQ(r["error"]["code"], "bad_request");
}

TEST(ControlProtocol, non_object_line_returns_bad_request) {
  auto r = call(control::dispatcher_t {}, "[1,2]");
  EXPECT_TRUE(r["id"].is_null());
  EXPECT_EQ(r["error"]["code"], "bad_request");
}

TEST(ControlProtocol, unknown_command) {
  auto r = call(control::dispatcher_t {}, R"({"id":3,"cmd":"x"})");
  EXPECT_EQ(r["id"], 3);
  EXPECT_EQ(r["ok"], false);
  EXPECT_EQ(r["error"]["code"], "unknown_command");
}

TEST(ControlProtocol, command_error_is_reported) {
  control::dispatcher_t d;
  d.add("boom", [](const nlohmann::json &) -> nlohmann::json { throw control::command_error("wrong", "msg"); });
  auto r = call(d, R"({"id":5,"cmd":"boom"})");
  EXPECT_EQ(r["ok"], false);
  EXPECT_EQ(r["error"]["code"], "wrong");
  EXPECT_EQ(r["error"]["message"], "msg");
}

TEST(ControlProtocol, other_exception_is_internal) {
  control::dispatcher_t d;
  d.add("boom", [](const nlohmann::json &) -> nlohmann::json { throw std::runtime_error("oops"); });
  auto r = call(d, R"({"id":6,"cmd":"boom"})");
  EXPECT_EQ(r["id"], 6);
  EXPECT_EQ(r["ok"], false);
  EXPECT_EQ(r["error"]["code"], "internal");
}

TEST(ControlProtocol, responses_end_with_newline_and_have_no_inner_newline) {
  control::dispatcher_t d;
  d.add("nl", [](const nlohmann::json &) { return nlohmann::json {{"s", "a\nb"}}; });
  for (auto line : {R"({"id":1,"cmd":"nl"})", "{nope", R"({"id":2,"cmd":"zz"})"}) {
    auto s = d.handle_line(line);
    ASSERT_FALSE(s.empty());
    EXPECT_EQ(s.back(), '\n');
    EXPECT_EQ(s.find('\n'), s.size() - 1);
  }
}

TEST(ControlProtocol, oversized_line_returns_bad_request) {
  std::string big(control::MAX_LINE_BYTES + 1, ' ');
  auto r = call(control::dispatcher_t {}, big);
  EXPECT_EQ(r["error"]["code"], "bad_request");
}

TEST(ControlProtocol, max_line_is_4_mib) {
  EXPECT_EQ(control::MAX_LINE_BYTES, std::size_t {4} << 20);
}

TEST(ControlProtocol, three_mib_line_round_trips) {
  // A 2 MiB cover is about 2.7 MiB in base64: the line limit must leave room for it.
  control::dispatcher_t d;
  d.add("echo", [](const nlohmann::json &a) { return nlohmann::json {{"size", a.at("data").get_ref<const std::string &>().size()}, {"data", a.at("data")}}; });
  const std::string payload(3 << 20, 'A');
  const auto line = nlohmann::json {{"id", 1}, {"cmd", "echo"}, {"args", {{"data", payload}}}}.dump();
  ASSERT_GT(line.size(), std::size_t {3} << 20);
  ASSERT_LT(line.size(), control::MAX_LINE_BYTES);
  auto r = call(d, line);
  ASSERT_EQ(r["ok"], true) << r.dump().substr(0, 200);
  EXPECT_EQ(r["result"]["size"], payload.size());
  EXPECT_EQ(r["result"]["data"], payload);
}

TEST(ControlProtocol, event_line_shape) {
  auto s = control::event_line("pairing.pin_required", nlohmann::json::object());
  EXPECT_EQ(s.back(), '\n');
  auto e = nlohmann::json::parse(s);
  EXPECT_EQ(e["event"], "pairing.pin_required");
  EXPECT_TRUE(e["data"].is_object());
  EXPECT_FALSE(e.contains("id"));
}
