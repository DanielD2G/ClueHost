/**
 * @file src/platform/windows/control_pipe_server.h
 * @brief Local named pipe server for the control channel.
 */
// macros
#pragma once

// standard includes
#include <memory>
#include <string>

// local includes
#include "src/control/control_protocol.h"

namespace control {
  /**
   * @brief Serves the line-delimited control protocol on \\.\pipe\<name> to local clients.
   *
   * One thread accepts connections (at most 8 at a time) and one thread per connection reads
   * requests, answers them with the dispatcher and writes queued lines. A write that does not
   * complete within 1 s closes that connection only.
   */
  class pipe_server_t {
  public:
    /**
     * @param pipe_name Pipe name without the \\.\pipe\ prefix; production uses "ClueHost.Control".
     * @param dispatcher Must outlive the server.
     */
    pipe_server_t(std::string pipe_name, const dispatcher_t &dispatcher);
    ~pipe_server_t();

    pipe_server_t(const pipe_server_t &) = delete;
    pipe_server_t &operator=(const pipe_server_t &) = delete;

    /**
     * @brief Create the first pipe instance and start the threads.
     * @return false if the first instance could not be created (no client SID, name taken, ...).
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
