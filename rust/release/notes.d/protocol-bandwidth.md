# PyroWave bitrate and small receive-buffer pacing
- **PyroWave bitrates up to 8 Gbps.** Raised the PyroWave bitrate ceiling from 2 Gbps to 8 Gbps with 64-bit bps math for high-refresh 10 GbE links, while keeping H.264, HEVC, and AV1 within their 2 Gbps hardware encoder limit.
- **Smoother bursts for small client receive buffers.** Reads the client's granted UDP receive buffer size (`x-rl-video[0].recvBufKiB`) during RTSP setup and caps packet pacing, segmented batch size, and keyframe bursts when the OS grants less than 2 MiB, leaving large-buffer clients unchanged.
