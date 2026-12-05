# ClueHost — app nativa de control (diseño)

Fecha: 2026-12-02. Estado: borrador para aprobar.

## Intención

ClueHost hereda de Vibepollo una interfaz web (`confighttp`, HTTPS en el puerto de config, frontend Vue de ~43k líneas) con login, sesiones, CSRF, API tokens, streaming WebRTC e integraciones que no usamos. Queremos:

1. **Sacar del host todo lo atado al web server.** Menos código en el proceso que hace streaming, menos superficie y menos cosas que mantener del upstream.
2. **Una app de escritorio local, en Rust con GPUI, con la estética del cliente Clue**, que cubra solo lo que usamos.
3. **Fijar en el código los ajustes que ya medimos** (thread de latencia del 2026-12-02), para que dejen de ser opciones que se pueden pisar sin querer.

La app es nuestra y corre en nuestra PC: **no hay login**.

## Qué hace la app

Lo que se usa en el día a día, según el usuario: PIN, ajustes de video y agregar apps. Además se mantienen mantenimiento (incluido actualizar) y logs.

| Sección | Contenido |
|---|---|
| Emparejar | Campo de PIN grande y nombre del dispositivo. Se abre sola cuando un cliente pide emparejar. Lista de dispositivos emparejados con desemparejar uno o todos. |
| Apps | Lista de apps de `apps.json`. Agregar, editar y borrar a mano: nombre, ejecutable, carpeta de trabajo y portada (imagen local). Reordenar. |
| Video | Una sola tarjeta con los pocos ajustes de video que se tocan (ver "Ajustes"). |
| Display | Tarjeta propia: display virtual y monitor de destino, resolución, Hz y HDR (ver "Ajustes"). |
| Entrada | Tarjeta propia: teclado, mouse, mando, tipo de mando, rumble (ver "Ajustes"). |
| Audio | Tarjeta propia: streamear audio, dispositivo, silenciar la PC (ver "Ajustes"). |
| Avanzado | Todas las demás claves de config, agrupadas, con controles generados a partir de un esquema. |
| Logs | Log en vivo con filtro por nivel y búsqueda; exportar a archivo. |
| Mantenimiento | Versión instalada, reiniciar el host, estado del driver del display virtual (incluido el aviso de render por software, WARP), buscar e instalar actualizaciones. |

## Objetivos, no objetivos y anti-objetivos

**Objetivos**
- Emparejar, apps, video, logs y mantenimiento desde la app, sin navegador.
- Borrar del host `confighttp`, el frontend web, WebRTC, el sistema de login/sesiones/CSRF/API tokens y el tray del host.
- Los ajustes medidos pasan a ser defaults o constantes del código.

**No objetivos**
- Integraciones con Steam, Playnite y Lutris (se borran).
- Streaming por navegador (WebRTC, se borra).
- Administración remota o desde otra PC de la LAN.
- Varios usuarios, permisos o login.
- Traducciones: la app va en español.
- Linux y macOS (ClueHost es solo Windows).

**Anti-objetivos** (sería un fracaso aunque funcione)
- Cualquier regresión de latencia o de fluidez del stream. El canal de control no toca el camino caliente y corre en hilos de prioridad normal o baja.
- Quedarse en algún momento sin forma de emparejar la tablet. La web se borra recién cuando la app cubre todo.
- Romper la compatibilidad con Moonlight, Artemis y Clue de serie (`nvhttp` y el protocolo de streaming no cambian).

## Restricciones

