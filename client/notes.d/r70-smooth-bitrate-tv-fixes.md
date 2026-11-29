## en
- Recommended settings rows (HDR, Stream smoothness, Picture quality) now only update their own option instead of resetting custom bitrate, resolution, frame rate, or codec (#184).
- Fixed Android Smoothest video stalling or dropping frames at 120 fps by keeping frame-rendered callbacks active on 1:1 refresh streams and giving hardware decode a 20 ms floor before catch-up drops (#176).
- Restored the 100 ms imperceptible compositor keepalive for manual "Keep TV video smooth" on Google TV Streamer 4K and escalated automatic TV recovery when stalls persist (#219).
