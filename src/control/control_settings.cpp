/**
 * @file src/control/control_settings.cpp
 * @brief settings.* and devices.* commands for the local control channel.
 */
// standard includes
#include <memory>
#include <mutex>
#include <utility>

// local includes
#include "control_commands.h"
#include "control_settings.h"
#include "settings_schema.h"

namespace control {
  namespace {
    /// Parses the schema on first use and keeps it. A failure is not cached, so a schema file
    /// that is fixed (or reinstalled) is picked up on the next call.
    class schema_cache_t {
    public:
      explicit schema_cache_t(std::function<nlohmann::json()> load):
          load_(std::move(load)) {}

      std::shared_ptr<const settings_schema_t> get() {
        std::lock_guard lock {mutex_};
        if (!schema_) {
          try {
            schema_ = std::make_shared<const settings_schema_t>(settings_schema_t::parse(load_()));
          } catch (const std::exception &e) {
            throw command_error("schema_unavailable", std::string("the settings schema could not be loaded: ") + e.what());
          }
        }
        return schema_;
      }

    private:
      std::mutex mutex_;
      std::function<nlohmann::json()> load_;
      std::shared_ptr<const settings_schema_t> schema_;
    };

    nlohmann::json array_or_empty(const std::function<nlohmann::json()> &f) {
      auto v = f ? f() : nlohmann::json::array();
      return v.is_array() ? v : nlohmann::json::array();
    }
  }  // namespace

  void
  register_settings_commands(dispatcher_t &d, settings_backend_t backend) {
    auto b = std::make_shared<settings_backend_t>(std::move(backend));
    auto cache = std::make_shared<schema_cache_t>(b->schema_document);

    d.add("settings.schema", [cache](const nlohmann::json &) {
      return cache->get()->document();
    });

    d.add("settings.get", [b, cache](const nlohmann::json &) {
      const auto schema = cache->get();
      const auto file = b->file_values();
      nlohmann::json values = nlohmann::json::object();
      nlohmann::json in_file = nlohmann::json::array();
      for (const auto &[key, def] : schema->defaults()) {  // sorted by key
        if (auto it = file.find(key); it != file.end()) {
          values[key] = schema->normalize_read(key, it->second);
          in_file.push_back(key);
        } else {
          values[key] = def;
        }
      }
      return nlohmann::json {{"values", std::move(values)}, {"in_file", std::move(in_file)}};
    });

    d.add("settings.set", [b, cache](const nlohmann::json &args) {
      const auto schema = cache->get();
      auto values = args.find("values");
      if (values == args.end() || !values->is_object() || values->empty()) {
        throw command_error("invalid_args", "'values' must be a non-empty object");
      }

      // Check everything before writing anything.
      std::map<std::string, std::optional<std::string>> patch;
      for (auto it = values->begin(); it != values->end(); ++it) {
        if (!schema->has_key(it.key())) {
          throw command_error("invalid_args", "unknown setting: " + it.key());
        }
        if (it->is_null()) {
          patch.emplace(it.key(), std::nullopt);
        } else if (it->is_string()) {
          patch.emplace(it.key(), it->get<std::string>());
        } else {
          throw command_error("invalid_args", it.key() + ": the value must be a string or null");
        }
      }
      for (const auto &[key, value] : patch) {
        if (value) {
          if (auto error = schema->validate(key, *value)) {
            throw command_error("invalid_value", *error);
          }
        }
      }

      config_apply_t result;
      try {
        result = b->apply(patch);
      } catch (const command_error &) {
        throw;
      } catch (const std::exception &e) {
        throw command_error("write_failed", e.what());
      }

      nlohmann::json keys = nlohmann::json::array();
      for (const auto &[key, _] : patch) {
        keys.push_back(key);
      }
      publish_event("settings.changed", {{"keys", std::move(keys)}});
      return nlohmann::json {
        {"applied_now", result.applied_now},
        {"deferred", result.deferred},
        {"restart_required", result.restart_required},
      };
    });

    d.add("devices.displays", [b](const nlohmann::json &) {
      return nlohmann::json {
        {"displays", array_or_empty(b->displays)},
        {"adapters", array_or_empty(b->adapters)},
      };
    });

    d.add("devices.audio_sinks", [b](const nlohmann::json &) {
      return nlohmann::json {{"sinks", array_or_empty(b->audio_sinks)}};
    });
  }
}  // namespace control
