# Bitrate tuner para Clue + ClueHost: estudio de viabilidad y diseño

**Fecha:** 2026-12-04. **Estado:** estudio. No se implementó nada.
**Alcance:** se leyó código de ClueHost (`origin/master` @ `0f226c53d`) y de Clue (`origin/main` @ `482f439c`, más la rama `clue/bitrate-tuner` del PR `DanielD2G/Clue#1`). También se leyeron las mediciones existentes y fuentes web. No se iniciaron streams ni se tocó la tablet o `ClueHostService`.

## Resumen

**Veredicto: es viable, y más barato de lo que parecía.** Hay tres piezas que ya existen y que el plan anterior no tenía en cuenta:

1. **El host ya cambia el bitrate en vivo.** El endpoint HTTPS `/bitrate?bitrate=<kbps>` (`nvhttp.cpp:7405` `setBitrate`) termina en `nvEncReconfigureEncoder` (`nvenc/nvenc_base.cpp:1137`) sin cortar la sesión.
   - Hoy, al **subir**, fuerza un IDR y resetea el control de tasa (`nvenc_base.cpp:1173-1176`). Al **bajar**, no.
   - El PR #1 de Clue reinicia la app del host en cada escalón porque no sabía que esto existía.
2. **El host ya tiene sondas UDP de capacidad con forma de video.** El endpoint `/pyrowave-udp-probe` (`nvhttp.cpp:7537`, `pyrowave_udp_probe.h`) manda ráfagas por frame a un fps y un ritmo de envío dados.
   - El endpoint no depende del códec: solo pide un cliente emparejado y que no haya stream. Lo único atado a PyroWave es el anuncio en `serverinfo` (`nvhttp.cpp:4698`).
3. **El cliente ya tiene reloj sincronizado con el host y timestamp de captura por frame** (`captureTiming`, mensajes `0x5510`/`0x5511`).
   - Con eso puede medir, frame por frame, el retardo de un sentido captura→completo. Es la señal de cola que usan GCC y BBR, y Steam no la tiene.

**Dificultad total:** media. El MVP es chico (1–2 semanas) y casi todo es del lado del cliente. El lazo de control en sesión es la parte delicada: no por el código, sino por validarlo en Wi-Fi.

**Por dónde empezar:**
- **Fase 0, en el host:** que subir el bitrate no fuerce un IDR.
- **Fase 1, en Clue:** prueba activa en **una sola sesión**, con escalones de bitrate vía `/bitrate`.
  - Se reutiliza del PR #1 la búsqueda, la UI, el guardado por PC+red y los tests.
  - Se reemplaza el "un escalón = una sesión" y se agregan criterios basados en el retardo captura→completo.

**Un dato que cambia la pregunta.** En la red de casa, la tablet decodifica 300 Mbps y el enlace es de 1.7–2.4 Gbps (`ClueClient/docs/measurements/2026-11-08-tb323fu-av1-bitrate.md`). La capacidad **no** es el límite ahí: subir el bitrate de 80 a 300 Mbps solo agrega cola de red, con un p99 que pasa de 1.2 a 3.4 ms. Entonces:
- El tuner no debe buscar "el máximo que no pierde paquetes".
- Debe buscar **el bitrate donde la calidad ya no mejora y la cola de latencia todavía no crece**.
- Además debe defenderse cuando la red empeora: otra habitación, 2.4 GHz, tráfico de fondo, otra red.

---

## 1. Cómo lo hacen los demás

**Etiquetas:**
- **[doc]**: documentación oficial, código, RFC o paper.
- **[comunidad]**: foros, prensa o ingeniería inversa.
- **[inferido]**: lectura propia.

Las páginas de soporte de Valve se renderizan con JavaScript y no se pudo leer su cuerpo; casi todo lo de Steam es [comunidad].

### 1.1 Steam Link / Steam Remote Play

