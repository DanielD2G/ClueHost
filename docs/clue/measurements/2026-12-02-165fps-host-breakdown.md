# 2026-12-02 — ClueHost a 165 fps: desglose del host, encoder y entrada nativa

**Cliente:** TB323FU a 165 Hz, Clue `feat/capture-timing` (con `captureTiming` y reloj sincronizado). Wi-Fi de casa.
**Host:** ClueHost (`ClueHostService`) solo, sin Apollo. HEVC P1 con split-frame forzado, 150 Mbps. Display virtual a 660 Hz (4×). `min_log_level = debug`.

## Contenido a 165 fps de verdad

**Por qué no llegaba a 165:** Chrome sincroniza la página al vsync y no la renderizaba a 165. Con ClueHost iba a 120, y con Apollo a veces a ~49.

**Cómo se resolvió:** las apps de prueba de ClueHost ("Clue Bitrate Test" y "Clue Photon") ahora arrancan Chrome con `--disable-gpu-vsync --disable-frame-rate-limit`. El limitador RTSS del host fija entonces el contenido en 165. Es el mismo esquema que un juego sin vsync con limitador.

| Corrida | Stream fps | Cadencia 1x | Decode p50 | Completo→pantalla p50 | Captura→completo p50 / p99 | Captura→pantalla (prog.) p50 / p99 | `hostLatency` p50 / p99 |
|---|---|---|---|---|---|---|---|
| B165-grid-1 | 165.03 | 99.6% | 3.25 | 17.46 | 4.73 / 8.67 | 22.07 / 28.59 | 2.1 / 3.1 |
| B165-grid-2 | 165.02 | 99.7% | 3.13 | 19.17 | 4.93 / 10.31 | 24.13 / 26.81 | 2.1 / 3.1 |
| B165-stages-1 | 165.02 | 99.6% | 3.16 | 18.20 | 4.85 / 9.16 | 23.11 / 28.97 | 2.1 / 3.1 |

Es la nueva línea base de referencia.

- Captura→pantalla varía unos 2 ms entre corridas idénticas. La diferencia sale casi entera de queue→present en SurfaceFlinger (16.7–18.8 ms p50), es decir, del lado del cliente.
- Ojo: el log de ClueHost dice "Display refresh rate [120Hz]", pero se refiere al monitor físico. El display virtual estaba a 660 Hz (`Win32_VideoController`).

## La F2 (follow-present) se eliminó

Con el display virtual a 660 Hz, el modo follow dejó el stream en **18 fps**, con `hostLatency` p50 de 27 ms. El hilo de captura queda bloqueado en `AcquireNextFrame` todo el tiempo y monopoliza el lock del dispositivo D3D11, que el encoder también necesita. Es el problema que advierte el comentario original junto al `sleep_for(10ms)`.

Como además no mostró ganancia de punta a punta (F3), se sacó el modo. Se mantiene el log de present→snapshot.

## Dónde se va el tiempo en el host (165 fps, promedios del log)

| Tramo | ms |
|---|---|
| Present de DWM → snapshot (`Clue capture present->snapshot`) | 0.4 |
| Snapshot → llamada de encode (conversión + paso a la cola, `Clue snapshot->encode start`) | 0.2 |
| Llamada de encode, NVENC (`Video encode call duration`) | 1.4–1.9 |
| Cola encoder → hilo de envío (`Video packet queue latency`) | 0.07 |
| FEC + envío del frame (`frame's overall network latency`) | 0.10 |
| **Present → último paquete enviado** | **~2.5** |

Captura→completo en el cliente da ~4.8 ms, así que ~2.3 ms son aire de Wi-Fi más el sesgo del reloj. **El host está en su piso: casi todo es NVENC.**

### Variantes del encoder (45 s por variante, promedio de la llamada de encode)

| Variante | Encode |
|---|---|
| HEVC P1, split forzado (actual) | 1.57 ms |
| HEVC P1, sin split | 2.51 ms |
| AV1 P1, split forzado | 1.55 ms |

El split-frame ahorra ~1 ms. AV1 no codifica más rápido y en el cliente decodifica ~0.5 ms más lento (2026-11-08), así que **HEVC con split forzado sigue siendo lo mejor**.

## Entrada: photon nativo

`tools/clue/photon/clue_photon.cpp` es una app nativa: ventana sin bordes, D3D11 con flip y tearing, polling de XInput ~1 ms, y present apenas cambia el botón A. Se instala en `C:\ProgramData\Clue\clue_photon.exe` como app "Clue Photon Native" de ClueHost y la lee el mismo `photon` de Clue.

| Corrida | Contenido | Mando | Botón → frame en cola p50 / p95 / p99 |
|---|---|---|---|
| photon-165-1 | Chrome (`gamepad-photon.html`) | ViGEm X360 | 65.6 / 91.6 / 130.4 |
| photon-165-vhf-1 | Chrome | VHF | 61.8 / 88.7 / 101.8 |
| native-1 | **nativo** | ViGEm | **16.8** / 22.1 / 23.6 |
| native-vigem-2 | nativo | ViGEm | 17.3 / 21.4 / 34.7 |
| native-vhf-1 | nativo | VHF | 17.0 / 64.0 / 108.3 |
| native-vigem-3 | nativo | ViGEm | 17.6 / 21.3 / 23.2 |
| native-vhf-2 | nativo | VHF | 17.2 / 22.1 / 31.2 |

**Lectura:**

- **Chrome agregaba ~48 ms** (Gamepad API y su pipeline de render). Por eso también la línea base de H3 (33 ms, POCO Pad) estaba inflada por el navegador.
- **El botón → frame real ronda los 17 ms.** El host aporta ~3 ms: recepción→inyección 0.03 ms (F1), polling de XInput ~0.5, present→snapshot ~0.5 y snapshot→enviado ~2.2. El resto es red de ida y vuelta, decode (~3.2) y release (~0.6).
- **ViGEm y VHF dan lo mismo** en p50. Hubo un único p95 malo con VHF (64 ms). Queda ViGEm, que es el automático para un cliente Xbox.
- Con contenido que cambia poco, la grilla de captura no agrega espera: present→snapshot da 0.3–0.8 ms de media, con un máximo de ~6 ms.

## Conclusión

Del lado del host quedan décimas de milisegundo; el piso lo pone NVENC (~1.5 ms). Los tramos grandes están fuera del host:

- SurfaceFlinger queue→present en la tablet: ~17 ms, unos 3 vsyncs a 165 Hz.
- Red: ~2 ms por sentido.
- Decode: ~3.2 ms.
