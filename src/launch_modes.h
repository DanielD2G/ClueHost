/**
 * @file src/launch_modes.h
 * @brief The two built-in launch modes that Clue offers above the app list.
 *
 * Desktop replaces the user's monitor with a single virtual screen. Second screen keeps the
 * user's monitor on and adds a virtual screen beside it. Mirror streams the user's monitor as it
 * is, with no virtual screen. All three are published in the app list
 * with fixed IDs, so the client finds them by ID and shows them as modes, not as app cards.
 */
#pragma once

#include "legacy_generated_app_identities.h"

#include <cstdint>
#include <string_view>

// Desktop keeps the UUID of the former built-in "Virtual Display" entry it replaces.
#define DESKTOP_MODE_UUID VIRTUAL_DISPLAY_UUID

namespace proc::launch_modes {
  enum class mode_e : std::uint8_t {
    none,  ///< A normal app: it always replaces the user's monitor.
    desktop,  ///< One screen that replaces the user's monitor.
    second_screen,  ///< A screen added next to the user's monitor, which stays on.
    mirror,  ///< The user's own monitor, streamed as it is; no virtual screen.
  };

  // Fixed wire IDs. Clue matches these numbers; configured apps never receive them.
  inline constexpr std::int32_t desktop_id = 2147483620;
  inline constexpr std::int32_t second_screen_id = 2147483621;
  inline constexpr std::int32_t mirror_id = 2147483622;

  inline mode_e from_uuid(const std::string_view uuid) {
    if (uuid == DESKTOP_MODE_UUID) return mode_e::desktop;
    if (uuid == SECOND_SCREEN_MODE_UUID) return mode_e::second_screen;
    if (uuid == MIRROR_MODE_UUID) return mode_e::mirror;
    return mode_e::none;
  }

  inline bool is_mode_uuid(const std::string_view uuid) {
    return from_uuid(uuid) != mode_e::none;
  }

  /** @brief Whether the mode streams a virtual screen (Desktop, Second screen) rather than the monitor. */
  inline bool uses_virtual_screen(const mode_e mode) {
    return mode == mode_e::desktop || mode == mode_e::second_screen;
  }

  /** @brief Whether a numeric app ID belongs to a launch mode, so no other app may take it. */
  inline bool is_mode_id(const std::int64_t id) {
    return id == desktop_id || id == second_screen_id || id == mirror_id;
  }
}  // namespace proc::launch_modes
