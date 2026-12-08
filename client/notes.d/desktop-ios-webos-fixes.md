## en
- Direct-UDP input now keeps high-polling-rate mice off the ENet fallback path, keeps absolute cursor moves ordered on one channel, and prevents stale analog or motion updates from overriding releases.

## desktop
- Windows and Apple clients: control-socket waits now use high-resolution OS timers with immediate wakeups on input instead of polling sleeps.
- Windows: fixed USB forwarding gamepad event-counter drift after opening or closing forwarded devices, and respected the Steam Controller direct-HID setting when resuming.
- iOS: fixed VideoToolbox decoder recovery after backgrounding, audio resume after system interruptions, deferred suspend handling, Audio-to-Haptics controller routing, and link-local IPv6 addresses.
- webOS TV: added a live once-per-stream warning when the TV's decoder falls behind (#248), fixed audio reload IDR ordering and HDR locking, and removed redundant swap-interval calls.
- Desktop: fixed virtual-pad release masks, macOS texture cache limit, and Audio-to-Haptics downmix and pacer hot-path overhead.
