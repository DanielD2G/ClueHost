/**
 * @file src/control/control_apps.cpp
 * @brief apps.* commands for the local control channel.
 */
// standard includes
#include <array>
#include <cctype>
#include <cstdint>
#include <memory>
#include <set>
#include <stdexcept>
#include <utility>

// local includes
#include "control_apps.h"
#include "control_commands.h"
#include "src/apps_store.h"

namespace control {
  namespace {
    constexpr std::size_t MAX_NAME_BYTES = 100;
    constexpr std::size_t MAX_COMMAND_BYTES = 32767;  // the Windows command-line limit
    constexpr std::size_t MAX_UUID_BYTES = 64;
    constexpr char BASE64_ALPHABET[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    bool has_control_chars(std::string_view s, bool allow_tab) {
      for (const unsigned char c : s) {
        if ((c < 0x20 && !(allow_tab && c == '\t')) || c == 0x7f) {
          return true;
        }
      }
      return false;
    }

    std::string trim(std::string_view s) {
      constexpr std::string_view ws = " \t\r\n";
      const auto first = s.find_first_not_of(ws);
      if (first == std::string_view::npos) {
        return {};
      }
      const auto last = s.find_last_not_of(ws);
      return std::string {s.substr(first, last - first + 1)};
    }

    std::string required_string(const nlohmann::json &args, const char *key) {
      const auto it = args.find(key);
      if (it == args.end() || !it->is_string()) {
        throw command_error("invalid_args", std::string("'") + key + "' must be a string");
      }
      return it->get<std::string>();
    }

    /// A uuid that is safe inside a file name: letters, digits, '-' and '_'.
    bool file_safe_uuid(std::string_view uuid) {
      if (uuid.empty() || uuid.size() > MAX_UUID_BYTES) {
        return false;
      }
      for (const unsigned char c : uuid) {
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '-' || c == '_')) {
          return false;
        }
      }
      return true;
    }

    /// The validated edit for upsert: {uuid?, name, cmd?, working_dir?}.
    nlohmann::json parse_edit(const nlohmann::json &args) {
      const auto app = args.find("app");
      if (app == args.end() || !app->is_object()) {
        throw command_error("invalid_args", "'app' must be an object");
      }
      nlohmann::json edit = nlohmann::json::object();

      if (const auto uuid = app->find("uuid"); uuid != app->end() && !uuid->is_null()) {
        if (!uuid->is_string()) {
          throw command_error("invalid_args", "'uuid' must be a string");
        }
        edit["uuid"] = *uuid;
      }

      const auto name = trim(required_string(*app, "name"));
      if (name.empty() || name.size() > MAX_NAME_BYTES) {
        throw command_error("invalid_args", "the name must be 1 to 100 bytes");
      }
      if (has_control_chars(name, false)) {
        throw command_error("invalid_args", "the name can't contain control characters");
      }
      edit["name"] = name;

      for (const auto &[wire, label] : {std::pair {"cmd", "command"}, std::pair {"working_dir", "working directory"}}) {
        const auto it = app->find(wire);
        if (it == app->end() || it->is_null()) {
          continue;
        }
        if (!it->is_string()) {
          throw command_error("invalid_args", std::string("'") + wire + "' must be a string");
        }
        const auto &value = it->get_ref<const std::string &>();
        if (value.size() > MAX_COMMAND_BYTES || has_control_chars(value, true)) {
          throw command_error("invalid_args", std::string("the ") + label + " must be one line of at most 32767 bytes");
        }
        edit[wire] = value;
      }
      return edit;
    }

    bool is_reserved_name(std::string_view name);

    constexpr std::size_t MAX_LIBRARY_KEY_BYTES = 200;
    constexpr std::size_t MAX_LIBRARY_ENTRIES = 5000;

    /// A library key: "source:id", printable, at most MAX_LIBRARY_KEY_BYTES.
    bool valid_library_key(std::string_view key) {
      const auto colon = key.find(':');
      return !key.empty() && key.size() <= MAX_LIBRARY_KEY_BYTES && colon != std::string_view::npos && colon > 0 &&
             colon + 1 < key.size() && !has_control_chars(key, false);
    }

