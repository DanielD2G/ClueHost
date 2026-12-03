/**
 * @file src/control/control_protocol.h
 * @brief Line-delimited JSON protocol for the local control channel.
 */
// macros
#pragma once

// standard includes
#include <cstddef>
#include <functional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>

// lib includes
#include <nlohmann/json.hpp>

namespace control {
  constexpr int PROTOCOL_VERSION = 1;
  constexpr std::size_t MAX_LINE_BYTES = 4 << 20;  // room for a 2 MiB cover in base64

  /**
   * @brief Error a command handler throws to report a structured failure to the client.
   */
  struct command_error: std::runtime_error {
    std::string code;

    command_error(std::string code, std::string message):
        std::runtime_error(std::move(message)),
        code(std::move(code)) {}
  };

  /// Handles one command. Receives the request args (always an object) and may throw command_error.
  using handler_t = std::function<nlohmann::json(const nlohmann::json &args)>;

  /**
   * @brief Maps command names to handlers and turns request lines into response lines.
   */
  class dispatcher_t {
  public:
    void
    add(std::string cmd, handler_t handler);

    /**
     * @brief Handle one request line.
     * @return Exactly one response line, terminated by '\n'.
     */
    std::string
    handle_line(std::string_view line) const;

  private:
    std::unordered_map<std::string, handler_t> handlers_;
  };

  /**
   * @brief Build an event line (no id) terminated by '\n'.
   */
  std::string
  event_line(std::string_view name, const nlohmann::json &data);
}  // namespace control
