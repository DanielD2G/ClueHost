## desktop
- Fixed high-refresh PyroWave streams above 2 Gbps (such as 4K 141 Hz on 2.5 GbE) switching prematurely to GF(2^16) FEC when each frame still fits fast GF(2^8) record framing, and eliminated per-frame GF(2^16) receive buffer allocations and header memmoves.
