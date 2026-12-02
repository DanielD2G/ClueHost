/**
 * @file src/control/control_host_backend.cpp
 * @brief Wires the control commands to the real host. Application target only.
 */
// standard includes
#include <chrono>
#include <thread>

// local includes
#include "control_commands.h"
#include "src/config.h"
#include "src/nvhttp.h"
#include "src/platform/common.h"
#include "src/process.h"
#include "src/rtsp.h"

namespace control {
  host_backend_t
  make_real_host_backend() {
    host_backend_t b;
    b.version = [] { return std::string {PROJECT_VERSION}; };
    b.host_name = [] { return config::nvhttp.sunshine_name; };
    b.streaming = [] { return rtsp_stream::session_count() > 0; };
    b.has_pending_pairing = [] { return nvhttp::has_pending_pairing(); };
    b.submit_pin = [](std::string pin, std::string name) { return nvhttp::pin(std::move(pin), std::move(name)); };
    b.list_clients = [] { return nvhttp::get_all_clients(); };
    b.unpair = [](std::string uuid) { return nvhttp::unpair_client(uuid); };
    b.unpair_all = [] { return nvhttp::erase_all_clients(); };
    b.rename = [](std::string uuid, std::string name) {
      const auto clients = nvhttp::get_all_clients();
      for (const auto &c : clients) {
        if (c.value("uuid", std::string {}) != uuid) {
          continue;
        }
        // Every other field is passed back as stored; nullopt leaves the
        // optional ones (config overrides, HDR profile, resolution mode) untouched.
        return nvhttp::update_device_info(
          uuid,
          name,
          c.value("display_mode", std::string {}),
          c.value("output_name_override", std::string {}),
          c.value("always_use_virtual_display", false),
          c.value("virtual_display_mode", std::string {}),
          c.value("virtual_display_layout", std::string {}),
          std::nullopt,
          c.value("prefer_10bit_sdr", false),
          std::nullopt,
          std::nullopt
        );
      }
      return false;
    };
    b.restart = [] {
      // Same path as the tray "Restart" item, deferred so the response line is written first.
      std::thread([] {
        std::this_thread::sleep_for(std::chrono::milliseconds(200));
        proc::proc.terminate();
        platf::restart();
      }).detach();
    };
    return b;
  }
}  // namespace control
