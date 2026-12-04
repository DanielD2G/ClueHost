/**
 * @file src/control/settings_schema.cpp
 * @brief The settings schema the native app renders its settings pages from. Pure: no I/O.
 */
// standard includes
#include <algorithm>
#include <charconv>
#include <stdexcept>

// local includes
#include "settings_schema.h"

namespace control {
  namespace {
    constexpr std::size_t MAX_TEXT_BYTES = 4096;

    [[noreturn]] void malformed(const std::string &what) {
      throw std::invalid_argument("settings schema: " + what);
    }

    const nlohmann::json &member(const nlohmann::json &obj, const char *name, const std::string &ctx) {
      auto it = obj.find(name);
      if (it == obj.end()) {
        malformed(ctx + " needs '" + name + "'");
      }
      return *it;
    }

    std::string string_member(const nlohmann::json &obj, const char *name, const std::string &ctx) {
      const auto &v = member(obj, name, ctx);
      if (!v.is_string()) {
        malformed(ctx + " needs a string '" + name + "'");
      }
      return v.get<std::string>();
    }

    const nlohmann::json &array_member(const nlohmann::json &obj, const char *name, const std::string &ctx) {
      const auto &v = member(obj, name, ctx);
      if (!v.is_array()) {
        malformed(ctx + " needs an array '" + name + "'");
      }
      return v;
    }

    std::optional<std::int64_t> optional_int(const nlohmann::json &obj, const char *name, const std::string &ctx) {
      auto it = obj.find(name);
      if (it == obj.end() || it->is_null()) {
        return std::nullopt;
      }
      if (!it->is_number_integer()) {
        malformed(ctx + " has a '" + name + "' that isn't an integer");
      }
      return it->get<std::int64_t>();
    }

    /// Only an optional minus and digits: no "+5", no "007", no spaces, no "-0".
    std::optional<std::int64_t> strict_int(std::string_view value) {
      if (value.empty()) {
        return std::nullopt;
      }
      const auto digits = value.front() == '-' ? value.substr(1) : value;
      if (digits.empty() || !std::all_of(digits.begin(), digits.end(), [](char c) { return c >= '0' && c <= '9'; })) {
        return std::nullopt;
      }
      if (digits.size() > 1 && digits.front() == '0') {
        return std::nullopt;
      }
      if (value == "-0") {
        return std::nullopt;
      }
      std::int64_t n = 0;
      const auto [end, ec] = std::from_chars(value.data(), value.data() + value.size(), n);
      if (ec != std::errc {} || end != value.data() + value.size()) {
        return std::nullopt;
      }
      return n;
    }

    /// config::to_bool, including its case sensitivity: "true", "yes", "enable", "enabled",
    /// "on", or any value containing '1'.
    bool parser_reads_true(std::string_view value) {
      return value == "true" || value == "yes" || value == "enable" || value == "enabled" || value == "on" ||
             value.find('1') != std::string_view::npos;
    }
  }  // namespace

  settings_schema_t settings_schema_t::parse(const nlohmann::json &doc) {
    if (!doc.is_object()) {
      malformed("the document must be an object");
    }
    const auto &version = member(doc, "version", "the document");
    if (!version.is_number_integer() || version.get<std::int64_t>() != 1) {
      malformed("unsupported version");
    }

    settings_schema_t schema;
    std::set<std::string> section_ids;
    for (const auto &section : array_member(doc, "sections", "the document")) {
      if (!section.is_object()) {
        malformed("a section must be an object");
      }
      const auto section_id = string_member(section, "id", "a section");
      if (!section_ids.insert(section_id).second) {
        malformed("duplicate section '" + section_id + "'");
      }
      const auto section_ctx = "section '" + section_id + "'";
      string_member(section, "label", section_ctx);
      for (const auto &group : array_member(section, "groups", section_ctx)) {
        if (!group.is_object()) {
          malformed("a group of " + section_ctx + " must be an object");
        }
        const auto group_ctx = "group '" + string_member(group, "id", "a group of " + section_ctx) + "'";
        string_member(group, "label", group_ctx);
        for (const auto &f : array_member(group, "fields", group_ctx)) {
          if (!f.is_object()) {
            malformed("a field of " + group_ctx + " must be an object");
          }
          const auto key = string_member(f, "key", "a field of " + group_ctx);
          if (key.empty()) {
            malformed("a field of " + group_ctx + " has an empty key");
          }
          const auto ctx = "field '" + key + "'";
          string_member(f, "label", ctx);
          if (auto d = f.find("description"); d != f.end() && !d->is_null() && !d->is_string()) {
            malformed(ctx + " has a 'description' that isn't a string");
          }
          if (auto r = f.find("restart"); r != f.end() && !r->is_null() && !r->is_boolean()) {
            malformed(ctx + " has a 'restart' that isn't a bool");
          }
          if (auto w = f.find("visible_when"); w != f.end() && !w->is_null()) {
            if (!w->is_object()) {
              malformed(ctx + " has a 'visible_when' that isn't an object");
            }
            string_member(*w, "key", "visible_when of " + ctx);
            string_member(*w, "equals", "visible_when of " + ctx);
          }

          field_t field;
          field.default_value = string_member(f, "default", ctx);
          const auto kind = string_member(f, "kind", ctx);
          if (kind == "bool") {
            field.kind = kind_e::boolean;
          } else if (kind == "int") {
            field.kind = kind_e::integer;
            field.min = optional_int(f, "min", ctx);
            field.max = optional_int(f, "max", ctx);
            optional_int(f, "step", ctx);
            if (field.min && field.max && *field.min > *field.max) {
              malformed(ctx + " has min above max");
            }
          } else if (kind == "select") {
            field.kind = kind_e::select;
            for (const auto &o : array_member(f, "options", ctx)) {
              if (!o.is_object()) {
                malformed(ctx + " has an option that isn't an object");
              }
              string_member(o, "label", ctx);
              field.options.insert(string_member(o, "value", ctx));
            }
            if (field.options.empty()) {
              malformed(ctx + " is a select without options");
            }
          } else if (kind == "text" || kind == "display_output" || kind == "display_adapter" || kind == "audio_sink") {
            field.kind = kind_e::text;
          } else {
            malformed("unknown kind '" + kind + "' for key '" + key + "'");
          }

          if (!schema.fields_.emplace(key, std::move(field)).second) {
            malformed("duplicate key '" + key + "'");
          }
        }
      }
    }
    schema.doc_ = doc;
    return schema;
  }

