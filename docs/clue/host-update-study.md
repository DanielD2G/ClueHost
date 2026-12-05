# Estudio: actualizar ClueHost desde Clue con un toque

Fecha: 2026-12-04. Estado: estudio de viabilidad y diseño, sin implementar. La implementación del actualizador
queda en cola hasta que existan el instalador nuevo y el primer release (`0.1.0`).
Base: `origin/master` en `6d5cef54a` (host) y `origin/main` en `88e41407` de `DanielD2G/Clue` (cliente).

**Veredicto:** se puede hacer, y la parte del cliente es chica. Lo difícil no es la UI ni el protocolo: es que
la PC ejecute código nuevo como SYSTEM porque lo pidió un dispositivo de la red, sin que nadie esté
mirando, y que vuelva sola si algo sale mal. Antes de eso faltan cosas básicas: releases, versionado,
firma, un instalador silencioso y arreglar los permisos de `C:\ClueHost`.

---

## 1. Qué hay hoy

### 1.1 Tres chequeos de actualización, ninguno instala nada

| Dónde | Qué consulta | Qué hace con el resultado |
|---|---|---|
| Host C++, `src/update.cpp:107-217` | `api.github.com/repos/<OWNER>/<REPO>/releases`, hasta 10 páginas. `OWNER/REPO` salen de `cmake/prep/build_version.cmake:29-47` y valen **`Nonary/vibepollo`** por defecto | Aviso en la bandeja ("New update available") con link (`update.cpp:138-167`). Corre al arrancar, cada `update_check_interval_seconds` (86400, `config.cpp:1139`) y 3 s después de empezar un stream. `update.cpp:245` dice "update command removed". `asset_info_t` tiene un campo `sha256` que nadie usa (`update.h:19`) |
| Web UI, `src_assets/common/assets/web/utils/updates.ts:253-278` y `components/layout/UpdateNotice.vue:42-100` | `Nonary/Vibepollo` directo desde el navegador | Aviso y link. El link solo se permite si apunta a `github.com/Nonary/Vibepollo/releases/...`. La UI vieja (`web-legacy/`) hace lo mismo |
| App Rust, `ui/cluehost-app/src/maintenance/releases.rs:7` | `api.github.com/repos/DanielD2G/ClueHost/releases/latest` | Chip "Update" y botón que abre la página del release (`maintenance/mod.rs:623-662`). Como no hay releases, muestra "No releases published yet" |

Solo la app apunta al repo correcto. `DanielD2G/ClueHost` es público, es un fork de `Nonary/Vibepollo`, y
`gh release list` no devuelve nada. Lo mismo pasa con `DanielD2G/Clue`.

### 1.2 Versión, y qué ve el cliente

- La versión se resuelve en `cmake/prep/build_version.cmake`: primero `BUILD_VERSION`, después el tag del
  entorno y por último el tag numérico más alto que esté mergeado. Exige `X.Y.Z` estricto (líneas 173-176).
  Hoy sale **`2.24.0`**, un tag heredado de Vibepollo. Los tests de `releases.rs` suponen versiones `2026.12.x`.
  La decisión para ClueHost es SemVer desde `0.1.0` (ver sección 5).
- La app recibe la versión real por el pipe: `host.hello` y `maintenance.status`
  (`src/control/control_commands.cpp:63-69`, `control_maintenance.cpp:104-126`).
- **El cliente no la recibe por ningún lado.** En `/serverinfo` (`src/nvhttp.cpp:4528-4760`), `appversion`
  vale `7.1.431.-1` y `GfeVersion` vale `3.23.0.74`: son constantes del protocolo GameStream (`nvhttp.h:54,59`).
  Además Clue exige que `appversion` tenga exactamente cuatro enteros (`NvHTTP.getServerAppVersionQuad`,
  `NvHTTP.java:852-866`, lo usa el emparejamiento), así que ahí no se puede poner otra versión.
- Las extensiones de hoy son campos opcionales en `/serverinfo` (`PowerActionVersion`, `SleepAllowed`,
  `VirtualDisplay*`, `Permission`...). Los sensibles solo aparecen por HTTPS con cliente emparejado
  (`nvhttp.cpp:4556-4562`). Las funciones con estado usan endpoints versionados, como `/power-actions/v1`.
  Un cliente de serie ignora los campos que no conoce y nunca llama a esos endpoints.
- `docs/clue/ROADMAP.md:3-10` dice que el host tiene que seguir funcionando con Moonlight de serie, y que
  toda mejora que necesite al cliente se negocia como extensión opcional. `Clue/ClueClient/AGENTS.md:47-49`
  dice ahora que Clue solo tiene que funcionar con ClueHost. Las dos reglas no chocan: el host negocia,
  y Clue puede asumir que el host es ClueHost.

### 1.3 Cómo se instala y se actualiza hoy

- **`tools/clue/install.sh`** (MSYS bash, instalación de desarrollo): compila la app Rust, detiene
  `ClueHostService`, mata los procesos, hace `cmake --install` de los componentes `application` y `assets`
  en `C:/ClueHost`, copia `sunshinesvc.exe`, `cluehost-app.exe` y `cluehostctl.exe`, y crea
  `config\sunshine.conf` (puerto base 57989) si no existe. **No instala drivers**: usa los de Apollo.
  No reinicia el servicio, no tiene modo silencioso ni chequeo de versión, y no vuelve atrás.
- **`tools/clue/setup-admin.ps1:21-40`** (una vez, como admin): reglas de firewall y
  `New-Service ClueHostService` con `C:\ClueHost\tools\sunshinesvc.exe` y arranque `Manual`. En esta PC el
  servicio está hoy en `Auto`, corriendo como `LocalSystem`.
- **`tools/clue/switch.ps1`**: alterna entre `ApolloService` y `ClueHostService`.
- **Instalador heredado** (`packaging/windows/`): MSI de WiX (`cmake/packaging/windows_wix.cmake`) más un
  bootstrapper en C# (`packaging/windows/bootstrapper/VibeshineInstaller.cs`, unas 8.900 líneas). Tiene modo
  silencioso (`/quiet /qn /passive`), actualización mayor del MSI en el lugar, drivers opcionales
  (pantalla virtual, gamepad VHF, usbip) como acciones diferidas, y códigos de salida 0, 3010, 1603, 1223 y
  3017. Pero instala `ApolloService` en `%ProgramFiles%\Apollo`, con el GUID de upgrade y la marca de
  Vibepollo. No sirve tal cual para ClueHost; otra sesión lo está rehaciendo (rama
  `feat/installer-redesign-40c64b`, todavía sin cambios commiteados).

### 1.4 Servicio, proceso y pipe

