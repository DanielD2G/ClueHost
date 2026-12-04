/**
 * @file src/control/control_settings.h
 * @brief settings.* and devices.* commands for the local control channel.
 */
// macros
#pragma once

// standard includes
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <unordered_map>

// lib includes
#include <nlohmann/json.hpp>

// local includes
#include "control_protocol.h"

namespace control {
  /// Mirrors config_store::apply_result.
  struct config_apply_t {
    bool applied_now = false;
    bool deferred = false;
    bool restart_required = false;
  };

  /**
   * @brief Functions the settings commands call into the host through. Faked in tests.
   */
  struct settings_backend_t {
    /// The schema JSON. May throw (missing or malformed file): the command reports
    /// `schema_unavailable` and asks again on the next call. Asked once after a success.
    std::function<nlohmann::json()> schema_document;
    /// The config file as `config::parse_config` reads it.
    std::function<std::unordered_map<std::string, std::string>()> file_values;
    /// Writes the patch (nullopt removes the key) and applies it. Wraps config_store::patch.
    std::function<config_apply_t(const std::map<std::string, std::optional<std::string>> &)> apply;
    std::function<nlohmann::json()> displays;  ///< [{id, name, active}]
    std::function<nlohmann::json()> adapters;  ///< [{id, name}]; id is the adapter_name value
    std::function<nlohmann::json()> audio_sinks;  ///< [{id, name}]; id is the audio_sink value
  };

  /**
   * @brief Register settings.schema, settings.get, settings.set, devices.displays and
   *        devices.audio_sinks on the dispatcher.
   */
  void
  register_settings_commands(dispatcher_t &d, settings_backend_t backend);

  /**
   * @brief Build the backend wired to the real host (defined in control_host_backend.cpp, app only).
   */
  settings_backend_t
  make_real_settings_backend();
}  // namespace control
