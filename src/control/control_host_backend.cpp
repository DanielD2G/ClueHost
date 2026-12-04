/**
 * @file src/control/control_host_backend.cpp
 * @brief Wires the control commands to the real host. Application target only.
 */
// standard includes
#include <chrono>
#include <filesystem>
#include <set>
#include <thread>

// local includes
#include "control_apps.h"
#include "control_commands.h"
#include "control_maintenance.h"
#include "control_settings.h"
#include "src/apps_store.h"
#include "src/config.h"
#include "src/confighttp.h"
#include "src/config_store.h"
#include "src/file_handler.h"
#include "src/logging.h"
#include "src/nvhttp.h"
#include "src/platform/common.h"
#include "src/process.h"
#include "src/rtsp.h"
#include "src/uuid.h"

#ifdef _WIN32
  #include "src/display_helper_integration.h"
  #include "src/platform/windows/audio_devices.h"
  #include "src/platform/windows/clue_vdd_health.h"
  #include "src/platform/windows/misc.h"
  #include "src/platform/windows/virtual_display.h"
#endif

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

  namespace {
#ifdef _WIN32
    /// The PnP identity of the GPU whose description is `adapter_name`, as the web UI saves it.
    std::string pnp_id_for_adapter(const std::string &adapter_name) {
      for (const auto &gpu : platf::enumerate_gpus()) {
        if (gpu.description == adapter_name) {
          return gpu.pnp_id;
        }
      }
      return {};
    }
#endif

    template<typename F>
    nlohmann::json array_or_log(const char *what, F &&f) {
      try {
        return f();
      } catch (const std::exception &e) {
        BOOST_LOG(warning) << "Control pipe: could not list " << what << ": " << e.what();
        return nlohmann::json::array();
      }
    }
  }  // namespace

  settings_backend_t
  make_real_settings_backend() {
    settings_backend_t b;
    // Read on each call until one parses; control_settings keeps the parsed schema.
    b.schema_document = [] {
      return nlohmann::json::parse(file_handler::read_file(SUNSHINE_ASSETS_DIR "/clue/settings_schema.json"));
    };
    b.file_values = [] {
      return config_store::read_file_values();
    };
    b.apply = [](const std::map<std::string, std::optional<std::string>> &values) {
      nlohmann::json patch = nlohmann::json::object();
      for (const auto &[key, value] : values) {
        patch[key] = value ? nlohmann::json(*value) : nlohmann::json(nullptr);
      }
#ifdef _WIN32
      // The app picks an adapter by name; pair it with its persistent identity like the web
      // UI does. Without a match config_store clears adapter_pnp_id (legacy name matching).
      if (auto it = values.find("adapter_name"); it != values.end() && it->second && !it->second->empty()) {
        if (auto pnp_id = pnp_id_for_adapter(*it->second); !pnp_id.empty()) {
          patch["adapter_pnp_id"] = pnp_id;
        }
      }
#endif
      const auto r = config_store::patch(patch);
      return config_apply_t {r.applied_now, r.deferred, r.restart_required};
    };
    b.displays = [] {
      return array_or_log("displays", [] {
        nlohmann::json out = nlohmann::json::array();
#ifdef _WIN32
        const auto devices = nlohmann::json::parse(
          display_helper_integration::enumerate_devices_json(display_device::DeviceEnumerationDetail::Full)
        );
        if (!devices.is_array()) {
          return out;
        }
        for (const auto &device : devices) {
          if (!device.is_object()) {
            continue;
          }
          // output_name stores the device id.
          const auto id = device.value("device_id", std::string {});
          if (id.empty()) {
            continue;
          }
          const auto display_name = device.value("display_name", std::string {});
          auto name = device.value("friendly_name", std::string {});
          if (name.empty()) {
            name = display_name.empty() ? id : display_name;
          } else if (!display_name.empty()) {
            name += " (" + display_name + ")";
          }
          const auto info = device.value("info", nlohmann::json {});
          out.push_back({
            {"id", id},
            {"name", name},
            {"active", info.is_object() && info.value("active", true)},
          });
        }
#endif
        return out;
      });
    };
    b.adapters = [] {
      return array_or_log("adapters", [] {
        nlohmann::json out = nlohmann::json::array();
#ifdef _WIN32
        // adapter_name stores the DXGI description; apply pairs the PnP id on save. Adapters are
        // deduplicated by description: with two identical GPUs, the first one enumerated is the one
        // pinned (pnp_id_for_adapter also takes the first match).
        std::set<std::string> seen;
        for (const auto &gpu : platf::enumerate_gpus()) {
          if (!gpu.description.empty() && seen.insert(gpu.description).second) {
            out.push_back({{"id", gpu.description}, {"name", gpu.description}});
          }
        }
#endif
        return out;
      });
    };
    b.audio_sinks = [] {
      return array_or_log("audio devices", [] {
        nlohmann::json out = nlohmann::json::array();
#ifdef _WIN32
        for (const auto &sink : platf::enumerate_audio_sinks()) {
          out.push_back({{"id", sink.id}, {"name", sink.name}});
        }
#endif
        return out;
      });
    };
    return b;
  }

  apps_backend_t
  make_real_apps_backend() {
    apps_backend_t b;
    b.lock = [] {
      return std::unique_lock {confighttp::apps_file_mutex()};
    };
    b.load = [] {
      return apps_store::load();
    };
    b.store = [](nlohmann::json file_tree) {
      apps_store::store(std::move(file_tree));
    };
    b.new_uuid = [] {
      return uuid_util::uuid_t::generate().string();
    };
    b.stage_cover = [](const std::string &uuid, const std::string &bytes, const std::string &ext) {
      return apps_store::stage_cover(uuid, bytes, ext, MAX_COVER_REPLY_BYTES);
    };
    b.commit_cover = [](const std::string &uuid, const std::string &staged) {
      return apps_store::commit_cover(uuid, staged);
    };
    b.discard_cover = [](const std::string &staged) {
      apps_store::discard_cover(staged);
    };
    b.read_cover = [](const std::string &image_path) {
      return apps_store::read_cover(image_path);
    };
    b.saved = [](const std::string &uuid) {
      // As the web UI's saveApp does: a running app picks up its edited overrides.
      (void) proc::proc.update_active_app_live_rtx_hdr_overrides(uuid);
    };
    return b;
  }

  void
  start_library_revert() {
#ifdef _WIN32
    std::wstring self(MAX_PATH, L'\0');
    for (;;) {
      const auto n = GetModuleFileNameW(nullptr, self.data(), static_cast<DWORD>(self.size()));
      if (n == 0) {
        return;
      }
      if (n < self.size()) {
        self.resize(n);
        break;
      }
      self.resize(self.size() * 2);
    }
    const auto helper = std::filesystem::path {self}.parent_path() / L"cluehost-optimize.exe";
    std::error_code ec;
    if (!std::filesystem::is_regular_file(helper, ec)) {
      return;
    }
    std::wstring cmd = L"\"" + helper.wstring() + L"\" revert-pending --all-users";
    STARTUPINFOW si {};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi {};
    if (CreateProcessW(helper.c_str(), cmd.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW | DETACHED_PROCESS, nullptr, helper.parent_path().c_str(), &si, &pi)) {
      CloseHandle(pi.hThread);
      CloseHandle(pi.hProcess);
      BOOST_LOG(info) << "Started the game library's pending-revert check"sv;
    } else {
      BOOST_LOG(warning) << "Could not start cluehost-optimize revert-pending: "sv << GetLastError();
    }
#endif
  }

  maintenance_backend_t
  make_real_maintenance_backend() {
    maintenance_backend_t b;
    b.version = [] { return std::string {PROJECT_VERSION}; };
    b.log_file = [] { return logging::current_log_file(); };
    b.log_generation = [] { return logging::current_log_generation(); };
    b.log_instance = [] {
      static const std::string instance = [] {
        const auto started = std::chrono::duration_cast<std::chrono::milliseconds>(
                               std::chrono::system_clock::now().time_since_epoch()
        )
                               .count();
#ifdef _WIN32
        return std::to_string(GetCurrentProcessId()) + "." + std::to_string(started);
#else
        return std::to_string(started);
#endif
      }();
      return instance;
    };
#ifdef _WIN32
    b.vdd = [] {
      const auto snapshot = proc::vDisplayDriverStatusSnapshot();
      return vdd_status_t {static_cast<int>(snapshot.status), static_cast<int>(snapshot.selection)};
    };
    b.warp = [] {
      const auto health = clue::vdd_health::query();
      return warp_status_t {health.driver_host_found, health.software_rendering, health.handle_count, clue::vdd_health::problem_message(health)};
    };
    b.vigem = [] {
      vigem_status_t v;
      v.installed = platf::is_vigem_installed(&v.version);
      v.required = platf::is_vigem_required(config::input.gamepad);
      return v;
    };
#endif
    return b;
  }
}  // namespace control
