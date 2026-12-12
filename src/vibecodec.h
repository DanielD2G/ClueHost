#pragma once

#include <windows.h>
#include <d3d11.h>
#include <filesystem>
#include <vector>
#include <cstdint>

namespace vibecodec {
  // The installation directory is the opt-in. Never search PATH or a client-supplied path.
  inline std::filesystem::path directory() {
    wchar_t exe[32768];
    const auto length = GetModuleFileNameW(nullptr, exe, 32768);
    if (!length || length == 32768) return {};
    return std::filesystem::path(exe).parent_path() / "vibecodec";
  }

  class adapter {
    using open_fn = void *(*)(const wchar_t *);
    using encode_fn = int (*)(void *, ID3D11Texture2D *, int, std::uint8_t *, std::uint32_t);
    using close_fn = void (*)(void *);
    HMODULE library {};
    open_fn open {};
    encode_fn encode {};
    close_fn close {};
    void *session {};

  public:
    adapter() {
      auto dir = directory();
      if (dir.empty()) return;
      library = LoadLibraryExW((dir / "vbc2host.dll").c_str(), nullptr,
                               LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
      if (!library) return;
      open = reinterpret_cast<open_fn>(GetProcAddress(library, "vbc2_open_v1"));
      encode = reinterpret_cast<encode_fn>(GetProcAddress(library, "vbc2_encode_v1"));
      close = reinterpret_cast<close_fn>(GetProcAddress(library, "vbc2_close_v1"));
    }
    adapter(const adapter &) = delete;
    adapter &operator=(const adapter &) = delete;
    ~adapter() {
      if (session) close(session);
      if (library) FreeLibrary(library);
    }
    bool available() const {
      if (!open || !encode || !close) return false;
      std::error_code error;
      const auto dir = directory() / "shaders";
      for (auto shader : {"search", "refine", "analyze", "threshold", "pack", "restore",
                          "restore16", "palette", "unpalette", "intra", "refresh", "nv12in", "nv12out"}) {
        if (!std::filesystem::is_regular_file(dir / (std::string(shader) + ".spv"), error)) return false;
      }
      return true;
    }
    bool start() {
      if (!session && available()) session = open((directory() / "shaders").c_str());
      return session != nullptr;
    }
    bool frame(ID3D11Texture2D *texture, bool refresh, std::vector<std::uint8_t> &bytes, bool &independent) {
      if (!session || !texture) return false;
      bytes.resize(360016);
      const auto n = encode(session, texture, refresh, bytes.data(), static_cast<std::uint32_t>(bytes.size()));
      if (n <= 16 || n > static_cast<int>(bytes.size())) return false;
      bytes.resize(n);
      independent = bytes[8] == 4 || bytes[8] == 5;
      return !refresh || independent;
    }
  };

  inline bool available() {
    static const bool installed = adapter().available();
    return installed;
  }

  inline bool profile(int format, int width, int height, int fps, int depth, int chroma, int kbps) {
    return format == 2 && width == 3040 && height == 1904 && fps == 165 &&
           depth == 0 && chroma == 0 && kbps == 300000;
  }
}  // namespace vibecodec
