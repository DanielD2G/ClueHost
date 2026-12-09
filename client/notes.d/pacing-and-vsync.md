## shared
- Aligned frame-pacing presets (Balanced, Lowest delay, Smoothest) across desktop and Android so VRR, V-Sync, and even-cadence pacing match each preset cleanly.
## desktop
- Split V-Sync and Fractional V-Sync into independent toggles under Refresh rate so you can override either one even when using Balanced or Smoothest frame pacing.
## android
- Improved Vulkan, PyroWave, and MediaCodec V-Sync pacing in Balanced and Smoothest modes to keep latency low and drop stale frames.
