# Colores apagados en el stream (2026-12-03)

El usuario ve el stream en Clue "muy apagado" frente al escritorio de la PC. Revisé los dos lados de la cadena y la medí en vivo con un patrón de color. **La cadena de video entrega los colores exactos.** El problema no está en el host ni en el decoder del cliente.

## La cadena hoy

| Etapa | Qué hace | Archivo | Valor medido |
|---|---|---|---|
| Pantalla virtual | SDR, 10 bpc, sin Advanced Color ni ACM | `src/platform/windows/virtual_display_sunshine.cpp:3167` | `hdr_enabled=false active=false active_color_mode=0`; DXGI `RGB_FULL_G22_NONE_P709` |
| Captura `ddx` | DDA en BGRA8 | `src/platform/windows/display_vram.cpp` | `Capture format [DXGI_FORMAT_B8G8R8A8_UNORM]` |
| Elección de colorspace | `encoderCscMode` del cliente: bits altos = matriz, bit 0 = rango | `src/video_colorspace.cpp:22-79` | `Client dynamicRange: 0`, `SDR (Rec. 709)`, `8-bit`, `Color range: MPEG` |
| RGB → YUV | Shader estándar (`saturate`), coeficientes BT.709 rango limitado (16–235 / 16–240) | `src_assets/windows/assets/shaders/directx/include/convert_yuv420_planar_y_ps_base.hlsl`, `video_colorspace.cpp:125-200` | Sin cambios respecto de Sunshine. SDR→PQ y TrueHDR solo corren en streams HDR |
| VUI de NVENC | `videoSignalTypePresentFlag=1`, primarios/transferencia/matriz BT.709, `videoFullRangeFlag=0` | `src/nvenc/nvenc_base.cpp:545-559` | HEVC P1 |
| Cliente: pedido | Rec. 709 (API ≥ 26), rango limitado (`checkbox_full_range` en `false` por defecto) | Clue `MediaCodecDecoderRenderer.java:470-485`, `PreferenceConfiguration.java:107` | — |
| Cliente: decoder | `KEY_COLOR_RANGE=LIMITED`, `KEY_COLOR_STANDARD=BT709`, `KEY_COLOR_TRANSFER=SDR_VIDEO` | `MediaCodecDecoderRenderer.java:513-535` | Salida de `c2.qti`: `color-standard=1 color-range=2 color-transfer=3` |
| Cliente: presentación | `SurfaceView` directo, sin GL ni HDR | `Game.java:301` | Capa con dataspace `0x10810000` (BT709, SMPTE170M, rango limitado), composición por HWC |
| Pantalla de la tablet (TB323FU) | — | — | `ColorMode::SRGB`, sin capas HDR. El panel soporta HDR10/HLG a 750 nits |

## Medición

Sesión Desktop real (3040×1904, 165 fps, HEVC), patrón HTML a pantalla completa en el host y `adb exec-out screencap` en la tablet. La captura toma la composición de SurfaceFlinger, es decir, después del decoder y de la conversión YUV→RGB:

| Enviado | Recibido |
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

El error máximo es ±1, que es el redondeo esperable de 8 bits con 4:2:0. Negro y blanco llegan enteros (no hay error de rango), los primarios saturan al máximo (no hay error de gama ni de matriz) y los grises intermedios coinciden (no hay doble gamma).

## Descartado

- **Rango limitado mostrado como completo, o al revés:** el negro llegaría como ~16 y el blanco como ~235. Llegan 0 y 255.
- **Matriz 601/709 cruzada:** los primarios y el `c04020` se desviarían varios valores. No se desvían.
- **HDR/PQ mostrado como SDR, o SDR en un dataspace HDR:** el stream es SDR de punta a punta y no hay capas HDR en la tablet.
- **ACM/WCG de Windows en la pantalla virtual**, aunque su EDID anuncia primarios BT.2020: Advanced Color está inactivo, la captura sale en BGRA8 y `MonitorDataStore` no tiene `AutoColorManagementEnabled` para ningún monitor `SMKD1CE…`.

## Causas que quedan, en orden

Ninguna se puede ver con una captura de pantalla, porque las dos están después del framebuffer:

1. **La referencia de la PC está realzada.** El monitor físico (`GSM81CD…`, LG) tiene `HDREnabled=1`. En HDR, los juegos con Auto HDR o RTX HDR se ven con mucho más brillo y saturación que la versión SDR que recibe la pantalla virtual. Los ajustes de escritorio de NVIDIA (vibración digital, gamma) se aplican al escanear la salida del monitor físico y nunca llegan a la captura, lo mismo que el modo de imagen del propio monitor ("vívido", gama nativa). **Cómo confirmarlo:** poner el mismo patrón o la misma escena en el LG con HDR apagado y la vibración digital en 50 %, y comparar.
2. **Modo de color de la tablet.** SurfaceFlinger está en `ColorMode::SRGB`, con colorimetría exacta. El modo `NATIVE` (en Lenovo suele llamarse "vívido") estira el sRGB a toda la gama del panel. El cambio afecta a todo el sistema, no solo a Clue. **Cómo confirmarlo:** cambiar el modo de color en Ajustes → Pantalla de la tablet y volver a mirar el stream.

