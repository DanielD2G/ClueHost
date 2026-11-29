## desktop
- Linux and Gamescope: Gamescope V-Sync FIFO recovery now counts decoder-thread queue replacements alongside pacer drops so streams recover cleanly from stuck FIFO queues after source frame-rate changes (#181).
- macOS: On macOS 14 and newer, stream phase lock now uses CADisplayLink vblank latch timing instead of polling SDL display timing (#116), and macOS app bundles report managed install detection and macOS update-check metadata accurately.
- Windows: Direct3D 11 presentation attaches to waitable DXGI flip-model swapchains when available, waits on the frame-latency object before upload and draw work, honors `NIGHTJAR_D3D11_MAX_LATENCY`, and steps aside cleanly after consecutive wait timeouts (`NIGHTJAR_WIN_DIRECTFLIP=0` disables).
