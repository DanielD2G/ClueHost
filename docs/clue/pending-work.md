# Trabajo pendiente en ClueHost y Clue

Auditoría del 2026-12-04, solo lectura. Base: `DanielD2G/ClueHost` `origin/master` en `6d5cef54a` y `DanielD2G/Clue` `origin/main` en `88e41407`, después de `git fetch` en los dos repos. Cada estado se comprobó contra el código, las ramas y los PRs, no contra lo que cada plan dice de sí mismo. En el cliente, todas las casillas de los planes siguen en `[ ]`, aunque el trabajo esté hecho, así que las casillas no sirven como fuente.

**Cómo leer las tablas**

- **Estado:** hecho, a medias, sin empezar o sin probar (está en el código, pero falta la prueba real).
- **Esfuerzo:** XS (menos de 1 h), S (unas horas), M (1 a 3 días), L (1 a 2 semanas), XL (más de 2 semanas).
- **Quién:** **Ejecutar** quiere decir que se puede mandar a un thread sin preguntar nada. **Decisión** quiere decir que primero tiene que decidir Daniel. **Permiso** quiere decir que la tarea ya está clara, pero usa el host instalado, la tablet o la PC (reiniciar, suspender), así que hace falta el OK de Daniel para ese momento.
- Los PRs se nombran como `ClueHost#N` y `Clue#N`.

## Estado al cierre del 2026-12-04

Las tablas de abajo son la foto de la auditoría. Esta sección agrega lo que se decidió y lo que se mandó a ejecutar después. La sesión que coordina los threads tomó estas decisiones como representante de Daniel.

**Decisiones tomadas** (la pregunta completa de cada una está en la sección 4)

| Decisión | Qué se decidió | Filas afectadas |
|---|---|---|
| D1 | Por ahora el instalador sale sin firma. El paso de firma queda preparado | H6 |
| D2 | El instalador instala sus propios drivers y deja de depender de Apollo. El primer release se publica cuando los pipelines funcionen, y lo publica Daniel | H6, C26 |
| D3 | La importación de Steam y Playnite del host se queda hasta que la biblioteca en Rust la reemplace | H1 |
| D4 | Se borran los workflows de upstream. Pages sale del repo Clue | H14, H15 |
| D5 | El host detecta las actualizaciones y la app las muestra | H16, H7 |
| D6 | La biblioteca va dentro de Apps | H20 |
| D7 | Optimización NVIDIA manual, por juego y con Revert. SteamGridDB, no por ahora | H22, H24 |
| D9 | Cerradas: `host.status_changed` (H10) y el nombre del dispositivo (C27) | H10, C27 |
| D12 | Los mockups `cluehost-steam` se guardan en `docs/`: están en [`docs/cluehost/mockups/cluehost-steam/`](../cluehost/mockups/cluehost-steam/decision.md) | H38 |
| D13 | Las entradas "Coming soon" del Quick Menu se esconden | C9 |
| D15 | Se corrige el nombre del producto en todos los idiomas | C22 |
| D16 | Se sigue usando el test de red y el STUN de Moonlight | C24 |

**Siguen abiertas para Daniel**

- **D8:** cómo identificar la red en el tuner.
- **D10:** el orden de las propuestas del roadmap.
- **D11:** las pruebas de color a ojo.
- **D14:** el hilo de envío con prioridad alta (la detección del enlace del mando quedó descartada, ver abajo).

**Criterio: nos centramos en Clue y ClueHost.** Lo que no aporte a los dos productos se descarta, en vez de quedar como pendiente. Lo pidió Daniel con estas palabras: "esas cosas ya dan igual. Nos centramos en clue".

**Descartado o cerrado**

