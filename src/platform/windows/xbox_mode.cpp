/**
 * @file src/platform/windows/xbox_mode.cpp
 * @brief Whether this PC can offer the Xbox mode launch mode (src/launch_modes.h), and the
 *        recovery of a session of it that never ended.
 */
#include "xbox_mode.h"

#include "misc.h"
#include "src/logging.h"
#include "src/platform/common.h"
#include "src/utility.h"

#include <chrono>
#include <filesystem>
#include <system_error>
#include <thread>
#include <Windows.h>

namespace platf::xbox_mode {
  namespace {
    // gamingexperience.h (Windows SDK 10.0.26100). Loaded by name: older Windows builds lack it.
    bool windows_supports_it() {
      const HMODULE api = LoadLibraryExW(L"api-ms-win-gaming-experience-l1-1-0.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
      if (!api) {
        return false;
      }
      const auto free_api = util::fail_guard([api]() {
        FreeLibrary(api);
      });
      const auto is_supported = reinterpret_cast<BOOL(WINAPI *)()>(
        reinterpret_cast<void *>(GetProcAddress(api, "IsGamingFullScreenExperienceSupported"))
      );
      if (!is_supported) {
        return false;
      }
      if (is_supported()) {
        return true;
      }
      // The host runs as SYSTEM inside the user's session. If Windows answers for the caller,
      // ask again as the user, who is the one that will enter the mode.
      if (!is_running_as_system()) {
        return false;
      }
      const HANDLE user_token = retrieve_users_token(false);
      if (!user_token) {
        return false;
      }
      const auto close_token = util::fail_guard([user_token]() {
        CloseHandle(user_token);
      });
      bool supported = false;
      const auto error = impersonate_current_user(user_token, [&]() {
        supported = is_supported() != FALSE;
      });
      return !error && supported;
    }

    // The program that switches the mode, if it is installed next to the host.
    std::filesystem::path installed_helper() {
      WCHAR host_path[MAX_PATH] = {};
      const DWORD length = GetModuleFileNameW(nullptr, host_path, ARRAYSIZE(host_path));
      if (length == 0 || length >= ARRAYSIZE(host_path)) {
        return {};
      }
      auto path = std::filesystem::path(host_path).parent_path() / L"cluehost-xbox-mode.exe";
      std::error_code ec;
      if (!std::filesystem::is_regular_file(path, ec)) {
        return {};
      }
      return path;
    }
  }  // namespace

  std::string helper() {
    const auto path = installed_helper();
    if (path.empty()) {
      BOOST_LOG(debug) << "Xbox mode is not offered: cluehost-xbox-mode.exe is not installed next to the host";
      return {};
    }
    if (!windows_supports_it()) {
      BOOST_LOG(debug) << "Xbox mode is not offered: Windows does not support it on this PC";
      return {};
    }
    return to_utf8(path.wstring());
  }

  void recover() {
    using namespace std::chrono_literals;

    const auto path = installed_helper();
    if (path.empty()) {
      return;
    }
    const auto cmd = '"' + to_utf8(path.wstring()) + "\" recover";
    boost::filesystem::path working_dir {path.parent_path().wstring()};
    auto env = bp::this_process::env();
    std::error_code ec;
    auto child = run_command(false, true, cmd, working_dir, env, nullptr, ec, nullptr);
    if (ec) {
      // Nobody is signed in yet: the host started at boot, when Windows is not in Xbox mode.
      BOOST_LOG(debug) << "Xbox mode recovery skipped: " << ec.message();
      return;
    }
    // The program gives Windows up to 20 s to leave the mode, then waits for the desktop.
    const auto deadline = std::chrono::steady_clock::now() + 35s;
    while (child.running() && std::chrono::steady_clock::now() < deadline) {
      std::this_thread::sleep_for(50ms);
    }
    if (child.running()) {
      BOOST_LOG(warning) << "Xbox mode recovery is taking too long; the host starts without waiting for it";
      try {
        child.detach();
      } catch (...) {
      }
      return;
    }
    child.wait(ec);
    if (ec) {
      BOOST_LOG(warning) << "Xbox mode recovery: wait failed: " << ec.message();
      return;
    }
    if (const auto code = child.exit_code(); code != 0) {
      BOOST_LOG(warning) << "Xbox mode recovery failed with exit code " << code << "; Windows may still be in Xbox mode";
    } else {
      BOOST_LOG(debug) << "Xbox mode recovery ran";
    }
  }
}  // namespace platf::xbox_mode