- `ClueHostService` ejecuta `tools/sunshinesvc.cpp`, el mismo wrapper de Apollo. Cada 3 s espera una sesión
  de consola y lanza `Sunshine.exe` con `CreateProcessAsUserW` en `winsta0\default`, como SYSTEM, dentro de
  un job con `KILL_ON_JOB_CLOSE` **y `BREAKAWAY_OK`** (líneas 62-76 y 445-478). Si el hijo muere lo relanza
  con backoff; si sale con `ERROR_SHUTDOWN_IN_PROGRESS`, el servicio se detiene.
- Quedan nombres heredados: el host abre `"ApolloService"` en `src/entry_handler.cpp:157` y en
  `src/platform/windows/service_startup.h:43,91`, y la tabla de servicio de `sunshinesvc` también dice
  `ApolloService`.
- El pipe `\\.\pipe\ClueHost.Control` lo sirve `sunshine.exe`
  (`src/platform/windows/control_pipe_server.cpp`), con `PIPE_REJECT_REMOTE_CLIENTS` y DACL
  `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0012019B;;;<SID del usuario de consola>)`. Comandos: `host.*`,
  `pairing.*`, `clients.*`, `settings.*`, `apps.*`, `logs.read` y `maintenance.status`. `host.restart`
  termina el proceso y `sunshinesvc` lo relanza; no hay comando para reiniciar el servicio en sí.
- La app (`ui/cluehost-app`) corre como el usuario y habla con el host por el pipe (`ui/cluehost-client`).
- **Regla de frontera del diseño de la app**
  (`docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md:89`): el host, que corre como SYSTEM,
  nunca abre una ruta ni ejecuta nada que mande un cliente. La misma spec (líneas 147-152) dice que la app
  descarga el instalador, verifica el SHA-256 publicado en el release y lo lanza con UAC. Ese diseño no
  sirve para actualizar desde la tablet: ver la sección 3.

### 1.5 Permisos por dispositivo: el caso de dormir la PC

- Los permisos son una máscara `PERM` (`src/crypto.h:48-77`) guardada por dispositivo en
  `sunshine_state.json`, en `named_devices[]`.
- Dormir **no** es un bit de `PERM`: es un campo aparte, `named_cert_t::allow_sleep`, con el comentario
  "Separate administrator opt-in, never inferred from PERM" (`crypto.h:121`).
- Pero ClueHost cambió el emparejamiento: **todo dispositivo nuevo recibe `PERM::_all` y
  `allow_sleep = true`** (`nvhttp.cpp:4031-4035`). La razón es que el PIN ya prueba que el usuario está en
  la PC.
- Cómo se comprueba (`src/power_action.cpp:37-126`, `nvhttp.cpp:4121-4150`):
  1. `GET /power-actions/v1`: exige identidad TLS emparejada y entrega un token de un solo uso (64 hex).
  2. `POST /power-actions/v1/sleep?token=…`: comprueba en orden POST, identidad, `allow_sleep` (403),
     soporte (501), que no haya apps ni sesiones (409), y token (se consume). Responde 202 y recién
     después duerme.
- En la web se activa o desactiva con un toggle (`ClientSettingsEditor.vue:435-447`). La app Rust no tiene
  controles de permisos.
- Ese patrón (bandera por dispositivo, token de un uso, solo si la PC está libre, 202 antes de actuar) es
  justo el que necesita la actualización. La diferencia es que la actualización **no** debe concederse
  sola al emparejar.

### 1.6 Firma y releases

- `.signpath/policies/Vibepollo/release-signing.yml` y `ci-windows.yml:106-135` configuran SignPath con la
  organización y el proyecto de **Nonary**. Solo firman si existe el secreto `signpath_api_token`.
- `sign-release.yml` firma y crea un release borrador en `${GITHUB_REPOSITORY}`. `daily-prerelease.yml` y
  `allocate-release-version.yml` solo corren en `Nonary/Vibepollo`. `ci-windows.yml` baja dependencias de
  Nonary (`libvirtualdisplay`, símbolos, TrueHDR) y **no compila la app Rust** (no hay paso de cargo).
- En `DanielD2G/ClueHost` nunca se publicó un release. ClueHost no tiene firma de código.

### 1.7 Permisos de archivo de la instalación actual (hallazgo)

```
C:\ClueHost                        NT AUTHORITY\Authenticated Users:(I)(M)  y  (I)(OI)(CI)(IO)(M)
C:\ClueHost\tools\sunshinesvc.exe  NT AUTHORITY\Authenticated Users:(I)(M)
```

`C:\ClueHost` cuelga de `C:\`, así que hereda **Modify para cualquier usuario autenticado**. Cualquier
programa que corra como Daniel puede reemplazar `sunshinesvc.exe` o `sunshine.exe`, que corren como SYSTEM.
También puede tocar `config\sunshine_state.json`, que guarda los dispositivos emparejados y sus permisos.
Hoy ya es una escalada local de privilegios, y un actualizador que corra como SYSTEM no se puede apoyar en
esa carpeta. **Arreglarlo es requisito previo**: instalar en `C:\Program Files\ClueHost`, o fijar en
`C:\ClueHost` una ACL sin herencia (SYSTEM y Administradores con control total, Users con lectura y
ejecución). La configuración tiene que quedar fuera del alcance de escritura del usuario.

### 1.8 Lo que importa del cliente Clue

(El `main` local de `C:\Users\Daniel\Documents\Clue` está 47 commits atrás de `origin/main`; leí la versión nueva.)

- Todo es Java con Views XML. No hay Compose ni Fragments.
- `ComputerManagerService` sondea `serverinfo` cada 1,5 s por HTTPS cuando hay emparejamiento. Marca la PC
  `OFFLINE` después de 3 fallos seguidos. Si la PC se cae con la Library abierta, `AppView` muestra
  `lost_connection` y se cierra (`AppView.java:224-249`). Un reinicio del host cierra la Library en unos 5 s
  si no se maneja aparte.
- Dormir la PC es la plantilla exacta: botón `action_sleep_pc` en la barra superior de la Library
  (`activity_launcher.xml:158-173`), visible solo si `getPowerActions()` dice que se permite; confirmación
  con un `StepOut`; si hay una app abierta, primero la cierra; manda el POST una sola vez; y mapea
  409/401/403/501 a mensajes.
- El selector de host (`ui/HostPicker.java`) ya tiene un estado transitorio, "Waking…", con un tiempo
  límite de 90 s (`markWaking`, `WAKE_TIMEOUT_MS`). Sirve de modelo para un estado "Updating…".
- Lenguaje visual: tokens de `clue_theme.xml` (fondo `#0A0B0D`, acento `#1A9FFF`, peligro `#FF8A80`),
  `StepOut` para confirmaciones, la pastilla `clue_home_badge`, `SegmentedProgressView` con 4 segmentos
  animados, y la spec `docs/superpowers/specs/2026-12-03-clue-droiddeck-look.md`. No hay banners ni
  snackbars: los avisos son Toasts.
