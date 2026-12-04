/**
 * @file src/control/control_maintenance.h
 * @brief logs.read and maintenance.status commands for the local control channel.
 */
// macros
#pragma once

// standard includes
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <optional>
#include <string>

// local includes
#include "control_protocol.h"

namespace control {
  /// logs.read returns the whole lines of this many trailing bytes on its first read.
  inline constexpr std::size_t LOG_INITIAL_BYTES = 256u << 10;
  /// logs.read reads at most this many bytes per call.
  inline constexpr std::size_t LOG_MAX_BYTES = 512u << 10;

  /// The virtual display driver's state, as raw VDISPLAY enum values.
  struct vdd_status_t {
    int status = 1;  ///< VDISPLAY::DRIVER_STATUS (0 ok, -1 failed, -2 version, -3 watchdog, 1 unknown).
    int selection = 0;  ///< VDISPLAY::DRIVER_SELECTION (0 unknown, 1 vibeshine, 2 sudovda).
  };

  /// clue::vdd_health::query() plus its problem_message().
  struct warp_status_t {
    bool driver_host_found = false;
    bool software_rendering = false;
    unsigned long handle_count = 0;
    std::optional<std::string> problem;
  };

  struct vigem_status_t {
    bool installed = false;
    std::string version;
    bool required = false;
  };

  /**
   * @brief Functions the maintenance commands call into the host through. Faked in tests.
   */
  struct maintenance_backend_t {
    std::function<std::string()> version;
    std::function<vdd_status_t()> vdd;
    std::function<warp_status_t()> warp;
    std::function<vigem_status_t()> vigem;
    /// The host's own current log file (logging::current_log_file()); empty when there is none.
    std::function<std::filesystem::path()> log_file;
    /// logging::current_log_generation(): odd while the log rotates. logs.read reads it before
    /// and after opening the file; a change or an odd value means the instance is uncertain.
    std::function<std::uint64_t()> log_generation;
    /// A token unique to this host process (pid and start time). It goes into logs.read's
    /// file_id, so a restarted host never takes the offset a client kept from the old one
    /// (the generation starts over and the log file can keep its name).
    std::function<std::string()> log_instance;
  };

  /**
   * @brief Register logs.read and maintenance.status on the dispatcher.
   *
   * logs.read takes only {offset?, file_id?}: it always reads the host's own log, never a path
   * from the client.
   */
  void
  register_maintenance_commands(dispatcher_t &d, maintenance_backend_t backend);

  /**
   * @brief Build the backend wired to the real host (defined in control_host_backend.cpp, app only).
   */
  maintenance_backend_t
  make_real_maintenance_backend();
}  // namespace control
