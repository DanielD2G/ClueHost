## en
- Fixed a crash when starting AV1 Dolby Vision streams on Android if the device's Dolby Vision decoder fails on the first frame; Nightjar now falls back cleanly to standard AV1 HDR10 instead of closing.
- Auto-forwarded USB controllers (such as the Steam Controller 2026 wireless puck) are no longer claimed by the built-in USB driver before forwarding attaches, and USB forwarding diagnostics now appear in problem reports.
- Stopped refresh-rate recovery from fighting 60 Hz step-downs on 60 fps streams or keeping an ineffective recovery heartbeat running on phones whose system policy locks the display to 60 Hz.