**Prueba de red**
- [comunidad] La app de Steam Link prueba la red en la primera conexión y tiene un botón "Network Test" ([Android Authority](https://www.androidauthority.com/steam-link-android-app-review-876645/)).
- [comunidad] El resultado se informa como un máximo exitoso, por ejemplo "Successful up to 100 Mb/s" en 5 GHz o "up to 45 Mb/s" en 2.4 GHz ([MakeTechEasier](https://maketecheasier.com/play-steam-games-on-phone-steam-link)).
- [comunidad] Según los usuarios, sube la tasa hasta que aparece pérdida y mira pérdida de frames, tiempo de red y varianza. Los resultados son poco consistentes ([Steam Community](https://steamcommunity.com/app/353380/discussions/0/2994296376469437412)). A veces dice "tu red no alcanza" y después se juega bien ([How-To Geek](https://www.howtogeek.com/354158/how-to-stream-your-pc-games-to-android-with-steam-link/)).
- **No documentado:** el método (rampa o trenes), la duración, los umbrales y el formato del resultado. Existe la página "[Steam Link - Suggested Network Settings](https://help.steampowered.com/en/faqs/view/3E3D-BE6B-787D-A5D2)", pero no se pudo leer.

**Ajustes**
- [comunidad] El límite de ancho de banda ofrece "Automatic", "Unlimited" y valores fijos. Los presets Fast/Balanced/Beautiful rondan 10/15/30 Mbps según un reseñista. "Automatic" funciona mejor después de correr la prueba (las mismas fuentes).
- [comunidad, notas de beta citadas por la prensa] En junio de 2026 "Unlimited" pasó a significar **bitrate adaptativo hasta 250 Mbit/s** si los dos extremos corren la beta ([linuxcompatible](https://www.linuxcompatible.org/story/valve-updates-stable-steam-client-with-250-mbit-s-remote-play-and-multicontroller-support/), [GamingOnLinux](https://www.gamingonlinux.com/2026/06/steam-beta-gets-improved-pipewire-session-logic-on-linux/page=1/)).
- [comunidad] La beta del 1 de octubre de 2026 (códec Pyrowave) incluye ([GamingOnLinux](https://www.gamingonlinux.com/2026/10/steam-client-beta-for-october-1st-brings-many-remote-play-pyrowave-improvements/)):
  - "cálculo automático de bitrate" de Pyrowave con convars `@PyrowavePSNR` y `@PyrowaveHeightFactor`;
  - un arreglo de "latencia que crece gradualmente en enlaces lentos";
  - un diálogo para recuperarse si la red no aguanta la configuración.
- [inferido] Un convar de PSNR indica que el "automático" de Pyrowave apunta, al menos en parte, a un **objetivo de calidad**, no solo a la capacidad de la red. Es la misma idea que el `B_techo` de §3.0.

**Ajuste en sesión**
- [comunidad] Steam mantiene un **"estimated bandwidth"** y se adapta a él. Los usuarios reportan estimaciones que se pasan de la capacidad real y congestionan el enlace, por ejemplo 26 Mbit/s estimados en un enlace de 16 ([hilo 1](https://steamcommunity.com/groups/homestream/discussions/0/522730701265877068), [hilo 2](https://steamcommunity.com/groups/homestream/discussions/0/517141624285535875)).
- [comunidad] El overlay de rendimiento detallado muestra el ancho de banda estimado y el usado, fps, pérdida, latencia de pantalla y ping ([hilo](https://steamcommunity.com/groups/homestream/discussions/0/540732889636623310)).
- [comunidad] Las notas de la beta desglosan la latencia en encode + red + decode + display ([Mixed](https://mixed-news.com/en/steam-client-beta-pyrowave-1-gbit-manual-bitrate-reset-latency/)).
- **No documentado:** el algoritmo, sus señales (retardo o pérdida) y sus pasos.
- [doc] GameNetworkingSockets, el código abierto de Valve, **no estima ancho de banda**: la tasa de envío es un tope manual ("Eventually we hope to have the library estimate the bandwidth", [`steamnetworkingtypes.h`](https://raw.githubusercontent.com/ValveSoftware/GameNetworkingSockets/master/include/steam/steamnetworkingtypes.h)). Nada indica que Remote Play lo use para el control de tasa.

**Qué tomar de Steam:**
- La prueba inicial es solo una **semilla**, y el ajuste en sesión hace el trabajo real. Steam lo tiene y aun así recibe quejas por sobreestimar.
- Al usuario le basta un número ("hasta X Mbps").
- El objetivo de calidad pone un techo además del de la red.

**Diferencia con Clue:** Steam controla los dos extremos igual que nosotros, pero no hay evidencia de que use retardo de un sentido con reloj sincronizado. Nosotros ya lo tenemos (`captureTiming`).

### 1.2 Moonlight / Sunshine y forks

- [doc] Moonlight usa un bitrate **fijo**. El valor por defecto sale de una tabla por resolución y un factor por fps (`getDefaultBitrate` en [`PreferenceConfiguration.java`](https://raw.githubusercontent.com/moonlight-stream/moonlight-android/master/app/src/main/java/com/limelight/preferences/PreferenceConfiguration.java)). Da ~71 Mbps a 2560×1600@160.
  - El bitrate pedido incluye el FEC: el encoder recibe ~20 % menos ([`Limelight.h`](https://raw.githubusercontent.com/moonlight-stream/moonlight-common-c/master/src/Limelight.h)).
- [doc] El aviso de "conexión pobre" (`ControlStream.c`) usa ventanas de 3 s:
  - POOR con ≥ 30 % de frames perdidos, o ≥ 15 % en dos ventanas seguidas.
  - OKAY con ≤ 5 %.
  - Es solo un aviso en la UI, sin control de tasa ([fuente](https://raw.githubusercontent.com/moonlight-stream/moonlight-common-c/master/src/ControlStream.c)). Es demasiado grueso para usarlo como señal.
- [doc] Sunshine de serie solo loguea las estadísticas de pérdida. No cambia el bitrate en sesión ([`stream.cpp`](https://raw.githubusercontent.com/LizardByte/Sunshine/master/src/stream.cpp)).
  - Tiene `fec_percentage` (20 por defecto), `max_bitrate` y `nvenc_vbv_increase`, que "puede causar pérdida" ([configuración](https://docs.lizardbyte.dev/projects/sunshine/latest/md_docs_2configuration.html)).
- **Forks:**
  - Apollo tiene la issue [#399](https://github.com/ClassicOldSong/Apollo/issues/399) abierta, sin implementación.
  - El fork [lesj0610/Sunshine PR #14](https://github.com/lesj0610/Sunshine/pull/14) (mergeado en el fork en octubre de 2026, apagado por defecto):
    - Baja el bitrate ante paquetes faltantes, frames perdidos o RTT muy por encima del de reposo.
    - Usa un piso de 1/5 del pedido y vuelve a subir de a poco.
    - Dice que **"NVENC cambia el bitrate del encoder en marcha sin keyframe"**. Apoya la Fase 0.
  - Vibepollo (nuestra base) tiene `/bitrate` y `/api/abr/capabilities` (§2.3), pensados para que un cliente "Foundation-compatible" corra su ABR local.
- **Qué tomar:** el patrón "cliente decide, host aplica por `/bitrate`" ya está probado en forks, y el piso del bitrate como fracción del pedido.

### 1.3 Parsec

- [doc] "Bandwidth Limit" es un **máximo**, repartido entre invitados ([soporte](https://support.parsec.app/hc/en-us/articles/32381199341716-Parsec-App-for-Windows)). La clave es `encoder_bitrate`, en Mbps ([opciones](https://support.parsec.app/hc/en-us/articles/360001562772-All-Advanced-Configuration-Options)).
- [doc] El protocolo BUD es UDP + DTLS con un control de congestión propio ([blog](https://parsec.app/blog/a-networking-protocol-built-for-the-lowest-latency-interactive-game-streaming-1fd5a03a6007/)):
  - Como no hay buffer de video, tiene que "detectar el evento de congestión antes de que empiece".
  - Busca saturar el enlace "justo en el borde sin pérdida ni latencia".
  - Admite ser conservador con RTT alto.
  - Las diapositivas del fundador mencionan "dynamic bitrate adjustment" ([slides](https://www.slideshare.net/BenjyBoxer/building-a-udp-protocol-for-cloud-gaming)).
  - **Señales y números: no documentados.**
- **Qué tomar:** el valor del usuario es techo, el encoder va por debajo de lo que estima el controlador, y la detección se basa en retardo (antes de la pérdida).

### 1.4 GeForce NOW

- [doc, notas de versión] ([release highlights](https://www.nvidia.com/en-in/geforce-now/release-highlights/)):
  - La prueba de red bajó de ~15 s a 5 s.
  - La prueba corre también en segundo plano al lanzar un juego.
  - Sube y baja **la resolución** en redes malas.
  - La opción "Adjust for network conditions" deja elegir "Optimal Latency" u "Optimal Quality".
- [doc] Charla de NVIDIA, diciembre de 2023 ([slides](https://www.slideshare.net/slideshow/111223extcloudgaminglatencygfnperspectivepdf/266026877)):
  - Control de congestión "loss- and OWD-based" y "OWD- and BWE-based".
  - Métricas **por frame**: pérdida, retardo de un sentido (OWD), RTT, estimación de ancho de banda y marcas ECN.
  - Mitigaciones: pacing, NACK + FEC, IDR u ocultamiento.
  - L4S en evaluación, con p99 de RTT −85 % en un operador.
- [comunidad] L4S quedó activado por defecto. Solo ayuda si el ISP o el router lo soportan ([Wccftech](https://wccftech.com/nvidia-shows-off-significant-level-up-of-the-geforce-now-experience-at-gamescom-2025/)).
  - [inferido] En una LAN Wi-Fi doméstica sin cola L4S no aporta nada.
- **Qué tomar:** prueba corta (5 s) que se repite en segundo plano al lanzar, que es nuestra revalidación de la etapa A. Retardo de un sentido por frame como señal principal. Bajar resolución cuando el bitrate llega al piso.

### 1.5 Control de congestión de WebRTC y afines

- [doc] **GCC** ([draft-ietf-rmcat-gcc-02](https://datatracker.ietf.org/doc/html/draft-ietf-rmcat-gcc-02)):
  - Agrupa paquetes en ráfagas de 5 ms y filtra la variación de retardo entre grupos (Kalman en el draft).
  - Detecta sobreuso con un umbral adaptativo que arranca en 12.5 ms y pide 10 ms sostenidos.
  - Controlador AIMD: sube como mucho **8 %/s** (aditivo cerca del punto de convergencia) y baja a **0.85 × la tasa recibida**.
  - Controlador por pérdida: +5 % con menos de 2 %, se mantiene entre 2 y 10 %, y ×(1 − 0.5p) por encima de 10 %.
- [doc] **libwebrtc actual:**
  - Reemplazó Kalman por un estimador **trendline**: pendiente por mínimos cuadrados del retardo acumulado, ventana de 20 grupos, suavizado 0.9, ganancia 4 ([`trendline_estimator.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/congestion_controller/goog_cc/trendline_estimator.cc)).
  - En [`aimd_rate_control.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/remote_bitrate_estimator/aimd_rate_control.cc) la subida tiene un tope de **1.5 × el throughput medido**: nunca corre muy por delante de lo que se entrega.
  - El feedback pasó al emisor con *transport-wide CC* (llegada por paquete).
  - `ProbeController` manda clusters de sondeo a 3× y 6× al arrancar, con ≥ 5 paquetes y ≥ 15 ms por cluster ([`probe_controller.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/congestion_controller/goog_cc/probe_controller.cc)).
- [doc] **BBR** ([draft-ietf-ccwg-bbr](https://www.ietf.org/archive/id/draft-ietf-ccwg-bbr-07.html)):
  - Modelo: máximo de tasa de entrega en una ventana más RTT mínimo en 10 s.
  - Sondea el RTT mínimo bajando la tasa a propósito.
  - Deja ~15 % de margen.
- [doc] **SQP** (Google) usa "trenes de paquetes acoplados al frame y espaciados" para muestrear el ancho de banda, más recuperación por retardo de un sentido. Mejoró sesiones buenas en Wi-Fi un 15 % frente a Copa ([arXiv 2207.11857](https://arxiv.org/abs/2207.11857)). **Es exactamente el patrón de las sondas `burst_t` de PyroWave.**
- [doc] **Trenes y pares de paquetes en Wi-Fi:**
  - La agregación A-MPDU es el factor que más degrada la estimación ([Marina et al.](https://homepages.inf.ed.ac.uk/mmarina/papers/secon14.pdf)).
  - El par de paquetes es una medida sesgada en WLAN ([arXiv 0902.0558](https://ar5iv.labs.arxiv.org/html/0902.0558)).
  - Conclusión: medir sobre frames enteros, no sobre pares, y siempre junto con el retardo.
- [doc] **SCReAM** ([RFC 8298](https://datatracker.ietf.org/doc/html/rfc8298)) y **NADA** ([RFC 8698](https://datatracker.ietf.org/doc/html/rfc8698)) usan retardo de cola como señal principal. Sus constantes (objetivo de 100 ms, RMAX de 1.5 Mbps) son de WAN y no sirven tal cual.
- [doc] **Literatura de cloud gaming:**
  - **Zhuge** ([SIGCOMM'22](https://chensun-me.github.io/papers/zhuge-sigcomm22.pdf)) confirma que la cola se forma en el AP Wi-Fi. Su solución necesita cambiar el AP.
  - **Pudica** ([NSDI'24](https://www.usenix.org/conference/nsdi24/presentation/wang-shibo), Tencent) apunta a cola casi cero con pacing adaptativo y paquetes de sondeo. Reporta 3.1× menos retardo medio de frame y 10× menos cortes en 57 000 sesiones.

### 1.6 Qué se copia y qué no

| Idea | Origen | En este diseño |
|---|---|---|
| Prueba inicial = semilla, no verdad | Steam, GeForce NOW | Etapa A + B guardadas por red; el lazo corrige (§3.1, §3.2) |
| Prueba corta repetida al lanzar | GeForce NOW (5 s en segundo plano) | Revalidación con la etapa A |
| Techo de calidad además del de red | Steam Pyrowave (convar PSNR) | `B_techo` |
| Retardo de un sentido por frame como señal principal | GCC, GeForce NOW, SQP, Pudica | `q` y `g` con reloj sincronizado |
| AIMD: −15 % sobre lo recibido, +≤ 8 %/s | GCC / libwebrtc | Igual, con meseta cerca del último fallo |
| No subir más allá de lo entregado | libwebrtc (1.5× throughput), ALR | Regla `rx ≥ 0.8·B` |
| Trenes con forma de frame, no pares | SQP, literatura Wi-Fi | Sondas `burst_t`, frames de 20 paquetes o más |
| Cambio de bitrate sin keyframe | lesj0610/Sunshine, header de NVENC | Fase 0 |
| Bajar resolución en el piso | GeForce NOW | Recomendación para la sesión siguiente |
| **No se copia:** umbral de 12.5 ms de GCC | — | Escala WAN; en LAN usamos ~2–2.5 ms (un tercio del período) |
| **No se copia:** el default de Moonlight (~71 Mbps) como techo | — | En la tablet medimos 150–300 Mbps sin problema; el techo lo dan la calidad y la prueba

---

## 2. Qué ya tenemos

### 2.1 PR `DanielD2G/Clue#1` "feat(tuner): bitrate autotuner"

Rama `clue/bitrate-tuner`, abierto el 2026-11-08: 9 commits, +2212/−5 líneas en 27 archivos. Está 52 commits detrás de `main`. Un `merge-tree` contra `origin/main` da **un solo conflicto**, en `res/values/strings.xml`.

**Qué hace:**

- **Spec y plan:** `ClueClient/docs/superpowers/specs/2026-10-20-bitrate-tuner-design.md`.
  - La prueba es "como la de Steam Link": corre sola la primera vez por PC + red, se puede lanzar a mano y sugiere un bitrate.
  - No cubre bitrate adaptativo durante el juego, ni resolución o fps.
- **Contenido de prueba:** una app "Clue Bitrate Test" en el host, que es Chrome en modo kiosco con ruido WebGL (`tools/host/bitrate-test.html`).
  - El instalador `install-bitrate-test.ps1` toca `apps.json` y **reinicia el servicio**.
  - Hoy existen generadores nativos mejores en ClueHost: `tools/clue/photon/clue_noise.exe` y `clue_noise_burst.exe` (ver `docs/clue/measurements/2026-12-02-peaks.md`).
- **Búsqueda** (`com/clue/tuner/BitrateSearch.java`):
  - Escalones ×1.3 desde 20 Mbps, con tope en 150 Mbps.
  - Después, bisección hasta que el hueco queda por debajo del 10 %.
  - Sugiere el mejor escalón estable × 0.85, redondeado a 5 Mbps y acotado por el máximo que declara el decoder.
- **Ejecución de cada escalón** (`BitrateTunerActivity` + modo prueba en `Game.java`):
  - **Cada escalón es una sesión nueva.** Cierra la app del host (`quitApp`), lanza `Game` con el bitrate del escalón, calienta 4 s, mide 12 s y desconecta.
  - Lo hace así porque, según el comentario en `BitrateTunerActivity.java:279`, "una sesión reanudada quedaba en ~12 Mbps".
- **Veredicto por escalón** (`StepVerdict.java`): el escalón es estable si cumple todo esto.
  - Frames perdidos < 0.5 %.
  - fps recibidos ≥ 90 %.
  - Decode p95 ≤ 2 períodos.
  - No presentados < 2 %.
  - Bitrate recibido ≥ 65 % del pedido.
  - RTT p95 de ENet ≤ RTT del primer escalón + 15 ms.
- **Medición** (`StepCollector.java`, `MediaCodecDecoderRenderer`):
  - Contadores acumulativos nuevos de frames recibidos, perdidos y renderizados, y bytes de video.
  - Decode p95 sacado de `FrameTrace`.
  - RTT muestreado a 10 Hz.
- **Guardado** (`TunerStore.java`): por UUID del PC y SSID, con "wired" o "unknown" como alternativas.
- **Oferta** (`TunerOffer.java`): diálogo en el primer lanzamiento a cada PC+red, más entradas en el menú del PC y en Ajustes.
- **Tests unitarios:** búsqueda, colector, veredicto y store.

**Qué le falta o qué está mal:**

| Problema | Por qué importa |
|---|---|
| Un escalón = una sesión (quit + launch + RTSP + 4 s de calentamiento) | Con ~8–10 escalones son varios minutos y mucho ruido entre escalones: cada uno abre la app y renegocia. Con `/bitrate` todo entra en **una** sesión de 60–90 s. |
| El criterio de red es pérdida de frames y RTT de ENet | El RTT de ENet viaja por el canal de control, no por el de video, y tiene granularidad gruesa. Llega tarde: cuando hay frames perdidos, la cola ya se llenó. Falta la señal temprana, que es el **retardo captura→completo** (reloj sincronizado) y su tendencia. |
| No usa la recuperación FEC | Los bloques recuperados (`reportFinalFrameFecStatus`) avisan antes de que se pierda un frame. |
| Tope de 150 Mbps y factor fijo de 0.85 | En casa sobra capacidad, así que el resultado siempre sería "150 × 0.85 = 125". No mide el codo calidad/latencia. |
| Usa el bitrate máximo que declara el decoder | El fabricante declara 100 Mbps (HEVC) y 80 Mbps (AV1), pero los dos funcionaron a 300. Ese tope recortaría de más. |
| Contenido: Chrome + WebGL instalado con UAC y reinicio del servicio | Es frágil. El ruido nativo de ClueHost ya existe y el host lo puede ofrecer sin tocar `apps.json` a mano. |
| SSID como clave de red | Desde Android 10, leer el SSID pide permiso de ubicación. Sin ese permiso cae en "unknown" y mezcla redes. |
| Sin ajuste en sesión | Está fuera de alcance por diseño, pero es la mitad del valor. |

**Conclusión: retomarlo en parte.** Hay que rehacer la ejecución de los escalones; el resto se reutiliza.
- **Se conserva:** `BitrateSearch` (con otros parámetros), `TunerStore` (con otra clave de red), `TunerOffer`, la UI, los contadores acumulativos de `MediaCodecDecoderRenderer` (incluidos los bytes recibidos, que en `main` no existen) y los tests.
- **Se reemplaza:** el modo "un escalón = una sesión" de `Game`, el veredicto y la app de Chrome.
- No conviene mergearlo tal cual: el resultado en casa sería siempre el mismo, y en una red mala tardaría minutos.

### 2.2 Calibración de PyroWave y FEC adaptativo en el host

**Las sondas** son `src/pyrowave_udp_probe.h` y los endpoints de `src/nvhttp.cpp`:

- **`GET /pyrowave-udp-probe?kbps&port&packetsize&token[&handshake=1][&fps&pacekbps]`** (`getPyroWaveUdpProbe`, `nvhttp.cpp:7537`).
  - Pide HTTPS con un cliente emparejado y que no haya stream activo ("Stop streaming before testing bandwidth").
  - Hace un handshake UDP con token para atravesar el firewall del cliente.
  - Manda **2 s** de paquetes. Cada uno lleva el token (32 B) y un número de secuencia de 32 bits (bytes 32–35).
  - Sin `fps`, reparte la tasa en grupos de 1 ms.
  - Con `fps` + `pacekbps` (`burst_t`), manda **con forma de video**: un frame cada 1/fps, y en cada ms un grupo de paquetes seguidos al ritmo `pacekbps`. Es el mismo patrón que el pacer del stream.
  - Responde por XML con `expected`, `sent`, `elapsedMs` y `sendRetries`. **El cliente cuenta lo que llegó.**
- **`GET /pyrowave-bandwidth-probe`:** descarga de 32 MiB por HTTPS/TCP. Mide throughput TCP, no lo que importa para video UDP con ráfagas.
- **El anuncio en `serverinfo`** (`PyroWaveUdpProbeVersion`, `PyroWaveUdpProbeBurstVersion`, `PyroWaveHostLinkMbps`, etc.) **solo sale si `pyrowave_mode >= 2`** (`nvhttp.cpp:4698`).
- **Cómo usa el resultado el host:** el cliente que calibra manda `x-ss-video[0].pyrowavePaceMbps` en el ANNOUNCE (`rtsp.cpp:2601`). El host lo usa como ritmo de envío, pero **solo en sesiones PyroWave** (`stream.cpp:2795`). Para HEVC/AV1 el ritmo sale de `pacing_max_bitrate_kbps`, con 800 Mbps fijos por defecto.
- **El modelo de presupuesto** está en `src/pyrowave_bandwidth.h`: costo real en el cable con 134 B de overhead por paquete, FEC del bloque crítico, `wire_ms(total_kbps, fps, link_mbps)` = ms que ocupa un frame en el enlace, y `delivery_target_ms = 4.0`.
  - **Esta es exactamente la relación que conviene usar para elegir el bitrate:** `t_frame = B_wire / (fps · C)`.

**El "FEC adaptativo" de PyroWave** (`pyrowave_policy.h:166-262`, `stream.cpp:2636-2668`) no sirve para HEVC/AV1.
- Protege el *bloque crítico* (la wavelet más gruesa) con paridad fija.
- Agrega paridad al detalle **solo si sobra bitrate** con imagen quieta y cadencia baja.
- Depende de que PyroWave sea solo intra y tenga capas; HEVC/AV1 no tienen ese corte crítico/detalle.

**Lo que sí se reutiliza para HEVC/AV1:**

- **Las sondas UDP con forma de frame.** Se reutilizan tal cual, salvo dos cambios:
  1. Anunciarlas en `serverinfo` aunque PyroWave esté apagado. Por ejemplo con `ClueLinkProbeVersion`, o directamente `PyroWaveUdpProbeBurstVersion` sin la condición.
  2. Agregar al paquete un timestamp de envío del host (µs, reloj `capture_clock`) y el índice de frame y de paquete dentro del frame.
  - Sin el timestamp igual se puede estimar el retardo relativo, porque el calendario de envío es determinista (`frame_start = start + k/fps`). Pero el timer del host puede despertarse tarde, y el timestamp elimina esa duda por 8 bytes.
- **`pyrowave::bandwidth::wire_bytes` / `wire_ms`:** para traducir capacidad medida en "ms por frame en el aire".
- **El ritmo calibrado (`pyrowavePaceMbps`)** se puede extender a HEVC/AV1 (es el pendiente del ROADMAP "Pacing según el enlace real").

**El controlador `host_adaptive_pacing`** (`src/video_adaptive_pacing.h`, port de `adaptive_pacing.rs` de Rubylight, apagado por defecto):
- Ya **consume el `0x5502`** (`stream.cpp:1780`) y el ping `0x0200`.
- Ajusta **solo el espaciado de paquetes, nunca el bitrate del encoder**.
- Su lógica de sondeo es lo más parecido que hay en el repo a lo que se necesita: subida tentativa, aceptación tras un intervalo de feedback, rechazo por pérdida, corte a la mitad por pérdida fuera de sondeo, y "dos frames fallidos distintos" antes de cortar.
- La deduplicación de reportes de bloque (`video_fec_status.h` `fec_reports.record`) se reutiliza directamente.

### 2.3 Inventario de señales

**Cliente (Clue `origin/main` + submódulo `moonlight-common-c` @ `7a00b8a`):**

| Señal | Dónde | Unidad / frecuencia | ¿Llega al host? |
|---|---|---|---|
| Primer paquete del frame (`receiveTimeUs`) | `VideoDepacketizer.c` (~l.831) → `DECODE_UNIT` → `MediaCodecDecoderRenderer.submitDecodeUnit` → `FrameTrace.onReceived` | µs, por frame | No |
| Frame completo (`enqueueTimeUs`) | `VideoDepacketizer.c` (~l.491), mismo camino | µs, por frame | No |
| Captura en el host, en reloj del cliente (`hostCaptureTimeUs` − offset) | `VideoDepacketizer.c` `processRtpPayload` (u64 tras el header) → `callbacks.c` `clueCaptureMonoUs` → `FrameTrace.captureUs` | µs, por frame (con `captureTiming`) | Es del host |
| Offset de reloj host↔cliente | `ControlStream.c` `sendCaptureClockRequest` (0x5510, 5 Hz) / `handleCaptureClockReply` (0x5511), la de menor RTT entre 32 → `LiGetHostClockOffset` | µs. El RTT mínimo **no** llega a Java (`callbacks.c` pasa `NULL`) | Intercambio |
| Latencia del host (`frameHostProcessingLatency`) | Header Sunshine (~l.902) → `FrameTrace.hostLatency01ms` | 0.1 ms, por frame | Es del host |
| Decode in/out, release, vsync objetivo, present | `FrameTrace.onDecodeInput/onDecodeOutput/onRelease/onPresented` (MCDR) | ns, por frame. `presentNs` es el vsync programado | No |
| Pérdida por bloque FEC (`SS_FRAME_FEC_STATUS` 0x5502) | `RtpVideoQueue.c` `reportFinalFrameFecStatus` → `ControlStream.c` `connectionSendFrameFecStatus` → `lossStatsThreadFunc` | Solo bloques **recuperados o irrecuperables**. Máx. 8 por cada 100 ms, unsequenced. Solo si `IS_SUNSHINE()` | **Sí** |
| Frames perdidos (huecos en `frameNumber`) | `MCDR.submitDecodeUnit` (l.1733) → `VideoStats.framesLost` | Contador; ventanas de 1 s | No (indirecto: IDR/RFI) |
| Pedido de IDR / RFI / ACK de LTR | `ControlStream.c` `requestIdrFrame`, `requestInvalidateReferenceFrames`, `connectionReceivedCompleteFrame` | Eventos | **Sí** |
| Ping periódico 0x0200 | `lossStatsThreadFunc` | 100 ms, reliable (alimenta el RTT de ENet) | **Sí** |
| RTT de ENet | `LiGetEstimatedRttInfo` → `MoonBridge.getEstimatedRttInfo` | ms; solo el overlay lo usa | No |
| ConnectionStatus POOR/OKAY | `ControlStream.c` `connectionSawFrame` (ventana de 3 s; POOR ≥ 30 %, o ≥ 15 % dos veces) → `Game.connectionStatusUpdate` | Evento; solo muestra un aviso | No |
| Variación de retardo de un sentido (PTS del host → salida del decoder) | `com/clue/video/PresentPolicy.trackArrival` (offset suavizado, histograma de 240 frames, `marginNs`, `remaps`) | Por frame, local | No |
| Estadísticas en vivo | `TraceStats` (240 frames, 1 Hz, solo con overlay), `FrameMeterStats` (2048 frames, 5 Hz), `PerfOverlayListener.onPerfNumbers` (1 Hz) | — | No |
| Bitrate recibido | **No existe en `main`.** El PR #1 agrega `clueBytesReceived` | — | — |
| Contadores RTP de FEC (`LiGetRTPVideoStats`) | Existen en C; solo se llenan `packetCountVideo/Fec`. Sin JNI | — | No |
| Capacidad del decoder | `MCDR.decoderCanMeetPerformancePoint` (performance points). `getBitrateRange` no se consulta en `main` | — | No |
| Velocidad del enlace Wi-Fi | No se lee (`WifiInfo.getRxLinkSpeedMbps` no pide permiso de ubicación) | — | No |

**Host (ClueHost `origin/master`):**

| Señal / actuador | Dónde | Notas |
|---|---|---|
| Latencia del host por frame (snapshot → envío) | `stream.cpp:2584-2589` → header del frame, `frame_processing_latency_logger`, `session->stats.last_encode_latency_us10` | 0.1 ms. El cliente la recibe por frame |
| Timestamp de captura (present de DWM) | `stream.cpp:2566-2577` (con `captureTiming`) | Reloj `capture_clock_microseconds` |
| Servidor de reloj | `stream.cpp:1744` (`capture_clock_request` → reply) | 5 Hz desde el cliente |
| Reportes 0x5502 | `stream.cpp:1780` → `video_fec_status.h` (parseo, dedupe) → `adaptive_pacing.on_block` | **Solo si `host_adaptive_pacing`.** Si no, se loguean como desconocidos |
| Contadores de envío (`traffic_t`: frames, bytes, packets, `send_losses`) | `video_adaptive_pacing.h:33`, send loop de `stream.cpp` | Pérdidas por buffer lleno del socket |
| Tamaño de cada frame codificado | Send loop (`payload.size()`) | Útil para separar "frame grande" de "red lenta" |
| **Bitrate en vivo** | `nvhttp.cpp:7405` `setBitrate` → `stream_broadcast_runtime.cpp:53` (admite contra el techo de pacing) → mail `dynamic_bitrate` → `video.cpp:5713` → `nvenc_base::set_bitrate` (`nvEncReconfigureEncoder`) | **Subir = `resetEncoder` + `forceIDR`.** Bajar = sin IDR. AMF tiene su `set_bitrate`. Los encoders avcodec reconstruyen la sesión |
| Capacidades ABR | `GET /api/abr/capabilities` → `{"supported":false,"features":["runtime_bitrate"]}` | Clientes tipo "Moonlight V+" ya corren su ABR local contra `/bitrate` |
| FEC | `config::stream.fec_percentage` (global, 20 %); baja en frames grandes para entrar en 4 bloques | No es por sesión ni dinámico |
| VBV | `nvenc_base.cpp:503-510`: 1 frame (`averageBitRate / fps`) + `vbv_percentage_increase` | Con VBV de 1 frame, el control de tasa se ajusta en ~1 frame |
| QP mínimo | Activado por defecto (HEVC 23) desde `2026-12-02-peaks.md` | Hace que el bitrate real quede **por debajo** del pedido con contenido fácil |

**Semántica del bitrate.** Al iniciar, el host toma `configuredBitrateKbps` y le resta el audio y 500 kbps (`rtsp.cpp:2472-2515`). `/bitrate` va **directo al encoder**. En los dos casos el FEC (20 %) y los headers van encima. En el cable eso da ≈ 1.2–1.25 × el bitrate del encoder. El diseño tiene que fijar una sola unidad: propongo **bitrate del encoder**, y calcular el costo en el cable con `pyrowave::bandwidth`.

### 2.4 Mediciones y herramientas existentes

| Fuente | Qué aporta al tuner |
|---|---|
| `ClueClient/docs/measurements/2026-11-08-tb323fu-av1-bitrate.md` | HEVC/AV1 a 80/150/300 Mbps con ruido a 3040×1904@120. Decode HEVC p95: 3.8 → 4.5 → 6.4 ms. Red+ensamblado p99: 1.2 → 2.1 → 3.4 ms. AV1 a 300: decode p95 9.4 ms. **No midió pérdida ni calidad.** |
| `ClueClient/docs/measurements/2026-11-08-tb323fu-165hz.md` | HEVC 150 @165: decode p50 2.6 ms, host 1.5–1.6 ms, 165.01 fps sin frames faltantes |
| `ClueClient/docs/measurements/2026-11-13-router-ab-puppis-vs-home.md` | A 150 Mbps no hay diferencia en la mediana entre redes. La cola sí: ping p99 7.5 (Puppis, canal libre) contra 10–20 ms (casa, canal compartido), y home-2 con 52 frames sin presentar. **El problema real es la cola, no la capacidad.** |
| `ClueClient/docs/measurements/2026-12-02-tb323fu-queue-present.md` | Captura→pantalla p50 25.6–28.0 ms. Captura→completo p50 entre 5.4 y 9.9 ms según la corrida |
| `docs/clue/measurements/2026-12-02-peaks.md` | Ruido continuo: captura→completo p50/p99 6.2/9.7 ms, red p99 ~2.6 ms, decode p99 ~7.5 ms. Frames gigantes tras escenas quietas (resuelto con QP mínimo). DSCP CS5 en video |
| `docs/clue/measurements/2026-12-02-165fps-host-breakdown.md`, `-f3-capture-timing.md` | Desglose del host (~2.5 ms) y validación del reloj sincronizado |
| `ClueClient/tools/sweep.sh` | Barrido códec × bitrate × fps contra "Clue Bitrate Test". Cadencia de SurfaceFlinger, TraceAnalyze, y cruce con el log del host (marca `host-bitrate-mismatch`). **Es la base de la validación A/B.** |
| `ClueClient/tools/TraceAnalyze.java` | p50/p95/p99 por tramo, captura→completo y captura→pantalla, cadencia programada |
| `tools/clue/photon/clue_noise*.exe` | Contenido que satura el bitrate. `--burst` alterna quieto y movimiento |

Lo que falta medir: **pérdida y cola contra bitrate con tráfico de fondo o pérdida inyectada**, y **calidad contra bitrate con contenido real**. Sin eso no se puede fijar el techo de calidad (ver §4).

---

## 3. Diseño propuesto

### 3.0 Idea central

Para un frame de `B` bits/s de encoder a `fps` cuadros/s, sobre una capacidad efectiva `C` del enlace en ráfaga, el tiempo en el aire por frame es:

```
t_aire ≈ 1.25 · B / (fps · C)        (1.25 = FEC 20 % + headers)
```

Ese tiempo se suma a cada frame en captura→pantalla. Por ejemplo, a 150 Mbps y 165 fps (0.91 Mbit por frame de encoder):

| C efectiva | t_aire |
|---|---|
| 1200 Mbps (5 GHz a 160 MHz, cerca) | ~0.9 ms |
| 400 Mbps (otra habitación) | ~2.8 ms |
| 150 Mbps (2.4 GHz o congestionado) | ~7.6 ms: más que un período de 6.06 ms. **La cola crece sin límite.** |

Entonces el tuner elige `B` con tres restricciones, y se queda con la menor:

1. **Red:** `t_aire(B, C_ráfaga) ≤ T_aire`, con un objetivo de ~2 ms (un tercio del período a 165 fps), y pérdida sostenida ≈ 0 a esa tasa media.
2. **Decoder:** decode p95 ≤ ~0.6 del período a la resolución, fps y códec elegidos.
3. **Calidad:** no pasar de `B_techo(res, fps, códec)`, el punto donde la calidad deja de mejorar. A falta de medición, un valor configurable: hoy 150 Mbps a 3040×1904@165 HEVC.

### 3.1 Prueba activa (antes de jugar, desde la app)

Tiene dos etapas. La primera no necesita stream; la segunda es **una** sesión.

**Etapa A: red (≈10–14 s, sin stream).** Usa el endpoint de sondas del host, generalizado.
- Clue pide `serverinfo`, ve `ClueLinkProbeVersion ≥ 1` y lanza las sondas UDP **con forma de video** a `fps` = el del stream:
  - `pacekbps` = el ritmo real de envío del host (hoy 800 Mbps).
  - Tasas medias crecientes: 40, 80, 150, 250, 400 Mbps en cable, 2 s cada una. Se corta en la primera que falla.
- **Recepción en el cliente:** socket UDP en un hilo propio, en Java con `DatagramSocket`, o en C dentro de `moonlight-core` para timestamps más finos. Por paquete registra la llegada (`System.nanoTime`), la secuencia, el frame y el timestamp del host.
- **Qué calcula:**
  - **Pérdida** por tasa, y si viene en ráfagas o aislada.
  - **Capacidad en ráfaga `C_ráfaga`:** por frame, `bytes_del_frame / (llegada_último − llegada_primero)`. Se usa la mediana y el p10 sobre los ~330 frames de cada tasa.
    - Solo cuentan frames de 20 paquetes o más: con trenes cortos, la agregación A-MPDU del Wi-Fi infla la estimación.
  - **Retardo relativo de un sentido** por paquete: `llegada − envío_host − min(...)`. De ahí salen el jitter (p99 − p50) y **la tendencia** (pendiente por regresión a lo largo de los 2 s).
    - Pendiente positiva sostenida = la cola crece = esa tasa media supera la capacidad sostenida `C_sost`.
  - La interpretación es como la del estimador *trendline* de GCC, solo que offline y con calendario conocido.
- **Resultado:** `C_ráfaga`, `C_sost` (la mayor tasa sin pendiente ni pérdida), pérdida base y jitter.
- **Cuidado con el ahorro de energía del Wi-Fi de la tablet.** Entre ráfagas, el chip puede dormirse y el primer paquete llega tarde. Por eso:
  - La sonda arranca con ~200 ms de tráfico de calentamiento que no se mide.
  - Se mide con fps altos, para no dejar huecos.

**Etapa B: stream real (≈60–90 s, una sesión).**
- **Contenido:** Clue lanza la app de ruido del host, con resolución, fps y códec del perfil.
  - Lo correcto es que ClueHost la ofrezca **sin instalar nada**: una app interna "Clue Bitrate Test" con `clue_noise.exe`, oculta en la biblioteca, como la app de input-only.
  - Reemplaza al Chrome kiosco del PR #1.
- **Escalones dentro de la sesión, vía `GET /bitrate?bitrate=`:**
  - Arranca en `B0 = min(0.5 · C_sost/1.25, 100 Mbps)`.
  - Sube ×1.25 cada **6 s** (2 s de asentamiento descartados y 4 s medidos) hasta el primer escalón que falla o hasta `min(C_sost/1.25 · 0.9, 300 Mbps)`.
  - Después hace 1–2 pasos de bisección y **confirma bajando** un escalón: la histéresis importa en Wi-Fi.
  - Con la Fase 0 hecha no hay IDR al subir; sin ella, el IDR cae en los 2 s descartados.
- **Criterios por escalón** (reemplazan a `StepVerdict`): se cumplen todos.
  - Frames perdidos = 0 y bloques FEC irrecuperables = 0.
  - Bloques recuperados < 1 % de los bloques. Esto necesita un contador local en `reportFinalFrameFecStatus` expuesto por JNI.
  - **Captura→completo p95 − p50 del escalón base ≤ 2 ms**, y pendiente ≈ 0. Esta es la señal de cola.
  - Decode p95 ≤ 0.6 × período (3.6 ms a 165 fps) y sin crecer escalón a escalón más de 1 ms.
  - Repetidos programados (`TraceStats.repeatedPct`) ≤ 0.5 %.
  - Latencia del host p99 ≤ 0.8 × período. Si falla, el límite es el **encoder**: se informa, y no tiene sentido bajar el bitrate.
  - Bitrate recibido ≥ 75 % del pedido. Con ruido debería dar ~100 %; menos indica techo del encoder o del pacing.
- **Recomendación:**
  - `B_rec = min(B_red, B_dec, B_techo)`, donde:
    - `B_red` = el mayor escalón estable × 0.8.
    - `B_dec` = el mayor escalón con el decoder en criterio × 0.9.
    - `B_techo` = el techo de calidad.
  - Si `B_red` queda por debajo de un mínimo útil, por ejemplo 30 Mbps a la resolución nativa, la prueba recomienda **bajar fps o resolución**, o pasar a AV1 si el decoder lo aguanta: más calidad por bit cuando el bitrate es bajo. Esa recomendación aplica a la próxima sesión.

**Qué ve el usuario.** Una pantalla de resultado, en la línea del launcher nuevo:

> **Red "Casa 5 GHz" · DanielsPC**
> Capacidad: ~900 Mbps en ráfaga · sin pérdida · jitter 0.8 ms
> Tablet: decodifica HEVC 3040×1904 a 165 fps hasta ≥ 250 Mbps
> **Recomendado: 150 Mbps** (≈ 1 ms por frame en el aire) — *límite: calidad*
> [Aplicar] [Ver detalle] [Repetir]

"Límite: red", "límite: tablet" o "límite: PC" dice qué cuello de botella mandó; eso evita preguntas. El detalle muestra la tabla de escalones.

**Cómo se guarda:**
- **Clave:** UUID del host + identidad de la red.
  - Sin permiso de ubicación no hay SSID ni BSSID en Android 10+.
  - Propuesta: SSID si el usuario dio el permiso (pedirlo **solo** para esto, explicando por qué). Si no, una huella con la IP del gateway + la subred + la banda (`WifiInfo.getFrequency`).
- **Valor:** `{C_ráfaga, C_sost, pérdida, jitter, B_red, B_dec(res,fps,códec), B_rec, link speed al medir (getRxLinkSpeedMbps), fecha, versión de prueba}`.
- **Revalidación:** al lanzar, si la *link speed* actual es < 60 % de la medida, o el resultado tiene más de 30 días, se corre **solo la etapa A** (≈ 6 s, en paralelo con el lanzamiento). Si `C_sost` cayó, el `B_max` de la sesión baja. La prueba completa queda manual.
- Se aplica escribiendo la preferencia de bitrate, como en el PR #1, y además como **techo** (`B_max`) del lazo en sesión.

### 3.2 Ajuste durante la sesión

**Dónde corre el lazo: en el cliente primero, en el host después.**

El cliente ya tiene casi todas las señales: retardo captura→completo con reloj sincronizado, tamaño de cada frame, latencia del host por frame, FEC local, decode y presentador. El actuador (`/bitrate`) también ya existe.
- Corriendo en Java se prueba con tests unitarios y además funciona contra Vibepollo/Apollo de serie con `/bitrate`.
- **Lo único que solo ve el host:** pérdidas por buffer lleno del socket, frames que el encoder pasó de presupuesto y el estado del pacer. Se mandan en un mensaje host→cliente (ver §3.3).

**Señales por ventana** (250 ms ≈ 41 frames a 165 fps):

| Señal | Cálculo | Qué indica |
|---|---|---|
| `q` cola | p95(captura→completo − latencia_host) − mínimo móvil de 10 s de lo mismo | Cola en la red o en el AP |
| `g` tendencia | Pendiente (regresión) del retardo de un sentido por frame, **corregida por tamaño**: se resta `bytes_i / C_est` para que un frame grande tras una escena quieta no parezca congestión | Cola creciendo (igual que el *trendline* de GCC) |
| `C_est` | Mediana de `bytes_frame / (completo − primer_paquete)` en frames de 20 paquetes o más | Capacidad instantánea en ráfaga |
| `Lu` | Frames perdidos, bloques irrecuperables, pedidos de IDR | Pérdida real |
| `Lr` | Bloques FEC recuperados / bloques | Aviso temprano |
| `D` | Decode p95 | Decoder saturado |
| `R` | Remaps de `PresentPolicy` y repetidos programados | Efecto visible |
| `H` | Latencia del host p99 | Encoder saturado (el bitrate no lo arregla) |
| `rx` | Bitrate recibido | Si el encoder usa lo que se le da |

**Controlador** (AIMD con detector de sobreuso, al estilo GCC pero con umbrales de LAN):

```
estado: B (bitrate del encoder), B_max (prueba activa), B_min = max(10 Mbps, 0.25·B_max),
        B_malo (último nivel donde hubo que bajar, se olvida en 60 s), t_ultimo_cambio

cada ventana de 250 ms:
  sobreuso = Lu > 0 en 2 ventanas seguidas
          o q > Q_alto (2.5 ms) en 2 ventanas seguidas
          o g > G_alto (sostenido en 2 ventanas)
          o Lr > 5 %
  decoder  = D > 0.75·período en 4 ventanas seguidas

  si sobreuso:      B_malo = B; B = max(B_min, min(0.85·B, 0.9·rx)); hold = 5 s
  si no, decoder:   B_max_sesión = 0.9·B; B = min(B, B_max_sesión); hold = 10 s
  si no, hold vencido y rx ≥ 0.8·B (no limitado por contenido):
       si B < 0.9·B_malo:  B = min(B_max, 1.08·B)  por segundo   (subida rápida lejos del último fallo)
       si no:              B = min(B_max, 1.02·B)  por segundo   (meseta cerca del último fallo)
  si H p99 > período: no tocar B; avisar "la PC no llega" y sugerir menos fps o resolución la próxima vez
```

**Cómo se evita que oscile:**
- **Asimetría:** baja rápido (×0.85 en ≥ 500 ms) y sube lento (+2–8 %/s).
- **Hold** de 5 s después de cada bajada.
- **Memoria del último fallo** (`B_malo`): sube más despacio cerca de él, como la meseta de CUBIC o el `inflight_hi` de BBRv2.
- **Banda muerta:** no se aplican cambios menores al 3 %.
- **Tasa de cambio limitada:** como máximo un `/bitrate` por segundo al subir y uno cada 500 ms al bajar. El host ya fusiona ráfagas de pedidos (`video.cpp:5713`).
- **No subir si el contenido no usa el bitrate** (`rx < 0.8·B`). Es el *application-limited region* de GCC: con QP mínimo y escenas fáciles el encoder no llena el presupuesto, y "subir" no prueba nada.
- **Filtrar picos de un frame:** escenas que cambian y frames grandes. Por eso `q` usa p95 de una ventana y `g` se corrige por tamaño, en vez de usar el máximo.
- **Límites:** nunca sobre `B_max` de la prueba (ni bajo `B_min`). Si se queda en `B_min` más de 10 s con sobreuso, hay que avisar: "La red no da para esta resolución".

**Cambiar el bitrate sin keyframe (Fase 0).**
- Hoy `nvenc_base::set_bitrate` pone `resetEncoder = 1` y `forceIDR = 1` cuando sube (`nvenc_base.cpp:1173-1176`). El motivo del comentario es "para no drenar el VBV viejo".
- Con VBV de 1 frame (`averageBitRate / fps`) el VBV se drena en ~1 frame, así que el IDR no compra nada. Y cuesta un frame de varias veces el tamaño normal justo cuando se está probando si la red aguanta más.
- El header de NVENC (`nvEncodeAPI.h`, `NV_ENC_RECONFIGURE_PARAMS`) dice que `resetEncoder` "should be used only with an IDR frame". Es decir: el camino sin IDR es `resetEncoder = 0, forceIDR = 0`, con solo `averageBitRate`, `maxBitRate` y `vbvBufferSize` cambiados.
- Existe la capacidad `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE`; hay que consultarla antes.
- El fork [lesj0610/Sunshine PR #14](https://github.com/lesj0610/Sunshine/pull/14) dice que ya lo hace así: cambia el bitrate de NVENC en marcha sin keyframe.
- **Hay reportes de que NVENC fuerza un IDR igual** en CQP o al cambiar el framerate ([foro de NVIDIA](https://forums.developer.nvidia.com/t/change-constant-qp-value-without-generating-idr/74004), [otro](https://forums.developer.nvidia.com/t/nvenc-generates-idr-frames-when-reconfiguring-the-codec-with-a-new-framerate/125469)). Nosotros usamos CBR y no cambiamos el framerate, pero hay que **medirlo**: ver "Medición pedida" en §4.
- **Propuesta:** opción `nvenc_bitrate_change_idr` (por defecto `false` en ClueHost), y log del tipo de frame posterior al cambio.
- Si el IDR resultara inevitable en algún driver, el lazo igual sirve: la subida es poco frecuente (≤ 1/s) y la bajada no lo necesita.
- Resolución y fps **no** se cambian en sesión: piden IDR, reconfigurar `MediaCodec` y renegociar. Quedan como recomendación para la sesión siguiente.

**FEC adaptativo** (después del bitrate, mismo lazo). Con `Lr ≈ 0` sostenido en una red limpia, el 20 % de FEC es ancho de banda tirado. El host podría bajar a la paridad mínima (2 paquetes por bloque) y subir a 20–30 % con `Lr` alto pero `Lu = 0`, que es pérdida aislada y no congestión: ahí el FEC sirve y bajar el bitrate no. Requiere que `fec_percentage` pase a ser por sesión. Es el pendiente "FEC adaptativo con el reporte `0x5502`" del ROADMAP.

### 3.3 Protocolo

**Lo que no necesita nada nuevo (Fases 0–2):**
- **Prueba activa, etapa B, y lazo en el cliente:** `GET /bitrate?bitrate=<kbps>` y `GET /api/abr/capabilities`, que ya existen. Clue los usa solo si `capabilities.features` contiene `"runtime_bitrate"`. Contra un host de serie sin ese endpoint, el tuner queda en "solo prueba estática" y el lazo se apaga.
- **Etapa A:** `/pyrowave-udp-probe` tal cual, si el host anuncia `PyroWaveUdpProbeBurstVersion`.

**Extensiones nuevas** (todas opcionales, por negociación):

| Qué | Canal | Negociación | Compatibilidad |
|---|---|---|---|
| `ClueLinkProbeVersion` = 2 en `serverinfo`: sonda con timestamp de envío (u64 µs) + frame y paquete, anunciada aunque PyroWave esté apagado | HTTPS (nvhttp) para pedirla, UDP para los datos | El cliente lee el campo XML; si no está, usa la v1 de PyroWave o salta la etapa A | Los clientes de serie ignoran campos XML desconocidos |
| App interna "Clue Bitrate Test" (ruido nativo) | `applist` / `launch` | Un atributo en `applist` (`<ClueTestPattern>1</ClueTestPattern>`) | Hosts de serie: el tuner pide instalarla o salta la etapa B |
| `x-clue-rate` en el SDP: `a=x-clue-rate.version:1` del host en el DESCRIBE; el cliente responde `x-clue-rate.version=1` en el ANNOUNCE | RTSP | El mismo patrón que `x-ss-video.captureTiming` (`rtsp.cpp:2169`, `2379`) | moonlight-common-c de serie ignora atributos desconocidos; un host de serie nunca lo ofrece |
| `0x7A01 CLUE_RATE_FEEDBACK` cliente→host, cada 250 ms: `q`, `g`, `C_est`, `Lr`, `Lu`, `D`, `R`, `rx`, número de ventana | Stream de control (ENet), canal genérico, **unsequenced** (igual que 0x5502: perder uno no importa y no bloquea la cola) | Solo si se negoció `x-clue-rate` | El host de serie nunca lo recibe |
| `0x7A02 CLUE_RATE_STATE` host→cliente, al cambiar el estado y a 1 Hz: bitrate aplicado, `send_losses`, frames sobre presupuesto, FEC actual y motivo del último cambio | Ídem | Ídem | — |
| `0x7A03 CLUE_RATE_SET` cliente→host: pedido de bitrate por el canal de control, en lugar de HTTPS | Ídem, reliable | Ídem | Reemplaza `/bitrate`, que hace un handshake TLS por pedido (el host cierra la conexión tras cada respuesta) |

El rango `0x7A00–0x7AFF` es el que reserva el ROADMAP para `x-clue-*`. El reloj ya lo resuelve `captureTiming`; no hace falta otro intercambio.

**Hacia dónde mover el lazo.** Con `0x7A01` el host puede correr el controlador él mismo, juntando el feedback del cliente con sus propias señales (tamaño de frame, `send_losses`, pacer). Reacciona sin TLS ni HTTP, y puede combinar bitrate, FEC y pacing en un solo lugar: el `adaptive_pacing_t` ya está ahí y comparte el dedupe del 0x5502. Recomiendo **empezar con el lazo en el cliente** y moverlo al host solo si la medición muestra que la latencia de `/bitrate` o la falta de señales del host importan.

---

## 4. Cómo se valida

**Brazos a comparar:**
1. **Fijo 150 Mbps** (hoy).
2. **Fijo al valor que recomienda la prueba activa.**
3. **Adaptativo** (lazo en sesión con `B_max` de la prueba).

**Condiciones de red** (cada una en un bloque, con los brazos intercalados ABCABC):

| Condición | Cómo se reproduce |
|---|---|
| Limpia | Puppis, canal 149, PC por cable, sin otros equipos |
| Tráfico de fondo | Otro equipo en el mismo AP con `iperf3` UDP de bajada a 200 y 400 Mbps (o TCP con varios flujos), desde la PC o un segundo equipo. Variante intermitente: 5 s encendido y 5 s apagado, que es lo que prueba al lazo |
| Pérdida inyectada | En el host, `clumsy` (WinDivert) sobre el puerto de video (57998): 0.5 % y 2 % de pérdida aleatoria, y una variante en ráfagas. Sirve para separar "pérdida aislada → FEC" de "congestión → bajar bitrate" |
| Enlace degradado | La tablet en otra habitación o en 2.4 GHz (PHY < 300 Mbps). Se anota la `link speed` |

**Contenido:**
- `clue_noise.exe` a 165 fps: peor caso, satura.
- `clue_noise_burst.exe --burst 3`: quieto → movimiento, prueba el filtro de frames grandes y el modo *app-limited*.
- Un juego real con una escena repetible, para la calidad.

**Corridas:** ≥ 3 por brazo y condición, de 120 s, con `sweep.sh` extendido (hoy ya intercala y cruza el log del host). Se descartan los primeros 10 s.

**Métricas** (de mayor a menor peso):

| Métrica | Fuente | "Mejor" significa |
|---|---|---|
| Captura→pantalla p50 y **p99** | `TraceAnalyze` (reloj sincronizado) | p99 menor sin empeorar p50 en más de 0.5 ms en red limpia |
| Cortes: huecos entre presents > 50 ms y > 200 ms, por minuto | `frames.csv` | Menos |
| Frames repetidos (cadencia 1x de SF, `repeatedPct`) | `sweep.sh`, `TraceStats` | Más 1x |
| Frames perdidos, pedidos de IDR, bloques irrecuperables | Log del cliente y del host | Menos |
| Bitrate medio entregado y **cambios de bitrate por minuto** en régimen | Log del host ("Applied runtime bitrate") | En limpia: ≤ 1 cambio/min y bitrate cerca de `B_rec`. Con fondo intermitente: sigue la capacidad sin oscilar |
| Calidad | QP medio por frame del encoder (NVENC lo entrega en `NV_ENC_LOCK_BITSTREAM::frameAvgQP`; hoy no se loguea, agregarlo), y VMAF/PSNR offline sobre una grabación del stream contra la fuente para la escena del juego real | Igual o mejor calidad a igual cola. En limpia, el brazo 2 no debe perder calidad visible contra el 1 |

**Criterio de aceptación:**
- En red limpia, los brazos 2 y 3 no empeoran p50 (±0.5 ms) ni la calidad.
- Con fondo o enlace degradado, el brazo 3 baja p99 y cortes de forma consistente en las 3 corridas, sin más de 2 cambios por minuto en tramos estables.

**Medición pedida** (antes de la Fase 0; necesita el host y la tablet libres, así que **no la corrí**):
1. Con `clue_noise.exe` a 165 fps y HEVC, empezar un stream a 80 Mbps y llamar a `/bitrate` con 120, 150, 100 y 60 Mbps cada 10 s (`curl` con el certificado del cliente, o un botón de debug en Clue).
2. En el host: verificar en el log "NvEnc: ... bitrate reconfigured" y el tamaño del frame posterior a cada cambio.
3. En el cliente: `frames.csv` (captura→completo) y SurfaceFlinger, para ver si hay salto o corte.
4. Repetir con un build que use `resetEncoder = 0, forceIDR = 0` al subir.
- **Decide:** si la Fase 0 hace falta, y cuánto tarda el control de tasa en asentarse tras un cambio. Eso fija los 2 s de asentamiento de la etapa B y la ventana del lazo.

**Otra medición que falta:** calidad contra bitrate (VMAF) con contenido real a 3040×1904@165, HEVC y AV1, para fijar `B_techo` con datos.

---

## 5. Riesgos, fases y recomendación

**Riesgos:**

| Riesgo | Mitigación |
|---|---|
| El Wi-Fi cambia en segundos (rate adaptation, vecinos, ahorro de energía): la prueba activa es una foto | Factor 0.8, revalidación con la etapa A, y sobre todo el lazo en sesión |
| Los trenes de paquetes mienten en Wi-Fi (agregación A-MPDU, colas del AP) | Solo frames de 20 paquetes o más, mediana y p10; la decisión final la toma la etapa B con video real |
| Contenido: CBR + QP mínimo hacen que el bitrate real quede bajo con escenas fáciles | Modo *application-limited*: no subir si `rx < 0.8·B` |
| Frames grandes tras escenas quietas parecen congestión | Corrección por tamaño en `g`; p95 por ventana; el QP mínimo ya acota los picos |
| `/bitrate` por HTTPS: un handshake TLS por pedido (~10–30 ms en Wi-Fi, a estimar) | Alcanza para ≤ 1 cambio/s; si no, `0x7A03` por el canal de control |
| IDR al subir (Fase 0 sin validar en todos los drivers) | Opción de config y medición; el lazo sube poco y despacio |
| Otras sesiones usan el mismo host (`set_bitrate_for_sessions` filtra por UUID de cliente) | Hoy hay un cliente; si hay más, que el lazo considere el agregado |
| Permiso de ubicación para el SSID | Huella de red alternativa |
| Hosts y clientes de serie | Todo va detrás de capacidades anunciadas; sin ellas el tuner se degrada a "prueba estática" o se apaga |

**Fases:**

| Fase | Qué | Dónde | Dificultad |
|---|---|---|---|
| **0** | Medición pedida. `set_bitrate` sin IDR al subir (opción), consultando `NV_ENC_CAPS_SUPPORT_DYN_BITRATE_CHANGE`. Log de tipo de frame y QP tras el cambio | ClueHost | Baja (1–2 días) |
| **1 · MVP** | Prueba activa etapa B en **una** sesión vía `/bitrate`. App interna de ruido en el host. Criterios nuevos (captura→completo, FEC recuperado, decode, repetidos, host). Resultado y guardado por PC+red. Retoma del PR #1: búsqueda, store, oferta, UI, contadores y tests | Clue + poco host | Media (1–2 semanas) |
| **2** | Etapa A: sondas UDP anunciadas sin PyroWave, v2 con timestamp. Receptor en Clue. Revalidación rápida al lanzar | Los dos | Media (1 semana) |
| **3** | Lazo en sesión en el cliente contra `/bitrate`, con las señales de §3.2, tests del controlador con trazas grabadas (las de `traces/` sirven para *replay*) y validación A/B completa | Clue | Media-alta (2–3 semanas, la mitad es validación) |
| **4** | `x-clue-rate` (`0x7A01`–`0x7A03`): estado del host al cliente; opcionalmente el lazo en el host junto a `adaptive_pacing_t`; FEC por sesión y adaptativo | Los dos (+ moonlight-common-c) | Alta (3–4 semanas) |
| **5** | Recomendaciones de resolución, fps o códec con datos de calidad (VMAF) por perfil | Clue | Media |

**Recomendación:**
1. Hacer la **Fase 0 y la Fase 1** ya. Cuestan poco, no cambian el protocolo, y resuelven lo que pidió Daniel: "una prueba y sale el bitrate".
2. La **Fase 3** es la que aporta más en el uso real, porque el problema medido es la cola en redes compartidas, no la capacidad. Conviene hacerla después de la Fase 2, que le da `B_max` y la revalidación.
3. Dejar la Fase 4 para cuando la Fase 3 muestre que hace falta.
4. **Sobre el PR #1:** no mergearlo como está. Abrir uno nuevo desde `main` que traiga sus piezas reutilizables y reemplace la ejecución por escalones en una sola sesión. Al abrirlo, cerrar el viejo con un link.
