/**
 * @file src/config_store_text.cpp
 * @brief Pure config text merge and apply decision. Links without the host.
 */
#include "config_store.h"

#include "config_key.h"

#include <algorithm>
#include <cstddef>
#include <vector>

namespace config_store {
  namespace {
    constexpr std::string_view utf8_bom = "\xEF\xBB\xBF";

    bool endline(char ch) {
      return ch == '\r' || ch == '\n';
    }

    bool space_tab(char ch) {
      return ch == ' ' || ch == '\t';
    }

    /// One physical line, or several for a multi-line `[...]` value.
    struct segment_t {
      std::size_t begin = 0;
      std::size_t content_end = 0;  ///< Before the line terminator.
      std::size_t end = 0;  ///< After the line terminator.
      std::string key;  ///< Normalized key; empty when the line is not an option.
      std::string comment;  ///< Trailing `# ...` of a single-line option.
    };

    std::size_t find_endline(std::string_view text, std::size_t pos) {
      while (pos < text.size() && !endline(text[pos])) {
        ++pos;
      }
      return pos;
    }

    std::size_t after_terminator(std::string_view text, std::size_t content_end) {
      if (content_end >= text.size()) {
        return text.size();
      }
      if (text[content_end] == '\r' && content_end + 1 < text.size() && text[content_end + 1] == '\n') {
        return content_end + 2;
      }
      return content_end + 1;
    }

    // Mirrors config.cpp skip_list.
    std::size_t skip_list(std::string_view text, std::size_t pos) {
      int stack = 1;
      while (pos < text.size() && stack) {
        if (text[pos] == '[') {
          ++stack;
        }
        if (text[pos] == ']') {
          --stack;
        }
        ++pos;
      }
      return pos;
    }

    // Splits text into lines and recognizes options with the rules of
    // config.cpp parse_option, so a key matches exactly when parse_config
    // would read it.
    std::vector<segment_t> scan(std::string_view text) {
      std::vector<segment_t> segments;
      std::size_t pos = 0;
      while (pos < text.size()) {
        segment_t segment;
        segment.begin = pos;
        segment.content_end = find_endline(text, pos);
        segment.end = after_terminator(text, segment.content_end);

        const std::size_t line_end = segment.content_end;
        std::size_t begin = pos;
        while (begin < line_end && space_tab(text[begin])) {
          ++begin;
        }
        const std::size_t hash = text.find('#', begin);
        const bool has_comment = hash != std::string_view::npos && hash < line_end;
        std::size_t endc = has_comment ? hash : line_end;
        while (endc > begin && space_tab(text[endc - 1])) {
          --endc;
        }
        const auto eq_it = std::find(text.begin() + begin, text.begin() + endc, '=');
        const std::size_t eq = static_cast<std::size_t>(eq_it - text.begin());
        if (eq != endc && eq != begin) {
          std::size_t end_name = eq;
          while (end_name > begin && space_tab(text[end_name - 1])) {
            --end_name;
          }
          std::size_t begin_val = eq + 1;
          while (begin_val < endc && space_tab(text[begin_val])) {
            ++begin_val;
          }
          if (begin_val != line_end) {
            std::string key = config::normalize_config_key(std::string {text.substr(begin, end_name - begin)});
            if (!key.empty()) {
              bool multiline = false;
              bool valid = true;
              if (begin_val < endc && text[begin_val] == '[') {
                const std::size_t list_end = skip_list(text, begin_val + 1);
                if (list_end == text.size() && text.size() == begin_val + 1) {
                  valid = false;  // parse_option rejects this case.
                } else if (list_end > line_end) {
                  multiline = true;
                  segment.content_end = find_endline(text, list_end);
                  segment.end = after_terminator(text, segment.content_end);
                }
              }
              if (valid) {
                segment.key = std::move(key);
                if (has_comment && !multiline) {
                  segment.comment = std::string {text.substr(hash, line_end - hash)};
                }
              }
            }
          }
        }

        pos = segment.end;
        segments.push_back(std::move(segment));
      }
      return segments;
    }

    bool ends_with_endline(const std::string &text) {
      return !text.empty() && endline(text.back());
    }
  }  // namespace

  std::string merge_config_text(std::string_view original, const patch_t &patch) {
    std::string out;
    if (original.starts_with(utf8_bom)) {
      out.append(utf8_bom);
      original.remove_prefix(utf8_bom.size());
    }
    const std::size_t prefix = out.size();
    const std::string_view eol = original.find("\r\n") != std::string_view::npos ? "\r\n" : "\n";

    patch_t normalized;
    for (const auto &[key, value] : patch) {
      auto normalized_key = config::normalize_config_key(key);
      if (!normalized_key.empty()) {
        normalized[std::move(normalized_key)] = value;
      }
    }

    std::set<std::string> written;
    for (const auto &segment : scan(original)) {
      const auto found = segment.key.empty() ? normalized.end() : normalized.find(segment.key);
      if (found == normalized.end() || (found->second && written.contains(segment.key))) {
        out.append(original.substr(segment.begin, segment.end - segment.begin));
        continue;
      }
      if (!found->second) {
        continue;  // Removal drops every line of the key.
      }
      out.append(segment.key).append(" = ").append(*found->second);
      if (!segment.comment.empty()) {
        out.append(" ").append(segment.comment);
      }
      const auto terminator = original.substr(segment.content_end, segment.end - segment.content_end);
      out.append(terminator.empty() ? eol : terminator);
      written.insert(segment.key);
    }

    if (out.size() > prefix && !ends_with_endline(out)) {
      out.append(eol);
    }
    for (const auto &[key, value] : normalized) {
      if (value && !written.contains(key)) {
        out.append(key).append(" = ").append(*value).append(eol);
      }
    }
    return out;
  }

  bool is_rtx_hdr_live_key(std::string_view key) {
    return key == "rtx_hdr" ||
           key == "rtx_hdr_sdr_brightness" ||
           key == "rtx_hdr_contrast" ||
           key == "rtx_hdr_saturation" ||
           key == "rtx_hdr_middle_gray" ||
           key == "rtx_hdr_peak_brightness";
  }

  bool can_hot_apply_during_session(const std::set<std::string> &keys) {
    if (keys.empty()) {
      return false;
    }

    for (const auto &key : keys) {
      if (key.rfind("app_focus_", 0) == 0 || key.rfind("playnite_", 0) == 0) {
        continue;
      }

      if (key.rfind("steam_", 0) == 0) {
        continue;
      }

      if (key == "hardware_metrics" || key == "hardware_metrics_interval" || key.rfind("realtime_stats_", 0) == 0) {
        continue;
      }

      if (is_rtx_hdr_live_key(key)) {
        continue;
      }

      if (key == "session_history_enabled") {
        return false;
      }

      if (key == "session_history_ttl_days" ||
          key == "session_history_db_size_limit_mb") {
        continue;
      }

      return false;
    }

    return true;
  }

  std::set<std::string> normalized_keys(const patch_t &patch) {
    std::set<std::string> out;
    for (const auto &[key, value] : patch) {
      auto normalized = config::normalize_config_key(key);
      if (!normalized.empty()) {
        out.insert(std::move(normalized));
      }
    }
    return out;
  }

  apply_result decide_apply(const std::set<std::string> &changed, bool streaming) {
    apply_result result;
    for (const auto &key : changed) {
      if (restart_required_keys.contains(key)) {
        result.restart_required = true;
        return result;
      }
    }
    if (can_hot_apply_during_session(changed) || !streaming) {
      result.applied_now = true;
    } else {
      result.deferred = true;
    }
    return result;
  }
}  // namespace config_store
