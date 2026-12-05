/**
 * @file src/platform/windows/xbox_mode.cpp
 * @brief Whether this PC can offer the Xbox mode launch mode (src/launch_modes.h).
 */
#include "xbox_mode.h"

#include "misc.h"
#include "src/logging.h"
#include "src/utility.h"

#include <filesystem>
#include <system_error>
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
  }  // namespace

  std::string helper() {
    WCHAR host_path[MAX_PATH] = {};
    const DWORD length = GetModuleFileNameW(nullptr, host_path, ARRAYSIZE(host_path));
    if (length == 0 || length >= ARRAYSIZE(host_path)) {
      return {};
    }
    const auto path = std::filesystem::path(host_path).parent_path() / L"cluehost-xbox-mode.exe";
    std::error_code ec;
    if (!std::filesystem::is_regular_file(path, ec)) {
      BOOST_LOG(debug) << "Xbox mode is not offered: " << to_utf8(path.wstring()) << " is not installed";
      return {};
    }
    if (!windows_supports_it()) {
      BOOST_LOG(debug) << "Xbox mode is not offered: Windows does not support it on this PC";
      return {};
    }
    return to_utf8(path.wstring());
  }
}  // namespace platf::xbox_mode
