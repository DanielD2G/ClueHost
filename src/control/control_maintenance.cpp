/**
 * @file src/control/control_maintenance.cpp
 * @brief logs.read and maintenance.status commands for the local control channel.
 */
// standard includes
#include <cstdint>
#include <fstream>
#include <memory>
#include <utility>

// local includes
#include "control_maintenance.h"
#include "log_reader.h"

namespace control {
  static_assert(MAX_LOG_REPLY_BYTES + (64u << 10) < MAX_LINE_BYTES, "a logs.read reply must fit in one line");
  static_assert(LOG_INITIAL_BYTES <= LOG_MAX_BYTES, "the first read must fit in one chunk");

  namespace {
    const char *vdd_status_name(int status) {
      switch (status) {
        case 0:
          return "ready";
        case -1:
          return "failed";
        case -2:
          return "version_incompatible";
        case -3:
          return "watchdog_failed";
        default:
          return "unknown";
      }
    }

    const char *vdd_selection_name(int selection) {
      switch (selection) {
        case 1:
          return "vibeshine";
        case 2:
          return "sudovda";
        default:
          return "unknown";
      }
    }

    nlohmann::json logs_read(const maintenance_backend_t &b, const nlohmann::json &args) {
      std::optional<std::uint64_t> offset;
      if (const auto it = args.find("offset"); it != args.end() && !it->is_null()) {
        if (!it->is_number_unsigned()) {
          throw command_error("invalid_args", "'offset' must be a non-negative integer");
        }
        offset = it->get<std::uint64_t>();
      }
      std::string client_file_id;
      if (const auto it = args.find("file_id"); it != args.end() && !it->is_null()) {
        if (!it->is_string()) {
          throw command_error("invalid_args", "'file_id' must be a string");
        }
        client_file_id = it->get<std::string>();
      }

      log_chunk chunk;
      const auto generation = [&b] { return b.log_generation ? b.log_generation() : std::uint64_t {0}; };
      const auto before = generation();
      const auto path = b.log_file ? b.log_file() : std::filesystem::path {};
      if (!path.empty()) {
        // "<name>#<instance>-<generation>": a rotation reopens the same name, so the name alone is
        // not enough, and a restarted host starts the generation over, hence the instance.
        // Labelled with the generation read before opening. When it is odd (rotation in progress)
        // or changed by the time the file is open, the opened instance is uncertain: send a fresh
        // tail. The label then differs from the next stable (even) value, so the next poll resets
        // again instead of applying this offset to another file.
        const auto name = path.filename().u8string();
        const auto instance = b.log_instance ? b.log_instance() : std::string {};
        const std::string file_id = std::string(name.begin(), name.end()) + "#" +
                                    (instance.empty() ? std::string {} : instance + "-") + std::to_string(before);
        std::ifstream file(path, std::ios::binary);
        if (file) {
          const auto after = generation();
          const bool stable = before == after && before % 2 == 0;
          file.seekg(0, std::ios::end);
          const auto end = file.tellg();
          const std::uint64_t size = end > 0 ? static_cast<std::uint64_t>(end) : 0;
          chunk = read_log_chunk(file, size, file_id, stable ? offset : std::nullopt, client_file_id,
                                 LOG_INITIAL_BYTES, LOG_MAX_BYTES);
        } else {
          // Briefly missing (mid-rotation) or unreadable: keep the client where it is.
          chunk.next_offset = offset.value_or(0);
          chunk.file_id = client_file_id.empty() ? file_id : client_file_id;
          chunk.reset = !offset;
        }
      } else {
        chunk.reset = !offset || !client_file_id.empty();
      }

      return {
        {"next_offset", chunk.next_offset},
        {"file_id", chunk.file_id},
        {"reset", chunk.reset},
        {"lines", std::move(chunk.lines)},
      };
    }

    nlohmann::json maintenance_status(const maintenance_backend_t &b) {
      const auto vdd = b.vdd ? b.vdd() : vdd_status_t {};
      const auto warp = b.warp ? b.warp() : warp_status_t {};
      const auto vigem = b.vigem ? b.vigem() : vigem_status_t {};
      return {
        {"version", b.version ? b.version() : std::string {}},
        {"vdd", {
          {"status", vdd_status_name(vdd.status)},
          {"selection", vdd_selection_name(vdd.selection)},
        }},
        {"warp", {
          {"driver_host_found", warp.driver_host_found},
          {"software_rendering", warp.software_rendering},
          {"handle_count", warp.handle_count},
          {"problem", warp.problem ? nlohmann::json(*warp.problem) : nlohmann::json(nullptr)},
        }},
        {"vigem", {
          {"installed", vigem.installed},
          {"version", vigem.version},
          {"required", vigem.required},
        }},
      };
    }
  }  // namespace

  void
  register_maintenance_commands(dispatcher_t &d, maintenance_backend_t backend) {
    auto b = std::make_shared<const maintenance_backend_t>(std::move(backend));
    d.add("logs.read", [b](const nlohmann::json &args) {
      return logs_read(*b, args);
    });
    d.add("maintenance.status", [b](const nlohmann::json &) {
      return maintenance_status(*b);
    });
  }
}  // namespace control