    /// The validated entries of apps.sync: [{key, name, cmd, working_dir, undo}].
    nlohmann::json parse_sync_entries(const nlohmann::json &args) {
      const auto list = args.find("entries");
      if (list == args.end() || !list->is_array()) {
        throw command_error("invalid_args", "'entries' must be an array");
      }
      if (list->size() > MAX_LIBRARY_ENTRIES) {
        throw command_error("invalid_args", "too many entries");
      }
      nlohmann::json out = nlohmann::json::array();
      std::set<std::string> keys;
      for (const auto &item : *list) {
        if (!item.is_object()) {
          throw command_error("invalid_args", "each entry must be an object");
        }
        const auto key = required_string(item, "key");
        if (!valid_library_key(key)) {
          throw command_error("invalid_args", "an entry has an invalid key");
        }
        if (!keys.insert(key).second) {
          throw command_error("invalid_args", "duplicate key " + key);
        }
        const auto name = trim(required_string(item, "name"));
        if (name.empty() || name.size() > MAX_NAME_BYTES || has_control_chars(name, false)) {
          throw command_error("invalid_args", "the name must be 1 to 100 bytes");
        }
        if (is_reserved_name(name)) {
          throw command_error("invalid_args", "That name is reserved.");
        }
        nlohmann::json entry {{"key", key}, {"name", name}};
        for (const char *wire : {"cmd", "working_dir", "undo"}) {
          const auto it = item.find(wire);
          if (it == item.end() || it->is_null()) {
            entry[wire] = "";
            continue;
          }
          if (!it->is_string() || it->get_ref<const std::string &>().size() > MAX_COMMAND_BYTES ||
              has_control_chars(it->get_ref<const std::string &>(), true)) {
            throw command_error("invalid_args", std::string("'") + wire + "' must be one line of at most 32767 bytes");
          }
          entry[wire] = *it;
        }
        if (entry["cmd"].get_ref<const std::string &>().empty()) {
          throw command_error("invalid_args", "an entry has no command");
        }
        out.push_back(std::move(entry));
      }
      return out;
    }

    /// Truthy the way the launcher reads "elevated" (util::get_non_string_json_value<bool>),
    /// plus "enabled" and non-zero numbers, to err on the safe side.
    bool truthy_flag(const nlohmann::json &node, const char *key) {
      if (!node.is_object()) {
        return false;
      }
      const auto it = node.find(key);
      if (it == node.end()) {
        return false;
      }
      if (it->is_boolean()) {
        return it->get<bool>();
      }
      if (it->is_number()) {
        return it->get<double>() != 0;
      }
      if (it->is_string()) {
        std::string lowered;
        for (const unsigned char ch : it->get_ref<const std::string &>()) {
          lowered.push_back(static_cast<char>(std::tolower(ch)));
        }
        lowered = trim(lowered);
        return lowered == "true" || lowered == "1" || lowered == "yes" || lowered == "enabled";
      }
      return false;
    }

    /// True when launching the app runs something elevated: the app itself, or one of its own
    /// prep or state commands (those run in the app's working directory).
    bool runs_elevated(const nlohmann::json &app) {
      if (truthy_flag(app, "elevated")) {
        return true;
      }
      for (const char *list : {"prep-cmd", "state-cmd"}) {
        const auto it = app.find(list);
        if (it == app.end() || !it->is_array()) {
          continue;
        }
        for (const auto &entry : *it) {
          if (truthy_flag(entry, "elevated")) {
            return true;
          }
        }
      }
      return false;
    }

    std::string string_or_empty(const nlohmann::json &node, const char *key) {
      const auto it = node.find(key);
      return it != node.end() && it->is_string() ? it->get<std::string>() : std::string {};
    }

