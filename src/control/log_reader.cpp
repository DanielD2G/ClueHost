/**
 * @file src/control/log_reader.cpp
 * @brief Reads the host log in chunks by byte offset, for logs.read. Pure.
 */
// standard includes
#include <algorithm>
#include <array>
#include <string_view>
#include <utility>

// local includes
#include "log_reader.h"

namespace control {
  namespace {
    constexpr std::string_view BOM = "\xEF\xBB\xBF";
    /// Bytes `{"level":"warning","text":""},` adds around the text.
    constexpr std::size_t LINE_OVERHEAD = 32;
    /// How far back an incremental read looks for the level of a leading continuation line.
    constexpr std::size_t LEVEL_LOOKBACK_BYTES = 4096;

    struct level_name_t {
      std::string_view prefix;
      const char *level;
    };

    // The prefixes logging::policy::severity_prefix writes.
    constexpr std::array<level_name_t, 8> LEVELS {{
      {"Verbose", "verbose"},
      {"Debug", "debug"},
      {"Info", "info"},
      {"Warning", "warning"},
      {"Error", "error"},
      {"Fatal", "fatal"},
      {"Tests", "debug"},
      {"Log", "info"},
    }};

    /// Upper bound of the text's size once JSON-escaped (invalid UTF-8 becomes U+FFFD).
    std::size_t escaped_size(std::string_view s) {
      std::size_t n = 0;
      for (const unsigned char c : s) {
        if (c < 0x20) {
          n += 6;
        } else if (c == '"' || c == '\\') {
          n += 2;
        } else if (c >= 0x80) {
          n += 3;
        } else {
          n += 1;
        }
      }
      return n;
    }

    /// {level, text} for "[ts]: Level: msg", or nullopt for a line in another shape.
    std::optional<std::pair<const char *, std::string>> parse_entry(std::string_view line) {
      if (line.empty() || line.front() != '[') {
        return std::nullopt;
      }
      const auto close = line.find("]: ");
      if (close == std::string_view::npos) {
        return std::nullopt;
      }
      const auto rest = line.substr(close + 3);
      for (const auto &[prefix, level] : LEVELS) {
        if (rest.size() >= prefix.size() + 2 && rest.substr(0, prefix.size()) == prefix &&
            rest.substr(prefix.size(), 2) == ": ") {
          std::string text;
          text.reserve(line.size());
          text.append(line.substr(0, close + 1));
          text.push_back(' ');
          text.append(rest.substr(prefix.size() + 2));
          return std::make_pair(level, std::move(text));
        }
      }
      return std::nullopt;
    }

    /// The level of the last entry that starts in the LEVEL_LOOKBACK_BYTES before `end`, or nullopt.
    std::optional<const char *> level_before(std::istream &file, std::uint64_t end) {
      const std::uint64_t from = end > LEVEL_LOOKBACK_BYTES ? end - LEVEL_LOOKBACK_BYTES : 0;
      std::string buf(static_cast<std::size_t>(end - from), '\0');
      file.clear();
      file.seekg(static_cast<std::streamoff>(from));
      file.read(buf.data(), static_cast<std::streamsize>(buf.size()));
      buf.resize(static_cast<std::size_t>(std::max<std::streamsize>(file.gcount(), 0)));

      std::optional<const char *> level;
      std::size_t pos = 0;
      if (from > 0) {
        // The window starts mid-line: skip that fragment.
        const auto nl = buf.find('\n');
        pos = nl == std::string::npos ? buf.size() : nl + 1;
      }
      while (pos < buf.size()) {
        const auto nl = buf.find('\n', pos);
        const auto stop = nl == std::string::npos ? buf.size() : nl;
        if (auto entry = parse_entry(std::string_view(buf).substr(pos, stop - pos))) {
          level = entry->first;
        }
        pos = stop + 1;
      }
      return level;
    }
  }  // namespace

  log_chunk read_log_chunk(std::istream &file, std::uint64_t file_size, const std::string &file_id,
                           std::optional<std::uint64_t> offset, const std::string &client_file_id,
                           std::size_t initial_bytes, std::size_t max_bytes) {
    log_chunk out;
    out.file_id = file_id;

    const bool tail = !offset || client_file_id != file_id || *offset > file_size;
    std::uint64_t start;
    if (tail) {
      out.reset = true;
      start = file_size > initial_bytes ? file_size - initial_bytes : 0;
    } else {
      start = *offset;
    }
    out.next_offset = start;
    if (max_bytes == 0 || start >= file_size) {
      return out;
    }

    // A tail that starts mid-file reads one byte early, to tell whether `start` is a line start.
    const bool align = tail && start > 0;
    const std::uint64_t begin = align ? start - 1 : start;
    const std::uint64_t want = std::min<std::uint64_t>(file_size - begin, max_bytes + (align ? 1 : 0));

    std::string buf(static_cast<std::size_t>(want), '\0');
    file.clear();
    file.seekg(static_cast<std::streamoff>(begin));
    file.read(buf.data(), static_cast<std::streamsize>(want));
    buf.resize(static_cast<std::size_t>(std::max<std::streamsize>(file.gcount(), 0)));
    const bool full = buf.size() == want && want >= max_bytes + (align ? 1 : 0);

    std::size_t pos = 0;
    if (align) {
      const auto nl = buf.find('\n');
      if (nl == std::string::npos) {
        // One line fills the whole tail: skip it.
        out.next_offset = begin + buf.size();
        return out;
      }
      pos = nl + 1;
    }
    if (begin + pos == 0 && std::string_view(buf).substr(0, BOM.size()) == BOM) {
      pos = BOM.size();
    }
    const std::size_t first = pos;

    const char *level = "info";
    if (!tail && start > 0) {
      // A chunk that starts with a continuation line keeps the level of the entry it continues.
      const auto nl = buf.find('\n', first);
      const auto stop = nl == std::string::npos ? buf.size() : nl;
      if (stop > first && !parse_entry(std::string_view(buf).substr(first, stop - first))) {
        level = level_before(file, start).value_or(level);
      }
    }
    std::size_t budget = 0;
    while (pos < buf.size()) {
      auto nl = buf.find('\n', pos);
      std::size_t end;
      std::size_t next;
      if (nl != std::string::npos) {
        end = nl;
        next = nl + 1;
      } else if (full && pos == first) {
        // A single line longer than max_bytes: cut it so the reader moves on.
        end = buf.size();
        next = buf.size();
      } else {
        break;  // a line still being written
      }

      std::string_view line(buf.data() + pos, end - pos);
      if (!line.empty() && line.back() == '\r') {
        line.remove_suffix(1);
      }
      if (!line.empty()) {
        std::string text;
        if (auto entry = parse_entry(line)) {
          level = entry->first;
          text = std::move(entry->second);
        } else {
          text = std::string(line);
        }
        const auto cost = escaped_size(text) + LINE_OVERHEAD;
        if (!out.lines.empty() && budget + cost > MAX_LOG_REPLY_BYTES) {
          break;
        }
        budget += cost;
        out.lines.push_back({{"level", level}, {"text", std::move(text)}});
      }
      pos = next;
    }
    out.next_offset = begin + pos;
    return out;
  }
}  // namespace control
