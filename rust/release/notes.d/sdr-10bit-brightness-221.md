# SDR 10-bit brightness
- **SDR 10-bit brightness on Windows 11 ACM / FP16 SDR desktops (#221):** Stopped dividing SDR FP16 captures by Windows' HDR SDR-content brightness slider or the 100-nit fallback when the display is not in HDR, and explicitly set `Av1OutMatrixCoeff` on AMD AMF AV1 encoders so AV1 10-bit SDR streams keep full brightness and exact color matrix signaling.