    bool is_reserved_name(std::string_view name) {
      constexpr std::string_view reserved = "desktop";
      const auto trimmed = trim(name);
      if (trimmed.size() != reserved.size()) {
        return false;
      }
      for (std::size_t i = 0; i < trimmed.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(trimmed[i])) != reserved[i]) {
          return false;
        }
      }
      return true;
    }

    /**
     * @brief Reject edits the pipe must not make. A local unprivileged process can reach the
     *        pipe, so it may not change what an elevated app runs (that would run its command
     *        elevated on the next launch), and may not name an app "Desktop" (that is the
     *        built-in Desktop launch mode).
     */
    void check_edit_allowed(const nlohmann::json &tree, const nlohmann::json &edit) {
      const auto uuid = string_or_empty(edit, "uuid");
      const nlohmann::json *existing = nullptr;
      if (!uuid.empty()) {
        if (const auto index = apps_store::find_index(tree, uuid)) {
          existing = &tree["apps"][*index];
        }
      }

      const auto name = string_or_empty(edit, "name");
      if (is_reserved_name(name) && (existing == nullptr || !is_reserved_name(string_or_empty(*existing, "name")))) {
        throw command_error("invalid_args", "That name is reserved.");
      }

      if (existing != nullptr && runs_elevated(*existing)) {
        for (const auto &[wire, stored] : {std::pair {"cmd", "cmd"}, std::pair {"working_dir", "working-dir"}}) {
          if (edit.contains(wire) && edit[wire].get<std::string>() != string_or_empty(*existing, stored)) {
            throw command_error("invalid_args", "Edit elevated apps in the web UI.");
          }
        }
      }
    }

    /// "png" / "jpg" from the magic bytes, or nullopt.
    std::optional<std::string> image_ext(std::string_view bytes) {
      static constexpr std::string_view png_sig {"\x89PNG\r\n\x1a\n", 8};
      static constexpr std::string_view jpeg_sig {"\xff\xd8\xff", 3};
      if (bytes.starts_with(png_sig)) {
        return "png";
      }
      if (bytes.starts_with(jpeg_sig)) {
        return "jpg";
      }
      return std::nullopt;
    }

    class apps_commands_t {
    public:
      explicit apps_commands_t(apps_backend_t backend):
          b_(std::move(backend)) {}

      std::unique_lock<std::recursive_mutex> lock() {
        return b_.lock ? b_.lock() : std::unique_lock {fallback_mutex_};
      }

      nlohmann::json load() {
        try {
          return b_.load();
        } catch (const command_error &) {
          throw;
        } catch (const std::exception &e) {
          throw command_error("read_failed", std::string("the apps file could not be read: ") + e.what());
        }
      }

      void store(nlohmann::json tree) {
        try {
          b_.store(std::move(tree));
        } catch (const command_error &) {
          throw;
        } catch (const std::invalid_argument &e) {
          throw command_error("invalid_args", e.what());
        } catch (const std::exception &e) {
          throw command_error("write_failed", e.what());
        }
      }

      /// load, require the uuid, and return its index.
      std::size_t require(const nlohmann::json &tree, const std::string &uuid) {
        const auto index = apps_store::find_index(tree, uuid);
        if (!index) {
          throw command_error("not_found", "no app with that uuid");
        }
        return *index;
      }

      apps_backend_t b_;

    private:
      std::recursive_mutex fallback_mutex_;
    };
  }  // namespace

  std::optional<std::string> base64_decode(std::string_view text) {
    std::array<int, 256> value {};
    value.fill(-1);
    for (int i = 0; i < 64; ++i) {
      value[static_cast<unsigned char>(BASE64_ALPHABET[i])] = i;
    }

    std::size_t data_len = text.size();
    while (data_len > 0 && text[data_len - 1] == '=') {
      --data_len;
    }
    const auto padding = text.size() - data_len;
    if (padding > 2 || (padding > 0 && text.size() % 4 != 0) || data_len % 4 == 1) {
      return std::nullopt;
    }

    std::string out;
    out.reserve(data_len / 4 * 3 + 2);
    std::uint32_t acc = 0;
    int bits = 0;
    for (std::size_t i = 0; i < data_len; ++i) {
      const int v = value[static_cast<unsigned char>(text[i])];
      if (v < 0) {
        return std::nullopt;
      }
      acc = (acc << 6) | static_cast<std::uint32_t>(v);
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        out.push_back(static_cast<char>((acc >> bits) & 0xff));
      }
    }
    return out;
  }

  std::string base64_encode(std::string_view bytes) {
    std::string out;
    out.reserve((bytes.size() + 2) / 3 * 4);
    std::size_t i = 0;
    for (; i + 3 <= bytes.size(); i += 3) {
      const auto n = (static_cast<std::uint32_t>(static_cast<unsigned char>(bytes[i])) << 16) |
                     (static_cast<std::uint32_t>(static_cast<unsigned char>(bytes[i + 1])) << 8) |
                     static_cast<std::uint32_t>(static_cast<unsigned char>(bytes[i + 2]));
      out.push_back(BASE64_ALPHABET[(n >> 18) & 63]);
      out.push_back(BASE64_ALPHABET[(n >> 12) & 63]);
      out.push_back(BASE64_ALPHABET[(n >> 6) & 63]);
      out.push_back(BASE64_ALPHABET[n & 63]);
    }
    const auto rest = bytes.size() - i;
    if (rest > 0) {
      std::uint32_t n = static_cast<std::uint32_t>(static_cast<unsigned char>(bytes[i])) << 16;
      if (rest == 2) {
        n |= static_cast<std::uint32_t>(static_cast<unsigned char>(bytes[i + 1])) << 8;
      }
      out.push_back(BASE64_ALPHABET[(n >> 18) & 63]);
      out.push_back(BASE64_ALPHABET[(n >> 12) & 63]);
      out.push_back(rest == 2 ? BASE64_ALPHABET[(n >> 6) & 63] : '=');
      out.push_back('=');
    }
    return out;
  }

  void
  register_apps_commands(dispatcher_t &d, apps_backend_t backend) {
    auto c = std::make_shared<apps_commands_t>(std::move(backend));

    d.add("apps.list", [c](const nlohmann::json &) {
      auto lock = c->lock();
      return apps_store::summarize(c->load());
    });

    d.add("apps.save", [c](const nlohmann::json &args) {
      const auto edit = parse_edit(args);
      std::string uuid;
      {
        auto lock = c->lock();
        auto tree = c->load();
        check_edit_allowed(tree, edit);
        const auto new_uuid = edit.value("uuid", std::string {}).empty() ? c->b_.new_uuid() : std::string {};
        try {
          tree = apps_store::upsert(std::move(tree), edit, new_uuid);
        } catch (const std::out_of_range &) {
          throw command_error("not_found", "no app with that uuid");
        }
        uuid = new_uuid.empty() ? edit["uuid"].get<std::string>() : new_uuid;
        c->store(std::move(tree));
      }
      if (c->b_.saved) {
        c->b_.saved(uuid);
      }
      publish_event("apps.changed");
      return nlohmann::json {{"uuid", uuid}};
    });

    d.add("apps.sync", [c](const nlohmann::json &args) {
      const auto entries = parse_sync_entries(args);
      apps_store::library_sync_t result;
      {
        auto lock = c->lock();
        auto tree = c->load();
        // Re-pointing an elevated app would run the new command elevated on the next launch.
        if (const auto apps = tree.find("apps"); apps != tree.end() && apps->is_array()) {
          for (const auto &app : *apps) {
            if (app.is_object() && !string_or_empty(app, apps_store::LIBRARY_KEY_FIELD).empty() && runs_elevated(app)) {
              throw command_error("invalid_args", "Edit elevated apps in the web UI.");
            }
          }
        }
        result = apps_store::sync_library(std::move(tree), entries, [&c] {
          return c->b_.new_uuid();
        });
        c->store(std::move(result.file_tree));
      }
      publish_event("apps.changed");
      return nlohmann::json {
        {"uuids", result.uuids},
        {"added", result.added},
        {"updated", result.updated},
        {"removed", result.removed},
      };
    });

    d.add("apps.delete", [c](const nlohmann::json &args) {
      const auto uuid = required_string(args, "uuid");
      {
        auto lock = c->lock();
        auto tree = c->load();
        c->require(tree, uuid);
        c->store(apps_store::remove(std::move(tree), uuid));
      }
      publish_event("apps.changed");
      return nlohmann::json::object();
    });

    d.add("apps.reorder", [c](const nlohmann::json &args) {
      const auto list = args.find("uuids");
      if (list == args.end() || !list->is_array()) {
        throw command_error("invalid_args", "'uuids' must be an array of strings");
      }
      std::vector<std::string> uuids;
      for (const auto &u : *list) {
        if (!u.is_string()) {
          throw command_error("invalid_args", "'uuids' must be an array of strings");
        }
        uuids.push_back(u.get<std::string>());
      }
      {
        auto lock = c->lock();
        c->store(apps_store::reorder(c->load(), uuids));
      }
      publish_event("apps.changed");
      return nlohmann::json::object();
    });

    d.add("apps.set_cover", [c](const nlohmann::json &args) {
      const auto uuid = required_string(args, "uuid");
      if (!file_safe_uuid(uuid)) {
        throw command_error("invalid_args", "'uuid' is not a valid app uuid");
      }
      const auto encoded = required_string(args, "png_or_jpeg_base64");
      if (encoded.size() > (MAX_COVER_UPLOAD_BYTES + 2) / 3 * 4) {
        throw command_error("too_large", "the cover is larger than 2 MiB");
      }
      const auto bytes = base64_decode(encoded);
      if (!bytes) {
        throw command_error("invalid_args", "'png_or_jpeg_base64' is not valid base64");
      }
      if (bytes->size() > MAX_COVER_UPLOAD_BYTES) {
        throw command_error("too_large", "the cover is larger than 2 MiB");
      }
      const auto ext = image_ext(*bytes);
      if (!ext) {
        throw command_error("invalid_image", "the cover must be a PNG or JPEG image");
      }
      {
        // Fail fast on an unknown uuid before the (slow) conversion.
        auto lock = c->lock();
        c->require(c->load(), uuid);
      }
      // Convert without the apps lock: the client launch path (nvhttp) takes the same lock.
      std::string staged;
      try {
        staged = c->b_.stage_cover(uuid, *bytes, *ext);
      } catch (const command_error &) {
        throw;
      } catch (const std::exception &e) {
        throw command_error("write_failed", e.what());
      }
      {
        auto lock = c->lock();
        nlohmann::json tree;
        std::optional<std::size_t> index;
        try {
          tree = c->load();
          index = apps_store::find_index(tree, uuid);
        } catch (...) {
          c->b_.discard_cover(staged);
          throw;
        }
        if (!index) {
          // The app was deleted while its cover was being converted.
          c->b_.discard_cover(staged);
          throw command_error("not_found", "no app with that uuid");
        }
        std::string image_path;
        try {
          image_path = c->b_.commit_cover(uuid, staged);
        } catch (const command_error &) {
          throw;
        } catch (const std::exception &e) {
          throw command_error("write_failed", e.what());
        }
        tree["apps"][*index]["image-path"] = image_path;
        c->store(std::move(tree));
      }
      publish_event("apps.changed");
      return nlohmann::json::object();
    });

    d.add("apps.get_cover", [c](const nlohmann::json &args) {
      const auto uuid = required_string(args, "uuid");
      std::string image_path;
      {
        auto lock = c->lock();
        const auto tree = c->load();
        const auto &app = tree["apps"][c->require(tree, uuid)];
        if (const auto it = app.find("image-path"); it != app.end() && it->is_string()) {
          image_path = it->get<std::string>();
        }
      }
      std::optional<std::string> png;
      if (!image_path.empty() && c->b_.read_cover) {
        png = c->b_.read_cover(image_path);
      }
      if (png && png->size() > MAX_COVER_REPLY_BYTES) {
        throw command_error("too_large", "the cover is too large to send");
      }
      return nlohmann::json {{"png_base64", png ? base64_encode(*png) : std::string {}}};
    });
  }
}  // namespace control
