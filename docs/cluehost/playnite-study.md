# Estudio: convertir el launcher de ClueHost en una biblioteca tipo Playnite

Fecha: 2026-12-04 · Rama: `feat/playnite-study-4bd7e7` (basada en `origin/master` `0f226c53d`) · Estado: **estudio de viabilidad, nada implementado**.

## Decisión (2026-12-04)

- **Integración propia, en Rust**, dentro de `ui/` (crate `cluehost-library` + página en `cluehost-app` + helpers `cluehost-launch` / `cluehost-optimize`).
- **De Playnite no se reusa código, binarios ni plugins**: solo la arquitectura y el conocimiento de dónde guarda los datos cada tienda. Por prolijidad, el crate lleva un `NOTICE` que da crédito a Playnite (MIT) como referencia. **No se mira código GPL** (Legendary, Heroic) ni AGPL.
- **Excepción acotada en C++:** el host es dueño de `apps.json` y del ciclo de vida de la sesión. Necesita el comando `apps.sync` y un gancho al arrancar que ejecute `cluehost-optimize revert-pending`. Toda la lógica vive en Rust y el host solo la invoca.
- `tools/playnite_launcher` y `steam_process_tracker` se mantienen hasta que el helper Rust los reemplace; después se borran junto con el resto de Steam/Playnite en la etapa 5.
- Esto actualiza el "no objetivo" del spec de la UI nativa: la biblioteca de juegos ahora es objetivo, pero en la app, no en el host.

## Veredicto en 30 segundos

