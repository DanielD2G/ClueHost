/**
 * @file tests/unit/platform/windows/test_control_pipe_server.cpp
 * @brief Tests for the control channel named pipe server, with real pipe clients.
 */
#include "src/platform/windows/control_pipe_server.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <optional>
#include <string>
#include <string_view>

#include <gtest/gtest.h>
#include <windows.h>

namespace {
  using namespace std::chrono_literals;
  using clock_type = std::chrono::steady_clock;

  std::string
  unique_pipe_name() {
    static std::atomic<int> counter {0};
    return "ClueHost.Control.Test." + std::to_string(GetCurrentProcessId()) + "." + std::to_string(counter++);
  }

  control::dispatcher_t
  echo_dispatcher() {
    control::dispatcher_t d;
    d.add("echo", [](const nlohmann::json &args) {
      return args;
    });
    return d;
  }

  std::string
  request(int id, std::string_view cmd = "echo") {
    return nlohmann::json {{"id", id}, {"cmd", cmd}, {"args", {{"n", id}}}}.dump() + "\n";
  }

  DWORD
  remaining_ms(clock_type::time_point deadline) {
    const auto now = clock_type::now();
    if (now >= deadline) {
      return 0;
    }
    return static_cast<DWORD>(std::chrono::duration_cast<std::chrono::milliseconds>(deadline - now).count());
  }

  /// Minimal overlapped pipe client with bounded waits.
  class client_t {
  public:
    client_t() {
      event_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    }

    ~client_t() {
      close();
      CloseHandle(event_);
    }

    client_t(const client_t &) = delete;
    client_t &operator=(const client_t &) = delete;

    bool
    connect(const std::string &name, std::chrono::milliseconds timeout = 2000ms) {
      const std::wstring path = L"\\\\.\\pipe\\" + std::wstring(name.begin(), name.end());
      const auto deadline = clock_type::now() + timeout;
      while (true) {
        handle_ = CreateFileW(path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, nullptr);
        if (handle_ != INVALID_HANDLE_VALUE) {
          return true;
        }
        const auto err = GetLastError();
        if (err != ERROR_PIPE_BUSY && err != ERROR_FILE_NOT_FOUND) {
          return false;
        }
        if (remaining_ms(deadline) == 0) {
          return false;
        }
        // The server creates its next listening instance shortly after a connect.
        if (err == ERROR_PIPE_BUSY) {
          WaitNamedPipeW(path.c_str(), (std::max)(remaining_ms(deadline), DWORD {1}));
        } else {
          Sleep(5);
        }
      }
    }

    void
    close() {
      if (handle_ != INVALID_HANDLE_VALUE) {
        CancelIoEx(handle_, nullptr);
        CloseHandle(handle_);
        handle_ = INVALID_HANDLE_VALUE;
      }
    }

    bool
    write_all(std::string_view data, std::chrono::milliseconds timeout = 5000ms) {
      OVERLAPPED ov {};
      ov.hEvent = event_;
      ResetEvent(event_);
      if (!WriteFile(handle_, data.data(), static_cast<DWORD>(data.size()), nullptr, &ov) && GetLastError() != ERROR_IO_PENDING) {
        return false;
      }
      if (WaitForSingleObject(event_, static_cast<DWORD>(timeout.count())) != WAIT_OBJECT_0) {
        CancelIoEx(handle_, &ov);
        DWORD ignored = 0;
        GetOverlappedResult(handle_, &ov, &ignored, TRUE);
        return false;
      }
      DWORD written = 0;
      return GetOverlappedResult(handle_, &ov, &written, FALSE) && written == data.size();
    }

    /// Read one '\n'-terminated line. Returns nullopt on timeout or EOF (see eof()).
    std::optional<std::string>
    read_line(std::chrono::milliseconds timeout = 2000ms) {
      const auto deadline = clock_type::now() + timeout;
      while (true) {
        if (auto pos = buffer_.find('\n'); pos != std::string::npos) {
          auto line = buffer_.substr(0, pos);
          buffer_.erase(0, pos + 1);
          return line;
        }
        char chunk[65536];
        OVERLAPPED ov {};
        ov.hEvent = event_;
        ResetEvent(event_);
        if (!ReadFile(handle_, chunk, sizeof(chunk), nullptr, &ov) && GetLastError() != ERROR_IO_PENDING) {
          eof_ = true;
          return std::nullopt;
        }
        if (WaitForSingleObject(event_, remaining_ms(deadline)) != WAIT_OBJECT_0) {
          CancelIoEx(handle_, &ov);
          DWORD got = 0;
          if (GetOverlappedResult(handle_, &ov, &got, TRUE) && got > 0) {
            buffer_.append(chunk, got);
            continue;
          }
          return std::nullopt;
        }
        DWORD got = 0;
        if (!GetOverlappedResult(handle_, &ov, &got, FALSE)) {
          eof_ = true;
          return std::nullopt;
        }
        buffer_.append(chunk, got);
      }
    }

