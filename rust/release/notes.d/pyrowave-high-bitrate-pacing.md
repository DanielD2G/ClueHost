# High-bitrate network pacing
- **Restored multi-gigabit packet pacing throughput (PyroWave 4K120 / 2.5GbE+).** Fixed a 7.0.4 regression where clamping per-batch send slack and timer wake lead to half the batch interval forced a ~500 µs Windows waitable-timer sleep on every sub-500 µs batch, capping high-bitrate streams around ~900 Mbps with elevated send latency and frame drops (#211).
