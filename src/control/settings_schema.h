/**
 * @file src/control/settings_schema.h
 * @brief The settings schema the native app renders its settings pages from. Pure: no I/O.
 */
// macros
#pragma once

// standard includes
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>

// lib includes
#include <nlohmann/json.hpp>

namespace control {
  /**
   * @brief A parsed and checked settings schema (`assets/clue/settings_schema.json`).
   *
   * Field kinds: `bool` ("enabled"/"disabled"), `int` (optional integer min/max/step), `select`
   * (non-empty options), `text`, and the device pickers `display_output`, `display_adapter` and
   * `audio_sink`, which hold free text the app fills from `devices.*`.
   */
  class settings_schema_t {
  public:
    /// @throws std::invalid_argument on a malformed schema (unknown kind, duplicate key, bad shape).
    static settings_schema_t parse(const nlohmann::json &doc);

    const nlohmann::json &document() const;

    bool has_key(const std::string &key) const;

    /// Checks a value about to be written. Returns an error message that names the key, or nullopt.
    std::optional<std::string> validate(const std::string &key, const std::string &value) const;

    /// Key to the value the host uses when the key is absent from the config file.
    std::map<std::string, std::string> defaults() const;

    /// A value read from the config file, as the schema shows it: a bool key is reported as
    /// "enabled"/"disabled" exactly as the config parser reads it; anything else is unchanged.
    std::string normalize_read(const std::string &key, const std::string &value) const;

  private:
    enum class kind_e {
      boolean,
      integer,
      select,
      text,
    };

    struct field_t {
      kind_e kind = kind_e::text;
      std::string default_value;
      std::optional<std::int64_t> min;
      std::optional<std::int64_t> max;
      std::set<std::string> options;
    };

    nlohmann::json doc_;
    std::unordered_map<std::string, field_t> fields_;
  };
}  // namespace control
