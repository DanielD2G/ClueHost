/**
 * @file src/platform/windows/audio_devices.h
 * @brief Lists the audio output devices the `audio_sink` setting can name.
 */
#pragma once

// standard includes
#include <string>
#include <vector>

namespace platf {
  struct audio_device_t {
    /// Endpoint ID, e.g. "{0.0.0.00000000}.{29dd7668-...}": the first thing `audio_sink`
    /// is matched against (see find_device_id in audio.cpp).
    std::string id;
    /// Endpoint friendly name, e.g. "Speakers (Realtek(R) Audio)".
    std::string name;
  };

  /**
   * @brief Active render endpoints, in the order Windows reports them.
   * @details Initializes COM (multithreaded) on the calling thread for the duration of the call.
   *          Returns an empty list when the endpoints cannot be enumerated.
   */
  std::vector<audio_device_t> enumerate_audio_sinks();
}  // namespace platf
