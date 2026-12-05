/**
 * @file src/platform/windows/xbox_mode.h
 * @brief Whether this PC can offer the Xbox mode launch mode (src/launch_modes.h).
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
}  // namespace platf::xbox_mode
