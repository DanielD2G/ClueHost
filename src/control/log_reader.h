/**
 * @file src/control/log_reader.h
 * @brief Reads the host log in chunks by byte offset, for logs.read. Pure.
 */
// macros
#pragma once

// standard includes
#include <cstddef>
#include <cstdint>
#include <istream>
#include <optional>
#include <string>
#include <vector>

// lib includes
#include <nlohmann/json.hpp>

namespace control {
  /// Rough ceiling on the serialized `lines` of one chunk, well under MAX_LINE_BYTES.
  inline constexpr std::size_t MAX_LOG_REPLY_BYTES = 3u << 20;

  struct log_chunk {
    std::uint64_t next_offset = 0;  ///< Where the next read starts (always a line boundary).
    std::string file_id;  ///< The file the offset belongs to.
    std::vector<nlohmann::json> lines;  ///< {level, text}; level is lowercase ("info", "warning"...).
    bool reset = false;  ///< The client must drop what it has: this is a fresh tail.
  };

  /**
   * @brief Reads whole lines from the log.
   *
   * Starts at `offset` when it belongs to `file_id` and is within the file; otherwise (no offset,
   * another file, or the file shrank) returns the whole lines of the last `initial_bytes` with
   * `reset` set. Reads at most `max_bytes` and stops at the last complete line; a line longer
   * than `max_bytes` is cut so the reader never stalls. The UTF-8 BOM is dropped. Each line
   * "[ts]: Level: msg" becomes {level, "[ts] msg"}; other lines continue the previous entry's level
   * (for a chunk that starts with one, the last entry in the 4 KiB before `offset`). Empty lines are skipped. Also stops early once the lines would serialize past MAX_LOG_REPLY_BYTES.
   */
  log_chunk read_log_chunk(std::istream &file, std::uint64_t file_size, const std::string &file_id,
                           std::optional<std::uint64_t> offset, const std::string &client_file_id,
                           std::size_t initial_bytes, std::size_t max_bytes);
}  // namespace control
