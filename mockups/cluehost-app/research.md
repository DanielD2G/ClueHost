# Investigación de referencias: ClueHost (shell + Emparejar)

Alcance: solo ESTRUCTURA e INTERACCIÓN. Paletas y tipografías de las referencias se ignoran; la identidad sale de `identity.md` (fondo #0B0F14 con glow azul, píldoras, tarjeta-portada con trazo blanco, botón primario píldora blanca, hints circulares abajo a la derecha).

## Nota de honestidad sobre el método

Los sitios de galerías (Dribbble, Behance, Mobbin) no dejan ver imágenes con las herramientas disponibles (WebFetch devuelve texto; en la colección de Dribbble solo había miniaturas). Por eso:
- Lo marcado **[verificado]** viene de texto real de las páginas citadas (docs, artículos, páginas de soporte).
- Lo marcado **[conocimiento]** es mi conocimiento del producto, no confirmado en esta sesión. Conviene que el usuario abra los links para ver las imágenes.
- No hice login, descargas ni formularios.

---

## Referencias (11)

### 1. Sunshine (host de Moonlight): flujo PIN en la web UI
- URL: https://github.com/moonlight-stream/moonlight-docs/wiki/Setup-Guide (y https://github.com/LizardByte/Sunshine/pull/2042 para nombrar al cliente)
- Organización [verificado]: el cliente (Moonlight) muestra el PIN; el host recibe una notificación de emparejamiento que redirige a una página "PIN" de la UI web (pestaña/botón PIN en la barra superior). Se escribe el PIN y, desde un PR de 2024, un nombre de dispositivo; sin nombre queda "Unknown".
- Interacción: el PIN viaja en dirección cliente → host. Formulario de dos campos (PIN + nombre), un botón. Es exactamente el flujo de ClueHost.
- Estados: sin solicitud, la página PIN sigue disponible igual (no hay estado "esperando"); con error, la doc solo remite a troubleshooting. Es el punto débil: no distingue "nadie pidió emparejar" de "listo para PIN".
- Qué resuelve en ClueHost: confirma el modelo mental (notificación en el host → PIN → nombre). Lo que hay que mejorar respecto a Sunshine: estado explícito de "esperando solicitud" vs "solicitud entrante de X".

### 2. GeForce Experience / diálogo de emparejamiento de GFE
- URL: https://github.com/moonlight-stream/moonlight-docs/wiki/Setup-Guide (sección GeForce Experience)
- Organización [verificado]: en el host aparece un diálogo modal que pide el PIN y se acepta; no hay pantalla permanente.
- Interacción: un momento modal que interrumpe, resuelve y desaparece. Si el diálogo no aparece, la doc manda a troubleshooting (fallo silencioso).
- Qué resuelve: el patrón "momento modal/takeover" para cuando el host está en bandeja. Lección negativa: el fallo silencioso; ClueHost debe poder reabrir la solicitud pendiente desde la bandeja/ventana.

### 3. Parsec (app de escritorio)
- URL: https://support.parsec.app/hc/en-us/articles/32381199341716-Parsec-App-for-Windows y https://support.parsec.app/hc/en-us/articles/32381587698196-Add-Remove-and-Manage-Friends
- Organización [verificado]: barra lateral izquierda con Computers, Settings, Friends, Help, Log out. La pestaña Computers lista máquinas; la propia lleva botón "Share", las demás "Connect". Friends: solicitudes enviar/aceptar/rechazar, permisos por defecto (nuevos amigos solo con "Gamepad"), "Unfriend" desde el menú del amigo. Campo para pegar enlace o peer ID abajo a la derecha (Linux).
- Interacción: lista con una acción primaria por fila y acciones destructivas en menú, no a la vista.
- Estados: la lista tiene botón Reload; solicitudes pendientes viven en Friends con aceptar/rechazar.
- Qué resuelve: patrón de fila con acción única visible y "desemparejar" escondido en menú "..." (hoy es un botón suelto por fila). Permisos por dispositivo como columna futura.

### 4. NVIDIA app (reemplazo de GeForce Experience): sidebar + overlay lateral
- URL: https://www.tomshardware.com/pc-components/gpus/new-nvidia-app-unifies-geforce-experience-and-ancient-control-panel-currently-in-beta-but-for-how-long y https://www.nvidia.com/en-eu/geforce/news/nvidia-app-download-and-features/
- Organización [verificado]: sidebar con inicio, drivers, ajustes gráficos, Redeem, Settings; el overlay (Alt+Z) pasó de menú a pantalla completa a un sidebar acotado. Control Panel migrando a la app por secciones.
- Interacción: Home como resumen de estado + secciones técnicas detrás; el overlay no tapa todo.
- Qué resuelve: ClueHost hoy tiene nav con una sola entrada; esta referencia valida un "Inicio/Estado" como primera pestaña y secciones técnicas (Video, Display, Audio, Avanzado) después, y un modo compacto/superpuesto para el momento de emparejar.

### 5. Steam Big Picture / UI Steam Deck
- URL: https://www.pcgamer.com/at-long-last-the-steam-deck-ui-has-replaced-steams-big-picture-mode y https://gamingonlinux.com/2026/05/steam-beta-brings-big-picture-mode-tweaks-linux-improvements-and-steam-controller-fixes
- Organización [verificado en titulares/resúmenes]: menú principal de secciones (Tienda, Biblioteca, Descargas, Ajustes) con un menú de acceso rápido superpuesto (notificaciones, amigos, ajustes rápidos). Cambio de mayo 2026: ajustes con diseño actualizado; navegar a una página de ajustes enfoca el primer ajuste, no el menú.
- Interacción [conocimiento]: ajustes en dos paneles (lista de categorías a la izquierda, filas de preferencia a la derecha), hints de botones abajo, foco siempre visible.
- Qué resuelve: la regla "al abrir una sección, el foco cae en el primer control útil" (para Emparejar: la primera casilla del PIN). Y el layout categorías + filas con radio 14 que ya está en la identidad de Clue.

### 6. Tema de Playnite que imita el dashboard de Xbox Series X|S
- URL: https://www.windowscentral.com/gaming/xbox/series-x-s-playnite-dashboard-on-pc-handhelds
- Organización [verificado solo el titular; detalle por conocimiento]: barra de navegación vertical, fila de "reciente", Guide overlay.
- Interacción [conocimiento]: tiles grandes enfocables en filas horizontales; un overlay "Guide" lateral para acciones rápidas sin perder contexto.
- Qué resuelve: confirma que en Windows un estilo consola es aceptable; fuente para el patrón "hero tile + fila secundaria".

### 7. OrbisPro (launcher estilo PS4 para Windows)
- URL: https://github.com/svengdk/orbispro
- Organización [verificado]: ajustes con emparejado Bluetooth, gestión de Wi-Fi e indicador de estado.
- Interacción: lista de dispositivos con estado y acción, en estética de consola (referencia de aspecto, repositorio archivado).
- Qué resuelve: ejemplo de que "dispositivos emparejados" puede vivir en una pantalla de ajustes de consola, no como tabla de admin.

### 8. Apple HIG: Digit entry views (tvOS)
- URL: https://developer.apple.com/design/human-interface-guidelines/digit-entry-views.md
- Organización [verificado]: vista de entrada de dígitos para un código de 5 cifras en Apple TV; el código aparece en el televisor durante el emparejamiento (Screen Mirroring) y se escribe en el dispositivo. Para AirPlay, un PIN de 4 dígitos.
- Interacción [conocimiento]: casillas grandes, un dígito enfocado a la vez, el teclado numérico es la entrada; la vista ocupa toda la pantalla (momento dedicado), con título corto arriba.
- Estados [conocimiento]: error = sacudida de las casillas y se vacían; éxito = la vista se cierra.
- Qué resuelve: el "momento de emparejar" a pantalla completa con PIN gigante, y la animación de error.

### 9. Homey: vista de pincode para emparejar
- URL: https://apps.developer.homey.app/the-basics/devices/pairing/system-views/pincode
- Organización [verificado]: título ("Enter pincode:"), pista opcional debajo, campo de N casillas (4 por defecto, teclado numérico). Si es correcto, avanza solo a la siguiente vista.
- Interacción: sin botón de confirmar; la validación ocurre al completar la última casilla. La doc no define error ni bloqueo.
- Qué resuelve: "auto-enviar al completar 4 dígitos" (el botón Emparejar queda para el nombre) y recordatorio de que el error y el reintento hay que diseñarlos.

### 10. Screenly: códigos de emparejamiento
- URL: https://www.screenly.io/docs/screens/reference/pairing-codes/
- Organización [verificado]: el dispositivo muestra un código de 8 caracteres, otra persona lo escribe en el panel. Caduca a 30 días; alfabeto sin caracteres confusos (0/o, 1/l/i, m/n). Tres motivos de rechazo enumerados: caducado o mal leído, workspace equivocado, sin licencia libre.
- Interacción: errores con causa concreta y acción sugerida ("reinicia y lee el código actual"), no "error".
- Qué resuelve: mensajes de error accionables en ClueHost ("PIN incorrecto o caducado: vuelve a mirar el PIN en el cliente") y mostrar caducidad.

### 11. Dribbble / SaaS Frame: pantallas de código y de dispositivos (galerías)
- URLs: https://dribbble.com/krisQT/collections/4922580-Pairing-Devices (shot "Connecting New Devices", Qubstudio, https://dribbble.com/shots/5906738-Connecting-New-Devices), https://dribbble.com/Supriya_224/tags/otp-screen, https://dribbble.com/mustafa_mahmoud/tags/otp, https://www.saasframe.io/examples/unkey-verification
- Organización [verificado de listados; imagen no vista salvo Unkey]: la colección agrupa pantallas de conexión de dispositivos (escaneo, conectando, conectado). Unkey: fondo casi negro con glow suave arriba y seis casillas centradas.
- Interacción [verificado Unkey]: un solo foco centrado, nada más compite. Dribbble tiene mucho "dribbble-ware": tomar la composición, no los datos.
- Qué resuelve: composición de "un solo elemento con glow" para la pantalla de PIN, que casa con la regla de la identidad (una cosa destacada por pantalla).

---

## Patrones transversales observados

1. El PIN es un momento, no un formulario permanente (GFE, Apple TV, Homey). Hoy ClueHost lo trata como formulario siempre visible.
2. Estados explícitos: Sunshine falla en distinguir "inactivo" de "listo". Screenly muestra errores con causa.
3. Entrada de código: casillas separadas, autoavance, autoenvío al completar, pegado de 4 dígitos (Apple, Homey, Unkey).
4. Listas de dispositivos: una acción primaria visible por fila y las destructivas en menú (Parsec); la acción masiva ("Desemparejar todos") separada y con confirmación.
5. Shell: sidebar con un Inicio/estado primero, secciones técnicas después (NVIDIA, Parsec, Steam).
6. Foco y hints: al entrar a una sección, el foco cae en el primer control; hints de teclas abajo (Steam).

---

## Direcciones estructurales candidatas (shell + pantalla Emparejar)

### A. "Consola con hero PC" (barra superior)
- Refs: Clue Android (clue-now.png), Xbox/Playnite, OrbisPro, Steam Deck UI.
- Cambios vs hoy: se elimina el sidebar. Barra superior de 72 px con íconos + píldoras (Inicio, Emparejar, Apps, Video, ... "Más"). Home = tarjeta-portada enorme con degradado y trazo blanco que ES "esta PC" (nombre PC-DE-PRUEBA, versión, chip "En línea", n.º de dispositivos) y debajo una fila de tarjetas de dispositivos emparejados. Hints circulares abajo a la derecha.
- Problema que resuelve: la identidad idéntica a Clue y la sensación de consola; reemplaza el aspecto de panel de admin. Riesgo: 9 secciones no caben como píldoras en 1000 px (necesita overflow "Más").

### B. "Sidebar + cabecera de estado + takeover de PIN"
- Refs: NVIDIA app, Parsec, GFE (diálogo modal).
- Cambios: se mantiene el sidebar pero con píldoras (selección blanco 12 %) y una cabecera de estado fija (PC, versión, chip). Emparejar muestra la lista de dispositivos como pantalla principal; cuando entra una solicitud, un panel/diálogo de 22 px de radio con scrim 70 % se superpone con el PIN y el nombre del dispositivo solicitante.
- Problema que resuelve: el momento clave deja de competir con la lista; escala bien a 9 secciones; es el cambio más barato de implementar.

### C. "Dos estados: calma / momento de emparejar a pantalla completa"
- Refs: Apple HIG digit entry, Unkey (un foco con glow), Homey.
- Cambios: la ventana tiene dos modos. Reposo: estado de la PC y lista de dispositivos, casi vacío, tranquilo. Con solicitud (o al pulsar "Emparejar nuevo"): toma toda la ventana con un PIN gigante de cuatro casillas con glow, el nombre del dispositivo solicitante arriba, autoenvío al completar, animación de error y de éxito, y salida con Esc. Al llegar la solicitud con la ventana en bandeja, se abre directamente en este modo.
- Problema que resuelve: la pregunta central "¿qué hago ahora?" tiene una sola respuesta visible. Riesgo: oculta el resto de la app mientras dura; hay que permitir cancelarlo.

### D. "Dashboard de tarjetas"
- Refs: NVIDIA app Home, Parsec Computers, Xbox dashboard.
- Cambios: Inicio es una cuadrícula de tarjetas enfocables (Estado de la PC, Emparejar con contador "2 dispositivos / 1 solicitud", Apps, Video, Display, Audio, Logs, Mantenimiento). Pulsar una abre su pantalla con botón Atrás (círculo con hint "B"). Sin nav persistente.
- Problema que resuelve: descubribilidad de las secciones futuras y un resumen de un vistazo; la tarjeta Emparejar puede pulsar con glow cuando hay solicitud. Coste: un clic más para llegar a cada ajuste; mala para usuarios de ratón que cambian mucho de sección.

### E. "Ajustes de consola en dos paneles"
- Refs: Steam Deck UI (categorías + filas), Clue settings nav (radio 26), OrbisPro.
- Cambios: izquierda, lista corta de categorías con píldora seleccionada; derecha, filas de preferencia de 52–60 px (radio 14, blanco 8 %). Emparejar deja de ser tarjeta de formulario y pasa a filas: "PIN de solicitud" (fila que se expande en casillas), "Nombre del dispositivo" (fila con campo), cada dispositivo emparejado como fila con chip "Conectado" y menú "...". Foco al primer control al entrar.
- Problema que resuelve: coherencia total con el resto de ajustes futuros (Video, Audio, Avanzado serán del mismo tipo de filas) y navegación por teclado/mando. Menos dramática en el momento del PIN que A o C.

### F. "Bandeja primero": mini-ventana de emparejar + app completa
- Refs: GFE (diálogo en host), Steam quick access overlay, overlay NVIDIA (Alt+Z).
- Cambios: dos superficies. Una tarjeta compacta (~420x300) anclada junto a la bandeja que aparece sola al entrar una solicitud con el nombre del dispositivo, el PIN y Emparejar / Rechazar; la ventana grande de 1000x720 queda para mantenimiento, con Inicio de estado + secciones.
- Problema que resuelve: el caso real de la ventana oculta en bandeja; el usuario no tiene que abrir la app entera para un PIN de 4 dígitos. Coste: dos superficies que mantener y probar.

### Combinaciones sugeridas
- B + C (sidebar de píldoras con cabecera de estado, y el momento de emparejar como takeover de PIN gigante) cubre el 90 % del problema con poco riesgo.
- A es la más fiel a Clue pero necesita resolver el desborde de píldoras.
- F es ortogonal y puede sumarse a cualquiera.