- Clue no se actualiza solo: no tiene `REQUEST_INSTALL_PACKAGES`, ni `PackageInstaller`, ni FileProvider.
  `versionCode = 1` fijo, `targetSdk 36`, `minSdk 21`. Se distribuye por sideload; CI arma los APK y crea un
  release con un tag `v*`, pero todavía no hay tags. Si falta `keystore.properties`, CI firma con la clave
  de debug.

---

## 2. Flujo propuesto, de punta a punta

### 2.1 Resumen

```
 Tablet (Clue)                     PC: sunshine.exe (SYSTEM)                 cluehost-updater.exe (SYSTEM)        GitHub
 ─────────────                     ──────────────────────────                 ─────────────────────────────        ──────
                                    cada 12 h: lanza "updater check" ───────► consulta releases, baja manifiesto ──► api.github.com
                                                                              verifica la firma, escribe status.json
 sondeo serverinfo (1,5 s) ◄─────── ClueUpdateAvailable=0.2.0
 badge "Update available"
 toca Update → GET /clue-update/v1 ► permiso, PC libre → token
 confirma → POST …/apply?token&version ► revalida todo, registra quién,
                                    escribe request.json, lanza el
                                    actualizador fuera del job ─────────────► revalida el release, descarga,
 progreso (GET cada 1 s) ◄───────── relee status.json                         verifica SHA-256 y firma
                                                                              avisa al host: "installing"
 "Restarting…" (host caído)                                                   instalador /quiet /upgrade
                                    (el instalador detiene el servicio,        espera el código de salida
                                     reemplaza binarios y lo arranca)          health check: pipe host.hello == 0.2.0
 PC ONLINE otra vez ◄────────────── nuevo host lee last_result.json           si falla: reinstala la versión anterior
 "Updated to 0.2.0"                                                       relanza la app de escritorio como el usuario
```

### 2.2 Quién detecta la actualización

El **host**, nunca el cliente. Lanza `cluehost-updater.exe check` al arrancar y cada 12 h (sin stream activo,
como hace hoy `update.cpp`). El actualizador:

