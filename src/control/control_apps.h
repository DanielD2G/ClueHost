/**
 * @file src/control/control_apps.h
 * @brief apps.* commands for the local control channel.
 */
// macros
#pragma once

// standard includes
#include <cstddef>
#include <functional>
#include <mutex>
#include <optional>
#include <string>

// lib includes
#include <nlohmann/json.hpp>

// local includes
#include "control_protocol.h"

namespace control {
  /// Largest decoded cover apps.set_cover accepts.
  inline constexpr std::size_t MAX_COVER_UPLOAD_BYTES = 2u << 20;
  /// Largest PNG apps.get_cover returns: its base64 plus the envelope must fit in one line.
  inline constexpr std::size_t MAX_COVER_REPLY_BYTES = (MAX_LINE_BYTES - 4096) / 4 * 3;

  /**
   * @brief Functions the apps commands call into the host through. Faked in tests.
   */
  struct apps_backend_t {
    /// Locks apps.json for a read-modify-write (confighttp::apps_file_mutex()).
    std::function<std::unique_lock<std::recursive_mutex>()> lock;
    /// The apps.json tree (apps_store::load).
    std::function<nlohmann::json()> load;
    /// Writes the tree (apps_store::store). std::invalid_argument means the change was rejected.
    std::function<void(nlohmann::json file_tree)> store;
    std::function<std::string()> new_uuid;
    /// Converts the cover bytes to a staged PNG (host-named) and returns its path. Called without
    /// the apps lock, because the conversion is slow. May throw command_error.
    std::function<std::string(const std::string &uuid, const std::string &bytes, const std::string &ext)> stage_cover;
    /// Moves a staged cover into place for the app and returns the image-path to record. Called
    /// with the apps lock held. Consumes the staged file, also when it throws.
    std::function<std::string(const std::string &uuid, const std::string &staged)> commit_cover;
    /// Deletes a staged cover that won't be committed (the app vanished meanwhile).
    std::function<void(const std::string &staged)> discard_cover;
    /// The PNG bytes behind an image-path, or nullopt.
    std::function<std::optional<std::string>(const std::string &image_path)> read_cover;
    /// Called after an app was saved (optional).
    std::function<void(const std::string &uuid)> saved;
  };

  /**
   * @brief Register apps.list, apps.save, apps.delete, apps.reorder, apps.set_cover and
   *        apps.get_cover on the dispatcher.
   */
  void
  register_apps_commands(dispatcher_t &d, apps_backend_t backend);

  /**
   * @brief Build the backend wired to the real host (defined in control_host_backend.cpp, app only).
   */
  apps_backend_t
  make_real_apps_backend();

  /**
   * @brief Start `cluehost-optimize.exe revert-pending --all-users` from the host's directory,
   *        detached, if it is installed there (Windows, app only).
   * @details A game the library optimized for a stream gets its own settings back on the next
   *          host start even when the PC lost power mid-session. The helper only restores
   *          backups recorded in each user's journal, so running it on every start is safe.
   */
  void
  start_library_revert();

  /// Strict standard base64 (padding optional). nullopt on any other character.
  std::optional<std::string> base64_decode(std::string_view text);
  std::string base64_encode(std::string_view bytes);
}  // namespace control
