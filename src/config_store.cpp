/**
 * @file src/config_store.cpp
 * @brief Host side of the config store: file I/O, Vulkan HDR layer and apply.
 */
#include "config_store.h"

#include "config.h"
#include "file_handler.h"
#include "logging.h"
#include "rtsp.h"
#include "webrtc_stream.h"

#include <nlohmann/json.hpp>
#include <stdexcept>

#ifdef _WIN32
  #include "platform/windows/misc.h"
#endif

namespace config_store {
  std::mutex &write_mutex() {
    static std::mutex mutex;
    return mutex;
  }

  bool has_active_stream_sessions() {
    return rtsp_stream::session_count() > 0 || webrtc_stream::has_active_or_pending_sessions();
  }

  void normalize_adapter_config_pair(nlohmann::json &config_object) {
    if (!config_object.is_object()) {
      return;
    }

    const auto adapter_name = config_object.find("adapter_name");
    if (adapter_name == config_object.end() ||
        !adapter_name->is_string() ||
        adapter_name->get_ref<const std::string &>().empty()) {
      config_object.erase("adapter_pnp_id");
      return;
    }

    const auto adapter_pnp_id = config_object.find("adapter_pnp_id");
    if (adapter_pnp_id == config_object.end() ||
        !adapter_pnp_id->is_string() ||
        adapter_pnp_id->get_ref<const std::string &>().empty()) {
      config_object.erase("adapter_pnp_id");
    }
  }

  void normalize_adapter_config_patch(nlohmann::json &patch_object) {
    if (!patch_object.is_object()) {
      return;
    }

    const auto adapter_name = patch_object.find("adapter_name");
    if (adapter_name == patch_object.end()) {
      // A PnP identity cannot independently replace half of the pair.
      patch_object.erase("adapter_pnp_id");
      return;
    }

    const bool name_is_nonempty =
      adapter_name->is_string() &&
      !adapter_name->get_ref<const std::string &>().empty();
    const auto adapter_pnp_id = patch_object.find("adapter_pnp_id");
    const bool pnp_is_nonempty =
      adapter_pnp_id != patch_object.end() &&
      adapter_pnp_id->is_string() &&
      !adapter_pnp_id->get_ref<const std::string &>().empty();
    if (!name_is_nonempty || !pnp_is_nonempty) {
      // A name-only patch explicitly selects legacy matching and must clear
      // any persistent identity inherited from the existing file.
      patch_object["adapter_pnp_id"] = nullptr;
    }
  }

  void persist_config(const std::string &contents, [[maybe_unused]] bool reconcile_vulkan_hdr_layer) {
#ifdef _WIN32
    const bool should_register = reconcile_vulkan_hdr_layer && config::vulkan_hdr_layer_preference(contents);
    // Apply an opt-out before publishing it. On failure, the caller can retry
    // without a saved "off" setting that still permits the DLL to load.
    if (reconcile_vulkan_hdr_layer && !should_register && !platf::set_vulkan_hdr_layer_enabled(false)) {
      throw std::runtime_error("Couldn't turn off the Vulkan HDR layer in Windows. Make sure ClueHost runs as a service, then try again.");
    }
#endif
    if (file_handler::write_file(config::sunshine.config_file.c_str(), contents) != 0) {
      throw std::runtime_error("Couldn't write the config file. Make sure ClueHost runs as a service.");
    }
#ifdef _WIN32
    // Apply an opt-in only after it has been saved.
    if (should_register && !platf::set_vulkan_hdr_layer_enabled(true)) {
      BOOST_LOG(warning) << "The Vulkan HDR layer is enabled but its Windows registration could not be applied.";
    }
#endif
  }

  std::unordered_map<std::string, std::string> read_file_values() {
    return config::parse_config(file_handler::read_file(config::sunshine.config_file.c_str()));
  }

  apply_result apply_changes(const std::set<std::string> &changed) {
    const auto result = decide_apply(changed, has_active_stream_sessions());
    if (result.applied_now) {
      config::apply_config_now();
    } else if (result.deferred) {
      config::mark_deferred_reload();
    }
    return result;
  }

  apply_result patch(const nlohmann::json &patch_in) {
    if (!patch_in.is_object()) {
      throw std::invalid_argument("PATCH body must be a JSON object");
    }
    nlohmann::json patch_tree = patch_in;
    normalize_adapter_config_patch(patch_tree);

    patch_t text_patch;
    for (auto it = patch_tree.begin(); it != patch_tree.end(); ++it) {
      const std::string &key = it.key();
      const nlohmann::json &value = it.value();
      if (value.is_null() || (value.is_string() && value.get_ref<const std::string &>().empty())) {
        text_patch[key] = std::nullopt;
      } else if (value.is_string()) {
        text_patch[key] = value.get<std::string>();
      } else {
        text_patch[key] = value.dump();
      }
    }

    {
      const std::lock_guard lock {write_mutex()};
      const auto original = file_handler::read_file(config::sunshine.config_file.c_str());
      persist_config(merge_config_text(original, text_patch), patch_tree.contains("vulkan_hdr_layer"));
    }

    // Decide on the keys as they were written, so " port" still needs a restart.
    return apply_changes(normalized_keys(text_patch));
  }
}  // namespace config_store