1. Lee `https://api.github.com/repos/DanielD2G/ClueHost/releases` (constante compilada, no configurable).
2. Toma el release más nuevo del canal elegido en la PC (estable o prueba).
3. Baja el manifiesto firmado `clue-release.json` y su firma, y los verifica (sección 4).
4. Escribe `status.json` en la carpeta protegida `%ProgramData%\ClueHost\update\`.

Solo se anuncia una versión cuyo manifiesto verificó. Así un release falso no llega ni a mostrarse.
La web UI y `update.cpp` dejan de consultar a Nonary: o leen ese mismo `status.json`, o se apagan. La app
de escritorio también lo lee por el pipe (`update.status`), en vez de consultar GitHub por su cuenta.

### 2.3 Cómo se le avisa al cliente: extensión negociada

Dos piezas, siguiendo el patrón de power actions:

**a) Campos nuevos en `/serverinfo`, solo por HTTPS con cliente emparejado.** Viajan gratis en el sondeo de
1,5 s y alcanzan para pintar el badge:

```xml
<ClueHostVersion>0.1.0</ClueHostVersion>
<ClueUpdateVersion>1</ClueUpdateVersion>          <!-- capacidad: el host entiende /clue-update/v1 -->
<ClueUpdateAvailable>0.2.0</ClueUpdateAvailable> <!-- vacío si está al día -->
<ClueUpdateState>idle</ClueUpdateState>
```

**b) Endpoint versionado `/clue-update/v1`** (HTTPS, certificado de cliente emparejado; 404 en hosts de serie):

- `GET /clue-update/v1` devuelve XML con `CurrentVersion`, `LatestVersion`, `Channel`, `NotesSummary`
  (texto plano corto, con tope de largo), `CheckedAt`, `State`, `Stage`, `Progress` (0-100), `LastResult`,
  `Allowed` (0/1), `BlockedReason` (`not_allowed`, `disabled`, `busy`, `needs_local_install`,
  `reboot_pending`, `client_too_old`) y, si `Allowed=1`, `UpdateToken` con `TokenLifetimeSeconds`.
- `POST /clue-update/v1/apply?token=…&version=0.2.0` devuelve 202 con `UpdateAccepted=1`. La versión
  no elige nada: es una afirmación ("actualizá a lo que me mostraste"). Si ya no coincide con la última
  verificada, el host responde 409. Errores: 401 sin identidad, 403 sin permiso, 409 ocupado o versión
  cambiada, 423 actualización en curso, 429 límite de frecuencia, 501 sin soporte.
- `POST /clue-update/v1/check?token=…` fuerza una nueva consulta (con límite de frecuencia). Va por POST y
  con token porque el host rechaza los parámetros extra en los GET (`NvHTTP.java:745-747`).

Moonlight de serie no ve nada nuevo: los campos son desconocidos y nunca llama al endpoint. Clue detecta
la función igual que con dormir: si recibe un 404 o falta `ClueUpdateVersion`, la función no existe.

### 2.4 Dónde lo muestra Clue

Respetando el lenguaje DroidDeck (sin pantallas nuevas):

1. **Selector de host** (`HostPicker`): debajo del estado, una segunda línea en acento:
   "Update available · 0.2.0". Durante la actualización el estado pasa a **"Updating…"**, como
   "Waking…".
2. **Barra superior de la Library**: un botón de 44 dp junto a `action_sleep_pc` (ícono de flecha hacia
   abajo, fondo `clue_host_chip_bg`), visible solo con `ClueUpdateAvailable` no vacío. Más un punto de acento
   en el chip del host. Se muestra aunque `Allowed=0`: al tocarlo, el `StepOut` explica "Allow updates for
   this device in ClueHost on the PC".
3. **Confirmación** (`StepOut` que crece desde el botón, como `confirmSleep`): "Update ClueHost to
   0.2.0?", la versión actual, el resumen de notas, "The host restarts; about a minute", y los botones
   Cancel / **Update** en acento. Si hay un juego abierto: "Ends <juego> first" (como hace dormir). Si el
   manifiesto exige un Clue más nuevo: "Update Clue first" (sección 6).
4. **Progreso**: el mismo `StepOut` queda abierto con `SegmentedProgressView`, cuyos 4 segmentos encajan con
   las 4 etapas: **Downloading · Verifying · Installing · Restarting**. Si se cierra, el progreso sigue en el
   selector ("Updating… 40%").
5. **Ajustes > Host Settings**: sección "ClueHost" con la versión, el canal (solo lectura; se cambia en la
   PC), la última consulta, "Check now" y el resultado de la última actualización. Y la versión del host en
   "View details".

### 2.5 Qué pasa al tocar Update, y cómo vuelve el cliente

1. Clue llama a `GET /clue-update/v1`. Si `Allowed=0` o `BlockedReason` no está vacío, muestra el motivo.
2. Con la confirmación (y después de cerrar el juego si hacía falta, como en `doSleep()`), manda **un
   solo** `POST …/apply`. Nunca lo reintenta: el token se consume.
3. Mientras el host está arriba, Clue consulta `GET /clue-update/v1` cada 1 s y anima las etapas.
4. Cuando llega `State=installing`, Clue entra en un estado de espera ("Updating…") que **suprime** el
   `lost_connection` de `AppView`. Lleva a la Library al selector con la fila en "Updating…", llama a
   `invalidateStateForComputer` para sondear rápido, y fija un tiempo límite de 5 min.
5. Cuando la PC vuelve a `ONLINE`, Clue consulta el endpoint otra vez:
   - `LastResult=succeeded` y `CurrentVersion` igual a la pedida: "ClueHost updated to 0.2.0" y vuelve
     a abrir la Library.
   - `rolled_back`: "Update failed. ClueHost went back to 0.1.0" con el motivo corto.
   - `succeeded` con `reboot_pending`: "Updated. Restart the PC to finish" (Clue no reinicia la PC).
   - Si se cumple el tiempo límite: "The host hasn't come back. Check the PC". Ese caso es el que hay que
     evitar con la vuelta atrás.
6. El emparejamiento sobrevive porque el instalador conserva `config\` (certificados y
   `sunshine_state.json`). Si no lo hiciera, la tablet perdería el emparejamiento. Es una prueba
   obligatoria del instalador.

---

## 3. Cómo se actualiza el host solo

### 3.1 Diseños comparados

| | A. La app de escritorio descarga y lanza el instalador con UAC (spec actual) | **B. Actualizador propio en Rust, lanzado por el host como SYSTEM, que corre el instalador en silencio** | C. winget |
|---|---|---|---|
| Funciona sin nadie en la PC | **No**: el aviso de UAC aparece en el escritorio seguro y alguien tiene que aceptarlo. Además la app tiene que estar abierta | Sí | A medias: winget como SYSTEM no tiene soporte oficial; es por usuario (paquete AppX) |
| Quién decide qué se ejecuta | La app, como usuario, desde una carpeta que el usuario puede escribir (cambio de archivo entre verificar y ejecutar) | El actualizador, como SYSTEM, desde una carpeta solo para SYSTEM, con una clave fijada en el binario | El manifiesto de `microsoft/winget-pkgs` (hash del instalador) |
| Progreso, verificación de salud, vuelta atrás | Nada fino | Todo a medida | No: winget no informa progreso ni vuelve atrás |
| Canal de prueba | Sí | Sí (prereleases) | Malo: cada versión pasa por la revisión de PRs de winget-pkgs (horas o días) |
| Esfuerzo | Bajo, pero no resuelve el pedido | Medio | Bajo de código, alto de proceso, y depende de terceros |
| Riesgo nuevo | Bajo | Es el componente que más hay que cuidar (sección 4) | Confianza en un tercero |

Descartados: hacerlo dentro de `sunshinesvc` (C++; obligaría a meter red y criptografía en el wrapper, y
se reemplazaría a sí mismo), y un parche binario propio (habría que duplicar la lógica del instalador:
servicio, firewall, drivers).

**Recomendación: B.** La app de escritorio deja de descargar: su botón "Update" de Maintenance llama por el
pipe a `update.apply`, que sigue el mismo camino que la tablet. A (lanzar el instalador a mano con UAC)
queda solo como recurso manual cuando hay alguien en la PC. Hay que actualizar la spec
(`2026-12-02-cluehost-native-ui-design.md:147-152`). La regla de frontera de la línea 89 se respeta: el
cliente no manda código, rutas ni URLs, solo una intención. El host ejecuta un binario que instaló él
mismo, y ese binario solo acepta lo que verifica contra una clave fijada.

Variante de B, si el job da problemas: registrar al instalar una tarea programada "ClueHost Updater" como
SYSTEM, que el host dispara con `IRegisteredTask::Run`. Corre fuera del árbol de procesos del servicio.
Agrega una pieza más; empezaría con el lanzamiento directo.

### 3.2 Paso a paso del diseño B

1. **Lanzamiento.** `sunshine.exe` copia `cluehost-updater.exe` desde la carpeta de instalación a
   `%ProgramData%\ClueHost\update\bin\`. Esa carpeta tiene ACL solo para SYSTEM y Administradores, y la copia
   se verifica por hash contra el original. Después la lanza con `CREATE_BREAKAWAY_FROM_JOB` y
   `CREATE_NO_WINDOW`. El job de `sunshinesvc` ya permite salir (`BREAKAWAY_OK`, `sunshinesvc.cpp:74-76`).
   Por correr desde una copia, el instalador puede reemplazar el actualizador original mientras corre, y
   el proceso sobrevive cuando el instalador detiene el servicio.
2. **Exclusión.** El actualizador toma un lock (mutex con nombre `Global\` y un archivo de lock) para que
   haya una sola actualización a la vez.
3. **Revalidación.** No confía en `request.json` más allá de la versión pedida: vuelve a consultar el
   release, baja el manifiesto, verifica la firma y comprueba versión, canal y que no sea un downgrade.
4. **Descarga.** Baja el instalador a `%ProgramData%\ClueHost\update\staging\`. Calcula el SHA-256 mientras
   descarga y lo compara con el del manifiesto. Después verifica Authenticode con el firmante fijado (cuando
   haya firma de código). El archivo se abre sin compartir escritura entre la verificación y la ejecución.
5. **Última comprobación.** Pregunta al host por el pipe (`host.status`) si sigue libre: sin stream, sin app
   retenida, sin emparejamiento en curso. Si está ocupado, aborta con `busy`.
6. **Aviso.** Llama a `update.prepare` por el pipe. El host marca `installing` (los clientes lo ven) y
   emite un evento a la app de escritorio para que se cierre sola. Si no se cierra en 5 s, el instalador
   la mata.
7. **Instalación.** Ejecuta `ClueHostSetup-<ver>.exe /quiet /upgrade /norestart /log <ruta>` y espera hasta
   10 min. El instalador detiene `ClueHostService` (con eso caen `sunshine.exe` y su job), reemplaza los
   binarios, conserva `config\` y arranca el servicio.
8. **Código de salida.** 0 es éxito. 3010 es éxito con reinicio pendiente. Cualquier otro es fallo y va
   a la vuelta atrás.
9. **Verificación de salud** (hasta 120 s):
   - el servicio está `Running`;
   - el pipe responde `host.hello` con `version == objetivo`;
   - el puerto HTTPS escucha;
   - y `sunshine.exe` no se reinicia en una ventana de 60 s (sin crash loop).

   Si no hay nadie logueado, no hay `sunshine.exe`: el actualizador se conforma con que el servicio quede
   estable y marca `verified=partial`.
10. **Éxito.** Escribe `last_result.json`, sube `max_installed_version`, guarda en caché el instalador
    nuevo (que será la vuelta atrás de la próxima vez) y borra el anterior a ese. Relanza
    `cluehost-app.exe` en la sesión del usuario (`WTSQueryUserToken` y `CreateProcessAsUserW`; SYSTEM tiene
    `SeTcbPrivilege`) si estaba abierta. La app muestra en la PC un toast "ClueHost updated to X (requested
    by <dispositivo>)".
11. **Fallo y vuelta atrás.** Corre el instalador de la versión anterior desde la caché local, con
    `/quiet /allow-downgrade`. Repite la verificación de salud y escribe `rolled_back` con el motivo. Si la
    vuelta atrás también falla, escribe `failed_needs_attention` y deja el servicio en Automático, para que
    al menos un reinicio de Windows lo intente de nuevo. Nunca baja nada para volver atrás: solo usa lo que
    ya estaba en la PC.

El primer update no tiene instalador en caché. Por eso el instalador nuevo, al instalarse, guarda una copia
de sí mismo en `update\cache\` (o el actualizador hace una copia de la carpeta de binarios antes de
instalar). Sin eso, el primer update remoto no tiene vuelta atrás y conviene hacerlo con alguien en la PC.

### 3.3 Binarios en uso, servicio y app

- `sunshine.exe`, `sunshinesvc.exe` y el driver de captura WGC se liberan al detener el servicio.
  `cluehost-app.exe` se cierra por el evento del pipe y, si no, el instalador la mata.
  `cluehost-updater.exe` corre desde la copia de `update\bin\`.
- El instalador tiene que dejar `ClueHostService` en Automático, con acciones de recuperación (reiniciar en
  los fallos 1 y 2). Así un crash del servicio no lo deja abajo hasta que alguien vaya a la PC.
- Antes de esto hay que corregir los `ApolloService` que quedan en el host. Si no, el autoarranque y el
  control del servicio apuntan a otro servicio.

### 3.4 Drivers y reinicio de Windows

- Hoy ClueHost no trae drivers propios (usa los de Apollo), así que el MVP no los toca.
- Cuando el instalador nuevo los incluya, el manifiesto declara la versión de cada driver. El instalador
  solo toca los que cambiaron (`pnputil /add-driver /install` como SYSTEM es silencioso si el certificado
  del editor ya está en `TrustedPublisher`, que se agrega en la primera instalación, con alguien en la PC).
- Un driver IddCx en uso puede pedir reinicio. Entonces el instalador devuelve 3010, el host informa
  `reboot_pending` y Clue muestra "Restart the PC to finish". **El actualizador nunca reinicia Windows.**
  Un reinicio remoto sería otra power action con su propio permiso, fuera de este estudio.
- MVP: si el manifiesto marca `drivers_changed` o `remote_update: false`, el host informa
  `needs_local_install` y Clue dice "This update must be installed at the PC".

### 3.5 Stream activo o juego abierto

La misma política que dormir: **solo con la PC libre** (`activity_t::busy()` de `power_action.cpp:30-32`:
app, sesiones, RTSP, captura, WebRTC). Clue ofrece "End game and update", que cierra la app primero. Si
alguien empieza un stream entre el `apply` y la instalación, el paso 5 aborta. La consulta periódica
tampoco corre durante un stream.

### 3.6 Qué necesita el instalador nuevo (rama `installer-redesign`)

| Requisito | Detalle |
|---|---|
| Modo silencioso | `/quiet`: sin UI, sin preguntas, sin reinicio (`/norestart` implícito), con `/log <ruta>` |
| Actualización en el lugar | Detecta la instalación existente (ruta en `HKLM\SOFTWARE\ClueHost\InstallPath`), detiene el servicio, reemplaza binarios, **conserva `config\`** (credenciales, `sunshine_state.json`, `apps.json`, portadas) y los logs, y arranca el servicio. Reinstalar la misma versión sirve de reparación |
| Downgrade solo explícito | Sin `/allow-downgrade`, rechaza instalar una versión menor (código propio). Con la bandera, permite la vuelta atrás |
| Códigos de salida | 0 éxito; 3010 éxito con reinicio; 1602/1223 cancelado; 1603 error fatal; 1618 hay otra instalación en curso; uno propio para "versión más nueva instalada". Si es MSI, los estándar alcanzan |
| ACL | Carpeta de instalación y `config\` sin herencia de `C:\` (ver 1.7). Crea `%ProgramData%\ClueHost\update\` con ACL solo para SYSTEM y Administradores |
| Servicio | `ClueHostService` en Automático, con acciones de recuperación y la ruta actualizada |
| Drivers | Solo los que cambian. `/skip-drivers` para el modo remoto del MVP. Informa 3010 si un driver queda pendiente |
| Autocontenido | No descarga nada durante la instalación: lo que se ejecuta es solo lo verificado |
| Versión registrada | Escribe `HKLM\SOFTWARE\ClueHost\Version`, que es la fuente para el actualizador |
| Incluye | `cluehost-updater.exe` (con la clave pública adentro) y una copia de sí mismo para la caché de vuelta atrás |
| Firmado | Authenticode cuando exista la firma. Nombre estable: `ClueHostSetup-<versión>.exe` |
| No relanza la app | Como SYSTEM no puede abrirla en la sesión del usuario: eso lo hace el actualizador |

Si el instalador nuevo es un MSI, la vuelta atrás es reinstalar el MSI anterior desde la caché (el MSI
bloquea downgrades si no se permite en `MajorUpgrade`). Si es un instalador propio que copia archivos,
puede servir también restaurar una copia de la carpeta. Cualquiera de los dos funciona si cumple la tabla.

---

## 4. Seguridad

### 4.1 Qué se protege

La capacidad de ejecutar código como SYSTEM en la PC de Daniel. Quien controle la cadena de actualización
controla la PC.

### 4.2 Modelo de amenazas

| # | Atacante | Qué intenta | Defensa |
|---|---|---|---|
| T1 | Alguien en la LAN, sin emparejar | Disparar una actualización o inyectar un instalador | El endpoint solo responde por HTTPS con certificado de cliente emparejado; los campos de update no aparecen en el `serverinfo` por HTTP; el cliente no puede mandar URL ni archivo |
| T2 | Tablet emparejada robada o comprometida | Instalar algo propio o forzar actualizaciones | No puede elegir qué se instala: solo "la última versión verificada". Necesita `allow_update` (apagado por defecto, se activa en la PC). Límite de frecuencia, solo con la PC libre, registro. Lo peor que logra es instalar la versión oficial más nueva |
| T3 | Hombre en el medio entre la PC y GitHub (Wi-Fi, DNS, proxy) | Servir un instalador modificado | TLS con validación del sistema, hosts permitidos (`api.github.com`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`) y, sobre todo, **firma del manifiesto con clave fijada**: aunque rompa TLS, no puede firmar |
| T4 | Cuenta de GitHub o repo comprometido | Publicar un release malicioso o reemplazar un asset | La clave que firma el manifiesto **no vive en GitHub** (sección 4.4). El SHA-256 que propone la spec actual, escrito en el cuerpo del release, no sirve contra esto: lo controla la misma cuenta |
| T5 | Proceso local sin privilegios en la PC | Cambiar el instalador entre la verificación y la ejecución; plantar DLLs; editar `sunshine_state.json` para darse `allow_update` | Carpetas de `update\` y de instalación solo para SYSTEM y Administradores (hoy **no** es así, ver 1.7); el archivo se abre sin compartir escritura; `SetDefaultDllDirectories` en el actualizador; el instalador corre desde una carpeta protegida |
| T6 | Cualquiera con un instalador viejo firmado | Downgrade a una versión con un fallo conocido | Versión del manifiesto mayor que la instalada **y** mayor que `max_installed_version` (guardado solo para SYSTEM); la vuelta atrás usa solo la caché local |
| T7 | Repetición | Reenviar un `apply` capturado | Token de un uso, de vida corta y atado a la identidad TLS; además TLS impide capturarlo |
| T8 | Molestia o denegación de servicio | Pedir actualizaciones en bucle, o una en medio de una partida | Solo con la PC libre; máximo una actualización cada 10 min; después de 2 vueltas atrás seguidas de la misma versión, no se reintenta solo |
| T9 | El propio actualizador | Un fallo al interpretar JSON, XML o el archivo como SYSTEM | Rust, código chico, sin descomprimir nada (ejecuta un instalador firmado), límites de tamaño, y el JSON del manifiesto se interpreta **después** de verificar la firma |

### 4.3 Defensas, en concreto

1. **Origen fijo.** El dueño y el repo están compilados en el actualizador (`DanielD2G/ClueHost`), sin
   opción de configuración en los builds de release. Hay que corregir `SUNSHINE_REPO_OWNER` y
   `SUNSHINE_REPO_NAME` en CMake, o dejar de usarlos.
2. **Manifiesto firmado** (`clue-release.json` y `clue-release.json.sig`), firmado con Ed25519 (formato
   minisign o propio). La clave pública va dentro de `cluehost-updater.exe` y admite dos claves para
   poder rotarlas. Contenido:

   ```json
   {
     "product": "ClueHost", "version": "0.2.0", "channel": "stable",
     "released_at": "2026-12-09T18:00:00Z",
     "min_from_version": "0.1.0", "min_client_version": "0.3.0",
     "remote_update": true, "drivers_changed": false,
     "files": [{ "name": "ClueHostSetup-0.2.0.exe", "size": 48123456,
                 "sha256": "…", "authenticode_thumbprint": "…" }]
   }
   ```

   La verificación es: firma válida, `product` igual a ClueHost, `version` igual al tag del release,
   canal permitido en la PC, versión mayor que la instalada y que el máximo histórico,
   `min_from_version` menor o igual a la instalada, y después tamaño y SHA-256 del archivo.
3. **Authenticode** del instalador (cuando exista firma de código): `WinVerifyTrust` y el certificado
   firmante comparado con uno fijado. Es una segunda capa y además evita SmartScreen en instalaciones
   manuales.
4. **Procedencia (fase posterior).** Atestaciones de artefactos de GitHub (Sigstore, gratis en repos
   públicos) para probar que el binario salió del workflow de `DanielD2G/ClueHost`. Sirve para auditar con
   `gh attestation verify`; verificarlo dentro del actualizador es opcional.
5. **El cliente nunca elige.** El `apply` lleva solo el token y la versión que el usuario vio, y la versión
   solo puede **coincidir** con la que ya verificó el host. No hay ningún parámetro de URL, ruta, archivo
   ni argumento.
6. **Permiso explícito por dispositivo.** Un campo nuevo, `named_cert_t::allow_update`, junto a
   `allow_sleep`, **en `false` por defecto y que no se concede al emparejar** (a diferencia de
   `nvhttp.cpp:4031-4035`). Se cambia solo desde la PC:
   - en la app, al terminar el emparejamiento, una casilla "Allow this device to install ClueHost updates",
     desmarcada (Daniel ya está en la PC para poner el PIN);
   - y en la página de dispositivos de la app y en la web UI.

   Ningún endpoint de red lo puede modificar. Además hay un interruptor global, `remote_update_enabled`
   (apagado por defecto), y el canal (`update_channel`), ambos solo en la PC.
7. **Token de un uso**, igual que dormir: 64 hex, 60 s de vida, atado al UUID del certificado, se consume
   en el `apply`.
8. **Registro.** Cada pedido y cada resultado quedan en:
   - el log del host;
   - `%ProgramData%\ClueHost\update\history.jsonl` (solo SYSTEM), con fecha, nombre del dispositivo, UUID,
     huella del certificado, IP, versión de origen y destino, hashes, resultado y duración;
   - y el registro de eventos de Windows (Application, fuente ClueHost).

   La app lo muestra en Maintenance y avisa con un toast en la PC.
9. **Carpetas.** `update\{bin,staging,cache}` y la carpeta de instalación, solo para SYSTEM y
   Administradores. Nunca `%TEMP%` del usuario.

### 4.4 Si se compromete el repo o la cuenta de releases

- **La clave de firma del manifiesto vive fuera de GitHub**: en la PC de Daniel, cifrada, con copia de
  respaldo offline, o mejor en una llave de hardware. Firmar es un paso manual (`cluehost-release sign`)
  después de que CI publique el borrador. Con eso, un atacante con la cuenta de GitHub puede publicar
  releases, pero ningún host los acepta.
- Si la clave estuviera en un secreto de Actions, comprometer la cuenta equivaldría a SYSTEM en la PC de
  Daniel la próxima vez que toque Update. Si se elige así por comodidad, al menos hay que usar un
  `environment` con revisor obligatorio, tags protegidos y 2FA con llave física. Pero la recomendación es la
  clave offline.
- **Revocación:** el actualizador acepta dos claves públicas. Si se pierde una, un release firmado con la
  otra puede sacarla. Si se pierden las dos, hay que reinstalar a mano en la PC.
- Que la actualización nunca sea automática (siempre hace falta un toque en un dispositivo autorizado)
  limita el daño: un release malicioso no se instala solo, aunque pase la firma.

### 4.5 Riesgos que quedan aun con todo eso

1. **Firmado no quiere decir sano.** Una versión oficial con un bug o una vulnerabilidad se instala igual.
   La vuelta atrás cubre "no arranca", pero no "arranca y funciona mal".
2. **Robo de la clave de firma.** Si la PC donde se firma está comprometida, el atacante ya tiene la PC: el
   riesgo nuevo es chico, pero existe.
3. **El actualizador es superficie nueva como SYSTEM.** Por eso tiene que ser chico, en Rust, y revisado.
4. **Escalada local por el pipe.** Si el pipe gana `update.apply`, cualquier proceso del usuario puede
   pedir una actualización. Solo puede instalar la versión oficial más nueva, así que es aceptable, pero
   conviene que también pida el interruptor global.
5. **Una tablet emparejada con `allow_update` puede forzar** actualizaciones oficiales en momentos
   molestos (solo con la PC libre).
6. **La vuelta atrás no deshace todo**: no deshace drivers instalados ni migraciones de configuración. Si
   una versión migra `sunshine.conf` o `sunshine_state.json`, el instalador tiene que guardar una copia
   antes.
7. **Quedarse sin host lejos de la PC.** Si fallan el instalador y la vuelta atrás, Daniel pierde el
   streaming hasta llegar a la PC. Se reduce con la verificación de salud, el canal de prueba y el MVP sin
   drivers; no desaparece.
8. **Fuera de este estudio, pero relacionado:** el emparejamiento concede `PERM::_all` y `allow_sleep`, y
   hoy cualquier proceso local puede editar los binarios y el estado (1.7). Hay que arreglar esto último
   antes del actualizador.
9. GitHub como dependencia: la API sin autenticar permite 60 consultas por hora por IP (alcanza de sobra
   cada 12 h), y si GitHub no responde no hay actualizaciones, sin otro efecto.

---

## 5. Lo que falta antes de poder hacerlo

1. **Versionado (decidido: SemVer, desde `0.1.0`).** Tags `v0.1.0`; prereleases del canal de prueba
   como `v0.2.0-beta.1`. Encaja con el `X.Y.Z[-pre]` que exige CMake. Hay una trampa: `0.1.0` es **menor**
   que los tags heredados de Vibepollo (`2.24.0`), así que:
   - CI tiene que pasar siempre `BUILD_VERSION` desde el tag, y `build_version.cmake` tiene que dejar de
     tomar "el tag numérico mergeado más alto" (que hoy da `2.24.0`): solo tags de ClueHost, o
     `0.0.0-dev` en builds locales;
   - la PC hoy reporta `2.24.0`, así que cualquier comparación (`releases.rs`, el actualizador) vería
     `0.1.0` como un downgrade. El primer release `0.1.0` se instala a mano, y el máximo histórico del
     actualizador (`max_installed_version`) arranca desde ahí;
   - los tests de `releases.rs`, que hoy suponen versiones `2026.12.x`, pasan a usar `0.x.y`.
2. **Exponer la versión al cliente** (`ClueHostVersion` en `serverinfo` por HTTPS).
3. **Apuntar el chequeo a `DanielD2G/ClueHost`** y unificarlo: `update.cpp`, `updates.ts`,
   `UpdateNotice.vue` y `releases.rs` pasan a leer una sola fuente (el `status.json` del actualizador), o
   se apagan.
4. **Corregir los nombres de servicio**: los `ApolloService` que quedan, y la tabla de `sunshinesvc`.
5. **ACL de la instalación** (1.7) y una ruta definitiva (`Program Files\ClueHost` o `C:\ClueHost`
   endurecido).
6. **Instalador nuevo** con todo lo de la tabla 3.6. Esto depende de la rama `installer-redesign`.
7. **Pipeline de release propio de ClueHost**: un workflow con tag `v*` que compile el host (MSYS2), **la
   app y el actualizador en Rust (hoy no hay cargo en CI)** y el instalador; que genere
   `clue-release.json` y la atestación (`actions/attest-build-provenance`); y que suba todo a un release
   **borrador**. Sin el runner propio ni las dependencias de Nonary que pide `ci-windows.yml`, o
   reemplazándolas.
8. **Firma:**
   - Clave Ed25519 del manifiesto (obligatoria): generarla, guardarla offline con respaldo, y un
     comando para firmar y publicar el borrador.
   - Firma de código Authenticode (recomendada, puede esperar): SignPath Foundation (gratis para código
     abierto, pero hay que postularse con un proyecto propio; la política de `.signpath/` es de Nonary) o
     Azure Artifact Signing (pago mensual, con validación de identidad y disponibilidad por país). Sin
     Authenticode, el ed25519 fijado alcanza para el actualizador; solo se pierde la segunda capa y el
     aviso de SmartScreen en instalaciones manuales.
9. **Canales:** estable para releases normales, prueba para prereleases. El campo `channel` del
   manifiesto tiene que coincidir con el tipo de release. El canal lo elige la PC.
10. **Pruebas del instalador en CI:** instalar, actualizar desde la versión anterior y volver atrás en un
    runner `windows-latest`, comprobando que `config\` sobrevive y que el servicio queda arriba. Hay
    un `tester-windows-installer.yml` heredado que puede servir de base.

---

## 6. De paso: avisar que hay un Clue nuevo (APK)

**Sí sirve el mismo mecanismo**, y además resuelve un problema real. Como el protocolo cambia con PRs
pareados en los dos repos, una actualización del host puede requerir un Clue más nuevo. Propuesta:

- El actualizador también consulta los releases de `DanielD2G/Clue`, con su propio manifiesto firmado
  (`versionCode`, `versionName`, variante, SHA-256 de cada APK).
- `GET /clue-update/v1` suma `ClientLatestVersionCode`, `ClientLatestVersionName` y
  `MinClientVersionCode` (del manifiesto del host). Clue compara con `BuildConfig.VERSION_CODE`.
- Si el Clue de la tablet es más viejo que `min_client_version` del host que se va a instalar, la
  confirmación dice "Update Clue first" y ofrece hacerlo.
- **Descarga:** la tablet tiene internet, así que lo más simple es bajar el APK directo del release de
  GitHub. Que el host haga de proxy (`GET /clue-update/v1/client.apk`, ya verificado) solo vale la pena si
  la tablet no tuviera salida a internet.

**Qué permite Android:**

- **Permiso** `REQUEST_INSTALL_PACKAGES` y la API `PackageInstaller` (sesión, escribir el APK, `commit`).
  El usuario tiene que habilitar una vez "Instalar apps desconocidas" para Clue.
- **Integridad gratis:** Android solo acepta la actualización si el APK está firmado con **la misma
  clave** que el instalado, y si el `versionCode` es mayor. Por eso:
  - los releases tienen que firmarse siempre con la clave real. Hoy CI cae a la clave de debug si falta
    `keystore.properties`: hay que hacerlo obligatorio para los tags;
  - `versionCode` tiene que salir de CI y crecer en cada release (hoy está fijo en 1);
  - hay que elegir el APK de la variante instalada (`standard` o `game`, que comparten `applicationId`).
- **Sin confirmación:** desde Android 12 (API 31), con
  `SessionParams.setRequireUserAction(USER_ACTION_NOT_REQUIRED)`, una app que se actualiza a sí misma
  puede instalar sin preguntar, si es el instalador registrado de su versión actual y tiene un
  `targetSdk` reciente (36 cumple). La primera vez (instalada por adb o desde el navegador) Android pide
  confirmación; después puede ser un toque o ninguno. No está garantizado: es una pista para el sistema,
  y capas como HyperOS pueden agregar su propio escaneo. En Android menor a 12 siempre pide confirmación.
- **Verificación de desarrolladores de Google:** desde el 30 de septiembre de 2026 rige en Brasil,
  Indonesia, Singapur y Tailandia, y Google anunció que se extiende a todos los países en 2027. Las apps de
  desarrolladores no verificados van a necesitar el flujo avanzado de sideload o adb. Hay un tipo de cuenta
  para aficionados (hasta 20 dispositivos, sin documento ni pago). Conviene registrarse antes de que llegue
  a la región de Daniel.

---

## 7. Fases, esfuerzo, riesgos y recomendación

### 7.1 Fases

Esfuerzo aproximado en días de trabajo con agentes, sin contar la espera de terceros (SignPath, Google).

| Fase | Qué | Esfuerzo | Depende de |
|---|---|---|---|
| **0. Bases** | SemVer `0.1.0`, `BUILD_VERSION` desde el tag e ignorar los tags heredados `2.x`; `ClueHostVersion` en `serverinfo`; chequeo apuntando a `DanielD2G/ClueHost` en una sola fuente; nombres de servicio; ACL de la instalación | 1-2 días | Nada |
| **1. Releases** | Workflow de release (host, Rust, instalador); manifiesto; clave Ed25519 offline y comando de firma; release borrador; primer release `0.1.0` instalado a mano | 3-5 días | Instalador con modo silencioso y actualización en el lugar (rama `installer-redesign`) |
| **2. MVP** | `cluehost-updater.exe` (consulta, aplica, verificación de salud, vuelta atrás con caché); `/clue-update/v1` y los campos de `serverinfo`; `allow_update` con casilla al emparejar; `update.*` por el pipe y Maintenance usándolos; en Clue, badge, botón, `StepOut` con 4 etapas, "Updating…" en el selector y resultado | 6-9 días | Fases 0 y 1 |
| **3. Endurecer** | Authenticode con firmante fijado; atestaciones; historial en la app y Event Log; canal de prueba; drivers con 3010 y `reboot_pending`; prueba de instalar, actualizar y volver atrás en CI | 4-6 días | Firma de código |
| **4. Clue (APK)** | Manifiesto de Clue, `min_client_version`, `PackageInstaller` con `USER_ACTION_NOT_REQUIRED`, `versionCode` desde CI y firma obligatoria | 3-4 días | Fase 2 |

### 7.2 MVP

- Solo canal estable. Solo con la PC libre. Nunca drivers: un release con `drivers_changed` muestra "Install
  at the PC". Nunca reinicia Windows.
- Manifiesto Ed25519 con clave offline como única barrera criptográfica. Authenticode viene después.
- `allow_update` por dispositivo, apagado por defecto, activado solo en la PC, más el interruptor global.
- Vuelta atrás con el instalador anterior desde la caché, y verificación de salud por el pipe.
- Registro en `history.jsonl` y en el log del host.
- En Clue: botón en la barra de la Library, confirmación, progreso de 4 etapas, "Updating…" en el
  selector, mensajes de resultado y tiempo límite de 5 min.
- La primera actualización remota, con alguien en la PC, para probar la vuelta atrás en vivo.

### 7.3 Riesgos principales

1. **Seguridad (el central):** ejecución como SYSTEM por la cadena de actualización. Se mitiga con la
   firma del manifiesto con clave fuera de GitHub, el origen fijo, el permiso explícito y las carpetas
   protegidas. Hoy la carpeta de instalación es escribible por el usuario, y eso hay que arreglarlo
   primero.
2. **Dejar la PC sin host lejos de ella:** verificación de salud, vuelta atrás, servicio en Automático
   con recuperación, MVP sin drivers y canal de prueba.
3. **Perder el emparejamiento** si el instalador pisa `config\`: tiene que ser una prueba obligatoria.
4. **Clue viejo contra un host nuevo:** `min_client_version` en el manifiesto.
5. **Dependencia del instalador nuevo:** sin modo silencioso, actualización en el lugar y códigos de
   salida, no hay nada que lanzar.
6. **Merges de Vibepollo** que vuelvan a tocar `update.cpp` o los workflows: mantener el código de
   ClueHost aparte (el actualizador Rust y un workflow propio) reduce los conflictos.

### 7.4 Recomendación

Hacerlo con el diseño B, pero en orden: primero las bases (fase 0) y el pipeline de releases con manifiesto
firmado (fase 1), coordinando con la sesión del instalador los requisitos de 3.6. Recién después el
actualizador y la UI de Clue. Sin releases firmados no hay nada que actualizar, y con `C:\ClueHost`
escribible por el usuario, un actualizador como SYSTEM empeora la seguridad en vez de mejorarla.

---

## Resumen corto

- **Veredicto:** viable con un actualizador propio en Rust que lanza el host como SYSTEM. Ejecuta el
  instalador nuevo en silencio, verifica la salud y vuelve atrás solo. El cliente solo pide; nunca elige
  qué se instala.
- **Dificultad:** media. Unos 15-25 días de trabajo con agentes hasta el MVP endurecido. Lo más pesado es
  el pipeline de releases, el instalador silencioso y el actualizador. En Clue es poco (copia el patrón de
  dormir la PC).
- **Riesgo principal:** ejecutar código como SYSTEM a pedido de la red. Se cubre con un manifiesto
  firmado con una clave Ed25519 fuera de GitHub, origen fijo, permiso `allow_update` apagado por defecto y
  carpetas protegidas. Lo que queda: una versión oficial con bugs, y el robo de la clave.
- **Por dónde empezar:** fase 0. Arreglar la ACL de `C:\ClueHost` (hoy cualquier usuario puede reemplazar
  binarios que corren como SYSTEM), adoptar SemVer `0.1.0` sin que ganen los tags heredados `2.x`, exponer `ClueHostVersion` y apuntar el chequeo a
  `DanielD2G/ClueHost`. En paralelo, pasarle a la sesión del instalador la tabla 3.6.
