/**
 * @file src/platform/windows/xbox_mode.h
 * @brief Whether this PC can offer the Xbox mode launch mode (src/launch_modes.h), and the
 *        recovery of a session of it that never ended.
 */
#pragma once

#include <string>

namespace platf::xbox_mode {
  /**
   * @brief Find the program that switches Windows into and out of its Xbox mode.
   * @return Its UTF-8 path, or empty when the mode cannot be offered: the helper is not installed
   *         next to the host, or Windows does not support its Xbox mode on this PC.
   */
  std::string helper();

  /**
   * @brief Undo an Xbox mode session that never ended because the host died while it ran.
   * @details Runs `cluehost-xbox-mode.exe recover` as the user and waits for it, so that no new
   *          session can start in between. The program leaves the mode and puts the windows back
   *          only when Windows is still in the mode that session entered; a mode the user entered
   *          is never touched. Does nothing when the program is not installed or nobody is
   *          signed in yet.
   */
  void recover();
}  // namespace platf::xbox_mode