  const nlohmann::json &settings_schema_t::document() const {
    return doc_;
  }

  bool settings_schema_t::has_key(const std::string &key) const {
    return fields_.contains(key);
  }

  std::optional<std::string> settings_schema_t::validate(const std::string &key, const std::string &value) const {
    auto it = fields_.find(key);
    if (it == fields_.end()) {
      return "unknown setting: " + key;
    }
    const auto &field = it->second;
    switch (field.kind) {
      case kind_e::boolean:
        if (value != "enabled" && value != "disabled") {
          return key + ": must be \"enabled\" or \"disabled\"";
        }
        return std::nullopt;
      case kind_e::integer:
        {
          const auto n = strict_int(value);
          if (!n) {
            return key + ": must be a whole number";
          }
          if (field.min && *n < *field.min) {
            return key + ": must be at least " + std::to_string(*field.min);
          }
          if (field.max && *n > *field.max) {
            return key + ": must be at most " + std::to_string(*field.max);
          }
          return std::nullopt;
        }
      case kind_e::select:
        if (!field.options.contains(value)) {
          return key + ": \"" + value + "\" is not one of the options";
        }
        return std::nullopt;
      case kind_e::text:
        // The value goes on one `key = value` line of the config file. A control character
        // would end or corrupt the line, and a leading '[' makes the parser read the value as a
        // list, which with unbalanced brackets swallows the following lines. No schema text
        // field is list-valued, so a leading '[' is never needed.
        if (value.size() > MAX_TEXT_BYTES) {
          return key + ": is too long";
        }
        if (std::any_of(value.begin(), value.end(), [](unsigned char c) { return c < 0x20 || c == 0x7f; })) {
          return key + ": must be a single line of text";
        }
        // '#' starts a comment and surrounding spaces are trimmed when the file is read back,
        // so such a value would be saved but not read as written.
        if (value.find('#') != std::string::npos) {
          return key + ": can't contain #";
        }
        if (!value.empty() && (value.front() == ' ' || value.back() == ' ')) {
          return key + ": can't start or end with a space";
        }
        if (!value.empty() && value.front() == '[') {
          return key + ": can't start with [";
        }
        return std::nullopt;
    }
    return key + ": unsupported kind";
  }

  std::map<std::string, std::string> settings_schema_t::defaults() const {
    std::map<std::string, std::string> out;
    for (const auto &[key, field] : fields_) {
      out.emplace(key, field.default_value);
    }
    return out;
  }

  std::string settings_schema_t::normalize_read(const std::string &key, const std::string &value) const {
    auto it = fields_.find(key);
    if (it == fields_.end()) {
      return value;
    }
    if (it->second.kind == kind_e::boolean) {
      return parser_reads_true(value) ? "enabled" : "disabled";
    }
    if (key == "min_log_level") {
      // config.cpp also accepts these names; report them as the schema's digit options.
      static const std::map<std::string, std::string> names {
        {"verbose", "0"},
        {"debug", "1"},
        {"info", "2"},
        {"warning", "3"},
        {"error", "4"},
        {"fatal", "5"},
        {"none", "6"},
      };
      if (auto name = names.find(value); name != names.end()) {
        return name->second;
      }
    }
    return value;
  }
}  // namespace control
