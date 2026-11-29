## en
- **Smoother recovery and mismatched refresh pacing.** Flushing stale decoder and display-queue state on codec recovery and stream/display rate changes keeps latency down, and Smoothest pacing caps excess queue debt on mismatched refresh rates.
- **Android 15/16 refresh hints in Stream Doctor.** Stream Doctor now surfaces OEM-specific 60 Hz unlock steps when a phone clamps high-refresh streams.
- **Automatic MediaTek and Exynos decoder tuning.** Retired the separate chipset tuning toggle; low-latency keys now probe automatically behind per-decoder hang quarantine, and MediaTek AV1 Dolby Vision stays strictly on safe switch keys.