- **Es viable, con dificultad media.** El 80 % del valor (juegos *instalados* de todas las tiendas, con portada, publicados a Clue y lanzables) sale de leer archivos locales y el registro. No hace falta login en ninguna tienda para eso.
- **Lo difícil no es detectar, es lanzar bien.** Las tiendas se lanzan con URIs (`steam://…`, `com.epicgames.launcher://…`) cuyo proceso termina al instante. El host tiene que seguir al proceso real del juego para saber cuándo terminó la sesión. Vibepollo ya resolvió esto para Steam y Playnite en C++; hay que generalizarlo.
- **"Settings óptimos de NVIDIA" es mucho más factible de lo esperado.** La NVIDIA App instalada en esta PC (11.0.9.585) levanta un **servidor MCP local** (`http://127.0.0.1:13508/mcp`) con las herramientas `nvapp_client_get_applications` (lista los juegos con su estado de optimización) y `nvapp_client_set_game_optimization` (aplica *Recommended / Quality / Balanced / Performance / Revert*). Es decir: podemos pedirle a NVIDIA que aplique **sus** settings óptimos, sin escribir nosotros ni un archivo de configuración de juego. Probado con The Witcher 3 ([§5.4](#54-prueba-real-con-the-witcher-3-2026-12-04)): aplica según la resolución de la pantalla activa, pero **su `Revert` no restaura los settings previos**, así que la reversión necesita backup propio.
- **La biblioteca completa (juegos que tenés pero no instalaste) es la parte cara y frágil:** requiere OAuth/APIs web no oficiales por tienda. Recomiendo dejarla fuera del MVP.
- **Recomendación:** empezar por un crate Rust `cluehost-library` con Steam + Xbox + Epic (instalados), un comando nuevo `apps.sync` en el host y el botón "Optimizar con NVIDIA". MVP en ~3–4 semanas de una persona. Ver [§8](#8-fases-esfuerzo-y-recomendación).

> **Ojo con una decisión previa:** el spec de la UI nativa (`docs/superpowers/specs/2026-12-02-cluehost-native-ui-design.md`) lista "Integraciones con Steam, Playnite y Lutris (se borran)" como **no objetivo**, y el plan de etapas las saca del schema y las programa para borrar en la etapa 5. Este estudio propone reintroducir el concepto, pero **en la app de escritorio (Rust), no en el host**. Antes de borrar el código C++ de Steam/Playnite en la etapa 5 conviene decidir esto, porque parte de ese código (seguimiento de procesos) es justo lo que hace falta.

---

## 1. Cómo está armada hoy `ui/cluehost-app`

| Aspecto | Estado actual |
|---|---|
| Workspace | `ui/Cargo.toml` con `cluehost-proto` (protocolo), `cluehost-client` (cliente tokio del pipe + `cluehostctl`), `cluehost-app` (la UI). |
| Framework de UI | **GPUI** vía `gpui-kit = 0.12.0` (el framework de Zed + componentes). Tray con `tray-icon`, HTTP con `ureq` (rustls), `image` solo PNG. |
| Habla con el host | Named pipe local `\\.\pipe\ClueHost.Control`, **un objeto JSON por línea** (`{id, cmd, args}` → `{id, ok, result|error}` + eventos `{event, data}`). Línea máxima 4 MiB (para portadas en base64). Versión de protocolo 1. |
| Proceso | La app corre **como el usuario logueado**; el host corre como servicio **SYSTEM** (`ClueHostService`). Esto importa: todo lo que vive en `HKCU`, `%APPDATA%`, paquetes Appx por usuario o la NVIDIA App solo se ve bien desde la app. |
| ¿Concepto de biblioteca? | **Sí, visual.** La página *Apps* ya es "una biblioteca estilo Steam": lista de 280 px con grupos, filtro, filas con portada, y a la derecha hero + capsule + play bar (`apps/mod.rs`, vocabulario en `library.rs`, arte en `art.rs`). Incluso hay un color "Steam" en `art::Cover`. |
| Datos de apps | `apps.list`, `apps.save`, `apps.delete`, `apps.reorder`, `apps.get_cover`, `apps.set_cover`, evento `apps.changed`. Cada app: `{uuid, name, cmd, working_dir, has_cover, system}`. Portada PNG/JPEG ≤ 2 MiB. |
| Lo que **no** soporta | `apps.save` (host: `src/control/control_apps.cpp`) solo acepta `name`, `cmd`, `working_dir`. No hay `detached`, `prep-cmd`, origen (tienda/ID), ni marca de "gestionada". Las apps elevadas se rechazan. |

**Cómo llega a Clue:** el host sirve a Moonlight/Clue la lista de `C:\ClueHost\config\apps.json` (vía `nvhttp`). Todo lo que la app de escritorio guarde con `apps.save` aparece en Clue. O sea, la "lista de streaming" **ya es** la salida natural de una biblioteca: no hay que inventar un canal nuevo hacia el cliente Android.

**Herencia de Vibepollo en el host (C++), hoy apagada:**

- Steam: `src/steam_integration.*` (parser VDF, escaneo de bibliotecas), `steam_auto_sync*`, `steam_artwork.*`, `steam_process_tracker.*`, `confighttp_steam.cpp`. Marca las entradas con `steam-managed`, `steam-id`, `steam-source`, `steam-install-dir`…
- Playnite: `src/platform/windows/playnite_*` + plugin C# `plugins/playnite/SunshinePlaynite` (expone la biblioteca de Playnite por un pipe) + `tools/playnite_launcher` (lanza y **espera el proceso del juego** por carpeta de instalación, con foco y Lossless Scaling).
- Lutris (Linux, irrelevante).
- En el `sunshine.conf` instalado: `steam_enabled = false`, `playnite_enabled = false`.

Esto es útil como referencia de *reconciliación* (entradas gestionadas vs manuales) y de *seguimiento de proceso*, aunque no lo usemos tal cual.

---

## 2. Arquitectura propuesta

```
ui/
  cluehost-library/        ← NUEVO crate sin UI, testeable, solo Windows
    src/model.rs           GameRecord, LaunchSpec, Source
    src/providers/{steam,xbox,epic,gog,ea,ubisoft,battlenet}.rs
    src/art.rs             resolución de portadas (local → CDN → SteamGridDB)
    src/nvidia.rs          cliente MCP de la NVIDIA App (optimización)
    src/cache.rs           %LOCALAPPDATA%\ClueHost\library\library.json
  cluehost-app/src/library_page/   ← NUEVA sección (o extensión de Apps)
  cluehost-proto / host    ← comando nuevo apps.sync
```

**Modelo mínimo:**

```rust
pub struct GameRecord {
    pub source: Source,            // Steam, Xbox, Epic, Gog, Ea, Ubisoft, BattleNet, Manual
    pub store_id: String,          // appid, AUMID, AppName, gameId…
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub exe_hints: Vec<PathBuf>,   // para seguir el proceso real
    pub launch: LaunchSpec,        // Uri(String) | Exe{path,args,cwd} | AppsFolder(AUMID)
    pub art: ArtRefs,              // cover 600x900, hero, logo (rutas locales o URLs)
}

pub trait LibraryProvider {
    fn source(&self) -> Source;
    fn is_present(&self) -> bool;                 // ¿la tienda está instalada?
    fn installed(&self) -> anyhow::Result<Vec<GameRecord>>;
}
```

**Flujo:** la app escanea en un hilo de fondo (al abrir + botón "Actualizar" + opcionalmente `notify` sobre los manifiestos), muestra la biblioteca agrupada por tienda (los `group_header` ya existen) y el usuario elige qué publicar a Clue (o "publicar todos los instalados").

**Integración con el host — comando nuevo `apps.sync`:**

```json
{"cmd":"apps.sync","args":{"source":"library","entries":[
  {"key":"steam:1649240","name":"Returnal","launch":{"uri":"steam://rungameid/1649240"},
   "install_dir":"C:\\…\\Returnal","exe_hints":["Returnal-Win64-Shipping.exe"]}]}}
```

- El host reconcilia solo las entradas con `library-managed: true` (alta/baja/cambio), **nunca toca las manuales** ni las de sistema, y emite un único `apps.changed`. Es el mismo patrón que ya usa `steam_sync_policy.cpp`.
- La portada sigue usando `apps.set_cover` (ya existe, ≤ 2 MiB).
- Alternativa más barata: extender `apps.save` con `detached` y campos extra. Peor: N idas y vueltas, sin borrado de juegos desinstalados, sin atomicidad.

**Ciclo de vida del stream (el punto crítico):** Sunshine/ClueHost termina la app cuando su proceso `cmd` sale. Con `steam://rungameid/…` el proceso "sale" en milisegundos. Opciones:

1. `detached` + seguimiento del proceso real (por `install_dir`/`exe_hints`, con timeout de arranque y de cierre). Es lo que hace `tools/playnite_launcher` y `steam_process_tracker`. **Recomendado:** extraer de ahí un "game watcher" genérico en el host (o un helper Rust `cluehost-launch.exe` que el host ejecute como `cmd` y que termine cuando termina el juego). El helper Rust es más simple de mantener junto a la biblioteca y no toca el camino caliente del stream.
2. Lanzar el `.exe` directo (sin la tienda). Funciona en GOG/juegos sin DRM, **rompe** en Steam (DRM/overlay), EA, Ubisoft y Xbox. Solo como fallback.

---

## 3. Tienda por tienda

Pruebas de **solo lectura** hechas en esta PC el 2026-12-04:

| Tienda | Encontrado en esta PC |
|---|---|
| Steam | 2 bibliotecas (`C:\Program Files (x86)\Steam`, `D:\SteamLibrary`), **20** `appmanifest_*.acf` (incluye redistribuibles y SteamVR, hay que filtrarlos); portadas locales en `appcache\librarycache\<appid>\library_600x900.jpg`, `library_hero.jpg`, `logo.png` (694 carpetas). |
| Xbox / Game Pass | **3** juegos en `X:\XboxGames\*\Content\MicrosoftGame.config` (Flight Simulator 2024, Persona 5 Royal, Valor Mortis), los mismos 3 vía `Get-AppxPackage` con `MicrosoftGame.config`. Gaming Services instalado. |
| Epic | `LauncherInstalled.dat` existe pero vacío (0 juegos), 0 manifiestos `.item`. |
| GOG | No instalado. |
| EA app | No instalado. |
| Ubisoft Connect | Instalado, 0 juegos en `Launcher\Installs`. |
| Battle.net | Instalado; **Diablo IV** detectado vía claves `Uninstall` (Publisher = Blizzard). `Agent\product.db` existe. |
| Playnite | Instalado, con plugins Steam/Epic/GOG/Xbox/Origin/Uplay/Battle.net/Humble + el conector `SunshinePlaynite`. |

### 3.1 Resumen

| Tienda | Instalados (local) | Biblioteca completa | Lanzamiento | Dificultad |
|---|---|---|---|---|
| **Steam** | `HKCU\Software\Valve\Steam\SteamPath` → `steamapps\libraryfolders.vdf` → `appmanifest_<id>.acf` (VDF). | Sin login: `userdata\<id>\config\localconfig.vdf` tiene apps con tiempo de juego (no todo lo comprado). Completa: Steam Web API `GetOwnedGames` con API key del usuario + SteamID64 (perfil público) o `licensecache` cifrado (no). | `steam://rungameid/<appid>` | **Baja** |
| **Xbox / MS Store / Game Pass** | `Windows.Management.Deployment.PackageManager::FindPackagesForUser("")` + `MicrosoftGame.config` (GDK) o `AppxManifest.xml` (UWP); filtrar por tener `MicrosoftGame.config` o estar en `XboxGames`. AUMID = `PackageFamilyName!AppId`. | Xbox Live (titlehub) con auth XBL/XSTS: OAuth Microsoft, tokens que caducan. Catálogo Game Pass "no instalado" requiere eso o el catálogo público. | `explorer.exe shell:AppsFolder\<AUMID>` o `IApplicationActivationManager::ActivateApplication` (devuelve PID ✔). | **Media** (WinRT + filtrar no-juegos + carpetas `WindowsApps` protegidas) |
| **Epic** | `%ProgramData%\Epic\UnrealEngineLauncher\LauncherInstalled.dat` (JSON) + `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` (JSON: `DisplayName`, `InstallLocation`, `LaunchExecutable`, `CatalogNamespace`, `CatalogItemId`, `AppName`). | API web de Epic con OAuth (lo que hace Legendary/Heroic/Playnite). No oficial. | `com.epicgames.launcher://apps/<ns>%3A<itemId>%3A<appName>?action=launch&silent=true` | **Baja** (instalados) / **Alta** (biblioteca) |
| **GOG** | Playnite: claves `Uninstall\<id>_is1` con Publisher `GOG.com` + `goggame-<id>.info` (JSON con `playTasks`) en la carpeta. Alternativa: `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<gameId>`. | Playnite usa login web + API de cuenta. Sin red: `%ProgramData%\GOG.com\Galaxy\storage\galaxy-2.0.db` (SQLite) tiene la biblioteca de Galaxy; formato no documentado. | `GalaxyClient.exe /launchViaAutostart /gameId=<id> /command=runGame /path="<dir>"` o el exe de `playTasks` (sin DRM). | **Baja** (instalados) / **Media** (biblioteca vía SQLite) |
| **EA app** | Registro `HKLM\SOFTWARE\WOW6432Node\Electronic Arts\<juego>` / `EA Games\…` (`Install Dir`) + `__Installer\installerdata.xml` en la carpeta del juego (contentIDs); offer IDs en `%ProgramData%\EA Desktop\InstallData`. **Playnite no tiene plugin de EA** en su repo oficial: no hay referencia de calidad. | API web EA con login (frágil). | `link2ea://launchgame/<id>` o el viejo `origin2://game/launch?offerIds=…`; ninguno documentado, hay que probar cuál anda en la EA app actual. | **Alta** (IDs y URIs sin documentar) |
| **Ubisoft Connect** | `HKLM\SOFTWARE\(WOW6432Node\)Ubisoft\Launcher\Installs\<id>` (`InstallDir`; el nombre de la subclave es el ID). | **Local, sin login**: Playnite lee `…\Ubisoft Game Launcher\cache\configuration\configurations` (protobuf con YAML embebido) para nombres y biblioteca. | `uplay://launch/<id>` | **Media** |
| **Battle.net** | Claves `Uninstall` cuyo `UninstallString` matchea `Battle\.net.*--uid=(…)`; fallback `%ProgramData%\Battle.net\Agent\product.db` (protobuf `InstalledProductInfo`), porque algunos juegos no crean claves. Mapear uid → código de producto. | API web Blizzard con login web. | `"Battle.net.exe" --exec="launch <código>"` (es lo que usa Playnite; el código de Diablo IV debería ser `Fen`, a confirmar). | **Media** (tabla de códigos a mano) |
| Amazon Games | `%LOCALAPPDATA%\Amazon Games\Data\Games\Sql\GameInstallInfo.sqlite` | `GameProductInfo.sqlite` (local) | `amazon-games://play/<id>` | Baja |
| itch.io | `%APPDATA%\itch\db\butler.db` (SQLite) | ídem | exe directo | Baja |
| Manual / emuladores | Lo que ya hace "Add app" | — | exe | — |

### 3.2 Crates de Rust útiles

| Necesidad | Crate | Comentario |
|---|---|---|
| Steam (rutas + VDF + manifiestos) | `steamlocate` 2.1 | Resuelve `libraryfolders.vdf`, `appmanifest`, shortcuts no-Steam. MIT, mantenido. |
| Escáner multi-tienda "hecho" | — | No hay uno usable: `game-scanner` (MIT) está abandonado desde 2022 y `lib_game_detector` es AGPL. Hay que escribirlo. |
| VDF genérico | `keyvalues-parser` / `keyvalues-serde` | Para `localconfig.vdf`, `loginusers.vdf`. |
| Registro | `winreg` | Ya trivial; o `windows-sys` que ya está. |
| Paquetes Appx / activación | `windows` (features `Management_Deployment`, `ApplicationModel`, `Win32_UI_Shell`) | `PackageManager`, `IApplicationActivationManager`. Es la única dependencia "pesada" nueva. |
| SQLite (GOG, Amazon, itch) | `rusqlite` (`bundled`) | |
| XML (`MicrosoftGame.config`, `installerdata.xml`) | `quick-xml` / `roxmltree` | |
| protobuf (Battle.net `product.db`) | `prost` | Requiere reconstruir el `.proto`. Alternativa: solo registro. |
| Seguir procesos | `windows-sys` (`ToolHelp32`, `QueryFullProcessImageNameW`, Job objects) | Lo mismo que hace `focus_utils.cpp`. |
| Cliente MCP (NVIDIA) | `ureq` + `serde_json` (ya están) | Son 3 POST JSON-RPC; no hace falta un SDK MCP. |

> El estado y la licencia exacta de cada crate están en la [sección 7](#7-licencias).

### 3.3 ¿Portar Playnite o reimplementar?

**Reimplementar, usando Playnite como especificación.** Razones:

- Playnite es C#/.NET Framework + WPF; su núcleo (`Playnite.SDK`, `LibraryPlugin`, `GameMetadata`, base LiteDB) no se "porta" a Rust, se reescribe. Lo valioso son **los detalles de cada plugin** (qué clave de registro, qué campo del manifiesto, qué filtro de "no es un juego", qué URI), y eso cabe en unos cientos de líneas Rust por tienda.
- La parte de detección de instalados de cada plugin es chica (Steam, Epic, GOG, Ubisoft: ~200–400 líneas C#). La parte de biblioteca completa (OAuth, scraping de APIs web) es la mayor parte del código y la que más se rompe; no la queremos en el MVP.
- Arquitectura a copiar de Playnite: **proveedor por tienda con interfaz común**, **ID estable = (plugin, GameId)**, separación entre *library provider* y *metadata provider*, y la regla de no borrar datos editados por el usuario al re-sincronizar.

**Dato de contexto:** Playnite mismo está en transición. El repo de plugins de GitHub se archivó el 2026-10-28, y Playnite 11 es una reescritura en alpha cuyo plugin de Steam, por ahora, solo importa instalados, sin vincular cuenta. O sea, ni Playnite considera "biblioteca completa por login" una pieza base. Eso refuerza empezar por instalados.

**Atajo opcional:** si el usuario ya tiene Playnite (esta PC lo tiene), el host ya sabe importar su biblioteca vía el conector `SunshinePlaynite`. Pero eso exige Playnite abierto, C#/.NET y Playnite 10 (el README avisa que Playnite 11 cambia el SDK). No lo recomiendo como camino principal; sí como importador alternativo más adelante.

---

## 4. Metadatos y arte

| Fuente | Qué da | Acceso | Licencia / condiciones |
|---|---|---|---|
| **Caché local de Steam** (`appcache\librarycache\<appid>\`) | `library_600x900.jpg` (portada vertical, encaja con las capsules 132×176 de la app), `library_hero.jpg`, `logo.png`, `header.jpg` | Lectura de disco, sin red | Arte de Valve/editor. Uso local para mostrar al usuario su propia biblioteca: el mismo uso que hace Steam. |
| **CDN de Steam** | Las mismas imágenes por appid (`…/store_item_assets/steam/apps/<appid>/library_600x900.jpg`, hero 1920×620, `logo.png`) | Sin key | Igual que arriba; no redistribuir. **Ojo:** muchos juegos nuevos usan una carpeta con hash (`…/apps/<appid>/<hash>/library_600x900.jpg`), así que el patrón fijo no sirve siempre: preferir la caché local o leer la ruta real de los datos de la app/tienda. |
| **Arte del paquete Xbox** | `Square150x150Logo`, `StoreLogo`, splash del `MicrosoftGame.config`/`AppxManifest` | Disco | Del editor, uso local. Calidad baja para portada vertical → complementar. |
| **Manifiestos Epic / GOG / EA** | Casi nada local (Epic guarda URLs de arte en el catálogo web) | — | — |
| **SteamGridDB** | Grids (600×900), heroes, logos, íconos para **cualquier** tienda, buscables por nombre o por ID de Steam/GOG/Epic… | API REST con **API key gratuita por usuario** | Arte subido por la comunidad; condiciones del servicio. Lo correcto es que **cada usuario ponga su propia key** (como hace Playnite). |
| **IGDB** (Twitch) | Metadatos: descripción, géneros, fecha, portadas | OAuth *client credentials* de Twitch (client id + secret), 4 req/s | **Gratis solo para uso no comercial**. Requiere secret → no puede ir embebido en un binario open source. Playnite lo resuelve con un proxy propio. |
| **PCGamingWiki** | Dónde está el archivo de config de cada juego, si soporta HDR/ultrawide/frame cap, IDs cruzados entre tiendas | API Cargo/MediaWiki pública, sin key | Contenido bajo licencia Creative Commons (ver §7). |

**Recomendación de arte:** local de Steam → CDN de Steam (si hay appid) → arte del paquete Xbox → SteamGridDB (opcional, con key del usuario) → la capsule generada que ya existe en `art.rs`. Convertir a PNG/JPEG ≤ 2 MiB antes de `apps.set_cover` (la `image` del workspace hoy solo trae `png`; sumar `jpeg`).

---

## 5. Settings gráficos óptimos

### 5.1 Hallazgo: la NVIDIA App ya expone esto localmente

En esta PC, la **NVIDIA App 11.0.9.585** instala `NvAppMcpServer.exe` y publica su descriptor en `%LOCALAPPDATA%\NVIDIA Corporation\NVIDIA app\McpServer\server.json`:

```json
{ "name": "nvidia-app", "http": "http://127.0.0.1:13508/mcp",
  "stdio": "C:\\Program Files\\NVIDIA Corporation\\NVIDIA App\\McpServer\\NvAppMcpServer.exe" }
```

Es un servidor **MCP** (Model Context Protocol, JSON-RPC sobre HTTP en localhost). `tools/list` devuelve 12 herramientas; las relevantes:

| Herramienta | Qué hace | ¿Solo lectura? |
|---|---|---|
| `nvapp_client_get_applications {game?, preset?}` | Lista los juegos que detectó la NVIDIA App con `opsSupported`, `belowMinimumSpec`, y por perfil `ac`/`battery`: `currentState` (`UNOPTIMIZED`…), `availablePresets` y `unavailableReason`. | Sí |
| `nvapp_client_set_game_optimization {game, preset, powerSource?}` | Aplica `Recommended` (la recomendación por juego de NVIDIA), `Quality`, `Balanced`, `Performance` o `Revert` (vuelve a los valores por defecto). | No (idempotente) |
| `nvapp_client_launch_application {game}` | Lanza un juego detectado. | No |
| `nvapp_client_get_driver_status`, `…_release_notes` | Estado del driver. | Sí |
| `nvapp_overlay_*` | Grabación, filtros, overlay de estadísticas. | Mixto |

Resultado real de `get_applications` acá (solo lectura): **16 apps detectadas, 12 con OPS**. 10 tienen los 4 presets disponibles (Assetto Corsa, League of Legends, Delta Force, The Thaumaturge, MSFS 2024, Armored Core VI, Diablo IV, The Witcher 3, Dragonsword Awakening, Sekiro). En Dragon's Dogma 2 y Clair Obscur dice *"the current game configuration is unavailable. Start and close the game…"*: NVIDIA necesita que el juego se haya abierto una vez para que exista su archivo de config.

Por dentro, NVIDIA baja por juego una tabla de configuraciones por GPU y resolución (`NvBackend\Recommendations\<juego>\…\pops.pub.tsv`, desde `wpc-download.gfe.nvidia.com`) y la aplica con scripts Lua propios (`ini_parser_v1.lua`, `context_v1.lua`…) que editan el archivo de config del juego. **No necesitamos reimplementar nada de eso**: lo pedimos por MCP.

**Qué es factible con esto:**

- En la ficha de cada juego: chip "NVIDIA: Optimizado / Sin optimizar / No soportado", y botón **"Aplicar óptimos de NVIDIA"** (preset `Recommended`) con **"Revertir"**.
- Opción "aplicar `Recommended` antes de cada stream" (idempotente).
- Matching juego ↔ NVIDIA: por nombre (`game` es el nombre que da NVIDIA) cruzado con `InstallDirectory` que la NVIDIA App guarda en `NvBackend\ApplicationStorage.json` (trae `Distributor`, `InstallDirectory`, `LaunchCmd`, `IsOpsSupported`). Cruzar por carpeta es más robusto que por nombre (ojo: hay nombres con encoding roto, p. ej. "Sekiroâ¢").

**Límites y riesgos:**

- **Función oficial pero sin contrato público** (ver §7): NVIDIA la anunció en las notas de la NVIDIA App 11.0.9.565 ("AI Agent Support for MCP server"; se activa en *Settings > Features > AI Agents and App Connections*), pero no documenta las herramientas ni da términos para terceros. La puede cambiar en cualquier actualización. Hay que tratarla como *best effort*: detectar `server.json`, probar `initialize`, y ocultar la función si falla; si el usuario la tiene desactivada, explicarle dónde activarla. No existe ninguna otra API pública de OPS (NVIDIA lo trata como un servicio propio por juego).
- Requiere la **NVIDIA App instalada y corriendo en la sesión del usuario**. Encaja con que la app de escritorio corra como usuario; el servicio SYSTEM no debería llamarla.
- **La resolución importa.** OPS elige settings para la resolución del monitor. Con streaming, el juego corre en la pantalla virtual con la resolución del cliente (tablet). Si se aplica antes de que exista esa pantalla, NVIDIA optimiza para el monitor físico. Plan: aplicar con el display de streaming ya activo (hook de inicio de sesión) o elegir la resolución "objetivo" en la NVIDIA App. **Hay que probarlo**.
- Solo GPUs NVIDIA y solo juegos con OPS (miles, pero no todos; 12 de 16 acá). Los juegos de Xbox con carpetas protegidas sí aparecen (MSFS 2024 lo soporta).
- Toca archivos de config del juego, pero lo hace NVIDIA con su propia lógica y con `Revert`. El riesgo para nosotros es bajo mientras no escribamos configs nosotros.

### 5.2 Otras vías (y por qué no las elegiría primero)

| Vía | Qué permite | Riesgo / costo |
|---|---|---|
| **Perfiles del driver (DRS vía NvAPI)** — lo que usa NVIDIA Profile Inspector | Ajustes a nivel driver por ejecutable: limitador de fps, V-Sync, low latency, override de DLSS (preset/modelo), Smooth Motion, ReBAR. **No** cambia settings dentro del juego (texturas, sombras, RT). | Escribe la base global del driver (`%ProgramData%\NVIDIA Corporation\Drs\nvdrsdb*.bin`). Un error afecta a todos los juegos; un update del driver puede pisarlo. Exige backup + restaurar. Útil como fase posterior para un "perfil de streaming" (p. ej. frame cap = fps del cliente). |
| **Escribir nosotros el archivo de config del juego** (con rutas de PCGamingWiki) | Control total. | **Alto**: un formato distinto por juego (INI, JSON, XML, binario, registro), el juego lo reescribe al cerrar, sincronización en la nube de Steam lo puede pisar, y hay que mantener "valores óptimos" propios por GPU y resolución. No escala. Solo para un puñado de juegos muy jugados. |
| **Presets propios ClueHost** (p. ej. "modo streaming": resolución nativa del cliente, fps cap = fps del stream, HDR según cliente) | Lo que más le importa al stream no son las sombras, sino resolución/fps/HDR/latencia. Gran parte de eso **ya lo decide el host** (pantalla virtual, HDR). | Bajo si se limita a lo que el host ya controla + DRS. |
| **GeForce Experience (legado)** | Lo mismo que la NVIDIA App, por la API interna `NvBackend` (HTTP local con token). | Discontinuado en favor de la NVIDIA App; no invertir. |
| **AMD/Intel** | AMD Adrenalin tiene "HYPR-RX" y perfiles, pero sin una API local equivalente conocida. | Fuera de alcance (ClueHost se centra en NVIDIA). |

### 5.3 Plan mínimo viable de settings

1. Leer `server.json`; si existe, cliente MCP mínimo (`initialize` → `notifications/initialized` → `tools/call`) con `ureq`. ~150 líneas.
2. Mostrar el estado OPS por juego (cruzando por `InstallDirectory`).
3. Botones "Aplicar óptimos de NVIDIA" (`Recommended`) y "Revertir"; nada automático en la primera versión.
4. Medir con un juego (p. ej. The Witcher 3) que aplicar con la pantalla virtual activa da los settings de la resolución del cliente.
5. Después, opcional: "aplicar antes de cada stream" y un perfil DRS de streaming.

### 5.4 Prueba real con The Witcher 3 (2026-12-04)

Hecha con el OK del usuario, con el juego cerrado, y con backup previo de `Documents\The Witcher 3`, de `bin\config` de la instalación y de `HKCU\Software\CD Projekt RED`. Al final se restauró el archivo original, verificado byte a byte (0 diferencias).

**Qué toca NVIDIA.** `set_game_optimization(Recommended)` escribió **un solo archivo del juego**: `Documents\The Witcher 3\dx12user.settings`. No tocó `user.settings` (DX11), ni los `.ini` de la instalación, ni el registro. Además actualizó su propio estado en `NvBackend\ApplicationState\<id>.json`. En ese JSON guarda una sección `Original` con los 38 valores previos y el `Tweak` aplicado (`Resolution 3840x2160`, posición 16 del slider).

**Qué cambió.** Solo 2 claves, porque la config del usuario ya estaba cerca de lo recomendado (RT, DLSS Performance, Frame Generation 2x):

| Clave | Antes | Después de Recommended |
|---|---|---|
| `[Viewport] Resolution` | `3040x1904` | `3840x2160` |
| `[Rendering/DRS] Enable` | (no estaba) | `false` |

**La resolución sale de la pantalla activa.** El monitor real es 3840x2160 a 120 Hz (Windows lo reporta como 2560x1440 por el escalado del 150 %), y NVIDIA eligió exactamente eso. El `3040x1904` previo **es casi seguro una resolución de streaming de la tablet que quedó guardada**: el problema que esta función tiene que resolver se ve ya hoy en esta PC.

**`Revert` no restaura tus settings.** `set_game_optimization(Revert)` respondió "restored the default settings" y reescribió el archivo, pero **dejó `3840x2160` y `DRS Enable=false`**, y borró la sección `Original` de su estado. O sea: el `Revert` de NVIDIA no sirve para "volver a como estaba". **La reversión tiene que hacerse con backup propio del archivo.**

**Consecuencias para el diseño:**

1. **Backup propio obligatorio.** Para Witcher 3 alcanza con un archivo. En general, el archivo que toca NVIDIA se puede descubrir la primera vez, comparando las carpetas candidatas antes y después de aplicar, como en esta prueba. Para el caso general, conviene un backup preventivo de las carpetas de config del juego.
2. **Aplicar con la pantalla de streaming ya activa.** Si no, optimiza para el monitor físico. Falta probar qué elige NVIDIA cuando están activas a la vez la pantalla virtual y el monitor.
3. **La alternativa "re-aplicar Recommended al volver al monitor" funciona** y no necesita backup: deja el juego bien para el monitor (hubiera corregido el `3040x1904`). Pero pisa cualquier ajuste manual del usuario, así que sirve de **plan B**: se usa cuando falta el backup o falla la restauración.

**¿NVIDIA dice qué archivo va a tocar?** No por el MCP: `get_applications` no da rutas. Localmente, cada juego trae scripts Lua *compilados* en `NvBackend\Recommendations\<juego>\<hash>\wrappers\current_game.lua`. A veces la ruta se lee entre las cadenas del bytecode:

| Juego | Ruta en el Lua |
|---|---|
| Dragon's Dogma 2 | `%game%\config.ini` |
| Diablo IV | `GSP_MYDOCUMENTS` + `Diablo IV\LocalPrefs.txt` |
| MSFS 2024 | `GSP_LOCAL_APPDATA` + `Packages\Microsoft.Limitless_8wekyb3d8bbwe\LocalCache\UserCfg.opt` |
| Armored Core VI | `GSP_APPDATA` + (ruta armada en tiempo de ejecución, no se lee) |
| The Witcher 3 | **no aparece** en ningún archivo de NvBackend (ni Lua, ni `.translation`, ni `fingerprint.db`); se arma en tiempo de ejecución |

Parsear bytecode de NVIDIA sería frágil y además no siempre funciona. Para que Clue haga backup **siempre**:

1. **Primera vez por juego (descubrimiento):** backup preventivo de los archivos de config chicos (por ejemplo < 2 MiB) en las carpetas candidatas: `Documents\<juego>`, `%APPDATA%`, `%LOCALAPPDATA%` (incluido `Packages\<PFN>\LocalCache` en Xbox), `Saved Games` y `bin\config` de la instalación. Se aplica el preset vigilando esas carpetas (`ReadDirectoryChangesW`, o comparando tiempos de modificación como en esta prueba) y se anota qué archivos tocó NVIDIA. Las rutas de PCGamingWiki y las cadenas legibles del Lua ayudan a acotar dónde buscar.
2. **Las siguientes veces:** backup solo de los archivos aprendidos, guardados en `%ProgramData%\ClueHost\optimize\<juego>.json`. Si después de aplicar se ve que se modificó algo fuera de esa lista, se agrega a la lista y esa sesión cae al plan B (re-aplicar Recommended con el monitor activo).

### 5.5 Flujo propuesto: optimizar al jugar en Clue y revertir siempre

```
Clue: clic en el juego → host /launch
  1. prep-cmd "do" (como el usuario) → cluehost-optimize apply <juego>
       a. si hay un diario pendiente de otra sesión, primero revierte
       b. escribe el diario %ProgramData%\ClueHost\optimize\pending.json (con flush)
       c. backup de los archivos de config del juego (descubiertos o candidatos)
       d. con la pantalla virtual ya activa: NVIDIA MCP Recommended
  2. lanza el juego por su tienda + sigue el proceso real
Fin por cualquier vía (Clue sale del juego, el usuario lo cierra, se corta la red → timeout):
  3. cierra el juego y espera a que el proceso termine (si no, el juego pisa la config al cerrar)
  4. prep-cmd "undo" → cluehost-optimize revert
       restaura los backups (temporal + MoveFileEx REPLACE_EXISTING|WRITE_THROUGH),
       verifica el hash y recién ahí borra el diario
  5. si falta el backup o falla la restauración: re-aplica Recommended con el monitor activo (plan B)
```

**"Siempre", aunque se apague la PC:** el diario se escribe **antes** de tocar nada y la reversión es idempotente. Se revisa y revierte:

- al terminar la sesión;
- **al arrancar el servicio ClueHost en el boot**: la restauración de archivos no necesita la NVIDIA App, así que puede hacerla el servicio antes de que alguien juegue en local;
- al iniciar sesión el usuario (la app de la bandeja), como respaldo;
- antes de cada lanzamiento nuevo.

**Costo aceptado:** lo que el usuario cambie dentro del juego durante el stream se pierde al revertir. En los juegos que guardan settings en Steam Cloud, la nube puede interferir.

---

## 6. Riesgos principales

| Riesgo | Impacto | Mitigación |
|---|---|---|
| Seguimiento del proceso del juego con URIs de tienda (stream que se corta al instante, o que nunca termina) | Alto: rompe la experiencia en Clue | Helper de lanzamiento con `install_dir`/`exe_hints`, timeouts, y reutilizar lo aprendido en `playnite_launcher`/`steam_process_tracker`. Probar tienda por tienda. |
| Cambiar el host (C++) mientras otras sesiones lo tocan | Medio | Cambio acotado: `apps.sync` + campos en `apps.json`; nada en el camino caliente del stream (anti-objetivo del spec). |
| Reintroducir algo que el spec decidió borrar | Medio (producto) | Decidirlo explícitamente; la biblioteca vive en la app, no en el host. |
| API MCP de NVIDIA cambia o desaparece | Medio | *Feature detection*, degradar a "no disponible". |
| APIs web de tiendas (biblioteca completa) | Alto mantenimiento, ToS | Fuera del MVP. Si se hace, una tienda por vez y con login explícito del usuario. |
| Falsos positivos (redistribuibles, herramientas, SteamVR, apps de la Store que no son juegos) | Bajo | Listas de exclusión como las de Playnite (`appid` de Steamworks Redist 228980, tipo `Tool`, etc.). |
| Juegos que piden elevación o tienen anti-cheat | Bajo–medio | El host ya rechaza apps elevadas; lanzar siempre por la tienda. |

---

## 7. Licencias

Ver la tabla verificada abajo. Resumen de criterio: **copiar lógica de Playnite y sus plugins es legal (MIT) con atribución; copiar código de proyectos GPL (Legendary, Heroic) no**, solo usarlos como documentación del protocolo.

| Componente | Licencia | ¿Se puede reutilizar en ClueHost? |
|---|---|---|
| **Playnite** (`JosefNemec/Playnite`, v10) | MIT | Sí, con el aviso de copyright. Playnite 11 (reescritura en repo privado, en **alpha**, SDK nuevo e incompatible con plugins de P10) promete la misma licencia; su código se publicaría "probablemente con la beta 2". |
| **Plugins de biblioteca** (`JosefNemec/PlayniteExtensions`: Amazon, BattleNet, Epic, Gog, Humble, Itchio, Rockstar, Steam, Uplay, Xbox) | MIT | Sí, con atribución. Ojo: el repo de GitHub está **archivado desde 2026-10-28** y dice haberse mudado a Codeberg (`codeberg.org/CrowIsTaken/PlayniteExtensions`); no pude confirmar la licencia de esa copia ni quién la mantiene. Usar la copia MIT de GitHub como referencia. **No hay plugin de EA/Origin** en ese repo (el "OriginLibrary" instalado acá es un plugin aparte). |
| Plugins de terceros de Playnite (HowLongToBeat, etc.) | Cada uno la suya | Revisar uno por uno; no los necesitamos. |
| **Legendary** (CLI de Epic) / **Heroic Games Launcher** | GPL-3.0 | **No copiar código.** Sí leerlos como documentación del protocolo de Epic/GOG y reimplementar. |
| `steamlocate` 2.1.1 | MIT | Sí |
| `keyvalues-parser` / `keyvalues-serde` 0.2.4 | MIT OR Apache-2.0 | Sí (ahora alojados en Codeberg) |
| `vdf-reader` 0.3.4 | MIT | Sí (alternativa) |
| `new_vdf_parser` 1.0.0 | **LGPL-2.1** | Evitar (enlace estático en Rust complica LGPL). |
| `lib_game_detector` 0.0.39 | **AGPL-3.0** | **No usar.** |
| `game-scanner` 1.1.4 | MIT | Abandonado desde 2022; solo como referencia. |
| `windows` 0.101 | MIT OR Apache-2.0 | Sí |
| `rusqlite` 0.43 | MIT | Sí |
| `prost` 0.14 | Apache-2.0 | Sí |
| `steamgriddb_api` 0.3.1 | MIT OR Apache-2.0 | Viejo (2022); la API es simple, mejor un cliente propio con `ureq`. |
| `nvapi` / `nvapi-sys` (Rust) | MIT | Abandonados (2018–2022), cobertura de DRS dudosa. |
| **NVAPI SDK** (`NVIDIA/nvapi`) | MIT | Sí: incluye headers, `nvapi64.lib` y los archivos de perfiles DRS (`NvApiDriverSettings.h/.c`). La implementación la pone el driver instalado. Bindings propios con `bindgen` si llega F6. |
| NVIDIA Profile Inspector | MIT | Referencia para DRS. |
| **MCP de la NVIDIA App** | Sin términos publicados | Es una función oficial (notas de versión de NVIDIA App 11.0.9.565: "AI Agent Support for Model Context Protocol (MCP) server", que permite listar juegos, aplicar settings óptimos y grabar; se activa en *Settings > Features > AI Agents and App Connections*). Pero NVIDIA **no publica nombres de herramientas, protocolo ni términos para terceros**. Usarlo localmente, con el consentimiento del usuario y como función opcional. |
| OPS de NVIDIA como dato | Propietario, sin API pública | No descargar ni redistribuir las tablas `pops` nosotros; solo pedirle a la NVIDIA App que las aplique. |
| **SteamGridDB** | Key gratuita por cuenta; términos de uso comercial no verificados | Que cada usuario ponga su key. |
| **IGDB** | Gratis **solo para uso no comercial**; comercial requiere acuerdo; necesita client secret de Twitch | Opcional, con credenciales del usuario. |
| **PCGamingWiki** | CC BY-NC-SA (versión no verificada) | Consultar en tiempo de ejecución con atribución; no empaquetar su contenido. |
| Arte de tiendas (Steam, Xbox) | Del editor | Mostrarlo localmente al dueño de la biblioteca; no redistribuirlo. |

---

## 8. Fases, esfuerzo y recomendación

Esfuerzo en días de una persona con experiencia en Rust/Windows (asistida), incluyendo tests.

| Fase | Contenido | Esfuerzo | Riesgo |
|---|---|---|---|
| **F0 — Decisión y plomería** | Decidir que la biblioteca vive en la app; comando `apps.sync` + marcas `library-managed`/`source`/`store-id` en el host; crate `cluehost-library` vacío con el modelo y tests. | 3–4 d | Bajo |
| **F1 — MVP** | Steam + Xbox + Epic (instalados); portadas locales de Steam / CDN / paquete Xbox; sección Biblioteca en la app; "Publicar en Clue"; helper de lanzamiento que sigue el proceso (empezar por Steam y Xbox, que dan PID o tienen appid). | 8–12 d | Medio (lanzamiento) |
| **F2 — Optimización NVIDIA** | Cliente MCP, estado OPS, Aplicar/Revertir, prueba con pantalla virtual. | 3–5 d | Medio (API no contractual) |
| **F3 — Resto de tiendas instaladas** | GOG, Battle.net, Ubisoft, EA, Amazon; tabla de códigos Battle.net; filtros. | 8–10 d | Medio (EA, Battle.net) |
| **F4 — Metadatos** | SteamGridDB con key del usuario; descripción/género (Steam store API pública o PCGamingWiki); vigilar cambios con `notify`. | 4–6 d | Bajo |
| **F5 — Biblioteca completa (no instalados)** | GOG vía `galaxy-2.0.db` (barato), Steam vía Web API con key del usuario (barato), luego Epic/Xbox/EA/Ubisoft/Battle.net con OAuth (caro y frágil). Botón "Instalar" que abre la tienda. | 3–6 semanas | Alto |
| **F6 — Perfiles de streaming** | DRS vía NvAPI (frame cap, low latency, DLSS override) con backup/restaurar; presets propios. | 1–2 semanas | Medio–alto |

**MVP útil (F0+F1+F2): ~3–4 semanas.** Todo lo "instalado" (F0–F4): ~6–8 semanas. Paridad con Playnite en biblioteca completa: varios meses y mantenimiento continuo.

**Recomendación:**

1. **Decidir primero** que esto revierte parcialmente el "no objetivo" del spec, y **no borrar todavía** `tools/playnite_launcher` ni `steam_process_tracker` en la etapa 5: son la referencia del seguimiento de procesos.
2. Empezar por **F0 + Steam + Xbox**: son las dos tiendas con juegos en esta PC, las más fáciles (Steam) y la que más le suma a un usuario de Game Pass (Xbox), y juntas validan el diseño completo: escaneo → publicación → lanzamiento → fin de sesión.
3. Hacer **F2 (NVIDIA)** inmediatamente después: es barato, diferencial y no depende de las demás tiendas.
4. Dejar la biblioteca completa por OAuth para el final, y solo si hay demanda real; el sustituto barato es GOG (SQLite) + Steam (Web API con key del usuario).
