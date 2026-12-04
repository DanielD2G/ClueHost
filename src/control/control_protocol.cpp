/**
 * @file src/control/control_protocol.cpp
 * @brief Line-delimited JSON protocol for the local control channel.
 */
// local includes
#include "control_protocol.h"

namespace control {
  namespace {
    std::string
    dump_line(const nlohmann::json &j) {
      // No indentation and replace invalid UTF-8, so the output is always a single valid line.
      auto s = j.dump(-1, ' ', false, nlohmann::json::error_handler_t::replace);
      s.push_back('\n');
      return s;
    }

    std::string
    error_line(const nlohmann::json &id, std::string_view code, std::string_view message) {
      return dump_line({
        {"id", id},
        {"ok", false},
        {"error", {{"code", code}, {"message", message}}},
      });
    }
  }  // namespace

  void
  dispatcher_t::add(std::string cmd, handler_t handler) {
    handlers_[std::move(cmd)] = std::move(handler);
  }

  std::string
  dispatcher_t::handle_line(std::string_view line) const {
    if (line.size() > MAX_LINE_BYTES) {
      return error_line(nullptr, "bad_request", "line too long");
    }

    auto req = nlohmann::json::parse(line, nullptr, false);
    if (req.is_discarded()) {
      return error_line(nullptr, "bad_json", "malformed JSON");
    }
    if (!req.is_object()) {
      return error_line(nullptr, "bad_request", "request must be an object");
    }

    // Echo the id back whenever it is usable, even if the rest of the request is not.
    nlohmann::json id = nullptr;
    if (auto it = req.find("id"); it != req.end() && it->is_number_integer()) {
      id = *it;
    }

    auto cmd = req.find("cmd");
    if (id.is_null() || cmd == req.end() || !cmd->is_string()) {
      return error_line(id, "bad_request", "request needs an integer id and a string cmd");
    }

    nlohmann::json args = nlohmann::json::object();
    if (auto it = req.find("args"); it != req.end()) {
      if (!it->is_object()) {
        return error_line(id, "bad_request", "args must be an object");
      }
      args = *it;
    }

    auto handler = handlers_.find(cmd->get<std::string>());
    if (handler == handlers_.end()) {
      return error_line(id, "unknown_command", "unknown command: " + cmd->get<std::string>());
    }

    try {
      auto result = handler->second(args);
      return dump_line({{"id", id}, {"ok", true}, {"result", std::move(result)}});
    }
    catch (const command_error &e) {
      return error_line(id, e.code, e.what());
    }
    catch (const std::exception &e) {
      return error_line(id, "internal", e.what());
    }
    catch (...) {
      return error_line(id, "internal", "unknown error");
    }
  }

  std::string
  event_line(std::string_view name, const nlohmann::json &data) {
    return dump_line({{"event", name}, {"data", data}});
  }
}  // namespace control