- **El host corre como SYSTEM** en la sesión del usuario (`ClueHostService` → `tools/sunshinesvc.exe` → `sunshine.exe`). El display virtual solo funciona así. La app corre como el usuario, así que no comparten memoria: hace falta IPC.
- `nvhttp` (emparejamiento y streaming con Moonlight) no depende de `confighttp` en tiempo de ejecución, salvo `confighttp::apps_file_mutex()` (`src/nvhttp.cpp:3343`). Hoy el PIN entra solo por `POST /api/pin` (`src/confighttp.cpp:5111` → `nvhttp::pin`).
- La lógica de escribir y aplicar la config (`persist_config`, `confighttp.cpp:3510`; aplicar en caliente o diferido según haya stream, `confighttp.cpp:510` y `config.cpp:3356`) y la de guardar apps viven dentro de `confighttp.cpp`. Hay que sacarlas a un módulo propio antes de borrar el server.
- Ya existe infraestructura de named pipes con descriptor de seguridad SDDL (`src/platform/windows/ipc/pipes.cpp`), usada para hablar con el display helper, que también corre como usuario.
- `wait_for_ui_ready()` (`src/entry_handler.cpp:253`) espera el puerto de config al arrancar. Hay que sacarla o reemplazarla.
- Toolchain: el host compila con MSYS2 UCRT64. La app compila con Rust (`rustup`, toolchain MSVC), que necesita Visual Studio Build Tools con C++ y el Windows SDK. Hoy no hay Rust instalado en la PC.
- GPUI y `gpui-component` (longbridge) están en desarrollo activo: se fija una versión exacta (crate de crates.io o commit de git).

## Enfoques considerados

| Enfoque | Qué es | A favor | En contra |
|---|---|---|---|
| **A. App GPUI + named pipe nuevo (elegido)** | El host expone un canal de control JSON por named pipe con ACL; la app (proceso de usuario, en el tray) le habla por ahí. Se borra el web server. | Cumple el objetivo de sacar la web. Reusa los pipes existentes. Sin HTTP, TLS, cookies ni CSRF. | Hay que escribir el servidor del pipe y su protocolo (~25 comandos). |
| B. App GPUI sobre la API HTTPS actual | Se desactiva el login para `127.0.0.1` y la app usa los endpoints existentes. | La app anda antes, sin tocar el host. | Todo el server web sigue vivo y hay que mantenerlo. Va contra la intención. |
| C. UI dentro de `sunshine.exe` | La UI corre en el proceso del host. | Sin IPC. | Correría como SYSTEM: el selector de archivos y el tray funcionan como otro usuario. No es Rust/GPUI. |

El usuario eligió **A** el 2026-12-02.

## Diseño

### Procesos

```
ClueHostService (SYSTEM)
  └─ sunshine.exe (SYSTEM, sesión del usuario)
       ├─ nvhttp / RTSP / stream        (sin cambios)
       └─ control pipe server            (nuevo, prioridad normal)
              ▲  \\.\pipe\ClueHost.Control  (JSON por líneas)
              │
cluehost-app.exe (usuario, tray, arranca con Windows)
```

### Canal de control

- **Transporte:** un named pipe, `\\.\pipe\ClueHost.Control`, con mensajes JSON separados por salto de línea. Acepta varias conexiones (por ejemplo, la app y una herramienta de línea de comandos).
- **Seguridad:** SDDL que permite SYSTEM, Administradores y el usuario de la sesión de consola. Ningún acceso de red: el pipe se crea con `PIPE_REJECT_REMOTE_CLIENTS`.
- **Regla de frontera (decisión de diseño):** cualquier programa del usuario puede abrir el pipe, así que **el host, que corre como SYSTEM, nunca abre una ruta de archivo que mande el cliente ni ejecuta nada que mande el cliente**. Las portadas cruzan el pipe como bytes (PNG/JPEG, con tope de tamaño) y el host las guarda con un nombre que elige él. La exportación de logs la escribe la app con las líneas que recibe. El instalador de actualizaciones lo descarga y lo lanza la app. El ejecutable de una app de `apps.json` es la excepción que ya existe hoy: el host lo lanza cuando un cliente emparejado pide esa app, igual que con la web.
- **Mensajes:**
  - Pedido: `{"id": 1, "cmd": "pairing.submit_pin", "args": {...}}`.
  - Respuesta: `{"id": 1, "ok": true, "result": {...}}` o `{"id": 1, "ok": false, "error": {"code": "...", "message": "..."}}`.
  - Evento, sin `id`: `{"event": "pairing.pin_required", "data": {...}}`.
- **Versionado:** `host.hello` devuelve la versión del host y la del protocolo. La app avisa si no coinciden.
- **Comandos** (lista inicial; el builder puede ajustar nombres):