## Arreglo

No hace falta cambiar código en el host ni en Clue: la cadena SDR es exacta y no tiene costo extra por frame. Si la diferencia es la causa 1, la solución que conserva lo que el usuario ve en la PC es **activar HDR en Clue**. La tablet soporta HDR10 y el host ya convierte el escritorio SDR a PQ (con RTX HDR TrueHDR si está activo). El costo por frame es un encode Main10 y la conversión a P010, que hay que medir contra la línea base antes de dejarlo como valor por defecto. Si la diferencia es la causa 2, alcanza con cambiar el ajuste de la tablet.

## HDR medido

Sesión Desktop real con **Enable HDR (Experimental)** activado en los ajustes de Clue. No cambié ningún valor por defecto en el código. Usé la misma resolución y los mismos fps que la línea base SDR: 3040×1904, HEVC, ~155 fps de stream sobre el panel a 60 Hz. En el host había un patrón animado ([`pattern.html`](2026-12-03-washed-out-colors/pattern.html)). La latencia viene de la herramienta `measure.sh` de Clue (frametimeline de SurfaceFlinger y traza `ClueTrace`) y del log del host.

### HDR10/PQ de punta a punta

| Etapa | Evidencia |
|---|---|
| Host: pantalla virtual | Advanced Color activado durante la sesión |
| Host: captura | `R16G16B16A16_FLOAT` (FP16) en vez de BGRA8 |
| Host: colorspace | Rec. 2020 + ST 2084 (PQ), 10 bits, metadatos HDR con 1015 nits de pico |
| Host: NVENC | HEVC P1 **Main10** |
| Cliente: decoder `c2.qti` | `color-standard=6` (BT2020), `color-transfer=6` (ST2084) |
| Cliente: Clue | `Display HDR mode enabled` |
| Tablet: capa en SurfaceFlinger | dataspace `BT2020_ITU_PQ`, `whitePointNits≈606` |

### Latencia SDR → HDR

| Métrica | SDR | HDR |
|---|---|---|
| Encode NVENC (media, log del host) | 1.42 ms | 1.44 ms |
| Snapshot → encode (host) | 0.13 ms | 0.14 ms |
| Decode p50 / p95 / p99 | 2.70 / 3.63 / 4.17 ms | 2.72 / 3.59 / 4.11 ms |
| Cola → pantalla p50 / p90 / p99 | 19.76 / 22.21 / 26.36 ms | 19.87 / 22.24 / 25.58 ms |
| Cadencia de SF en 1× | 99.6 % | 99.8 % |

Las diferencias quedan dentro del ruido entre corridas: **HDR no tiene un costo de latencia medible** ni en el host ni en el cliente. Las líneas crudas están en [`measure-sdr.txt`](2026-12-03-washed-out-colors/measure-sdr.txt) y [`measure-hdr.txt`](2026-12-03-washed-out-colors/measure-hdr.txt).

### Capturas

- [`screencap-sdr.png`](2026-12-03-washed-out-colors/screencap-sdr.png): idéntica al patrón (±1), igual que en la medición de arriba.
- [`screencap-hdr.png`](2026-12-03-washed-out-colors/screencap-hdr.png): `screencap` convierte las capas HDR a sRGB con el tone mapper de SurfaceFlinger, así que **no muestra lo que emite el panel**. En esa conversión el blanco queda en `c8c9c9`, el gris `808080` en `666666`, el `e0e0e0` en `b1b1b1` y el `c04020` en `8d3d29`. Los primarios se ven menos saturados (rojo `b92623`, verde `57c83e`, azul `170bbe`). Con una captura no se puede saber si en el panel la imagen también se ve más oscura o si solo es un efecto de la conversión. Para saberlo hace falta medir el panel con un colorímetro o comparar a ojo.

### Recomendación

**No activar HDR por defecto.** Con HDR, Windows mapea el escritorio y los juegos SDR al sRGB exacto dentro del contenedor PQ: no ganan saturación ni brillo frente al stream SDR, que ya es exacto. Lo único que se agrega es una conversión de tono más en la tablet (SDR→PQ en el host, PQ→panel en SF), y no podemos verificar su resultado con capturas. El ajuste conviene **activarlo a mano para juegos con HDR nativo o RTX HDR**, porque su costo de latencia es nulo. Por lo tanto, la queja de colores apagados sigue teniendo las dos causas de arriba (la referencia realzada en la PC y el modo de color de la tablet), y HDR no la resuelve en el escritorio.
