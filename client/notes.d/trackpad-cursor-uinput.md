## en
- **Trackpad cursor visibility on devices with virtual mouse inputs:** Automatic mouse mode and Local mouse cursor now wait for real physical mouse or touchpad input instead of triggering at stream start on OEM `uinput` virtual mouse devices (such as on Samsung, Lenovo, and Android handhelds), keeping the PC cursor visible in Trackpad mode (#262).
- **USB forwarding `SET_CONFIGURATION` diagnostics:** Problem reports now explain when the client USB host controller rejects `SET_CONFIGURATION` with a bandwidth limit (`ENOSPC`, `-28`) (#242).
