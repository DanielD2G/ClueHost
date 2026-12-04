# 2026-12-03 — App nativa, etapa 1: A/B del host con el pipe de control y la app abierta

**Qué se comparó:**
- **Anterior:** el ClueHost que estaba instalado (build del 2026-12-02 20:20, sin pipe de control).
- **Esta rama** (`feat/native-ui-stage1`): host con `\\.\pipe\ClueHost.Control`, más la app nativa (`cluehost-app.exe`) abierta y conectada durante cada corrida.

**Condiciones:**
- TB323FU por Wi-Fi de casa, "Clue Bitrate Test".
- HEVC a 150 Mbps, cliente a 165 fps.
- `sweep.sh 120 "forceh265 150000 165"`, 120 s por corrida.
- Cada cambio de build reinicia `ClueHostService`.
- `sweep.sh` lanza por defecto contra "DanielsPC" (Apollo). Se usó una copia de `tools/` con el nombre `ClueHost`.

| Corrida | Build | Helper de display | Stream fps | hostLatency p50 / p99 | Decode p50 / p99 | Completo→pantalla p50 / p99 | Cadencia 1x |
|---|---|---|---|---|---|---|---|
| A1 | anterior | en frío | **19.07** | 7.4 / 56.3 | 5.13 / 7.53 | 21.64 / 27.24 | 0.9% |
| B1 | esta rama | heredado | 165.01 | 1.7 / 2.0 | 3.20 / 6.28 | 19.15 / 22.79 | 99.7% |
| A2 | anterior | heredado | 165.01 | 1.7 / 2.0 | 3.20 / 6.37 | 19.35 / 22.42 | 99.7% |
| B2 | esta rama | heredado | 165.01 | 1.7 / 2.0 | 3.21 / 6.05 | 18.08 / 22.82 | 99.7% |
| A3 | anterior | en frío | **18.89** | 8.5 / 44.4 | 5.17 / 7.53 | 21.70 / 26.84 | 1.0% |
| B3 | esta rama | en frío | 165.00 | 1.7 / 2.0 | 3.23 / 6.24 | 18.61 / 22.60 | 99.6% |

(ms. Trazas en `Clue/traces`: `20261203-010442`, `-010751`, `-011055`, `-011404`, `-011754`, `-012120`.)

"Heredado" significa que el `sunshine_display_helper.exe` de la corrida anterior siguió vivo durante el cambio de build. En B2 eso además impidió copiar el helper nuevo. "En frío" significa que se cerraron todos los procesos bajo `C:\ClueHost` antes de arrancar.

## Lectura

- **El pipe de control y la app abierta no cambian el host.** En las corridas válidas, `hostLatency` da 1.7 / 2.0 ms en los dos builds, igual hasta el décimo. Decode y cadencia también son iguales. Completo→pantalla varía ±1 ms entre corridas sin orden por build, como ya se vio en la F3.
- **El build anterior arranca a ~19 fps cuando el helper de display arranca en frío.** Pasó en las dos corridas en frío del build anterior (A1, A3). Esta rama en frío (B3) da 165 fps. No es efecto de la app: el build anterior no tiene pipe y la app no estaba abierta en sus corridas. Queda anotado por si reaparece en el build actual.
