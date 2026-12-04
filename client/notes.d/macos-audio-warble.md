## desktop
- Fixed intermittent underwater audio warble on macOS by raising stream thread QoS and socket service types, inhibiting App Nap and timer coalescing during streams, keeping Opus decoder state synchronized across dropped packets, fading packet-loss concealment cleanly, holding burst-grown jitter cushions with hysteresis, and refreshing the device buffer period on audio output hotplug.
