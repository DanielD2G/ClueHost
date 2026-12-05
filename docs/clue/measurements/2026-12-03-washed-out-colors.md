# Washed-out colors in the stream (2026-12-03)

The user sees the stream in Clue as "very washed out" compared with the PC desktop. I reviewed both sides of the chain and measured it live with a color pattern. **The video chain delivers the exact colors.** The problem is not in the host or in the client's decoder.

## The chain today

| Stage | What it does | File | Measured value |
|---|---|---|---|
| Virtual display | SDR, 10 bpc, no Advanced Color or ACM | `src/platform/windows/virtual_display_sunshine.cpp:3167` | `hdr_enabled=false active=false active_color_mode=0`; DXGI `RGB_FULL_G22_NONE_P709` |
| `ddx` capture | DDA in BGRA8 | `src/platform/windows/display_vram.cpp` | `Capture format [DXGI_FORMAT_B8G8R8A8_UNORM]` |
| Colorspace choice | Client's `encoderCscMode`: high bits = matrix, bit 0 = range | `src/video_colorspace.cpp:22-79` | `Client dynamicRange: 0`, `SDR (Rec. 709)`, `8-bit`, `Color range: MPEG` |
| RGB → YUV | Standard shader (`saturate`), BT.709 limited-range coefficients (16–235 / 16–240) | `src_assets/windows/assets/shaders/directx/include/convert_yuv420_planar_y_ps_base.hlsl`, `video_colorspace.cpp:125-200` | Unchanged from Sunshine. SDR→PQ and TrueHDR only run in HDR streams |
| NVENC VUI | `videoSignalTypePresentFlag=1`, BT.709 primaries/transfer/matrix, `videoFullRangeFlag=0` | `src/nvenc/nvenc_base.cpp:545-559` | HEVC P1 |
| Client: request | Rec. 709 (API ≥ 26), limited range (`checkbox_full_range` `false` by default) | Clue `MediaCodecDecoderRenderer.java:470-485`, `PreferenceConfiguration.java:107` | — |
| Client: decoder | `KEY_COLOR_RANGE=LIMITED`, `KEY_COLOR_STANDARD=BT709`, `KEY_COLOR_TRANSFER=SDR_VIDEO` | `MediaCodecDecoderRenderer.java:513-535` | `c2.qti` output: `color-standard=1 color-range=2 color-transfer=3` |
| Client: presentation | Direct `SurfaceView`, no GL or HDR | `Game.java:301` | Layer with dataspace `0x10810000` (BT709, SMPTE170M, limited range), HWC composition |
| Tablet display (TB323FU) | — | — | `ColorMode::SRGB`, no HDR layers. The panel supports HDR10/HLG at 750 nits |

## Measurement

Real Desktop session (3040×1904, 165 fps, HEVC), full-screen HTML pattern on the host and `adb exec-out screencap` on the tablet. The capture takes the SurfaceFlinger composition, that is, after the decoder and the YUV→RGB conversion:

| Sent | Received |
|---|---|
| `000000` | `000000` |
| `ffffff` | `ffffff` |
| `ff0000` | `ff0100` |
| `00ff00` | `00ff01` |
| `0000ff` | `0100ff` |
| `808080` | `808080` |
| `ffff00` | `feff00` |
| `00ffff` | `00feff` |
| `ff00ff` | `ff00fe` |
| `202020` | `1f1f1f` |
| `e0e0e0` | `dfdfdf` |
| `c04020` | `bf401f` |

The maximum error is ±1, which is the expected rounding for 8 bits with 4:2:0. Black and white arrive intact (no range error), the primaries saturate fully (no gamut or matrix error) and the mid grays match (no double gamma).

## Ruled out

- **Limited range shown as full, or the reverse:** black would arrive as ~16 and white as ~235. They arrive as 0 and 255.
- **Crossed 601/709 matrix:** the primaries and `c04020` would be off by several values. They aren't.
- **HDR/PQ shown as SDR, or SDR in an HDR dataspace:** the stream is SDR end to end and there are no HDR layers on the tablet.
- **Windows ACM/WCG on the virtual display**, even though its EDID advertises BT.2020 primaries: Advanced Color is inactive, the capture comes out in BGRA8 and `MonitorDataStore` has no `AutoColorManagementEnabled` for any `SMKD1CE…` monitor.

## Remaining causes, in order

Neither can be seen with a screenshot, because both are after the framebuffer:

