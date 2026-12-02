/**
 * @file src/control/control_commands.h
 * @brief Host, pairing and client commands for the local control channel.
 */
// macros
#pragma once

// standard includes
#include <functional>
#include <string>
#include <string_view>

// lib includes
#include <nlohmann/json.hpp>

// local includes
#include "control_protocol.h"

namespace control {
  /**
   * @brief Functions the commands call into the host through. Faked in tests.
   */
  struct host_backend_t {
    std::function<std::string()> version;
    std::function<std::string()> host_name;
    std::function<bool()> streaming;
    std::function<bool()> has_pending_pairing;
    std::function<bool(std::string pin, std::string name)> submit_pin;
    std::function<nlohmann::json()> list_clients;
    std::function<bool(std::string uuid)> unpair;
    std::function<bool()> unpair_all;
    std::function<bool(std::string uuid, std::string name)> rename;
    std::function<void()> restart;
  };

  /**
   * @brief Register host.*, pairing.* and clients.* commands on the dispatcher.
   */
  void
  register_host_commands(dispatcher_t &d, host_backend_t backend);

  /**
   * @brief Build the backend wired to the real host (defined in control_host_backend.cpp, app only).
   */
  host_backend_t
  make_real_host_backend();

  /**
   * @brief Set the destination of published events. Thread-safe; an empty function clears it.
   *
   * The sink must only enqueue the line and return: it must not block, do pipe I/O on the
   * caller's thread, or call back into nvhttp. publish_event is called from nvhttp's pair handler
   * while pairing_sessions_mutex is held.
   */
  void
  set_event_sink(std::function<void(std::string line)> sink);

  /**
   * @brief Publish an event line to the sink. No-op when no sink is set. Thread-safe.
   */
  void
  publish_event(std::string_view name, const nlohmann::json &data = nlohmann::json::object());
}  // namespace control