| Área | Comandos | Eventos |
|---|---|---|
| Host | `host.hello`, `host.status` (versión, stream activo, cliente conectado), `host.restart` | `host.status_changed` |
| Emparejar | `pairing.pending` (hay un pedido esperando PIN), `pairing.submit_pin(pin, name)`, `pairing.request_otp(passphrase, name)`, `clients.list`, `clients.unpair(uuid)`, `clients.unpair_all`, `clients.rename(uuid, name)` | `pairing.pin_required`, `clients.changed` |
| Apps | `apps.list`, `apps.save(app)` (alta o edición), `apps.delete(uuid)`, `apps.reorder(uuids)`, `apps.set_cover(uuid, bytes_base64)`, `apps.get_cover(uuid)` | `apps.changed` |
| Ajustes | `settings.schema` (claves con tipo, opciones, rango, default, grupo y si piden reinicio), `settings.get(keys?)`, `settings.set(values)` → devuelve qué se aplicó ya, qué queda para cuando termine el stream y qué pide reiniciar. Lo usan Video, Display, Entrada, Audio y Avanzado. | `settings.changed` |
| Dispositivos | `devices.displays` (monitores y adaptadores para elegir destino), `devices.audio_sinks` (salidas de audio) | |
| Logs | `logs.tail(lines)`, `logs.subscribe(min_level)`, `logs.unsubscribe` | `logs.line` |
| Mantenimiento | `maintenance.status` (driver del display virtual, WARP, ViGEm) | `maintenance.warning` |

- La implementación del host llama directamente a `nvhttp::pin`, `nvhttp::request_otp`, `nvhttp::get_all_clients`, `nvhttp::unpair_client` y `nvhttp::erase_all_clients`, y al módulo de config y apps que se extrae de `confighttp.cpp`.

### Ajustes

**Pasan a defaults o constantes del código** (hoy algunos están solo en `C:\ClueHost\config\sunshine.conf`):

| Ajuste | Valor | Tratamiento |
|---|---|---|
| `capture` | `ddx` | Default |
| `nvenc_split_encode` | `enabled` | Default |
| `nvenc_twopass` | `disabled` | Default |
| `frame_limiter_enable` | `disabled` | Default |
| `dd_use_sunshine_virtual_display_driver` | `enabled` | Default |
| QP mínimo NVENC | activado, HEVC 23 | Ya es default; no aparece en la UI |
| Hilo de entrada de alta prioridad, FEC ajustado a 4 bloques, DSCP, `captureTiming` | — | Ya son comportamiento fijo del código |

"Default" significa: el código arranca con ese valor y la app no lo muestra, pero `sunshine.conf` todavía lo puede pisar para una prueba A/B. Se borran del parser solo las claves de cosas que ya no existen en ClueHost: AMD, QSV, Linux, WebRTC, Steam/Playnite/Lutris y las opciones de la web (login, CSRF, `origin_web_ui_allowed`, tokens). **Nunca se borra una clave que aparezca en el `sunshine.conf` instalado** (`C:\ClueHost\config\sunshine.conf`). El resto (audio, entrada, display, ajuste fino del encoder) queda en el parser con su default actual.

**Tarjeta de video de la app** (propuesta inicial): códec preferido (HEVC o AV1, vía `hevc_mode` y `av1_mode`) y bitrate máximo (`max_bitrate`). Resolución, fps y bitrate de cada sesión los sigue eligiendo el cliente.

**Secciones hechas a mano** (propuesta inicial de campos; el usuario puede ajustarla):

| Sección | Claves |
|---|---|
| Display | `dd_configuration_option`, `output_name` y `adapter_name` (elegidos de `devices.displays`), `dd_resolution_option` + `dd_manual_resolution`, `dd_refresh_rate_option` + `dd_manual_refresh_rate`, `dd_hdr_option`, `dd_config_revert_on_disconnect` |
| Entrada | `keyboard`, `mouse`, `controller`, `gamepad`, `forward_rumble`, `dualsense_haptics_gain`, `native_pen_touch`, `high_resolution_scrolling` |
| Audio | `stream_audio`, `audio_sink` y `virtual_sink` (elegidos de `devices.audio_sinks`), `keep_sink_default`, `high_quality_audio` |

