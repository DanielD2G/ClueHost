/**
 * @file tests/unit/test_control_commands.cpp
 * @brief Tests for the host and pairing control commands with a fake backend.
 */
#include "src/control/control_commands.h"

#include <gtest/gtest.h>
#include <string>
#include <vector>

namespace {
  struct fixture_t {
    control::dispatcher_t d;
    bool pending = true;
    bool pin_result = true;
    bool unpair_result = true;
    bool rename_result = true;
    int submit_calls = 0;
    std::string last_uuid;
    std::string last_name;
    nlohmann::json clients = nlohmann::json::array();
    std::vector<std::string> events;

    fixture_t() {
      control::host_backend_t b;
      b.version = [] { return std::string {"1.2.3"}; };
      b.host_name = [] { return std::string {"HostPC"}; };
      b.streaming = [] { return true; };
      b.has_pending_pairing = [this] { return pending; };
      b.submit_pin = [this](std::string, std::string name) {
        ++submit_calls;
        last_name = name;
        return pin_result;
      };
      b.list_clients = [this] { return clients; };
      b.unpair = [this](std::string uuid) {
        last_uuid = uuid;
        return unpair_result;
      };
      b.unpair_all = [] { return true; };
      b.rename = [this](std::string uuid, std::string name) {
        last_uuid = uuid;
        last_name = name;
        return rename_result;
      };
      b.restart = [] {};
      control::register_host_commands(d, b);
      control::set_event_sink([this](std::string line) { events.push_back(std::move(line)); });
    }

    ~fixture_t() {
      control::set_event_sink(nullptr);
    }

    nlohmann::json call(const std::string &cmd, nlohmann::json args = nlohmann::json::object()) {
      nlohmann::json req {{"id", 1}, {"cmd", cmd}, {"args", std::move(args)}};
      return nlohmann::json::parse(d.handle_line(req.dump()));
    }
  };
}  // namespace

TEST(ControlCommands, hello_reports_protocol_version) {
  fixture_t f;
  auto r = f.call("host.hello");
  EXPECT_TRUE(r["ok"].get<bool>());
  EXPECT_EQ(r["result"]["protocol"], 1);
  EXPECT_EQ(r["result"]["version"], "1.2.3");
  EXPECT_EQ(r["result"]["host_name"], "HostPC");
}

TEST(ControlCommands, status_and_pending_and_restart) {
  fixture_t f;
  auto r = f.call("host.status");
  EXPECT_TRUE(r["result"]["streaming"].get<bool>());
  EXPECT_TRUE(r["result"]["pairing_pending"].get<bool>());
  EXPECT_TRUE(f.call("pairing.pending")["result"]["pending"].get<bool>());
  EXPECT_TRUE(f.call("host.restart")["ok"].get<bool>());
}

TEST(ControlCommands, submit_pin_without_pending_is_error) {
  fixture_t f;
  f.pending = false;
  auto r = f.call("pairing.submit_pin", {{"pin", "1234"}, {"name", "Tablet"}});
  EXPECT_FALSE(r["ok"].get<bool>());
  EXPECT_EQ(r["error"]["code"], "no_pending_pairing");
  EXPECT_EQ(f.submit_calls, 0);
}

TEST(ControlCommands, submit_pin_rejects_non_four_digits) {
  fixture_t f;
  for (const char *pin : {"123", "12a4", "12345"}) {
    auto r = f.call("pairing.submit_pin", {{"pin", pin}, {"name", "Tablet"}});
    EXPECT_EQ(r["error"]["code"], "invalid_args") << pin;
  }
  EXPECT_EQ(f.call("pairing.submit_pin", {{"pin", "1234"}, {"name", ""}})["error"]["code"], "invalid_args");
  EXPECT_EQ(f.call("pairing.submit_pin", {{"pin", "1234"}})["error"]["code"], "invalid_args");
  EXPECT_EQ(f.submit_calls, 0);
}

TEST(ControlCommands, submit_pin_rejected_by_nvhttp) {
  fixture_t f;
  f.pin_result = false;
  auto r = f.call("pairing.submit_pin", {{"pin", "1234"}, {"name", "Tablet"}});
  EXPECT_EQ(r["error"]["code"], "pin_rejected");
  EXPECT_TRUE(f.events.empty());
}

TEST(ControlCommands, submit_pin_ok_publishes_clients_changed) {
  fixture_t f;
  auto r = f.call("pairing.submit_pin", {{"pin", "1234"}, {"name", "Tablet"}});
  EXPECT_TRUE(r["ok"].get<bool>());
  ASSERT_EQ(f.events.size(), 1u);
  auto ev = nlohmann::json::parse(f.events[0]);
  EXPECT_EQ(ev["event"], "clients.changed");
}

TEST(ControlCommands, list_clients_maps_fields) {
  fixture_t f;
  f.clients = nlohmann::json::array({{{"uuid", "u1"}, {"name", "A"}, {"connected", true}, {"perm", 5}, {"display_mode", "x"}}});
  auto r = f.call("clients.list");
  ASSERT_EQ(r["result"]["clients"].size(), 1u);
  auto c = r["result"]["clients"][0];
  EXPECT_EQ(c.size(), 3u);
  EXPECT_EQ(c["uuid"], "u1");
  EXPECT_EQ(c["name"], "A");
  EXPECT_TRUE(c["connected"].get<bool>());
}

TEST(ControlCommands, unpair_unknown_is_not_found) {
  fixture_t f;
  f.unpair_result = false;
  EXPECT_EQ(f.call("clients.unpair", {{"uuid", "zz"}})["error"]["code"], "not_found");
  EXPECT_EQ(f.call("clients.unpair", nlohmann::json::object())["error"]["code"], "invalid_args");
  EXPECT_TRUE(f.events.empty());
  f.unpair_result = true;
  EXPECT_TRUE(f.call("clients.unpair", {{"uuid", "u1"}})["ok"].get<bool>());
  EXPECT_EQ(f.events.size(), 1u);
}

TEST(ControlCommands, unpair_all_publishes) {
  fixture_t f;
  EXPECT_TRUE(f.call("clients.unpair_all")["ok"].get<bool>());
  EXPECT_EQ(f.events.size(), 1u);
}

TEST(ControlCommands, rename_validates_name) {
  fixture_t f;
  EXPECT_EQ(f.call("clients.rename", {{"uuid", "u1"}, {"name", ""}})["error"]["code"], "invalid_args");
  EXPECT_EQ(f.call("clients.rename", {{"uuid", "u1"}, {"name", std::string(65, 'a')}})["error"]["code"], "invalid_args");
  EXPECT_TRUE(f.call("clients.rename", {{"uuid", "u1"}, {"name", std::string(64, 'a')}})["ok"].get<bool>());
  f.rename_result = false;
  EXPECT_EQ(f.call("clients.rename", {{"uuid", "u1"}, {"name", "B"}})["error"]["code"], "not_found");
}

TEST(ControlCommands, publish_without_sink_is_noop) {
  control::set_event_sink(nullptr);
  control::publish_event("pairing.pin_required");
  SUCCEED();
}
