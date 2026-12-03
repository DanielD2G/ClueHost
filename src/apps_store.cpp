/**
 * @file src/apps_store.cpp
 * @brief Reads and writes the real apps.json and cover files for the control channel.
 */
// standard includes
#include <atomic>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <stdexcept>

// local includes
#include "apps_store.h"
#include "config.h"
#include "confighttp.h"
#include "control/control_protocol.h"
#include "file_handler.h"
#include "logging.h"
#include "platform/common.h"
#include "process.h"

#ifdef _WIN32
  #include "platform/windows/image_convert.h"
#endif

namespace apps_store {
  namespace fs = std::filesystem;

  nlohmann::json load() {
    std::lock_guard lock {confighttp::apps_file_mutex()};
    auto tree = nlohmann::json::parse(file_handler::read_file(config::stream.file_apps.c_str()));
    if (!tree.is_object()) {
      throw std::runtime_error("the apps file is not a JSON object");
    }
    const auto original = tree;
    // A null or numeric uuid would make migrate_apps throw: drop it so a new one is generated.
    tree = drop_invalid_uuids(std::move(tree));
    // Same normalization the web UI's app list does: every app gets a uuid (so the pipe can
    // address it) and the remote-session apps exist unless the user removed them.
    proc::migrate_apps(&tree, nullptr);
    confighttp::ensure_remote_session_apps(tree);
    if (tree != original) {
      try {
        store(tree);
      } catch (const std::exception &e) {
        BOOST_LOG(warning) << "apps_store: could not persist the normalized apps file: " << e.what();
      }
    }
    return tree;
  }

  void store(nlohmann::json file_tree) {
    std::lock_guard lock {confighttp::apps_file_mutex()};
    // No re-sort: the pipe keeps the order apps.reorder set. refresh_client_apps_cache throws
    // std::invalid_argument when the change would invalidate a Remote Monitor profile.
    if (!confighttp::refresh_client_apps_cache(file_tree, false)) {
      throw std::runtime_error("the apps file could not be written");
    }
  }

#ifdef _WIN32
  namespace {
    fs::path covers_dir() {
      const auto dir = platf::appdata() / "covers";
      std::error_code ec;
      fs::create_directories(dir, ec);
      if (ec) {
        throw std::runtime_error("could not create the covers folder: " + ec.message());
      }
      return dir;
    }

    /// A file name part no other set_cover in this process uses at the same time.
    std::string unique_suffix() {
      static std::atomic<std::uint64_t> counter {0};
      return std::to_string(++counter);
    }
  }  // namespace
#endif

  std::string stage_cover(const std::string &uuid, const std::string &bytes, const std::string &ext, std::size_t max_png_bytes) {
#ifdef _WIN32
    const auto dir = covers_dir();
    std::error_code ec;
    // The caller checked that uuid only holds letters, digits, '-' and '_'.
    const auto suffix = unique_suffix();
    const auto src = dir / ("app_" + uuid + "_src_" + suffix + "." + ext);
    const auto staged = dir / ("app_" + uuid + "_new_" + suffix + ".png");
    {
      std::ofstream out(src, std::ios::binary | std::ios::trunc);
      out.write(bytes.data(), static_cast<std::streamsize>(bytes.size()));
      if (!out) {
        out.close();
        fs::remove(src, ec);
        throw std::runtime_error("could not write the cover");
      }
    }

    // Convert to a staged file, so a failure keeps the current cover.
    const bool converted = platf::img::convert_to_png_96dpi(src.wstring(), staged.wstring());
    fs::remove(src, ec);
    if (!converted) {
      fs::remove(staged, ec);
      throw control::command_error("invalid_image", "the cover could not be read as an image");
    }
    const auto size = fs::file_size(staged, ec);
    if (ec || size > max_png_bytes) {
      fs::remove(staged, ec);
      throw control::command_error("too_large", "the cover is too large once converted to PNG");
    }
    return staged.string();
#else
    (void) uuid;
    (void) bytes;
    (void) ext;
    (void) max_png_bytes;
    throw std::runtime_error("covers are only supported on Windows");
#endif
  }

  std::string commit_cover(const std::string &uuid, const std::string &staged) {
#ifdef _WIN32
    const auto dst = covers_dir() / ("app_" + uuid + ".png");
    std::error_code ec;
    fs::copy_file(staged, dst, fs::copy_options::overwrite_existing, ec);
    std::error_code ignored;
    fs::remove(staged, ignored);
    if (ec) {
      throw std::runtime_error("could not save the cover: " + ec.message());
    }
    return dst.string();
#else
    (void) uuid;
    (void) staged;
    throw std::runtime_error("covers are only supported on Windows");
#endif
  }

  void discard_cover(const std::string &staged) {
    std::error_code ignored;
    fs::remove(staged, ignored);
  }

  std::optional<std::string> read_cover(const std::string &image_path) {
    const auto validated = proc::validate_app_image_path(image_path);
    if (validated == DEFAULT_APP_IMAGE_PATH) {
      return std::nullopt;
    }
    return proc::read_validated_app_image(validated);
  }
}  // namespace apps_store
