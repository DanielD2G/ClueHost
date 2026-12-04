/**
 * @file src/platform/windows/control_pipe_server.cpp
 * @brief Local named pipe server for the control channel.
 *
 * Threading: one accept thread, plus one thread per connection that owns every read and write
 * on its pipe. Responses and broadcasts go through the connection's outbound queue, so
 * broadcast() only enqueues and never does pipe I/O on the caller's thread.
 */
// standard includes
#include <atomic>
#include <chrono>
#include <cstddef>
#include <deque>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <system_error>
#include <thread>
#include <utility>
#include <vector>

// platform includes
#ifndef WIN32_LEAN_AND_MEAN
  #define WIN32_LEAN_AND_MEAN
#endif
#include <winsock2.h>
#include <Windows.h>
#include <sddl.h>
#include <WtsApi32.h>

// local includes
#include "control_pipe_server.h"
#include "src/logging.h"

namespace control {
  namespace {
    constexpr DWORD MAX_CONNECTIONS = 8;
    constexpr DWORD PIPE_BUFFER_BYTES = 64 * 1024;
    constexpr DWORD WRITE_TIMEOUT_MS = 1000;
    constexpr DWORD RETRY_DELAY_MS = 1000;
    /// A client that falls this far behind is dropped instead of growing the queue without bound.
    constexpr std::size_t MAX_QUEUED_BYTES = 8 << 20;

    struct handle_closer_t {
      void
      operator()(HANDLE h) const {
        if (h && h != INVALID_HANDLE_VALUE) {
          CloseHandle(h);
        }
      }
    };

    using unique_handle_t = std::unique_ptr<void, handle_closer_t>;

    unique_handle_t
    make_event(bool manual_reset) {
      return unique_handle_t {CreateEventW(nullptr, manual_reset ? TRUE : FALSE, FALSE, nullptr)};
    }

