## desktop
- Fixed Smoothness (and other in-order V-Sync) frame pacing stalling and dropping frames on Linux X11/Xwayland EGL (including Steam Deck Game Mode): in-order V-Sync now presents directly via V-Sync instead of waiting on `EGL_CHROMIUM_sync_control` swap completion before `SDL_RenderPresent`, avoiding stacked 2-refresh pre-present waits and swap-counter lock-in behind gamescope.
