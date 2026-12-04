## desktop
- Windows V-Sync Balanced and VRR pacing now keep fractional hold anchors in aim-grid coordinates, skip redundant full-viewport 4K clears, cache D3D11 back-buffer render target views, and bound VRR GPU waits to the active scan and frame budget (#275).
- Linux tty/KMS, Wayland, and Gamescope now share a unified HDR display check that refreshes on settings focus and display hotplug, so HDR Auto enables HDR on KMS HDR displays (#276).
- Linux Wayland and Gamescope now step back to an SDR swapchain when starting an SDR stream instead of keeping an HDR swapchain active (#216).
