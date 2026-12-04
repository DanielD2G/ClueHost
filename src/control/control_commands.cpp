/**
 * @file src/control/control_commands.cpp
 * @brief Host, pairing and client commands for the local control channel.
 */
// standard includes
#include <algorithm>
#include <cctype>
#include <memory>
#include <mutex>
#include <utility>

// local includes
#include "control_commands.h"

namespace control {
  namespace {
    constexpr std::size_t MAX_NAME_BYTES = 64;

    std::mutex sink_mutex;
    std::function<void(std::string)> sink;

    std::string
    required_string(const nlohmann::json &args, const char *key) {
      auto it = args.find(key);
      if (it == args.end() || !it->is_string()) {
        throw command_error("invalid_args", std::string("missing or invalid '") + key + "'");
      }
      return it->get<std::string>();
    }

    std::string
    required_name(const nlohmann::json &args) {
      auto name = required_string(args, "name");
      if (name.empty() || name.size() > MAX_NAME_BYTES) {
        throw command_error("invalid_args", "name must be 1 to 64 bytes");
      }
      return name;
    }
  }  // namespace

  void
  set_event_sink(std::function<void(std::string line)> new_sink) {
    std::lock_guard lock {sink_mutex};
    sink = std::move(new_sink);
  }

  void
  publish_event(std::string_view name, const nlohmann::json &data) {
    std::function<void(std::string)> copy;
    {
      std::lock_guard lock {sink_mutex};
      copy = sink;
    }
    if (copy) {
      copy(event_line(name, data));
    }
  }

  void
  register_host_commands(dispatcher_t &d, host_backend_t backend) {
    auto b = std::make_shared<host_backend_t>(std::move(backend));

    d.add("host.hello", [b](const nlohmann::json &) {
      return nlohmann::json {
        {"protocol", PROTOCOL_VERSION},
        {"version", b->version()},
        {"host_name", b->host_name()},
      };
    });

    d.add("host.status", [b](const nlohmann::json &) {
      return nlohmann::json {
        {"streaming", b->streaming()},
        {"pairing_pending", b->has_pending_pairing()},
      };
    });

    d.add("host.restart", [b](const nlohmann::json &) {
      b->restart();
      return nlohmann::json::object();
    });

    d.add("pairing.pending", [b](const nlohmann::json &) {
      return nlohmann::json {{"pending", b->has_pending_pairing()}};
    });

    d.add("pairing.submit_pin", [b](const nlohmann::json &args) {
      auto pin = required_string(args, "pin");
      if (pin.size() != 4 || !std::all_of(pin.begin(), pin.end(), [](unsigned char c) { return std::isdigit(c) != 0; })) {
        throw command_error("invalid_args", "pin must be 4 digits");
      }
      auto name = required_name(args);
      if (!b->has_pending_pairing()) {
        throw command_error("no_pending_pairing", "no pairing request is waiting for a PIN");
      }
      if (!b->submit_pin(std::move(pin), std::move(name))) {
        throw command_error("pin_rejected", "the PIN was rejected");
      }
      publish_event("clients.changed");
      return nlohmann::json::object();
    });

    d.add("clients.list", [b](const nlohmann::json &) {
      nlohmann::json out = nlohmann::json::array();
      const auto all = b->list_clients();
      if (all.is_array()) {
        for (const auto &c : all) {
          out.push_back({
            {"uuid", c.value("uuid", std::string {})},
            {"name", c.value("name", std::string {})},
            {"connected", c.value("connected", false)},
          });
        }
      }
      return nlohmann::json {{"clients", std::move(out)}};
    });

    d.add("clients.unpair", [b](const nlohmann::json &args) {
      auto uuid = required_string(args, "uuid");
      if (!b->unpair(std::move(uuid))) {
        throw command_error("not_found", "client not found");
      }
      publish_event("clients.changed");
      return nlohmann::json::object();
    });

    d.add("clients.unpair_all", [b](const nlohmann::json &) {
      if (!b->unpair_all()) {
        throw command_error("failed", "could not unpair all clients");
      }
      publish_event("clients.changed");
      return nlohmann::json::object();
    });

    d.add("clients.rename", [b](const nlohmann::json &args) {
      auto uuid = required_string(args, "uuid");
      auto name = required_name(args);
      if (!b->rename(std::move(uuid), std::move(name))) {
        throw command_error("not_found", "client not found");
      }
      publish_event("clients.changed");
      return nlohmann::json::object();
    });
  }
}  // namespace control
