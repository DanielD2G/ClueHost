## en
- **3rd stylus button and eraser tip customization.** Styluses that report `BUTTON_TERTIARY` (0x04) now route through the configurable Tertiary button mapping on both native pen and fallback paths, and custom Tail mappings now trigger when touching the screen with a `TOOL_TYPE_ERASER` eraser tip (nightjar#283).
- **Direct numeric entry in HDR display calibration.** Tap **Enter values** (or the luminance readout) on the HDR calibration screen to type black floor, peak brightness, and full-frame sustained nits directly (nightjar#272).
- **Maximize screen brightness in HDR.** Added an optional setting under Video to temporarily raise screen brightness to maximum during active HDR streams and restore your normal brightness on SDR, pause, or exit (Rubylight#232).
- **Option to disable Wake-on-LAN.** Added a **Wake-on-LAN** toggle under Streaming → Connection (on Android and Desktop) so you can prevent Nightjar from sending any Wake-on-LAN packets (nightjar#299).
