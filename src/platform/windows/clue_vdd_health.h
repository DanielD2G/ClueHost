/**
 * @file src/platform/windows/clue_vdd_health.h
 * @brief Clue: detect a virtual display driver that fell back to software rendering.
 *
 * The Sunshine virtual display driver runs in a WUDFHost.exe process. When it cannot create
 * its D3D11 device on the render adapter (seen as E_OUTOFMEMORY after a handle leak inside
 * that process), it falls back to WARP: every composed frame then goes through the CPU, one
 * core saturates and full-screen motion is captured at ~50 fps. Only a reboot recovers it.
 */
#pragma once

#include <optional>
#include <string>

namespace clue::vdd_health {
  /// Handle count above which the driver host is treated as leaking (a healthy one has ~300).
  constexpr unsigned long kLeakingHandleCount = 20000;

  struct status_t {
    bool driver_host_found = false;  ///< A WUDFHost.exe hosts sunshinevirtualdisplaydriver.dll.
    unsigned long handle_count = 0;  ///< Open handles of that process.
    bool software_rendering = false;  ///< D3D10Warp.dll is loaded in it.
  };

  /// Inspect the driver host process. Cheap enough to call every few seconds.
  status_t query();

  /// A user-facing message when the driver is (or is about to be) rendering in software.
  std::optional<std::string> problem_message(const status_t &status);
}  // namespace clue::vdd_health