**Avanzado:** todas las claves que quedan en el parser y no están en las secciones anteriores ni fijas, agrupadas como hoy en la web (display avanzado, fluidez, entrada avanzada, audio avanzado, video avanzado, red, host, archivos). Cada control sale de `settings.schema`: interruptor, número con rango, lista de opciones o texto. Las claves que piden reinicio lo indican.

**El esquema vive en el host**, al lado del parser (`config.cpp`), y se sirve por `settings.schema`. Así la app y el host no se desincronizan, y una clave nueva aparece en Avanzado sin tocar la app. Los textos (nombre y descripción de cada clave, en español) también vienen del esquema; se pueden partir de las traducciones al español que ya tiene la web.

Al guardar: `settings.set` escribe `sunshine.conf` con el mismo merge que hoy hace `PATCH /api/config` y aplica al instante si no hay stream, o al terminar el stream si hay uno. La app muestra cuál de los dos pasó.

### Apps

- Se guarda en `apps.json` con el mismo formato y el mismo mutex de hoy.
- La portada se elige con el selector de archivos de Windows, en el proceso de la app (como usuario). La app lee la imagen y se la manda al host como bytes; el host la guarda en su carpeta de portadas.
- Las apps de prueba de Clue (Photon, Noise, Bitrate Test) siguen siendo apps normales.

### Actualizar

- **Origen:** releases de GitHub de `DanielD2G/ClueHost`. La app consulta la API pública (`/repos/DanielD2G/ClueHost/releases/latest`) y compara con la versión del host.
- **Mientras no haya releases:** la sección muestra la versión instalada y "sin releases publicados", sin errores. Se instala con `ClueHostSetup-<versión>.exe` armado desde el código, o con `tools/clue/install.sh` para desarrollo.
- **Con releases:** la app descarga `ClueHostSetup-<versión>.exe` del release, verifica el SHA-256 publicado en el release (`ClueHostSetup-<versión>.exe.sha256`) y lo lanza ella misma con `--silent --launch`, con elevación (UAC). El host no participa. El instalador detiene el servicio y la app, reemplaza los archivos de `C:\ClueHost` sin tocar `config\`, vuelve a arrancar el servicio y abre la app. Sale con 0, 3010 (hace falta reiniciar) o 1603 (falló; el log queda en `%TEMP%\ClueHostSetup.log`). El contrato completo está en [`docs/clue/installer.md`](../../clue/installer.md).
- El pipeline de CI que publica releases es parte de este trabajo, pero de la última etapa.

### Tray y arranque

- El tray del host (`src/system_tray.cpp`) se borra. El tray lo pone la app: abrir, estado (stream activo o no), reiniciar el host, salir.
- La app arranca al iniciar sesión (entrada en `HKCU\...\Run` o tarea programada). Si el host no está, muestra "ClueHost no está corriendo" y reintenta.
- Con `pairing.pin_required`, la app trae su ventana al frente en la sección Emparejar, con el campo de PIN enfocado.
- **Si la app no está corriendo cuando un cliente pide emparejar:** el pedido queda pendiente en el host, como hoy, hasta que vence el tiempo de Moonlight. Al conectarse, la app consulta `pairing.pending` y, si hay uno, abre Emparejar. Abrir la app desde el menú Inicio alcanza para emparejar; no hace falta el tray del host.

### Estética

Se traslada el tema del launcher de Clue (`ClueClient/app/src/main/res/values/clue_launcher.xml` y `clue_theme.xml`):

| Token | Valor |
|---|---|
| Fondo | `#0B0F14` |
| Superficie (diálogos, paneles) | `#151C27` |
| Tarjeta | `#1A2230` |
| Fila | blanco al 8 % (`#14FFFFFF`) |
| Divisor | blanco al 12 % (`#1FFFFFFF`) |
| Acento | `#7CC4FF` |
| Texto / texto tenue | `#FFFFFF` / blanco al 70 % |
| Brillo de foco | `#E8F1FF` |
| Radio de tarjeta | 14 px |

