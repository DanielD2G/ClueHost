## en
- Fractional V-Sync is now on by default for even cadence on 2x-4x displays (60 fps on 120 Hz measured 0.00% >±4 ms jitter vs 5.66% off on Android; zero overhead on 1:1 or VRR streams).
- Android async decoding and Balanced 60-on-120 Hz pacing eliminate double-judder pairs and reduce client-caused >±4 ms outliers to 0.05% at 120 Hz.

## desktop
- Fixed Fractional V-Sync 3-refresh stalls on Windows D3D11 by compensating compositor deadline offsets, holding 60 fps on 120 Hz windowed displays at 60.00-60.01 fps with 0.42-0.43 ms p95 cadence error (vs 40.17 fps and 98.75% >±4 ms before).
- Fixed Fractional V-Sync staying suppressed when VRR falls back to V-Sync in windowed mode, engaging 2-refresh cadence automatically with default VRR enabled (0.00%-0.38% >±4 ms across 60-on-120 Hz runs).
- Stopped windowed VRR streams from waiting on the scan line or holding DXGI presents when falling back to V-Sync, and fixed the Linux PyroWave GPU decode timeout build error.
