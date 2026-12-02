/**
 * @file src/clue_idle_session.cpp
 * @brief Clue: end a session that was left behind so the host PC gets its screen back.
 */
#include "clue_idle_session.h"

#include "config.h"
#include "globals.h"
#include "logging.h"
#include "process.h"
#include "rtsp.h"

#include <chrono>
#include <optional>

using namespace std::literals;

namespace clue::idle_session {
  namespace {
    constexpr auto kCheckInterval = 5s;

    // Only touched from task_pool's single worker.
    std::optional<std::chrono::steady_clock::time_point> idle_since;

    void tick() {
      const int timeout_secs = config::video.dd.paused_virtual_display_timeout_secs;
      const bool app_running = proc::proc.current_app_id() > 0;
      const bool streaming = rtsp_stream::session_count_no_cleanup() > 0;

      if (timeout_secs <= 0 || !app_running || streaming) {
        idle_since.reset();
      } else {
        const auto now = std::chrono::steady_clock::now();
        if (!idle_since) {
          idle_since = now;
          BOOST_LOG(info) << "Clue: app left running with no stream; ending the session in " << timeout_secs
                          << "s unless a client reconnects";
        } else if (now - *idle_since >= std::chrono::seconds(timeout_secs)) {
          BOOST_LOG(info) << "Clue: no stream for " << timeout_secs
                          << "s; ending the session so the host gets its display back";
          idle_since.reset();
          proc::proc.terminate();
        }
      }

      task_pool.pushDelayed(tick, kCheckInterval);
    }
  }  // namespace

  void start() {
    task_pool.pushDelayed(tick, kCheckInterval);
  }
}  // namespace clue::idle_session