1. **The PC reference is enhanced.** The physical monitor (`GSM81CD…`, LG) has `HDREnabled=1`. In HDR, games with Auto HDR or RTX HDR look much brighter and more saturated than the SDR version the virtual display receives. NVIDIA desktop settings (digital vibrance, gamma) are applied when scanning out the physical monitor's output and never reach the capture, and the same goes for the monitor's own picture mode ("vivid", native gamut). **How to confirm:** show the same pattern or the same scene on the LG with HDR off and digital vibrance at 50 %, and compare.
2. **Tablet color mode.** SurfaceFlinger is in `ColorMode::SRGB`, with exact colorimetry. The `NATIVE` mode (Lenovo usually calls it "vivid") stretches sRGB to the panel's full gamut. The change affects the whole system, not just Clue. **How to confirm:** change the color mode in the tablet's Settings → Display and look at the stream again.

## Fix

No code change is needed in the host or in Clue: the SDR chain is exact and has no extra per-frame cost. If the difference is cause 1, the fix that preserves what the user sees on the PC is **enabling HDR in Clue**. The tablet supports HDR10 and the host already converts the SDR desktop to PQ (with RTX HDR TrueHDR if active). The per-frame cost is a Main10 encode and the conversion to P010, which must be measured against the baseline before making it the default. If the difference is cause 2, changing the tablet setting is enough.

## HDR measured

Real Desktop session with **Enable HDR (Experimental)** turned on in Clue's settings. I didn't change any default in the code. I used the same resolution and fps as the SDR baseline: 3040×1904, HEVC, ~155 fps of stream on the panel at 60 Hz. The host showed an animated pattern ([`pattern.html`](2026-12-03-washed-out-colors/pattern.html)). Latency comes from Clue's `measure.sh` tool (SurfaceFlinger frametimeline and `ClueTrace` trace) and from the host log.

### HDR10/PQ end to end

| Stage | Evidence |
|---|---|
| Host: virtual display | Advanced Color on during the session |
| Host: capture | `R16G16B16A16_FLOAT` (FP16) instead of BGRA8 |
| Host: colorspace | Rec. 2020 + ST 2084 (PQ), 10 bits, HDR metadata with 1015 nits peak |
| Host: NVENC | HEVC P1 **Main10** |
| Client: `c2.qti` decoder | `color-standard=6` (BT2020), `color-transfer=6` (ST2084) |
| Client: Clue | `Display HDR mode enabled` |
| Tablet: layer in SurfaceFlinger | dataspace `BT2020_ITU_PQ`, `whitePointNits≈606` |

### SDR → HDR latency

| Metric | SDR | HDR |
|---|---|---|
| NVENC encode (mean, host log) | 1.42 ms | 1.44 ms |
| Snapshot → encode (host) | 0.13 ms | 0.14 ms |
| Decode p50 / p95 / p99 | 2.70 / 3.63 / 4.17 ms | 2.72 / 3.59 / 4.11 ms |
| Queue → screen p50 / p90 / p99 | 19.76 / 22.21 / 26.36 ms | 19.87 / 22.24 / 25.58 ms |
| SF cadence at 1× | 99.6 % | 99.8 % |

The differences are within run-to-run noise: **HDR has no measurable latency cost** on either the host or the client. The raw lines are in [`measure-sdr.txt`](2026-12-03-washed-out-colors/measure-sdr.txt) and [`measure-hdr.txt`](2026-12-03-washed-out-colors/measure-hdr.txt).

### Screenshots

- [`screencap-sdr.png`](2026-12-03-washed-out-colors/screencap-sdr.png): identical to the pattern (±1), same as in the measurement above.
- [`screencap-hdr.png`](2026-12-03-washed-out-colors/screencap-hdr.png): `screencap` converts HDR layers to sRGB with the SurfaceFlinger tone mapper, so it **doesn't show what the panel emits**. In that conversion white ends up at `c8c9c9`, gray `808080` at `666666`, `e0e0e0` at `b1b1b1` and `c04020` at `8d3d29`. The primaries look less saturated (red `b92623`, green `57c83e`, blue `170bbe`). A screenshot can't tell whether the image also looks darker on the panel or whether it's only an effect of the conversion. Finding out requires measuring the panel with a colorimeter or comparing by eye.

### Recommendation

**Don't enable HDR by default.** With HDR, Windows maps the desktop and SDR games to exact sRGB inside the PQ container: they gain no saturation or brightness over the SDR stream, which is already exact. All it adds is one more tone conversion on the tablet (SDR→PQ on the host, PQ→panel in SF), and we can't verify its result with screenshots. The setting is worth **turning on manually for games with native HDR or RTX HDR**, since its latency cost is zero. So the washed-out colors complaint still has the two causes above (the enhanced reference on the PC and the tablet's color mode), and HDR doesn't solve it on the desktop.
