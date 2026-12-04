/**
 * @file src/platform/windows/control_pipe_server.h
 * @brief Local named pipe server for the control channel.
 */
// macros
#pragma once

// standard includes
#include <chrono>
#include <functional>
#include <memory>
#include <optional>
#include <string>

// local includes
#include "src/control/control_protocol.h"

namespace control {
  /**
   * @brief Serves the line-delimited control protocol on \.\pipe\<name> to local clients.
   *
   * One thread accepts connections (at most 8 at a time) and one thread per connection reads
   * requests, answers them with the dispatcher and writes queued lines. A write that does not
   * complete within 1 s closes that connection only.
   *
   * Access: SYSTEM and Administrators, plus one user (the console user when running as SYSTEM,
   * otherwise the process user) with read/write data rights but not FILE_CREATE_PIPE_INSTANCE.
   * That user's clients must therefore open the pipe with GENERIC_READ | FILE_WRITE_DATA (not
   * GENERIC_WRITE, which includes FILE_CREATE_PIPE_INSTANCE and is denied).
   */
  class pipe_server_t {
  public:
    /// Returns the string SID to grant access to, or nullopt if there is none yet.
    using sid_resolver_t = std::function<std::optional<std::wstring>()>;

    /**
     * @param pipe_name Pipe name without the \.\pipe\ prefix; production uses "ClueHost.Control".
     * @param dispatcher Must outlive the server.
     * @param resolve_sid Empty uses the console/process user as described above. Tests inject one.
     * @param retry_interval How long to wait between attempts to create the pipe.
     */
    pipe_server_t(std::string pipe_name, const dispatcher_t &dispatcher, sid_resolver_t resolve_sid = {}, std::chrono::milliseconds retry_interval = std::chrono::seconds {3});
    ~pipe_server_t();

    pipe_server_t(const pipe_server_t &) = delete;
    pipe_server_t &operator=(const pipe_server_t &) = delete;

    /**
     * @brief Start the server thread, which creates the pipe and accepts clients.
     *
     * Creating the pipe needs a user SID, which does not exist at boot until a user logs on, so
     * the thread retries every retry_interval until it succeeds or stop() is called.
     * @return false only if the thread could not be started (or start() was already called).
     */
    bool
    start();

    /**
     * @brief Cancel all I/O and join every thread. Idempotent.
     */
    void
    stop();

    /**
     * @brief Queue a line (terminated by '\n') for every live connection.
     *
     * Only enqueues and returns: it never blocks on pipe I/O, so it is safe to call while the
     * caller holds its own locks.
     */
    void
    broadcast(const std::string &line);

  private:
    struct impl_t;
    std::unique_ptr<impl_t> impl_;
  };
}  // namespace control
