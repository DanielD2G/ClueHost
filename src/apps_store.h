/**
 * @file src/apps_store.h
 * @brief apps.json operations for the local control channel.
 *
 * The pure transforms (apps_store_json.cpp) take and return the whole apps.json tree
 * (`{"apps": [...], "removed-system-apps": {...}}`) and never drop fields they don't know.
 * The host functions (apps_store.cpp, application target only) read and write the real file.
 */
#pragma once

// standard includes
#include <functional>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

// lib includes
#include <nlohmann/json.hpp>

namespace apps_store {
  /// Uuids of the synthetic Remote Monitor / Remote Input apps. Keep in step with the
  /// control_identity_t table in src/remote_session.cpp (monitor and input entries).
  inline constexpr std::string_view REMOTE_MONITOR_UUID = "9a1c5a25-58fe-40e0-b9aa-7d3f00000005";
  inline constexpr std::string_view REMOTE_INPUT_UUID = "9a1c5a25-58fe-40e0-b9aa-7d3f00000006";

  /// The key a deleted system app is kept under in "removed-system-apps" ("desktop", "input",
  /// "monitor"), or nullopt for an ordinary app. Same rule as confighttp's deleteApp.
  std::optional<std::string> system_key(const nlohmann::json &app);

  /// Removes "uuid" from apps whose uuid is not a non-empty string (null, a number, ""), so
  /// proc::migrate_apps generates a new one instead of throwing.
  nlohmann::json drop_invalid_uuids(nlohmann::json file_tree);

  /// Index of the app with this uuid in file_tree["apps"].
  std::optional<std::size_t> find_index(const nlohmann::json &file_tree, std::string_view uuid);

  /// {"apps":[{uuid,name,cmd,working_dir,has_cover,system,library_key}]}. has_cover = a
  /// non-empty image-path; library_key is "" for apps the game library doesn't manage.
  nlohmann::json summarize(const nlohmann::json &file_tree);

  /**
   * @brief Merge an edit ({uuid?, name, cmd?, working_dir?}) into the app with that uuid, or
   *        append a new app with new_uuid when the edit has no (or an empty) uuid.
   * @details Only name, cmd and working-dir are touched; every other field is kept. The name of
   *          Remote Input / Remote Monitor is fixed, so it is not overwritten.
   *          An edit whose uuid isn't in the file throws std::out_of_range.
   */
  nlohmann::json upsert(nlohmann::json file_tree, const nlohmann::json &edit, const std::string &new_uuid);

  /// Field that marks an app as managed by the desktop app's game library, holding its stable
  /// key ("steam:292030", "xbox:Microsoft.Limitless", …).
  inline constexpr const char *LIBRARY_KEY_FIELD = "library-key";
  /// Seconds the host waits for a library launcher to close its game when the session ends.
  inline constexpr int LIBRARY_EXIT_TIMEOUT_SECS = 30;

  /// What sync_library did.
  struct library_sync_t {
    nlohmann::json file_tree;
    /// {key: uuid} for every entry of the sync, so the caller can put covers on them.
    nlohmann::json uuids = nlohmann::json::object();
    int added = 0;
    int updated = 0;
    int removed = 0;
  };

  /**
   * @brief Reconcile the library-managed apps with `entries` ([{key, name, cmd, working_dir,
   *        undo}], already validated, keys unique).
   * @details A managed app whose key is listed gets the entry's name, cmd and working-dir, the
   *          launcher's fixed settings (auto-detach and wait-all off, exit-timeout
   *          LIBRARY_EXIT_TIMEOUT_SECS) and a single non-elevated prep-cmd whose undo is the
   *          entry's (none when it is empty); its uuid, cover, position and other fields stay.
   *          A managed app whose key is not listed is removed. New keys are appended with
   *          new_uuid(). Apps without a library key are never touched.
   */
  library_sync_t sync_library(nlohmann::json file_tree, const nlohmann::json &entries, const std::function<std::string()> &new_uuid);

  /// Remove the app with this uuid. A system app is recorded under removed-system-apps.
  nlohmann::json remove(nlohmann::json file_tree, const std::string &uuid);

  /// Put the listed uuids first, in that order. Unlisted apps keep their relative order at the end.
  nlohmann::json reorder(nlohmann::json file_tree, const std::vector<std::string> &uuids);

  // ---- host (apps_store.cpp) ----

  /// Read apps.json, filling missing uuids and the synthetic remote-session apps.
  /// Persists the file when that changed it. Call with confighttp::apps_file_mutex() held.
  nlohmann::json load();

  /// Validate and write apps.json without re-sorting it, then refresh the app list.
  /// Throws std::invalid_argument (rejected change) or std::runtime_error (write failed).
  void store(nlohmann::json file_tree);

  /// Convert a cover (PNG or JPEG bytes) for the app to a staged PNG and return the staged path.
  /// Takes no lock. Throws control::command_error (invalid_image / too_large) or std::runtime_error.
  std::string stage_cover(const std::string &uuid, const std::string &bytes, const std::string &ext, std::size_t max_png_bytes);

  /// Move a staged cover into place as the app's cover and return its image-path. The staged
  /// file is gone afterwards, also when this throws (std::runtime_error).
  std::string commit_cover(const std::string &uuid, const std::string &staged);

  /// Delete a staged cover.
  void discard_cover(const std::string &staged);

  /// The validated PNG an image-path points to, or nullopt when there is none.
  std::optional<std::string> read_cover(const std::string &image_path);
}  // namespace apps_store