    /// Wait until the server closes the connection (reads and discards data).
    bool
    wait_eof(std::chrono::milliseconds timeout = 2000ms) {
      const auto deadline = clock_type::now() + timeout;
      while (!eof_ && remaining_ms(deadline) > 0) {
        buffer_.clear();
        read_line(std::chrono::milliseconds(remaining_ms(deadline)));
      }
      return eof_;
    }

    bool
    eof() const {
      return eof_;
    }

  private:
    HANDLE handle_ = INVALID_HANDLE_VALUE;
    HANDLE event_ = nullptr;
    std::string buffer_;
    bool eof_ = false;
  };

  nlohmann::json
  parse(const std::optional<std::string> &line) {
    if (!line) {
      return nullptr;
    }
    return nlohmann::json::parse(*line, nullptr, false);
  }
}  // namespace

TEST(ControlPipeServer, request_response_roundtrip) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t c;
  ASSERT_TRUE(c.connect(name));
  ASSERT_TRUE(c.write_all(request(7)));
  const auto resp = parse(c.read_line());
  ASSERT_TRUE(resp.is_object());
  EXPECT_EQ(resp["id"], 7);
  EXPECT_EQ(resp["ok"], true);
  EXPECT_EQ(resp["result"]["n"], 7);
}

TEST(ControlPipeServer, two_clients_are_served_independently) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t a;
  client_t b;
  ASSERT_TRUE(a.connect(name));
  ASSERT_TRUE(b.connect(name));

  // Two requests in one write from B, one from A, interleaved.
  ASSERT_TRUE(b.write_all(request(20) + request(21)));
  ASSERT_TRUE(a.write_all(request(10)));

  EXPECT_EQ(parse(a.read_line())["id"], 10);
  EXPECT_EQ(parse(b.read_line())["id"], 20);
  EXPECT_EQ(parse(b.read_line())["id"], 21);
}

TEST(ControlPipeServer, broadcast_reaches_all_clients) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t a;
  client_t b;
  ASSERT_TRUE(a.connect(name));
  ASSERT_TRUE(b.connect(name));
  // A round-trip on each guarantees the server registered both connections.
  ASSERT_TRUE(a.write_all(request(1)));
  ASSERT_TRUE(b.write_all(request(2)));
  ASSERT_TRUE(a.read_line());
  ASSERT_TRUE(b.read_line());

  const auto event = control::event_line("test.event", {{"x", 1}});
  server.broadcast(event);

  const auto expected = event.substr(0, event.size() - 1);
  EXPECT_EQ(a.read_line(), expected);
  EXPECT_EQ(b.read_line(), expected);
}

TEST(ControlPipeServer, oversized_line_drops_only_that_client) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t a;
  client_t b;
  ASSERT_TRUE(a.connect(name));
  ASSERT_TRUE(b.connect(name));

  // The server may close A before the whole write is consumed, so the write result is not checked.
  a.write_all(std::string(control::MAX_LINE_BYTES + 1, 'x'));
  EXPECT_TRUE(a.wait_eof());

  ASSERT_TRUE(b.write_all(request(5)));
  EXPECT_EQ(parse(b.read_line())["id"], 5);
}

TEST(ControlPipeServer, stalled_client_does_not_block_broadcast) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t a;  // never reads
  client_t b;
  ASSERT_TRUE(a.connect(name));
  ASSERT_TRUE(b.connect(name));
  ASSERT_TRUE(b.write_all(request(1)));
  ASSERT_TRUE(b.read_line());

  const std::string payload(4096, 'p');
  const auto event = control::event_line("test.bulk", {{"p", payload}});
  const auto count = (4u << 20) / event.size() + 1;

  const auto start = clock_type::now();
  for (std::size_t i = 0; i < count; ++i) {
    server.broadcast(event);
  }
  server.broadcast(control::event_line("test.last", nlohmann::json::object()));

  // B drains everything and sees the last event within 3 s, even though A is stalled.
  bool got_last = false;
  while (!got_last && clock_type::now() - start < 3s) {
    const auto line = b.read_line(std::chrono::milliseconds(remaining_ms(start + 3s)));
    if (!line) {
      break;
    }
    got_last = parse(line)["event"] == "test.last";
  }
  EXPECT_TRUE(got_last);
  EXPECT_LT(clock_type::now() - start, 3s);
}

TEST(ControlPipeServer, stop_is_prompt_with_connected_clients) {
  const auto d = echo_dispatcher();
  const auto name = unique_pipe_name();
  control::pipe_server_t server {name, d};
  ASSERT_TRUE(server.start());

  client_t a;
  client_t b;
  ASSERT_TRUE(a.connect(name));
  ASSERT_TRUE(b.connect(name));
  ASSERT_TRUE(a.write_all(request(1)));
  ASSERT_TRUE(a.read_line());
  // B has a half line pending and stops reading; the server also has a broadcast queued for it.
  ASSERT_TRUE(b.write_all("{\"id\":"));
  server.broadcast(control::event_line("test.event", nlohmann::json::object()));

  const auto start = clock_type::now();
  server.stop();
  EXPECT_LT(clock_type::now() - start, 2s);
  EXPECT_TRUE(a.wait_eof());

  // Idempotent.
  server.stop();
}
