/**
 * @file src/platform/windows/clue_vdd_health.cpp
 * @brief Clue: detect a virtual display driver that fell back to software rendering.
 */
#include "clue_vdd_health.h"

// clang-format off
#include <windows.h>
#include <tlhelp32.h>
// clang-format on

#include <cwchar>

namespace clue::vdd_health {
  namespace {
    struct handle_closer {
      HANDLE h;
      ~handle_closer() {
        if (h && h != INVALID_HANDLE_VALUE) {
          CloseHandle(h);
        }
      }
    };

    /// Returns {hosts the driver, has WARP loaded} for one process.
    std::pair<bool, bool> inspect_modules(DWORD pid) {
      handle_closer snap {CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid)};
      if (snap.h == INVALID_HANDLE_VALUE) {
        return {false, false};
      }
      MODULEENTRY32W module {};
      module.dwSize = sizeof(module);
      bool driver = false;
      bool warp = false;
      for (BOOL ok = Module32FirstW(snap.h, &module); ok; ok = Module32NextW(snap.h, &module)) {
        if (_wcsicmp(module.szModule, L"sunshinevirtualdisplaydriver.dll") == 0) {
          driver = true;
        } else if (_wcsicmp(module.szModule, L"D3D10Warp.dll") == 0) {
          warp = true;
        }
      }
      return {driver, warp};
    }
  }  // namespace

  status_t query() {
    status_t status {};
    handle_closer snap {CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)};
    if (snap.h == INVALID_HANDLE_VALUE) {
      return status;
    }
    PROCESSENTRY32W entry {};
    entry.dwSize = sizeof(entry);
    for (BOOL ok = Process32FirstW(snap.h, &entry); ok; ok = Process32NextW(snap.h, &entry)) {
      if (_wcsicmp(entry.szExeFile, L"WUDFHost.exe") != 0) {
        continue;
      }
      const auto [driver, warp] = inspect_modules(entry.th32ProcessID);
      if (!driver) {
        continue;
      }
      status.driver_host_found = true;
      status.software_rendering = warp;
      handle_closer process {OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, entry.th32ProcessID)};
      if (process.h) {
        DWORD handles = 0;
        if (GetProcessHandleCount(process.h, &handles)) {
          status.handle_count = handles;
        }
      }
      break;
    }
    return status;
  }

  std::optional<std::string> problem_message(const status_t &status) {
    if (!status.driver_host_found) {
      return std::nullopt;
    }
    if (status.software_rendering) {
      return "The host's virtual display driver is rendering in software, so motion will stutter "
             "(about 50 fps). Restart the host PC to recover it.";
    }
    if (status.handle_count > kLeakingHandleCount) {
      return "The host's virtual display driver is leaking resources and will soon render in software "
             "(stutter). Restart the host PC when convenient.";
    }
    return std::nullopt;
  }
}  // namespace clue::vdd_health