Botones en forma de píldora, tipografía media, filas altas (52–60 px) y foco visible con brillo, igual que en Clue. La app tiene que verse como parte de la misma familia.

### Dónde vive

- Código de la app: `ui/cluehost-app/` en el repo de ClueHost, como un proyecto Cargo independiente del build de CMake.
- El empaquetado copia `cluehost-app.exe` al lado de `sunshine.exe` en `C:\ClueHost`. `tools/clue/install.sh` también la compila y la instala.

## Etapas

Cada etapa deja todo funcionando. La web sigue disponible hasta la etapa 5.

1. **Base:** toolchain de Rust, app con el tema de Clue y el tray, servidor del pipe con `host.*`, emparejamiento y dispositivos. Se puede emparejar desde la app.
2. **Ajustes:** módulo de config extraído de `confighttp.cpp`, esquema en el host, `settings.*` y `devices.*`, secciones Video, Display, Entrada, Audio y Avanzado, defaults fijos en el código y borrado de claves de cosas que ya no existen.
3. **Apps:** módulo de apps extraído, `apps.*`.
4. **Logs y mantenimiento:** `logs.*`, `maintenance.*`, chequeo de releases.
5. **Limpieza de la web:** borrar `confighttp*`, el frontend web, el login/sesiones/CSRF/API tokens, el tray del host (incluidas sus llamadas desde `nvhttp.cpp`) y `wait_for_ui_ready`. Arranque automático de la app. Pipeline de releases en CI. El instalador ya existe: `ClueHostSetup.exe` ([`ui/cluehost-setup`](../../../ui/cluehost-setup), [`docs/clue/installer.md`](../../clue/installer.md)) instala el host, el servicio, la app con arranque al iniciar sesión (`--background`), los drivers y el firewall,; el pipeline de releases (su propia rama) lo arma con `packaging/windows/clue-setup/build.ps1` y lo publica.
6. **Borrar WebRTC:** `webrtc_stream` tiene ganchos en `nvhttp.cpp`, `audio.cpp`, `audio_context.cpp`, `display_helper_integration.cpp`, `frame_limiter.cpp`, `config.cpp` y `power_action.cpp`, varios en el camino caliente. Va en su propia etapa, después de la 5, con su propia medición. Se puede editar el código de `nvhttp` y del stream; lo que no cambia es el protocolo con los clientes.

## Medición

- **Cuándo:** antes de mergear las etapas 1, 5 y 6.
- **Qué:** corridas alternadas (A, B, A, B) de `sweep.sh 120 "forceh265 150000 165"` contra la versión anterior. El host no puede empeorar en `hostLatency`, captura→completo ni cadencia.
- **Dónde:** el script está en `C:\Users\Daniel\Documents\Clue\ClueClient\tools\sweep.sh` (repo de Clue). Necesita la tablet de referencia conectada por `adb` y corriendo Clue. El agente puede correrlo si la tablet está conectada, como se hizo en el thread de latencia; si no, lo corre el usuario.

## Decisiones del builder

- Versión exacta de GPUI y `gpui-component`, y estructura interna de la app.
- Nombres finales de los comandos del pipe y formato de errores.
- Cómo se detecta el SID del usuario de la consola para el SDDL.
- ~~Formato del paquete de release~~: resuelto, es `ClueHostSetup-<versión>.exe` (Rust + GPUI, con el tema de la app) con su `.sha256` al lado. Falta decidir cómo se publica en el release.

## Cambios

- **2026-12-03, etapas 2–4:**
  - La app está en inglés (pedido del usuario), con el tono del cliente Clue en Android.
  - Sin barra de título nativa: la app dibuja la suya (franja de arrastre y botones minimizar/maximizar/cerrar).
  - La limpieza de los parsers del web UI pasa a la etapa 5, junto con el resto del borrado de la web.
  - Los logs se leen por sondeo (`logs.read` con offset), no por eventos.
  - Actualizaciones: solo buscar la última release en GitHub y abrir su página; no descarga ni instala.