    std::wstring
    widen(const std::string &s) {
      if (s.empty()) {
        return {};
      }
      const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
      std::wstring out(static_cast<std::size_t>(n), L'\0');
      MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), out.data(), n);
      return out;
    }

    /// Copy the TokenUser of a token into storage; returns the SID inside it or nullptr.
    PSID
    token_user_sid(HANDLE token, std::vector<BYTE> &storage) {
      DWORD size = 0;
      GetTokenInformation(token, TokenUser, nullptr, 0, &size);
      if (GetLastError() != ERROR_INSUFFICIENT_BUFFER || size == 0) {
        return nullptr;
      }
      storage.resize(size);
      if (!GetTokenInformation(token, TokenUser, storage.data(), size, &size)) {
        return nullptr;
      }
      const PSID sid = reinterpret_cast<TOKEN_USER *>(storage.data())->User.Sid;
      return IsValidSid(sid) ? sid : nullptr;
    }

    /**
     * @brief SID allowed to use the pipe besides SYSTEM and Administrators.
     *
     * Running as SYSTEM, it is the user of the active console session; otherwise (development)
     * it is the user of this process. Failures are logged at debug level because the server
     * retries this until a user logs on, and reports the outcome itself.
     */
    std::optional<std::wstring>
    resolve_client_sid() {
      HANDLE raw = nullptr;
      if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw)) {
        BOOST_LOG(debug) << "Control pipe: OpenProcessToken failed, error=" << GetLastError();
        return std::nullopt;
      }
      unique_handle_t process_token {raw};

      std::vector<BYTE> storage;
      PSID sid = token_user_sid(process_token.get(), storage);
      if (!sid) {
        BOOST_LOG(debug) << "Control pipe: could not read the process user SID, error=" << GetLastError();
        return std::nullopt;
      }

      unique_handle_t user_token;
      if (IsWellKnownSid(sid, WinLocalSystemSid)) {
        const DWORD session = WTSGetActiveConsoleSessionId();
        if (session == 0xFFFFFFFF) {
          BOOST_LOG(debug) << "Control pipe: no active console session";
          return std::nullopt;
        }
        raw = nullptr;
        if (!WTSQueryUserToken(session, &raw)) {
          BOOST_LOG(debug) << "Control pipe: WTSQueryUserToken failed for session " << session << ", error=" << GetLastError();
          return std::nullopt;
        }
        user_token.reset(raw);
        sid = token_user_sid(user_token.get(), storage);
        if (!sid) {
          BOOST_LOG(debug) << "Control pipe: could not read the console user SID, error=" << GetLastError();
          return std::nullopt;
        }
      }

      LPWSTR text = nullptr;
      if (!ConvertSidToStringSidW(sid, &text)) {
        BOOST_LOG(debug) << "Control pipe: ConvertSidToStringSidW failed, error=" << GetLastError();
        return std::nullopt;
      }
      std::wstring out {text};
      LocalFree(text);
      return out;
    }
  }  // namespace

  struct pipe_server_t::impl_t {
    struct connection_t {
      unique_handle_t pipe;
      unique_handle_t wake = make_event(false);  ///< Signalled when the outbound queue has work.
      std::mutex mutex;
      std::deque<std::string> outbound;
      std::size_t queued_bytes = 0;
      bool overflowed = false;
      std::atomic<bool> finished {false};
      std::thread thread;
    };

    std::string name;
    std::wstring path;
    const dispatcher_t &dispatcher;
    sid_resolver_t resolve_sid;  ///< Empty: resolve_client_sid().
    std::chrono::milliseconds retry_interval;
    unique_handle_t stop_event = make_event(true);
    unique_handle_t slot_event = make_event(false);  ///< Signalled when a connection ends.
    PSECURITY_DESCRIPTOR security = nullptr;

    std::mutex lifecycle_mutex;
    bool started = false;
    bool stopped = false;
    std::thread accept_thread;

    std::mutex connections_mutex;
    std::vector<std::shared_ptr<connection_t>> connections;

    impl_t(std::string pipe_name, const dispatcher_t &d, sid_resolver_t resolver, std::chrono::milliseconds retry):
        name(std::move(pipe_name)),
        path(L"\\\\.\\pipe\\" + widen(name)),
        dispatcher(d),
        resolve_sid(std::move(resolver)),
        retry_interval(retry) {}

    ~impl_t() {
      if (security) {
        LocalFree(security);
      }
    }

    HANDLE
    create_instance(bool first) {
      SECURITY_ATTRIBUTES sa {sizeof(sa), security, FALSE};
      DWORD open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
      if (first) {
        // Fail instead of joining a pipe someone else created first under our name.
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
      }
      const HANDLE h = CreateNamedPipeW(path.c_str(), open_mode, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, MAX_CONNECTIONS, PIPE_BUFFER_BYTES, PIPE_BUFFER_BYTES, 0, &sa);
      return h == INVALID_HANDLE_VALUE ? nullptr : h;
    }

    static void
    enqueue(connection_t &c, const std::string &line) {
      {
        std::lock_guard lock {c.mutex};
        if (c.overflowed) {
          return;
        }
        if (c.queued_bytes + line.size() > MAX_QUEUED_BYTES) {
          c.overflowed = true;
          c.outbound.clear();
          c.queued_bytes = 0;
        } else {
          c.outbound.push_back(line);
          c.queued_bytes += line.size();
        }
      }
      SetEvent(c.wake.get());
    }

    void
    broadcast(const std::string &line) {
      std::lock_guard lock {connections_mutex};
      for (const auto &c : connections) {
        if (!c->finished) {
          enqueue(*c, line);
        }
      }
    }

    /// Write one line, waiting at most WRITE_TIMEOUT_MS. False closes the connection.
    bool
    write_line(connection_t &c, OVERLAPPED &ov, const std::string &line) {
      ResetEvent(ov.hEvent);
      ov.Offset = ov.OffsetHigh = 0;
      if (!WriteFile(c.pipe.get(), line.data(), static_cast<DWORD>(line.size()), nullptr, &ov) && GetLastError() != ERROR_IO_PENDING) {
        return false;
      }
      HANDLE waits[] = {stop_event.get(), ov.hEvent};
      const DWORD r = WaitForMultipleObjects(2, waits, FALSE, WRITE_TIMEOUT_MS);
      DWORD written = 0;
      if (r != WAIT_OBJECT_0 + 1) {
        CancelIoEx(c.pipe.get(), &ov);
        GetOverlappedResult(c.pipe.get(), &ov, &written, TRUE);
        if (r == WAIT_TIMEOUT) {
          BOOST_LOG(warning) << "Control pipe: a client did not read for 1 s; closing it";
        }
        return false;
      }
      return GetOverlappedResult(c.pipe.get(), &ov, &written, FALSE) && written == line.size();
    }

    /// Write everything queued. False closes the connection.
    bool
    flush(connection_t &c, OVERLAPPED &ov) {
      while (true) {
        std::string line;
        {
          std::lock_guard lock {c.mutex};
          if (c.overflowed) {
            BOOST_LOG(warning) << "Control pipe: a client fell too far behind; closing it";
            return false;
          }
          if (c.outbound.empty()) {
            return true;
          }
          line = std::move(c.outbound.front());
          c.outbound.pop_front();
          c.queued_bytes -= line.size();
        }
        if (!write_line(c, ov, line)) {
          return false;
        }
      }
    }

    /**
     * @brief Answer the complete lines in partial, starting the search at search_from.
     * @return false if a line is longer than MAX_LINE_BYTES.
     */
    bool
    handle_lines(connection_t &c, std::string &partial, std::size_t search_from) {
      std::size_t start = 0;
      std::size_t pos;
      while ((pos = partial.find('\n', search_from)) != std::string::npos) {
        std::string_view line {partial.data() + start, pos - start};
        start = search_from = pos + 1;
        if (line.size() > MAX_LINE_BYTES) {
          return false;
        }
        if (!line.empty() && line.back() == '\r') {
          line.remove_suffix(1);
        }
        if (!line.empty()) {
          // Through the queue, so responses stay ordered with broadcasts.
          enqueue(c, dispatcher.handle_line(line));
        }
      }
      partial.erase(0, start);
      return partial.size() <= MAX_LINE_BYTES;
    }

    void
    run_connection(connection_t &c) {
      const auto read_event = make_event(true);
      const auto write_event = make_event(true);
      OVERLAPPED read_ov {};
      read_ov.hEvent = read_event.get();
      OVERLAPPED write_ov {};
      write_ov.hEvent = write_event.get();
      std::vector<char> chunk(PIPE_BUFFER_BYTES);
      std::string partial;
      bool read_pending = false;

      while (true) {
        if (!read_pending) {
          ResetEvent(read_ov.hEvent);
          if (!ReadFile(c.pipe.get(), chunk.data(), static_cast<DWORD>(chunk.size()), nullptr, &read_ov) && GetLastError() != ERROR_IO_PENDING) {
            break;  // the client went away
          }
          read_pending = true;
        }

        HANDLE waits[] = {stop_event.get(), read_ov.hEvent, c.wake.get()};
        const DWORD r = WaitForMultipleObjects(3, waits, FALSE, INFINITE);
        if (r == WAIT_OBJECT_0 + 1) {
          read_pending = false;
          DWORD got = 0;
          if (!GetOverlappedResult(c.pipe.get(), &read_ov, &got, FALSE)) {
            break;  // EOF or broken pipe
          }
          const auto search_from = partial.size();
          partial.append(chunk.data(), got);
          if (!handle_lines(c, partial, search_from)) {
            BOOST_LOG(warning) << "Control pipe: a client sent a line over " << MAX_LINE_BYTES << " bytes; closing it";
            break;
          }
          if (!flush(c, write_ov)) {
            break;
          }
        } else if (r == WAIT_OBJECT_0 + 2) {
          if (!flush(c, write_ov)) {
            break;
          }
        } else {
          break;  // stop requested or wait failure
        }
      }

      if (read_pending) {
        CancelIoEx(c.pipe.get(), &read_ov);
        DWORD ignored = 0;
        GetOverlappedResult(c.pipe.get(), &read_ov, &ignored, TRUE);
      }
      DisconnectNamedPipe(c.pipe.get());
      c.pipe.reset();
      {
        std::lock_guard lock {c.mutex};
        c.outbound.clear();
        c.queued_bytes = 0;
      }
      c.finished = true;
      SetEvent(slot_event.get());
    }

    /// Join the threads of finished connections and drop them. Returns how many are still live.
    std::size_t
    reap() {
      std::vector<std::shared_ptr<connection_t>> done;
      std::size_t live = 0;
      {
        std::lock_guard lock {connections_mutex};
        for (auto it = connections.begin(); it != connections.end();) {
          if ((*it)->finished) {
            done.push_back(std::move(*it));
            it = connections.erase(it);
          } else {
            ++live;
            ++it;
          }
        }
      }
      for (const auto &c : done) {
        c->thread.join();
      }
      return live;
    }

    /// Wait for a client on instance. Returns false if stop was requested (instance is closed).
    bool
    wait_for_client(unique_handle_t &instance, bool &connected) {
      const auto event = make_event(true);
      OVERLAPPED ov {};
      ov.hEvent = event.get();
      connected = false;
      if (ConnectNamedPipe(instance.get(), &ov)) {
        connected = true;
        return true;
      }
      switch (GetLastError()) {
        case ERROR_PIPE_CONNECTED:
          connected = true;
          return true;
        case ERROR_IO_PENDING:
          break;
        default:
          return true;  // e.g. the client already closed; try a fresh instance
      }
      HANDLE waits[] = {stop_event.get(), ov.hEvent};
      const DWORD r = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
      DWORD ignored = 0;
      if (r != WAIT_OBJECT_0 + 1) {
        CancelIoEx(instance.get(), &ov);
        GetOverlappedResult(instance.get(), &ov, &ignored, TRUE);
        instance.reset();
        return false;
      }
      connected = GetOverlappedResult(instance.get(), &ov, &ignored, FALSE) != FALSE;
      return true;
    }

    bool
    stop_requested(DWORD wait_ms) {
      return WaitForSingleObject(stop_event.get(), wait_ms) == WAIT_OBJECT_0;
    }

    void
    accept_loop(unique_handle_t instance) {
      while (true) {
        if (!instance) {
          // A listening instance counts toward MAX_CONNECTIONS, so only create one when a slot is free.
          while (reap() >= MAX_CONNECTIONS) {
            HANDLE waits[] = {stop_event.get(), slot_event.get()};
            if (WaitForMultipleObjects(2, waits, FALSE, INFINITE) != WAIT_OBJECT_0 + 1) {
              return;
            }
          }
          if (stop_requested(0)) {
            return;
          }
          instance.reset(create_instance(false));
          if (!instance) {
            BOOST_LOG(error) << "Control pipe: CreateNamedPipeW failed, error=" << GetLastError();
            if (stop_requested(RETRY_DELAY_MS)) {
              return;
            }
            continue;
          }
        }

        bool connected = false;
        if (!wait_for_client(instance, connected)) {
          return;
        }
        if (!connected) {
          instance.reset();
          continue;
        }

        auto c = std::make_shared<connection_t>();
        c->pipe = std::move(instance);
        c->thread = std::thread([this, c] {
          run_connection(*c);
        });
        std::lock_guard lock {connections_mutex};
        connections.push_back(std::move(c));
      }
    }

    /**
     * @brief Resolve the client SID, build the ACL and create the first instance.
     * @param why Set to the reason on failure, for rate-limited logging by the caller.
     */
    unique_handle_t
    try_create_first_instance(std::string &why) {
      const auto sid = resolve_sid ? resolve_sid() : resolve_client_sid();
      if (!sid) {
        why = "no user SID to grant access to yet (no user logged on?)";
        return {};
      }
      // The user gets read/write data, attributes and EA, READ_CONTROL and SYNCHRONIZE, but not
      // FILE_CREATE_PIPE_INSTANCE (0x4, part of GW), so it cannot create rogue server instances.
      const std::wstring sddl = L"D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0012019B;;;" + *sid + L")";
      if (security) {
        LocalFree(security);
        security = nullptr;
      }
      if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.c_str(), SDDL_REVISION_1, &security, nullptr)) {
        why = "could not build the security descriptor, error=" + std::to_string(GetLastError());
        security = nullptr;
        return {};
      }
      unique_handle_t first {create_instance(true)};
      if (!first) {
        why = "could not create the pipe, error=" + std::to_string(GetLastError());
      }
      return first;
    }

    /// Retry until the first instance exists. Returns false if stop was requested first.
    bool
    wait_for_first_instance(unique_handle_t &instance) {
      std::string last_why;
      while (true) {
        std::string why;
        instance = try_create_first_instance(why);
        if (instance) {
          BOOST_LOG(info) << "Control pipe: listening on \\\\.\\pipe\\" << name;
          return true;
        }
        // Log once per distinct reason; at boot this repeats until a user logs on.
        if (why != last_why) {
          BOOST_LOG(warning) << "Control pipe: \\\\.\\pipe\\" << name << " not created: " << why
                             << "; retrying every " << retry_interval.count() << " ms";
          last_why = std::move(why);
        }
        if (stop_requested(static_cast<DWORD>(retry_interval.count()))) {
          return false;
        }
      }
    }

    bool
    start() {
      std::lock_guard lifecycle {lifecycle_mutex};
      if (started) {
        return false;
      }
      if (!stop_event || !slot_event) {
        BOOST_LOG(error) << "Control pipe: CreateEventW failed, error=" << GetLastError();
        return false;
      }
      try {
        accept_thread = std::thread([this] {
          unique_handle_t first;
          if (wait_for_first_instance(first)) {
            accept_loop(std::move(first));
          }
        });
      } catch (const std::system_error &e) {
        BOOST_LOG(error) << "Control pipe: could not start its thread: " << e.what();
        return false;
      }
      started = true;
      return true;
    }

    void
    stop() {
      std::lock_guard lifecycle {lifecycle_mutex};
      if (!started || stopped) {
        return;
      }
      stopped = true;
      SetEvent(stop_event.get());
      accept_thread.join();

      std::vector<std::shared_ptr<connection_t>> all;
      {
        std::lock_guard lock {connections_mutex};
        all.swap(connections);
      }
      for (const auto &c : all) {
        c->thread.join();
      }
    }
  };

  pipe_server_t::pipe_server_t(std::string pipe_name, const dispatcher_t &dispatcher, sid_resolver_t resolve_sid, std::chrono::milliseconds retry_interval):
      impl_(std::make_unique<impl_t>(std::move(pipe_name), dispatcher, std::move(resolve_sid), retry_interval)) {}

  pipe_server_t::~pipe_server_t() {
    stop();
  }

  bool
  pipe_server_t::start() {
    return impl_->start();
  }

  void
  pipe_server_t::stop() {
    impl_->stop();
  }

  void
  pipe_server_t::broadcast(const std::string &line) {
    impl_->broadcast(line);
  }
}  // namespace control