| Qué | Estado | Evidencia |
|---|---|---|
| C3: [Clue#1](https://github.com/DanielD2G/Clue/pull/1), el autotuner viejo | Cerrado el 2026-12-04 con un comentario: queda reemplazado por el plan de `docs/clue/bitrate-tuner-study.md` | La rama `clue/bitrate-tuner` se conserva, porque el estudio reutiliza la búsqueda, el guardado por PC y red, la UI y las pruebas |
| C16: detectar el enlace del mando (USB, BT o 2,4 GHz) y la parte de D14 que lo preguntaba | Descartado | El diagnóstico de mandos Bluetooth (worktree `adoring-hodgkin-931aa6`, rama local `claude/adoring-hodgkin-931aa6`, un commit sin push) se descarta. Se comprobó que solo contiene `measurements/2026-10-19-mandos-bluetooth.md`, `tools/controller/*` y artefactos de build ignorados. **Falta borrarlos:** el permiso del entorno bloqueó `git worktree remove` y `git branch -D`, así que los tiene que borrar Daniel |

**En curso**

| Filas | Quién lo lleva |
|---|---|
| H19 | **Hecho:** el crate `ui/cluehost-library` ya está en `origin`, commit `d589a828e`, rama `feat/playnite-study-4bd7e7` |
| H20 a H24 (biblioteca) | **Pausada por decisión de Daniel.** El foco ahora es el modo Xbox y Clue. El trabajo hecho queda en la rama `feat/playnite-study-4bd7e7` |
| H11 (merge de `ClueHost#2`) | La sesión del modo Xbox |
| H6, H12, H13, H16 | La sesión del pipeline de release |
| H7 | La sesión del instalador, [ClueHost#6](https://github.com/DanielD2G/ClueHost/pull/6) |
| H3, H4 | [ClueHost#5](https://github.com/DanielD2G/ClueHost/pull/5) |
| Ajustes del host | Rama `feat/settings-cleanup-4064f7` |
| C1, C2 y [Clue#12](https://github.com/DanielD2G/Clue/pull/12) | La sesión del panel de la Library |
| C21, C22, C25, C26 | Las sesiones de release y de ajustes de Clue |
| C4 | Se sube el estudio del tuner |
| H38 | Hecho en este PR (mockups copiados a `docs/cluehost/mockups/`) |

---

## 1. ClueHost

### 1.1 UI nativa (spec `docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`)

Las etapas 1 a 4 están en `master`: protocolo de control, pipe, `cluehost-proto`, `cluehost-client` y `cluehostctl`, Pairing, Settings, Apps, Logs y Maintenance. Llegaron con `ClueHost#1`, commits `3a2fa3714` a `0b5f28df7`. Lo que sigue es lo que falta.

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| H1 | Borrar la web UI y `confighttp` | Etapa 5 | Sin empezar | `src/confighttp.cpp` y `confighttp_{steam,playnite,lutris,rtss}.cpp` siguen ahí. `main.cpp:1111` arranca `confighttp::start`. CMake compila la web con npm (`cmake/targets/common.cmake:9-10`, `web.cmake:36`). `src_assets/common/assets/web` está intacto | 1) Pasar `apps_file_mutex`, `refresh_client_apps_cache` y `ensure_remote_session_apps` de `confighttp` a `apps_store` (los usan `apps_store.cpp:31,42,57` y `nvhttp.cpp:3344`). 2) Reemplazar los usos de `confighttp::PORT_HTTPS` (`upnp.cpp:97`, `entry_handler.cpp:33,280`, `http_auth.cpp:1302+`) y `wait_for_ui_ready` (`entry_handler.cpp:253`, `config.cpp:2646`). 3) Borrar la web, el target npm y las claves muertas de `config.cpp` (8 claves de steam, playnite, webrtc y csrf). 4) Hacer la medición A/B que pide el spec | Mergear H11. Decidir sobre la importación de Steam y Playnite que hoy vive en `confighttp_*` (D3) | L | Decisión (D3) y después Ejecutar |
| H2 | Login, sesiones, CSRF y tokens de la web | Etapa 5 | Sin empezar | `http_auth.cpp`, `config_http_login_limiter.h` y `config_http_policy.cpp` siguen presentes | Borrarlos junto con H1 | H1 | (dentro de H1) | Ejecutar con H1 |
| H3 | Tray propio del host | Etapa 5 | A medias | `src/system_tray*.cpp/h` siguen y están activos por defecto (`config.cpp:1133`, `true // system_tray`). `main.cpp:742` arranca el tray y `nvhttp.cpp` lo llama en las líneas 2996, 4400 y 7136. `ClueHost#5` solo agrega `system_tray = disabled` desde `tools/clue/install.sh` | Mergear `ClueHost#5`. Después, en la etapa 5, borrar `system_tray*` y sus llamadas | `ClueHost#5` debería mergearse junto con H4 o después (sin el tray del host y sin autostart, después de reiniciar no queda ningún icono ni aviso de PIN) | S (#5) + S | Ejecutar (otra sesión ya está en #5) |
| H4 | Arranque automático de `cluehost-app` al iniciar sesión | Etapa 5 | Sin empezar | No hay código de clave Run ni de tarea programada en `ui/` | Registrar la app al iniciar sesión (clave Run o tarea programada) desde `install.sh` y, más adelante, desde el instalador | — | S | Ejecutar |
| H5 | Seguimientos de `ClueHost#5` en el tray de la app | Etapa 1 T6 y `ClueHost#5` | A medias | `ui/cluehost-app/src/tray.rs:27-31` solo tiene Open, Restart host y Quit | Mostrar el estado del stream en el icono o el tooltip, como pedía el spec en la etapa 1. Reponer los avisos que se pierden con el tray del host apagado: cliente emparejado o conectado, error al lanzar, falta ViGEm, actualización disponible | H4 | S–M | Ejecutar |
| H6 | Pipeline de release e instalador propios | Etapa 5 | Sin empezar | `.github/workflows/*` son los de upstream (`sign-release.yml` con SignPath, `daily-prerelease.yml`, sin ningún paso de cargo). WiX y CPack (`cmake/packaging/windows*.cmake`) no empaquetan `cluehost-app`, `cluehostctl` ni `cluehost-xbox-mode`. La única instalación es `tools/clue/install.sh`, que depende de Apollo instalado (usa sus drivers y copia su `apps.json`). No hay ningún release en ninguno de los dos repos | Un workflow que compile host y `ui/` y publique un instalador con los binarios de Rust y los drivers, sin depender de Apollo, con versión propia | Decisiones D1 y D2 (firma y drivers) | L | Decisión |
| H7 | Descarga e instalación de actualizaciones desde la app | Etapa 4, pasada a la 5 | Sin empezar | `ui/cluehost-app/src/maintenance/releases.rs:7` solo consulta `DanielD2G/ClueHost/releases/latest`, y como no hay releases siempre dice que no hay | Descarga, verificación SHA-256 e instalación con UAC | H6 | M | Ejecutar después de H6 |
| H8 | Borrar WebRTC | Etapa 6 | Sin empezar | `src/webrtc_stream.cpp` y sus enganches en unos 12 archivos. Solo queda fuera de la compilación por `SUNSHINE_ENABLE_WEBRTC OFF` (`cmake/prep/options.cmake:18`) | Borrar el código, las opciones y `cmake/dependencies/webrtc.cmake`. Medición A/B | H1 | M | Ejecutar |
| H9 | Textos "ClueHost Web UI" en mensajes que ve el cliente | Etapa 5 | Sin empezar | `nvhttp.cpp:4204` y `nvhttp_bitrate_policy.h:38` | Cambiar el texto para que apunte a la app de escritorio | — | XS | Ejecutar |
| H10 | Evento `host.status_changed` | Etapa 1 T2 | Sin empezar, reemplazado por polling | La app consulta `host.status` periódicamente (`shell.rs:36`) | Nada, salvo que el polling moleste. Propuesta: cerrarlo como descartado | — | — | Decisión menor (D9) |

### 1.2 PRs, CI y publicación

| # | Qué es | Origen | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| H11 | [ClueHost#2](https://github.com/DanielD2G/ClueHost/pull/2): modos de lanzamiento, modo Xbox y base de la biblioteca | Release del 2026-12-04 | A medias: abierto, MERGEABLE, 16 commits, cabeza `e1763580a` | Su contraparte del cliente, `Clue#8`, ya está mergeada, así que el cliente publica botones que el host de `master` todavía no tiene. Checks en rojo: `host-regressions` y `windows / Windows` (ver H12 y H13), que ya fallaban en `ClueHost#1` | Aprobar el merge. Antes o después, arreglar H12 y H13 para que el CI quede en verde. El `AGENTS.md` del fork y `docs/cluehost/` existen solo en esta rama | H12 y H13 si se quiere CI verde | XS (merge) | Decisión (aprobar merge) |
| H12 | CI `host-regressions` falla | CI | Roto | `tests/input/test_legacy_feedback_admission.py:46` lee `src/platform/linux/input/inputtino_gamepad.cpp`, que se borró con la limpieza a solo Windows | Sacar del test la parte de Linux, o el test entero si solo cubre Linux | — | XS | Ejecutar |
| H13 | CI `windows / Windows` falla | CI | Roto | `test_component_resource_config_catalog` falla (1 de 207, run `47388691421`). Localmente fallan además 10 tests que ya fallaban en la base: `steam_artwork`, `encoder_probe_lifetime`, `video_capture_demand`, `wgc_gpu_priority`, `vulkan_hdr_layer_registration`, `legacy_driver_trust_plan`, `display_reboot_state`, `usbip_package`, `bootstrap_migration` y `common_assets`. `video_pacing_admission` no compila con GCC 16 | Arreglar `resource_config_catalog` para el CI y repasar los otros: arreglarlos o borrarlos si prueban código que ya no existe | — | S–M | Ejecutar |
| H14 | "Deploy GitHub Pages" falla en cada push a `master` | CI de upstream (`update-pages.yml`) | Roto | `actions/configure-pages`: "Get Pages site failed … Not Found". Pages no está habilitado en el repo. El workflow publicaba los paquetes Arch de upstream | Borrar el workflow, o habilitar Pages si se quiere un sitio | — | XS | Decisión (D4) |
| H15 | Workflows de upstream que no aplican | CI | Sin empezar | `daily-prerelease`, `sign-release` (SignPath de Nonary), `allocate-release-version`, bots de issues (`logs-needed-*`, `fixed-issue-follow-up`, `environment-specific-closure`, `_top-issues`), `localize` y `tester-windows-installer` | Borrar lo que no aplica y reescribir lo que quede dentro de H6 | D4 | S | Decisión (D4) y después Ejecutar |
| H16 | Avisos de actualización y enlaces que apuntan a Vibepollo | Marca | Sin empezar | `cmake/prep/build_version.cmake:29-30`: `SUNSHINE_REPO_OWNER "Nonary"`, `SUNSHINE_REPO_NAME "vibepollo"`. Lo usa `src/update.cpp:129`, con chequeo cada 24 h por defecto (`config.cpp:1139`). También `CMakeLists.txt:9`, `cmake/prep/options.cmake:4,6`, `cmake/packaging/common.cmake:12`, `OverviewView.vue:532,538`, `src_assets/windows/misc/sunshine-setup.ps1:18` y 121 menciones en `packaging/windows/bootstrapper/VibeshineInstaller.cs` | Cambiar el valor por defecto a `DanielD2G/ClueHost` (o apagar el chequeo del host y dejar solo el de la app) y cambiar URLs y nombres. El instalador `Vibeshine*` se reescribe con H6 | — | S | Ejecutar (ver D5 para decidir quién avisa) |
| H17 | Host instalado en esta PC anterior al cambio de logos | Marca | Desactualizado | `C:\ClueHost\sunshine.exe` es del 2026-12-04 a las 14:21 y `cluehost-app.exe` de las 14:24, ambos de la rama `feat/xbox-mode-study-129542`. Los logos (`ClueHost#3`) se mergearon a las 15:18 | Reinstalar desde `master` con `tools/clue/install.sh` cuando se mergeen #2 y #5 | H11, H3 | XS | Permiso (toca el host instalado) |
| H18 | Limpieza a solo Windows | Roadmap y memoria del proyecto | A medias | 34 archivos de `src/` todavía tienen bloques `__linux__` o `__APPLE__`. Los submódulos de flatpak siguen en `.gitmodules` | Borrar el código y los submódulos que no son de Windows | — | M | Ejecutar |

### 1.3 Biblioteca de juegos tipo Playnite (estudio `docs/cluehost/playnite-study.md`, en `ClueHost#2`)

> **Pausada por decisión de Daniel (2026-12-04).** El foco ahora es el modo Xbox y Clue. H19 ya está hecho: el crate se subió a `origin` en el commit `d589a828e` de la rama `feat/playnite-study-4bd7e7`. H20 a H24 quedan en pausa, no descartadas.

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| H19 | **Crate `ui/cluehost-library` sin commitear** | F0, F1 y F3 | A medias y **en riesgo**: se pierde si se borra el worktree | Worktree `playnite-study-4bd7e7`: 20 archivos `.rs`, unas 2.200 líneas, unas 30 pruebas, `ui/Cargo.toml` con el nuevo miembro y `Cargo.lock`. Ya hay proveedores reales con pruebas para Steam, Xbox, Epic, GOG, Battle.net, Ubisoft y EA. `art.rs` lee el arte local y el CDN de Steam. Están `procs.rs`, `sync.rs`, `model.rs`, `vdf.rs` y `settings.rs` | Commitearlo en una rama y pushearlo antes de cualquier limpieza, sin los `build-*.log`. Falta el `NOTICE` que acredita a Playnite y que promete la sección Decision del estudio | — | XS | Ejecutar (urgente) |
| H20 | Página Library en `cluehost-app` y botón "Publicar en Clue" | F1 | Sin empezar | `cluehost-app/Cargo.toml` no depende de `cluehost-library`. El `library.rs` de `master` es otra cosa: el vocabulario de la UI de los mockups. No hay wrapper de `apps.sync` en `ui/` | Una página con escaneo en segundo plano y publicación por `apps.sync` (llamada desde `cluehost-client`) | H19, H11 | L | Decisión (D6: página nueva o parte de Apps) |
| H21 | Helper `cluehost-launch.exe` (lanzar y seguir el proceso del juego) | F1 | Sin empezar | `ui/cluehost-launch/src` está vacío, sin `Cargo.toml`. La lógica de seguimiento ya está en `procs.rs` y `LaunchSpec` en `sync.rs` | Crear el binario y sumarlo al workspace, a `install.sh` y al instalador | H19 | M | Ejecutar |
| H22 | Optimización NVIDIA y helper `cluehost-optimize.exe` | F2 | Sin empezar (los archivos son esqueletos) | `nvidia.rs` y `optimize.rs` solo contienen `//! (in progress)`. `ui/cluehost-optimize/src` está vacío. El host de `ClueHost#2` ya llama a `revert-pending --all-users` al arrancar, pero solo si el exe existe (`control_host_backend.cpp:251-255`; si no está, no hace nada) | Cliente MCP de la NVIDIA App, registro `pending.json`, copia de seguridad y restauración, el exe. La NVIDIA App no tiene un contrato MCP publicado | H19 | L | Decisión (D7: si se hace y con qué consentimiento) |
| H23 | `apps.sync` y la reversión al arrancar, probadas contra la biblioteca real | F0 | Sin probar | `ClueHost#2` lo declara en "Not tested": solo corrieron sus pruebas unitarias | Prueba de punta a punta cuando existan H20 y H22 | H20, H22 | S | Ejecutar después |
| H24 | Metadatos (SteamGridDB, vigilar cambios con `notify`), biblioteca completa y perfiles DRS | F4 a F6 | Sin empezar | — | Todo. SteamGridDB necesita una API key del usuario | H20 | XL | Decisión (D7) |

### 1.4 Modo Xbox (estudio `docs/cluehost/xbox-mode-study.md`, en `ClueHost#2`)

La implementación está hecha y se probó con un stream real: entrar, desconectar, reanudar y salir (§11.1). Falta esto:

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| H25 | Pruebas en vivo pendientes | §8.3 y §11.1 (T4 a T8) | Sin probar | §11.1 del estudio. También lo dice la nota `implementacion.md` de la sesión xbox-mode-study | Probar con mando (Guide y salir solo con el mando), el corte por inactividad de 10 minutos, un corte de red real, Win+L con el modo activo y el diálogo de confirmación de la primera vez en un usuario nuevo. Además, que `exit` cierre la app de Xbox si antes no estaba abierta y respete un modo que ya estaba puesto (hoy solo hay pruebas unitarias). T7 (llamarlo desde SYSTEM) es opcional | H11 | S–M | Permiso (host y tablet) |
| H26 | Recuperación al arrancar el host después de un cuelgue | §5.5 | Sin empezar | §11: "No hay todavía una reversión al arrancar el host" | Archivo marcador y `exit` al arrancar si quedó el modo puesto | H11 | S | Ejecutar |
| H27 | Detalles al restaurar las ventanas | §11.1 | Defecto menor | Steam queda arriba de las demás ventanas, ClueHost pierde el foco y Riot Client queda corrido 16 px | Restaurar el orden Z y el foco, y revisar el corrimiento de 16 px | H11 | S | Ejecutar |
| H28 | Empaquetar `cluehost-xbox-mode.exe` | `ClueHost#2` | Sin empezar | Solo lo copia `install.sh`. "The release installer does not package it yet" | Sumarlo al instalador | H6 | (dentro de H6) | Ejecutar con H6 |

### 1.5 Roadmap del streaming (`docs/clue/ROADMAP.md`) y mediciones abiertas

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| H29 | Alinear la fase del host con el vsync de la tablet (el cliente reporta la fase y el host alinea captura y codificación) | ROADMAP F3 y spec del cliente §H6 | Sin empezar: propuesta | No hay código `x-clue-*` ni del rango `0x7A00` en `src/` | Diseño del protocolo con moonlight-common-c y Clue (C23) | C23 | L | Decisión (D10) |
| H30 | FEC adaptativo con los reportes `0x5502` más LTR con ACK e invalidación de referencias | ROADMAP | Sin empezar: propuesta | Solo existe el ajuste fijo de FEC a 4 bloques (`41b3f6491`). Upstream ya trae RFI (`nvenc_base.cpp:373`) y el parseo del estado de FEC (`stream.cpp:1778`) | Diseño y medición | — | L | Decisión (D10) |
| H31 | Pacing según el enlace real en vez de 800 Mbps fijos | ROADMAP | Sin empezar | Upstream trae `host_adaptive_pacing` como opción (`config.cpp:2261`), nunca medido por nosotros | Medir la opción de upstream y decidir si queda | — | S–M | Ejecutar (medición) |
| H32 | Envío por slices en pipeline. IddCx con frame push en lugar de DDA | ROADMAP | Sin empezar: propuesta | — | Estudio | — | L | Decisión (D10) |
| H33 | Fuga de handles en libvirtualdisplay | ROADMAP | Sin empezar | El submódulo no tiene ningún cambio nuestro | Reproducir y arreglar | — | M | Ejecutar |
| H34 | Driver de pantalla virtual renderizando por software (WARP) en esta PC | Hallazgo de la sesión xbox-mode-study | Abierto | El log del host dice "Restart the host PC to recover it". El aviso existe (`clue_vdd_health`, `3198ce068`) | Reiniciar la PC y comprobar que vuelve a la GPU. Si se repite, investigar | — | XS | Permiso (reiniciar la PC) |
| H35 | Mediciones abiertas | `docs/clue/measurements/*` | Sin probar | f0-f1-f2: por qué Apollo queda en unos 49 fps (probablemente WARP, sin confirmar) y el A/B de photon bajo contención. F1: A/B del hilo de input con el pool de tareas ocupado. f3: guardar el RTT y el offset del reloj en `summary.txt` y medir juegos reales con Reflex o con limitador. peaks: si el router respeta DSCP, ráfagas y tráfico Wi-Fi de fondo. stage1: la build vieja a unos 19 fps con el display helper en frío | Correr esas mediciones y escribir los resultados | Algunas con H34 | M | Permiso (host y tablet) |
| H36 | Colores apagados del stream | `2026-12-03-washed-out-colors.md` | Causa sin confirmar | La cadena SDR llega exacta de punta a punta (±1 código). Se descartaron el rango, la matriz 601/709, HDR/PQ y ACM. Quedan dos causas sin probar: la referencia de la PC está realzada (monitor LG con HDR activo, Auto HDR o RTX HDR, vibrance digital de NVIDIA) y la tablet está en `ColorMode::SRGB`. HDR no cuesta latencia medible | Las dos pruebas manuales del documento: PC con HDR apagado y vibrance al 50 %, y tablet en modo vívido o nativo. Es un juicio a ojo, así que lo tiene que hacer Daniel | — | S | Decisión (D11) y Permiso |
| H37 | Permisos completos al emparejar | `ca3045e62` (en `master`) | Sin probar | `nvhttp.cpp:2974`: "Clue: full access, as on first pairing" | Emparejar un cliente nuevo y re-emparejar uno existente, y comprobar que tiene todos los permisos (por ejemplo, suspender) | — | XS | Permiso (tablet) |
| H38 | Mockups "cluehost-steam" sin commitear | Rediseño de la app de escritorio | Hecho en el código. Los mockups quedaron sueltos | Worktree `optimistic-elbakyan-ae48d6`, `mockups/cluehost-steam/` sin seguimiento: `decision.md`, 4 opciones HTML, `research.md`, previews. La app de `master` ya implementa la dirección elegida | Commitearlos en `docs/` como registro o borrarlos con el worktree. **Hecho:** copiados a `docs/cluehost/mockups/cluehost-steam/` | — | XS | Hecho (D12) |

---

## 2. Clue

### 2.1 PRs y trabajo en curso

| # | Qué es | Origen | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| C1 | [Clue#11](https://github.com/DanielD2G/Clue/pull/11): bloquear el cliente en horizontal | Pedido de Daniel | Sin probar: borrador, build en verde, MERGEABLE | El cuerpo del PR dice "Not tested: inside a live stream" | Con un stream activo y auto-rotate apagado, poner `user_rotation` en 0, 1, 2 y 3 y confirmar que `dumpsys window` dice ROTATION_90 o ROTATION_270. Probar también el diálogo del PIN y la POCO Pad. Ojo: la propiedad `PROPERTY_COMPAT_ALLOW_RESTRICTED_RESIZABILITY` deja de servir con targetSdk 37 | Host libre | S | Permiso (host y tablet) |
| C2 | Panel inferior de la Library | Sesión `clue-library-detail` | En curso | `origin/feat/library-detail-panel-6e91a5`: 2 commits (`40007015`, `c8302943`), sin PR | Lo sigue esa sesión | — | — | En curso |
| C3 | [Clue#1](https://github.com/DanielD2G/Clue/pull/1): autotuner viejo | Octubre de 2026 | Superado | 9 commits, CONFLICTING, 61 commits detrás de `main`, sin checks. El estudio del tuner dice "no mergearlo como está. Abrir uno nuevo desde `main` … Al abrirlo, cerrar el viejo con un link" | **Cerrado el 2026-12-04.** La rama `clue/bitrate-tuner` se conserva: el estudio reutiliza `BitrateSearch`, `TunerStore`, `TunerOffer`, la UI, los contadores del decoder y las pruebas | — | — | Cerrado |

### 2.2 Bitrate tuner (estudio `docs/clue/bitrate-tuner-study.md`, en ClueHost)

El estudio está en la rama local `feat/bitrate-tuner-study-1180c3` del repo ClueHost, commit `0fe91e62c`, **sin push y sin PR**. El estudio mismo dice "No se implementó nada", y se confirmó: no existen `BitrateSearch`, `TunerStore`, `StepVerdict`, `x-clue-rate` ni `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE` en `main` ni en `master`.

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| C4 | Publicar el estudio | — | Hecho localmente, sin publicar | Commit `0fe91e62c` solo local | Pushear la rama y abrir un PR de docs | — | XS | Ejecutar |
| C5 | Fase 0 (host): `set_bitrate` sin forzar IDR, chequeo de la capacidad DYN_BITRATE, log del tipo de frame y el QP | Estudio, fase 0 | Sin empezar | — | Todo | C4 | M | Ejecutar |
| C6 | Fase 1, MVP: prueba activa en una sesión vía `/bitrate`, app de ruido en el host, criterios nuevos, guardado por PC y red | Estudio, fase 1 | Sin empezar | — | Todo, reutilizando partes de `Clue#1` | C5. Decisión D8 sobre la clave de red | L | Decisión (D8) |
| C7 | Fases 2 y 3: sondas UDP con revalidación al lanzar, y lazo de control dentro de la sesión | Estudio, fases 2 y 3 | Sin empezar | — | Todo | C6 | XL | Ejecutar después de C6 |
| C8 | Fases 4 y 5: protocolo `x-clue-rate`, FEC por sesión y recomendaciones de resolución, fps y códec por VMAF | Estudio, fases 4 y 5 | Sin empezar | — | Todo | C7, C23 | XL | Decisión (D10) |

### 2.3 Planes del cliente (`ClueClient/docs/superpowers/`, spec `2026-10-19-clue-client-design.md`)

Ya están hechos: H0 (identidad, firma, valores por defecto), H1 (trazas, overlay, analizador, línea base, reloj sincronizado con ClueHost), el presentador de H2 (`ready-margin`, PR #5), H3 T1 a T3 y T5, H4 (AAudio), el launcher de consola, el look DroidDeck, 165 Hz, AV1 y 300 Mbps, y los modos de lanzamiento. Falta esto:

| # | Qué es | Plan o etapa | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| C9 | Entradas del Quick Menu que solo muestran "Coming soon" | Port de Artemis | A medias, **visible para el usuario** | `Game.java:3411-3441` tiene 7 `CLUE: TODO port from Artemis`: pan y zoom, rotar, botón flotante, teclas especiales en pantalla, teclado completo y sensibilidad táctil. Están conectadas a entradas visibles (`GameMenu.java:385, 404-405, 422-424, 436`). La pestaña Display entera es de esqueletos. El toque con 4 o 5 dedos llama al esqueleto del teclado (`Game.java:2192, 2295`) | Portarlas o esconderlas hasta que existan | — | S (esconder) / L (portar) | Decisión (D13) |
| C10 | Probar el ciclo real de dormir y despertar la PC | PR #6 | Sin probar | `1982c6ee`. Dormir usa `GET` y `POST /power-actions/v1` (`NvHTTP.java:745-810`) desde `AppView.java:787-960`. Despertar usa Wake-on-LAN desde el selector de host (`AppView.java:766`). PR #6, "Not verified": "it would suspend the dev PC" | Suspender la PC desde Clue, despertarla con WoL y volver a conectar | H37 (permiso de suspender) | S | Permiso (suspende la PC) |
| C11 | Modos de lanzamiento cuando el host duerme en un arranque en frío | PR #7 y PR #8 | Sin probar | Lo marcan como no probado los dos PRs | Probar que vuelve al selector de host | — | XS | Permiso (tablet) |
| C12 | Async decode medido. ADPF / PerformanceHintManager. RFI en c2.qti | Spec §H2 | A medias | El async decode está apagado por defecto, "off until measured" (`PreferenceConfiguration.java:470,807`), y corre en Java, no con el `AMediaCodec` nativo que pedía el spec. No hay `PerformanceHint` en el código. No hay ningún documento que verifique RFI | A/B del async decode. Decidir si ADPF y el decode nativo valen la pena. Verificar RFI | — | M | Ejecutar (medición) y después Decisión |
| C13 | Pruebas en la POCO Pad y de calidad de imagen | PR #3, PR #5, mediciones | Sin probar | Presentador en la POCO Pad y en el Wi-Fi de casa (`2026-11-13-presenter-keep-if-ready.md:54-55`). 165 Hz en la POCO Pad sin la categoría game. 144 fps a 144 Hz (`165hz.md:55-56`). Calidad de AV1 con contenido real (`av1-bitrate.md:30`). Sobrecarga de las trazas, objetivo ≤1 % de CPU (`baseline-clue-0.1.md:47-49`) | Correrlas y escribir los resultados | POCO Pad disponible | M | Permiso (dispositivos) |
| C14 | H3: hilo de envío con prioridad alta (T4) y envío en el hilo que llama (T6) | Plan H3 | Sin empezar | No está en la rama del fork de moonlight-common-c. La línea base dice que la ganancia (≤0,3 ms) no se puede validar | Implementarlo o dejar escrito que se descarta | — | S (descartar) / M | Decisión (D14) |
| C15 | H3: documento de resultados (T7) y medición de T5 | Plan H3 | A medias | `2026-10-19-h3-input.md` no existe. El resultado con 10 % de pérdida de T5 (redundancia) solo está en el mensaje de `21ebc909` | Escribir el documento con lo que ya está medido | — | S | Ejecutar |
| C16 | Detectar el enlace del mando (USB, BT o 2,4 GHz), su frecuencia de reporte y recomendar | Spec §H3.4 | Sin empezar | No hay código. La rama local `claude/adoring-hodgkin-931aa6` (sin push) tiene el diagnóstico de mandos Bluetooth (el G8+ queda limitado a 25 Hz por su firmware BLE) y herramientas en `ClueClient/tools/controller/` | **Descartado** (criterio: foco en Clue y ClueHost). El diagnóstico se descarta | — | — | Descartado |
| C17 | H5: `recvmmsg`, buffers de socket y aviso de 2,4 GHz o RSSI bajo | Spec §H5 | Sin empezar | No hay `recvmmsg` ni código de RSSI | Todo | — | M | Ejecutar |
| C18 | H4: documentar el objetivo "0 audio perdido en 10 min". Audio de menor latencia en el host | Spec §H4 y propuesta del roadmap | El cliente está hecho, falta el documento. El host no tiene nada | AAudio EXCLUSIVE está activo por defecto (`clue_aaudio.c:280`). El roadmap califica el audio del host como "Aceptable" (WASAPI unos 10 ms, Opus 5 ms) | Medición de 10 minutos. Decidir si se busca bajar la latencia del lado del host | — | S / M | Ejecutar (medición) y Decisión (D10) |
| C19 | DroidDeck: comparar con `sweep.sh` con el overlay prendido y apagado. Menús de pulsación larga en juegos | Spec DroidDeck y PR #6 | Sin probar | No hay documento | Medir y verificar | — | S | Permiso (tablet) |
| C20 | queue→present: ideas que no se probaron | `2026-12-02-tb323fu-queue-present.md:48-53` | Cerrado por Daniel | Sin probar: categoría de frame rate, GameManager, menos buffers en el BufferQueue | Nada, salvo que se reabra | — | — | Cerrado |

### 2.4 Marca, versión y publicación

| # | Qué es | Origen | Estado | Evidencia | Qué falta exactamente | Depende de | Esfuerzo | Quién |
|---|---|---|---|---|---|---|---|---|
| C21 | Iconos de Moonlight que siguen en uso | H0 T2 y cambio de logos | A medias | `ClueClient/app/src/main/ic_launcher-web.png` es idéntico (blob `59244cec`) al de upstream `824c37f9`, de 2017. `res/mipmap-{h,m,xh,xxh,xxxh}dpi/ic_launcher.png` e `ic_launcher_foreground.png` son los de upstream y son el icono en API 21 a 25. `drawable-xhdpi/atv_banner.png` es el banner de Android TV (`AndroidManifest.xml:53`). `drawable/app_icon.png` parece no usarse | Generar los PNG desde `ic_clue_foreground.xml` y borrar `app_icon.png` si nadie lo usa | — | S | Ejecutar |
| C22 | Textos que nombran a "Moonlight" como producto | Marca | A medias | `res/values/strings.xml:29,32-34,70,180,185,243,285`. `values-es/strings.xml` tiene 11 líneas, entre ellas la `:264` "Mostrar la política de privacidad de Moonlight", que ya no es cierto porque el enlace va a la política de Clue. Hay 25 idiomas más con 245 menciones, y los idiomas se pueden elegir (`locales_config.xml`). El "About" (`preferences.xml:355`), el namespace `schemas.moonlight-stream.com`, los paquetes `com.limelight` y los comentarios que enlazan issues de upstream deben quedarse | Corregir inglés y español. Para los otros idiomas, ver D15 | D15 | S (en y es) | Ejecutar (en y es), Decisión (resto) |
| C23 | Protocolo `x-clue-*` (negociación por SDP, reporte de fase de vsync, feedback por frame) | Spec §H6 y §7 | Sin empezar | No hay `x-clue` en ningún lado. `AGENTS.md` permite cambiar el protocolo junto con ClueHost | Diseño conjunto con H29 y C8 | — | L | Decisión (D10) |
| C24 | Servicios de Moonlight que la app sigue usando | Marca y dependencia externa | Sin empezar | Test de red contra `android.conntest.moonlight-stream.org` (`utils/ServerHelper.java:27`, usado desde `PcView.java:959`). STUN en `stun.moonlight-stream.org` (`ComputerManagerService.java:381`). Enlace a la wiki de Artemis (`preferences.xml:282`) | Reemplazarlos, quitarlos o aceptar la dependencia | — | S | Decisión (D16) |
| C25 | Versión 0.1.0 fija | H0 | A medias | `versionName "0.1.0"` y `versionCode = 1` (`build.gradle:32-33`) nunca cambiaron. El "About" escribe "Clue 0.1.0" a mano (`preferences.xml:355`) | Tomar la versión de `BuildConfig` y subirla en cada release | C26 | XS | Ejecutar |
| C26 | Primer release publicado | CI | Sin empezar | `.github/workflows/build-apk.yml` crea un Release cuando se pushea un tag `v*`, y los secretos de la clave de firma están cargados. Nunca hubo tag y `gh release list` está vacío. El README (`:108`) y `setup.md:33` lo admiten | Decidir cuándo publicar y pushear el tag `v0.1.0` | C21, C22, C25 | XS | Decisión (D2) |
| C27 | Nombre del dispositivo que el cliente manda al emparejar | Spec §H0 | Pasado al host | `NvHTTP.java:831` sigue mandando `devicename=roth`, el valor de upstream. El nombre se escribe en el host al emparejar (`docs/setup.md:52`) | Nada si alcanza con eso | — | — | Cerrar (D9) |

---

## 3. Siguiente paso, en orden

Primero lo que está en riesgo de perderse, después lo que desbloquea otras cosas y lo que está a un paso de terminar.

1. **H19: commitear y pushear el crate `ui/cluehost-library`.** Hoy existe solo como cambios sin commitear en un worktree. Es XS y evita perder unas 2.200 líneas.
2. **C4: pushear el estudio del bitrate tuner** (`feat/bitrate-tuner-study-1180c3`) y abrir un PR de docs.
3. **H12 y H13: dejar el CI del host en verde.** Uno es una línea en un test de Python y el otro es un test de componentes. Destraba ver con claridad cualquier PR.
4. **H11: mergear `ClueHost#2`.** El cliente ya publica los modos (`Clue#8`). Destraba H1, H20, H25, H26 y H27, y trae `AGENTS.md` y `docs/cluehost/` a `master`.
5. **H4 y después H3: autostart de la app y merge de `ClueHost#5`.** Sin autostart, apagar el tray del host deja la PC sin icono ni aviso de PIN después de reiniciar.
6. **H16 y H9: dejar de avisar actualizaciones de Vibepollo** y cambiar los textos "Web UI". Son chicos y le llegan al usuario.
7. **C1: probar `Clue#11` dentro de un stream** y mergearlo.
8. **C21, C22 (en y es) y C25: cerrar la marca del cliente.** Después, C26: primer release `v0.1.0` de Clue.
9. **H17: reinstalar el host desde `master`** cuando estén #2 y #5 (con permiso). Junto con eso, **H34: reiniciar la PC** para salir de WARP.
10. **H36, H37, C10 y C11: pruebas manuales cortas con Daniel** (colores, permisos al emparejar, dormir y despertar, arranque en frío).
11. **C15: escribir el documento de resultados de H3** con lo que ya está medido.
12. **H1, H2 y H8: etapas 5 y 6 de la UI nativa**, después de D3.
13. **H6 y H7: pipeline de release e instalador**, después de D1 y D2. Incluye H28.
14. **C5 y C6: fases 0 y 1 del bitrate tuner**, después de D8. `Clue#1` ya está cerrado.
15. **H20 y H21: página Library y helper de lanzamiento**, después de D6.
16. El resto: H5, H18, H25 a H27, H31, H33, H35, C12 a C19, y las propuestas del roadmap cuando se decidan.

## 4. Decisiones que solo puede tomar Daniel

> Al cierre del 2026-12-04 ya están decididas todas menos D8, D10, D11 y D14. La respuesta de cada una está en "Estado al cierre del 2026-12-04", al principio del documento.

- **D1.** ¿Cómo se firma el instalador del host: certificado propio, SignPath o sin firma por ahora?
- **D2.** ¿El host instala sus propios drivers (pantalla virtual, mando) o sigue dependiendo de Apollo instalado? ¿Y cuándo sale el primer release de cada proyecto (ClueHost y Clue `v0.1.0`)?
- **D3.** Al borrar `confighttp`: ¿se pierde ya la importación de Steam y Playnite del host, o se espera a que la biblioteca en Rust la reemplace?
- **D4.** ¿Borramos los workflows de upstream (Pages, daily-prerelease, bots de issues) o habilitamos Pages para algo?
- **D5.** ¿Quién avisa de las actualizaciones: el host, la app o los dos?
- **D6.** La biblioteca de juegos, ¿va en una página nueva o como parte de Apps?
- **D7.** ¿Se hace la optimización NVIDIA por juego, con qué consentimiento? ¿Se usa SteamGridDB con una API key tuya?
- **D8.** Tuner: ¿con qué se identifica "esta red" si no se pide el permiso de ubicación? (`Clue#1` ya está cerrado.)
- **D9.** ¿Damos por cerrados el evento `host.status_changed` (H10) y el nombre del dispositivo en el cliente (C27)?
- **D10.** ¿Cuáles de estas propuestas del roadmap se encaran, y en qué orden: alinear con el vsync, LTR con FEC adaptativo, envío por slices o IddCx, protocolo `x-clue-*` y audio de menor latencia en el host?
- **D11.** Colores: ¿hacemos juntos las dos pruebas a ojo? ¿Recomendamos en la guía el modo vívido de la tablet o HDR?
- **D12.** Los mockups `cluehost-steam`: ¿se guardan en `docs/` o se borran?
- **D13.** Las entradas "Coming soon" del Quick Menu: ¿se portan de Artemis o se esconden?
- **D14.** H3: ¿se descarta el hilo de envío con prioridad alta? (La detección del enlace del mando quedó descartada.)
- **D15.** Los 25 idiomas que nombran a Moonlight: ¿se traducen, se corrigen a mano o se dejan solo inglés y español?
- **D16.** ¿Seguimos usando el test de red y el STUN de Moonlight o los reemplazamos?
- **Aprobaciones pendientes:** merge de `ClueHost#2`, reinstalar el host, reiniciar la PC, suspender la PC y usar la tablet para las pruebas (H17, H25, H34 a H37, C1, C10, C11, C13, C19).

## 5. Lo que se puede borrar

Comprobado con `git cherry` contra `origin/master` y `origin/main`: "0 únicos" quiere decir que todos sus commits ya están, o tienen su equivalente, en la rama principal.

**ClueHost**

| Qué | Contenido | Qué se pierde |
|---|---|---|
| Worktrees y ramas `clue/windows-only` (`agent-a3dbc366…`), `feat/confident-lederberg-41a706`, `feat/elastic-ardinghelli-10d2a0` y `feat/clue-branding-readme-7269a2` | 0 únicos, sin cambios sueltos | Nada |
| Worktree `determined-cannon-12e9db` (rama `feat/optimistic-elbakyan-ae48d6`) | 1 commit, equivalente a `ca3045e62` en `master` | Nada |
| Worktree y rama `feat/stream-colors-95d090` | 2 commits de docs, ya en `master` (`0521d0231`, `e72e3ca90`) | Nada |
| Worktree `optimistic-elbakyan-ae48d6` (rama `release/2026-12-04`, ya mergeada como `ClueHost#1`) | Sin seguimiento: `mockups/cluehost-steam/`, más un puntero de submódulo `third-party/build-deps` | Nada: los mockups ya están copiados en `docs/cluehost/mockups/` |
| Worktree `xbox-mode-study-129542` (rama local `feat/xbox-mode-study-129542`) | Mismo commit que la cabeza de `ClueHost#2` (`e1763580a`). Los cambios sueltos son solo de fin de línea en `tokens.ts` y `tokens.css`, más el submódulo | Nada, una vez mergeado #2. Antes del merge, nada que no esté en `origin` |
| Worktree `wonderful-napier-76784f` | Rama local 11 commits detrás de su `origin`. Los cambios sueltos son solo de fin de línea | Nada (todo está en `origin/feat/wonderful-napier-76784f`) |
| Worktree `playnite-study-4bd7e7` | Sus 6 commits están en #2, **pero tiene el crate sin commitear** | **El crate de la biblioteca, si no se hace H19 antes** |
| Worktree `bitrate-tuner-study-1180c3` | 1 commit sin push | **El estudio del tuner, si no se hace C4 antes** |
| Rama remota `feat/single-tray-icon-7d9fc3` y `feat/clue-branding-readme-7269a2` | La primera es `ClueHost#5`, abierto. La segunda está mergeada | Nada para la segunda. La primera se borra después del merge |
| Ramas remotas heredadas de upstream: `archive/*`, `codex/*`, `copilot/*`, `fix/*`, `release/2.*`, `signpath-*`, `arch-repo`, `canary`, `validation/*`, `vibe-test`, `wgc/simplified` y `merge/vibe-vibe` | Historia de Vibepollo | Nada nuestro. Conviene decidirlo junto con D4 |
| Checkout principal `C:\Users\Daniel\Documents\ClueHost` en `master` | Es el `master` de upstream: 347 commits detrás de `origin/master` y 0 adelante | Nada. Conviene ponerlo al día con `git pull` |

**Clue**

| Qué | Contenido | Qué se pierde |
|---|---|---|
| [Clue#1](https://github.com/DanielD2G/Clue/pull/1) y la rama `clue/bitrate-tuner` | Autotuner viejo, en conflicto | El PR ya está cerrado (2026-12-04). La rama se mantiene, porque el estudio reutiliza partes |
| Worktree `agent-adf0e03c96114a904` | Los primeros 8 de los 9 commits de `clue/bitrate-tuner` | Nada |
| Worktrees `agent-a34add9a…`, `agent-a5ba1b92…`, `agent-ac4907f6…`, `bold-ptolemy-ba3ee7`, `capture-timing`, `clue-165hz-3b1658` (`ci/apk-builds`), `friendly-bell-3c98ad` (`measure/tb323fu-queue-present`), `launcher-ui`, `droiddeck-look-985b4d`, `launch-modes`, `xbox-mode` y `clue-readme-docs-30ad32` | 0 únicos, sin cambios sueltos | Nada |
| Worktree `clue-pc-env` (`tools/clue-pc-env`) | 1 commit, equivalente ya en `main` | Nada |
| Worktree `adoring-hodgkin-931aa6` (`claude/adoring-hodgkin-931aa6`) | 1 commit sin push: diagnóstico de mandos BT, 11 archivos, 655 líneas (`measurements/2026-10-19-mandos-bluetooth.md` y `tools/controller/*`) | Nada que se quiera conservar: Daniel pidió descartarlo. Está pendiente de borrar, porque el permiso del entorno bloqueó el borrado |
| Ramas remotas mergeadas: `ci/apk-builds`, `clue/bitrate-300-av1`, `clue/h0-h1`, `clue/launcher-ui`, `feat/clue-165hz-3b1658`, `feat/clue-readme-docs-30ad32`, `feat/droiddeck-look-985b4d`, `feat/launch-modes`, `fix/shortest-path-host-address` y `docs/credit-droiddeck` | Ya en `main` | Nada |
| Checkout principal `C:\Users\Daniel\Documents\Clue` en `main` | 47 commits detrás de `origin/main`. El submódulo `moonlight-common-c` está modificado | Revisar el submódulo antes de hacer `git pull` |

---

## Resumen

- **Pendientes:** 65 filas. Son 38 de ClueHost (H1 a H38) y 27 de Clue (C1 a C27). Dos están en curso en otras sesiones (H3 con `ClueHost#5`, y C2) y dos están cerradas o casi (C20 y C27).
- **Los cinco más importantes:**
  1. H19: el crate de la biblioteca está sin commitear y se puede perder.
  2. H11: `ClueHost#2` sigue abierto, aunque el cliente ya está mergeado.
  3. H12 y H13: el CI del host está en rojo.
  4. H1 a H6: la etapa 5 de la UI nativa, con autostart, instalador y release, no se hizo. Es lo que dejó afuera el borrado del tray.
  5. C9 y C21 a C26: el cliente muestra funciones "Coming soon", conserva iconos y textos de Moonlight y nunca tuvo un release.
- **Se pueden mandar a ejecutar sin preguntar nada:** 26 (H4, H5, H9, H12, H13, H16, H18, H19, H21, H23, H26, H27, H31, H33, C4, C5, C12 en su parte de medición, C15, C17, C21, C22 en inglés y español, C25, más H7, H8, H28 y C7 cuando se cumplan sus dependencias). Otras 11 filas (H17, H25, H34 a H37, C1, C10, C11, C13 y C19) necesitan solo un permiso puntual para usar el host, la tablet o la PC, y el resto espera una de las 16 decisiones.
