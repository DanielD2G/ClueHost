/**
 * @file src/apps_store_json.cpp
 * @brief Pure apps.json transforms for the control channel (no host dependencies).
 */
// standard includes
#include <stdexcept>
#include <utility>

// local includes
#include "apps_store.h"

namespace apps_store {
  namespace {
    std::string string_field(const nlohmann::json &app, const char *key) {
      const auto it = app.find(key);
      return it != app.end() && it->is_string() ? it->get<std::string>() : std::string {};
    }

    nlohmann::json &apps_array(nlohmann::json &file_tree) {
      if (!file_tree.is_object()) {
        file_tree = nlohmann::json::object();
      }
      auto &apps = file_tree["apps"];
      if (!apps.is_array()) {
        apps = nlohmann::json::array();
      }
      return apps;
    }
  }  // namespace

  std::optional<std::string> system_key(const nlohmann::json &app) {
    if (!app.is_object()) {
      return std::nullopt;
    }
    const auto uuid = string_field(app, "uuid");
    if (uuid == REMOTE_INPUT_UUID) {
      return "input";
    }
    if (uuid == REMOTE_MONITOR_UUID) {
      return "monitor";
    }
    if (string_field(app, "name") == "Desktop") {
      return "desktop";
    }
    return std::nullopt;
  }

  nlohmann::json drop_invalid_uuids(nlohmann::json file_tree) {
    if (!file_tree.is_object()) {
      return file_tree;
    }
    const auto apps = file_tree.find("apps");
    if (apps == file_tree.end() || !apps->is_array()) {
      return file_tree;
    }
    for (auto &app : *apps) {
      if (!app.is_object()) {
        continue;
      }
      const auto it = app.find("uuid");
      if (it != app.end() && (!it->is_string() || it->get_ref<const std::string &>().empty())) {
        app.erase(it);
      }
    }
    return file_tree;
  }

  std::optional<std::size_t> find_index(const nlohmann::json &file_tree, std::string_view uuid) {
    if (uuid.empty() || !file_tree.is_object()) {
      return std::nullopt;
    }
    const auto apps = file_tree.find("apps");
    if (apps == file_tree.end() || !apps->is_array()) {
      return std::nullopt;
    }
    for (std::size_t i = 0; i < apps->size(); ++i) {
      const auto &app = (*apps)[i];
      if (app.is_object() && string_field(app, "uuid") == uuid) {
        return i;
      }
    }
    return std::nullopt;
  }

  nlohmann::json summarize(const nlohmann::json &file_tree) {
    nlohmann::json out = nlohmann::json::array();
    const auto apps = file_tree.is_object() ? file_tree.find("apps") : file_tree.end();
    if (file_tree.is_object() && apps != file_tree.end() && apps->is_array()) {
      for (const auto &app : *apps) {
        if (!app.is_object()) {
          continue;
        }
        out.push_back({
          {"uuid", string_field(app, "uuid")},
          {"name", string_field(app, "name")},
          {"cmd", string_field(app, "cmd")},
          {"working_dir", string_field(app, "working-dir")},
          {"has_cover", !string_field(app, "image-path").empty()},
          {"system", system_key(app).has_value()},
        });
      }
    }
    return nlohmann::json {{"apps", std::move(out)}};
  }

  nlohmann::json upsert(nlohmann::json file_tree, const nlohmann::json &edit, const std::string &new_uuid) {
    auto &apps = apps_array(file_tree);
    const auto uuid = string_field(edit, "uuid");

    nlohmann::json *app;
    if (uuid.empty()) {
      apps.push_back({{"uuid", new_uuid}});
      app = &apps.back();
    } else {
      const auto index = find_index(file_tree, uuid);
      if (!index) {
        throw std::out_of_range("no app with uuid " + uuid);
      }
      app = &apps[*index];
    }

    // The remote-session apps keep their fixed names (confighttp forces them too).
    if (edit.contains("name") && uuid != REMOTE_INPUT_UUID && uuid != REMOTE_MONITOR_UUID) {
      (*app)["name"] = edit["name"];
    }
    if (edit.contains("cmd")) {
      (*app)["cmd"] = edit["cmd"];
    }
    if (edit.contains("working_dir")) {
      (*app)["working-dir"] = edit["working_dir"];
    }
    return file_tree;
  }

  nlohmann::json remove(nlohmann::json file_tree, const std::string &uuid) {
    auto &apps = apps_array(file_tree);
    const auto index = find_index(file_tree, uuid);
    if (!index) {
      return file_tree;
    }
    if (const auto key = system_key(apps[*index])) {
      auto &removed = file_tree["removed-system-apps"];
      if (!removed.is_object()) {
        removed = nlohmann::json::object();
      }
      removed[*key] = apps[*index];
    }
    apps.erase(apps.begin() + static_cast<std::ptrdiff_t>(*index));
    return file_tree;
  }

  nlohmann::json reorder(nlohmann::json file_tree, const std::vector<std::string> &uuids) {
    auto &apps = apps_array(file_tree);
    nlohmann::json ordered = nlohmann::json::array();
    std::vector<bool> moved(apps.size(), false);
    for (const auto &uuid : uuids) {
      if (uuid.empty()) {
        continue;
      }
      for (std::size_t i = 0; i < apps.size(); ++i) {
        if (!moved[i] && apps[i].is_object() && string_field(apps[i], "uuid") == uuid) {
          ordered.push_back(std::move(apps[i]));
          moved[i] = true;
          break;
        }
      }
    }
    for (std::size_t i = 0; i < apps.size(); ++i) {
      if (!moved[i]) {
        ordered.push_back(std::move(apps[i]));
      }
    }
    apps = std::move(ordered);
    return file_tree;
  }
}  // namespace apps_store
