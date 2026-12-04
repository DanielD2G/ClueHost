/**
 * @file src/config_store.h
 * @brief Shared config merge and apply logic for the web UI and the control pipe.
 *
 * The pure part (`config_store_text.cpp`) merges a patch into `sunshine.conf`
 * text without losing comments, unknown keys or key order, and decides whether
 * a change applies now, waits for the stream to end, or needs a restart. The
 * host part (`config_store.cpp`) reads and writes the file and applies changes.
 */
#pragma once

#include <map>
#include <mutex>
#include <nlohmann/json_fwd.hpp>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>

namespace config_store {
  /// Key to new raw value; nullopt removes every line of the key.
  using patch_t = std::map<std::string, std::optional<std::string>>;

  /**
   * @brief Merge a patch into config file text.
   * @details Lines are matched with the same rules as `config::parse_config`
   *          (normalized key, `#` comments, multi-line `[...]` lists). The first
   *          occurrence of a key is the effective one, so that is the line that
   *          changes; later duplicates stay. Untouched lines are copied byte for
   *          byte. New keys are appended in sorted key order (patch_t is a
   *          std::map). CRLF files stay CRLF, and the result always ends with
   *          a newline.
   */
  std::string merge_config_text(std::string_view original, const patch_t &patch);

  struct apply_result {
    bool applied_now = false;
    bool deferred = false;
    bool restart_required = false;
  };

  inline const std::set<std::string> restart_required_keys {"port", "address_family", "upnp", "pkey", "cert"};

  /// RTX HDR keys that are pushed live into a running stream.
  bool is_rtx_hdr_live_key(std::string_view key);

  /// True when every key can be applied while a stream is running.
  bool can_hot_apply_during_session(const std::set<std::string> &keys);

  /// The keys as merge_config_text writes them (config::normalize_config_key), without the
  /// ones that normalize to nothing. Restart and hot-apply rules match these.
  std::set<std::string> normalized_keys(const patch_t &patch);

  /// Pure decision: restart wins, otherwise apply now when idle or hot-appliable, otherwise defer.
  apply_result decide_apply(const std::set<std::string> &changed, bool streaming);

  // ---- Host part (config_store.cpp) ----

  /// Serializes config file writes and Windows registry changes tied to them.
  std::mutex &write_mutex();

  bool has_active_stream_sessions();

  void normalize_adapter_config_pair(nlohmann::json &config_object);
  void normalize_adapter_config_patch(nlohmann::json &patch_object);

  /// Write the whole config file. Caller holds write_mutex().
  void persist_config(const std::string &contents, bool reconcile_vulkan_hdr_layer);

  /// parse_config(read_file(config file)).
  std::unordered_map<std::string, std::string> read_file_values();

  /// Decide with the live stream state, then apply now or mark a deferred reload.
  apply_result apply_changes(const std::set<std::string> &changed);

  /**
   * @brief PATCH semantics: null or empty string removes the key, a string is
   *        stored raw, anything else is stored as dump(). Normalizes the adapter
   *        pair, merges under write_mutex(), persists, then applies or defers.
   * @throws std::invalid_argument when the patch is not an object;
   *         std::runtime_error when the file cannot be written.
   */
  apply_result patch(const nlohmann::json &patch);
}  // namespace config_store
