# ClueHost — roadmap

ClueHost es el host propio de [Clue](https://github.com/DanielD2G/Clue): un fork de Vibepollo (`Nonary/Vibepollo`, GPL-3.0) que parte del tag **2.24.0** de `canary`, la misma versión que corre hoy en la PC de referencia. Valen las reglas de `ClueClient/AGENTS.md`:

- Ninguna optimización entra sin medición contra la línea base.
- La entrada tiene prioridad sobre el video y el audio.
- Ninguna cola del pipeline crece más allá de un frame.
- Los clientes Moonlight y Artemis de serie siguen funcionando. Toda mejora que necesite al cliente se negocia como extensión opcional.

Acordado con el usuario el 2026-12-02: fase 0 primero, después **entrada**, después **captura y fluidez**, y al final las extensiones.

## Dónde está hoy la latencia

Mediciones de Clue (TB323FU a 165 Hz, HEVC 150 Mbps, Vibepollo P1 con split-frame forzado):

| Tramo | p50 | Fuente |
|---|---|---|
| Host, de `snapshot` a antes del envío (`hostLatency01ms`) | 1.5 ms | `frames.csv` |
| Red y ensamblado | ~0–2 ms | traza de Clue |
| Decode | 2.7 ms | traza de Clue |
| Frame completo → pantalla real | 17.4 ms | SurfaceFlinger |
| Botón → frame en cola (POCO Pad, 120 Hz) | 33 ms, de los cuales ~22 ms son "host + red" sin desglosar | `photon.sh` |

`hostLatency01ms` **no incluye** la espera de la grilla de captura ni el envío, así que subestima la latencia real del host (ver F2).

## Camino caliente del host (2.24.0)

| Etapa | Qué hace | Archivo | Evaluación |
|---|---|---|---|
| Captura DDA | Duerme hasta una grilla fija a los fps del cliente y después hace `snapshot(0ms)` | `src/platform/windows/display_base.cpp:509-546` | Media espera de período en promedio (~3 ms a 165 fps), uno en el peor caso. No entra en `hostLatency` |
| Captura DDA | `AcquireNextFrame` bloqueante, `CopyResource` con keyed mutex | `display_base.cpp:341`, `display_vram.cpp:2714` | Bien |
| Captura WGC | Helper fuera de proceso: hasta 3 copias, 2 saltos y 2 keyed mutex | `tools/sunshine_wgc_capture.cpp:1867-2016` | Se usa `ddx`; fuera del camino |
| Conversión | Pixel shader en otro dispositivo, `AcquireSync(0,3000)` | `display_vram.cpp:507-680` | Bien |
| Prioridad de GPU | REALTIME (HIGH con HAGS salvo `nv_realtime_hags`) | `display_base.cpp:1134-1179` | Bien |
| Captura → encode | `safe::event_t` de un solo lugar, el más nuevo pisa | `src/video.h:113`, `video.cpp:3424` | Bien (sin cola) |
| NVENC | P1, ULL, CBR, VBV de 1 frame, sin B-frames, sincrónico con un frame en vuelo | `src/nvenc/nvenc_base.cpp:385-498, 940-1083` | Bien. Split-frame y two-pass ya configurados en `sunshine.conf` |
| Encode → envío | `queue_t` de 32 que se vacía al desbordar; salto a `videoBroadcastThread` | `video.cpp:3737-3765`, `stream.cpp:2414` | Un salto de hilo; 2–3 memcpy de frame completo |
| FEC | RS por bloque en el hilo de envío, asigna por bloque | `stream.cpp:1302-1378` | Bien |
| Pacing | 800 Mbps fijos, el frame siguiente espera la cola del anterior | `stream.cpp:2752, 2955, 3102` | ~0.3 ms por frame a 1 GbE: bajo |
| Entrada | Un solo hilo de `task_pool`, prioridad normal, compartido con otras tareas | `src/main.cpp:725`, `src/input.cpp:2081-2219` | **Riesgo**: la entrada puede esperar detrás de otras tareas |
| Control ENet | `iterate(5ms o 150ms)`, un evento por pasada | `stream.cpp:2295` | El rumble puede esperar hasta 150 ms sin tráfico entrante |
| Audio | WASAPI compartido (~10 ms), Opus de 5 ms | `platform/windows/audio.cpp:410` | Aceptable |
| Extensiones | `x-ss-video.captureTiming` (timestamp de captura + sync de reloj), FEC status `0x5502`, RFI | `rtsp.cpp:2169`, `stream.cpp:1744` | Base para F3 |

## Estado (2026-12-02)

| Fase | Estado | Detalle |
|---|---|---|
| F0 build e instalación | Hecho | MSYS2 UCRT64 + .NET 8 SDK; `tools/clue/install.sh`, `setup-admin.ps1` (firewall + `ClueHostService`), `switch.ps1` |
| F0 línea base A/A | Hecho, 1 corrida por host | ClueHost = Apollo dentro de 0.1 ms. El contenido no llegó a 165 fps (ver informe) |
| F0.4 instrumentación | Parcial | Logs present→snapshot y recepción→inyección. Falta el log por frame de encode/envío |
| F1 entrada | Implementado | Hilo propio de alta prioridad. En reposo, recepción→inyección = 0.03 ms. Falta A/B con contención |
| F2 follow-present | Implementado, apagado por defecto | En el host, −2 ms de present→snapshot. Con reloj sincronizado (F3), captura→pantalla no cambia (±1 ms entre rondas) |
| F3 captureTiming | Hecho (instrumentación) | ClueHost manda el present de DWM y Clue (`feat/capture-timing`) negocia, sincroniza el reloj y registra captura→completo (p50 ~5 ms) y captura→pantalla. Falta el reporte de fase de vsync y el feedback por frame |
| Solo Windows | Hecho (archivos enteros) | Rama `clue/windows-only` integrada. Quedan bloques `#ifdef` en archivos compartidos y submódulos de Linux |
| App nativa, etapa 1 | Hecho | `cluehost-app.exe` (Rust/GPUI) con pipe de control `\\.\pipe\ClueHost.Control`, bandeja y la sección Emparejar (diseño "Momento"). `install.sh` la instala. A/B: el host no cambia (hostLatency 1.7 / 2.0 ms en los dos builds) |
| App nativa, etapas 2–4 | Hecho | Páginas Apps, Video, Display, Input, Audio, Advanced, Logs y Maintenance, en inglés. Los ajustes salen de `assets/clue/settings_schema.json` (comandos `settings.*`, `devices.*`); apps por `apps.*` con portadas en base64; logs por `logs.read` (offset + `file_id` que cambia al rotar); estado por `maintenance.status`; buscar actualizaciones contra GitHub releases (solo aviso y link). `cluehostctl call <cmd> [json]` para probar el pipe a mano |

Informes: [measurements/2026-12-02-f0-f1-f2.md](measurements/2026-12-02-f0-f1-f2.md), [measurements/2026-12-02-f3-capture-timing.md](measurements/2026-12-02-f3-capture-timing.md) y [measurements/2026-12-03-native-ui-stage1.md](measurements/2026-12-03-native-ui-stage1.md).

## Fases

### F0 — Arranque y línea base

1. **Compilar en Windows.** MSYS2 UCRT64 con los paquetes de `ci-windows.yml` y `cmake -B build -G Ninja`. Sin WebRTC ni drivers propios: se reusan los drivers de la instalación de Apollo.
2. **Instalar sin pisar Apollo.** Paquete portable (`package_portable`) en `C:\ClueHost`, con config propia y las credenciales copiadas, para que la tablet ya emparejada lo reconozca. Para cambiar de host: se detiene `ApolloService`, se corre ClueHost y después se restaura el servicio. `tools/clue/` trae scripts para cambiar en los dos sentidos.
3. **Línea base.** Con `ClueClient/tools/sweep.sh 120 "forceh265 150000 165"`, dos corridas contra Vibepollo 2.24.0 de serie y dos contra ClueHost sin cambios, alternadas. El build propio tiene que dar lo mismo que el oficial (control A/A). Para la entrada, `photon.sh` con `tools/host/gamepad-photon.html`.
4. **Instrumentación del host.** Log por frame (capture → encode → primer y último paquete enviado) y por evento de entrada (recepción → inyección), para desglosar lo que hoy `hostLatency01ms` no ve.

**Riesgo:** bajo. El build local puede diferir del oficial (WebRTC, TrueHDR, firma), y eso lo detecta el A/A.

### F1 — Entrada (prioridad máxima)

- **Hilo de entrada propio** con prioridad alta (y MMCSS), en lugar del `task_pool` compartido. El procesamiento y la inyección pasan apenas llega el paquete; el coalescing de `batch()` solo actúa si el hilo se atrasa.
- **Instrumentación:** recepción ENet → `SendInput`/ViGEm, con p50 y p99 en el log.
- **Medición:** `photon.sh` 100 pulsaciones × 2 corridas por variante, alternadas, más el tramo recepción → inyección del log.
- **Ganancia esperada:** bajar el p99 de entrada cuando el `task_pool` está ocupado. En reposo, el p50 puede no moverse.
- **Riesgo:** bajo. Hay que mantener el orden de los eventos y el contrato con VHF y ViGEm.

### F2 — Captura que sigue al present (fluidez y latencia de video)

- Con DDA, en vez de dormir hasta la grilla y muestrear, esperar el frame con `AcquireNextFrame(timeout)` y mandarlo apenas llega. La grilla queda solo como tope de tasa: si llega antes del próximo slot, se manda igual y el slot se corre. Va detrás de una opción de config, así se puede comparar A/B.
- **Medición:** `hostLatency01ms` no captura esta mejora. Se mide con el desfase present → snapshot del nuevo log del host y, del lado del cliente, con completo → pantalla y cadencia de SurfaceFlinger (`sweep.sh`).
- **Ganancia esperada:** ~media espera de período en promedio (~3 ms a 165 fps) entre el present del juego y la captura.
- **Riesgo:** medio. Con contenido de escritorio a 660 Hz (display virtual a 4×) puede subir la tasa de frames o el jitter del timestamp. Se protege con el tope de tasa.

### F3 — Extensiones host↔cliente (`x-clue-*`)

- **Reporte de fase de vsync** del cliente al host: el host alinea su grilla de captura/encode a la fase del panel y elimina el batido de relojes (ciclo de ~50 s a 120.02 fps).
- **Feedback por frame:** completado y presentación por frame. Sirve para el control de tasa y para cerrar el lazo de latencia.
- Se negocia en el SDP con prefijo propio, después de las líneas de serie, y con un rango de tipos de control propio (por ejemplo `0x7A00`–`0x7AFF`). Se reusa el sync de reloj de `captureTiming`.
- **Medición:** cadencia de SurfaceFlinger (repeticiones por minuto) y completo → pantalla.
- **Riesgo:** medio. Necesita cambios en `moonlight-common-c` del cliente.

### Más adelante

- **Solo Windows.** ClueHost se desarrolla únicamente para Windows (decisión del 2026-12-02). Se puede borrar el código de Linux, macOS y FreeBSD (`src/platform/linux`, `src/platform/macos`, sus workflows y empaquetados) cuando convenga. Mientras tanto no se lo mantiene ni se lo prueba.
- Envío pipelineado por slices (slice i → bloque FEC i), si NVENC en Blackwell entrega salida parcial.
- Pacing según el enlace real en vez de 800 Mbps fijos (ganancia chica a 1 GbE).
- FEC adaptativo con el reporte `0x5502` y LTR con ACK.
- Captura IddCx frame-push (ya existe opt-in en 2.24.0): medirla contra DDA.

## Cómo se mide

| Herramienta | Qué da |
|---|---|
| `ClueClient/tools/sweep.sh 120 "forceh265 150000 165"` | Cadencia de SurfaceFlinger, completo → pantalla, decode, `hostLatency01ms` y lo que logueó el host en esa corrida |
| `ClueClient/tools/measure.sh` | Una corrida en un modo de pacing |
| `ClueClient/tools/photon.sh 100` | Botón → frame en cola, sin cámara |
| Log por frame de ClueHost (F0.4) | Captura, encode y envío en el reloj del host |

Siempre corridas alternadas (A, B, A, B) de al menos 120 s. Los resultados van a `docs/clue/measurements/`.

## Actualización 2026-12-02 (tarde): 165 fps y desglose

- **Contenido a 165 fps:** se logra con Chrome sin vsync y el limitador RTSS del host. Nueva línea base: captura→pantalla ~22–24 ms y captura→completo ~4.8 ms ([informe](measurements/2026-12-02-165fps-host-breakdown.md)).
- **F2 eliminada:** con el display virtual a 4× monopolizaba el lock de D3D11 y dejaba el stream en 18 fps.
- **Host en su piso:** present→enviado ~2.5 ms, con NVENC ~1.5 ms (el split forzado ahorra 1 ms; AV1 no es más rápido).
- **Entrada:** con la app nativa `tools/clue/photon`, botón→frame en cola da ~17 ms. La página de Chrome agregaba ~48 ms. ViGEm y VHF dan lo mismo.
- **Próximos tramos grandes, fuera del host:** SurfaceFlinger en la tablet (~17 ms) y Wi-Fi (~2 ms por sentido). Del lado del host solo quedan décimas.

## Hallazgo 2026-12-02 (noche): el display virtual renderizaba por software

Con un generador de ruido nativo (`tools/clue/photon/clue_noise.cpp`, cambia todos los pixels en cada frame a 165 fps exactos), la captura no pasaba de **~50 fps** y la app misma de **~76 fps**: `Present` quedaba bloqueado. La GPU estaba ociosa y `WUDFHost.exe` (proceso del driver `sunshinevirtualdisplaydriver.dll`) estaba al **100 % de un núcleo**.

- **Causa:** el driver tenía cargado `D3D10Warp.dll` (render por software). En ETW (proveedor `3d5d3bd9-8500-4523-9334-583f4b5e6f80`) cada asignación de swapchain mostraba esta secuencia: `RenderDeviceFallback`, con `D3D11CreateDevice` sobre la RTX (LUID correcto) fallando con `0x8007000E` (`E_OUTOFMEMORY`); después un dispositivo WARP, y `SwapChainSetDevice` fallando con `E_INVALIDARG`. Así 318 veces en 6 s.
- El proceso del driver tenía **83 874 handles** abiertos, acumulados desde las 14:30 a lo largo de decenas de streams. Hay una fuga en el driver (o en IddCx) que termina agotando los recursos de GPU del proceso.
- **Efecto:** cada frame pasa por la CPU. Con movimiento de pantalla completa (juegos), la captura cae a ~50 fps y aparecen tirones. Le pasa igual a Apollo, que usa el mismo driver. Probablemente explica los "49 fps" con Apollo.
- **Arreglo inmediato:** reiniciar la PC. `pnputil /restart-device` deja el dispositivo pendiente de reinicio.
- **Pendiente:** encontrar la fuga en `third-party/libvirtualdisplay` (`driver_main.cpp`, ciclo de asignación y retiro de swapchains) y que ClueHost detecte el fallback a WARP (handles del `WUDFHost` o `D3D10Warp.dll` cargado) y avise.

## Actualización 2026-12-02 (noche): picos eliminados

[Informe](measurements/2026-12-02-peaks.md).

- Después de reiniciar, el display virtual vuelve a la GPU: ruido real a 165 fps, captura cada 6.06 ms exactos y `hostLatency` p99 de 1.6 ms. ClueHost detecta y avisa si el driver vuelve a caer a WARP.
- **QP mínimo activado por defecto** (HEVC 23): el frame posterior a una escena quieta baja de 2.5 MB a 710 kB, y queue→present p99 de ~120 ms a ~23 ms.
- El FEC ya no se apaga en frames grandes: baja el porcentaje para entrar en 4 bloques.
- DSCP verificado en captura: video CS5, audio y control CS7.
