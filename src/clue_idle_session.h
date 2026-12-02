/**
 * @file src/clue_idle_session.h
 * @brief Clue: end a session that was left behind so the host PC gets its screen back.
 */
#pragma once

namespace clue::idle_session {
  /**
   * @brief Start watching for an app that keeps running with no stream connected.
   *
   * When an app has been running with no streaming session for
   * `dd_paused_virtual_display_timeout_secs` (ClueHost default: 600 s; 0 disables it), the
   * session is ended exactly like the Web UI's "close app" (proc::proc.terminate()), which
   * removes the virtual display and restores the physical one. This closes the app.
   *
   * Upstream's paused-display timeout never applies to a normal paused app: it keeps its
   * client identity for Resume and the display cleanup returns before scheduling anything.
   */
  void start();
}  // namespace clue::idle_session
