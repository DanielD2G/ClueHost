# 2026-12-02 — F3: captura→pantalla con reloj sincronizado, y la F2 revisada

**Qué se agregó:**

- **ClueHost** (`ada2f60c4`): en `captureTiming`, el timestamp de captura es ahora el present de DWM (`frame_timestamp` crudo, antes del pacing). Antes era el instante del snapshot. Si el backend no tiene present, se usa el snapshot.
- **Clue** (rama `feat/capture-timing`):
  - `moonlight-common-c` (`clue/capture-timing`) negocia `x-ml-video.captureTiming` cuando el host anuncia `x-ss-video.captureTiming:1`.
  - Lee los 8 bytes de captura que siguen al header corto.
  - Intercambia `0x5510`/`0x5511` cinco veces por segundo por el canal de control y toma como offset de reloj la muestra de menor RTT entre las últimas 32.
  - El JNI pasa la captura al reloj de la traza. `frames.csv` gana la columna `captureUs`, y `TraceAnalyze`/`sweep.sh` informan `captura->completo` y `captura->pantalla(prog.)`.
  - Los hosts de serie no anuncian el atributo y no cambian. Vibepollo 2.24.0 sí lo anuncia, con el timestamp del snapshot.

**Condiciones:** ClueHost en la TB323FU (Wi-Fi de casa), "Clue Bitrate Test" (contenido a 120 fps), cliente a 120 fps, HEVC a 150 Mbps. `clue_capture_follow_present` alternado G, F, G, F, 120 s por corrida.

| Corrida | Modo | Stream fps | Captura→completo p50 / p95 / p99 | Captura→pantalla (prog.) p50 / p95 / p99 | Completo→pantalla p50 | Cadencia 1x |
|---|---|---|---|---|---|---|
| F3-grid-1 | grilla | 120.01 | 5.53 / 7.99 / 9.45 | 24.99 / 31.76 / 32.91 | 18.19 | 99.7% |
| F3-follow-1 | follow | 120.74 | 4.94 / 7.15 / 11.01 | 25.99 / 30.85 / 31.38 | 21.48 | 99.5% |
| F3-grid-2 | grilla | 120.01 | 5.13 / 6.93 / 9.56 | 25.79 / 30.29 / 31.54 | 21.25 | 99.3% |
| F3-follow-2 | follow | 120.77 | 5.09 / 7.70 / 9.86 | 24.81 / 28.46 / 32.90 | 18.61 | 99.7% |

(ms. Trazas: `traces/20261202-153816`, `-154149`, `-154528`, `-154900`. Resumen en `traces/cluehost-f3.txt`.)

## Lectura

- **La F2 no mejora la latencia de punta a punta en este escenario.**
  - Captura→pantalla: grilla 24.99 y 25.79 ms, follow 25.99 y 24.81 ms. La diferencia cambia de signo entre rondas (±1 ms).
  - Captura→completo baja en promedio solo ~0.3 ms con follow (0.6 y 0.04 ms por ronda).
  - La ganancia de ~2 ms de present→snapshot que muestra el log del host no aparece en el cliente con una magnitud que se pueda separar del ruido.
- **Completo→pantalla no sirve para comparar modos del host.** Esta vez salió al revés que en la medición anterior: follow 21.48 / 18.61 ms contra grilla 18.19 / 21.25 ms. La domina la fase entre la llegada y el vsync del panel, que cambia en cada sesión.
- **Captura→completo es la métrica nueva útil**, y por primera vez mide host + red con el mismo reloj: p50 ~5 ms y p99 ~9.5–11 ms.
  - Sumando `hostLatency01ms` (~2 ms) y la red (~0.3 ms), quedan ~2.5 ms desde el present de DWM hasta el snapshot y el error del reloj.
- **Límite del reloj:** el offset sale del intercambio sobre Wi-Fi. Una asimetría en el enlace se suma igual a todas las muestras de una sesión, y puede cambiar entre sesiones en el orden de 1 ms. Para resolver diferencias menores a ~1 ms hace falta más corridas o registrar el RTT del offset en la traza.

## Decisión

- `clue_capture_follow_present` sigue **apagado por defecto**. No mejora de punta a punta, manda a la tasa del display virtual en vez de la del cliente, y en las corridas follow el queue→present p99 sale alto (69–179 ms contra 26–28 ms con grilla).
- `captureTiming` con el present de DWM queda como instrumentación estándar: con ClueHost, cada corrida de `sweep.sh` informa captura→completo y captura→pantalla.

## Pendientes

- Registrar el RTT y el offset del reloj en `summary.txt`, para estimar el error por sesión.
- Con esta métrica, medir lo que la F2 no resolvió: contenido a 165 fps de verdad y juegos reales con Reflex/limitador.
