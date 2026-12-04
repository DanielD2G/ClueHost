# Decisión — ClueHost app nativa (shell + Emparejar)

## Votos de los críticos (top 3 de cada uno)
- UX: F, B, A (endurecida). C y E se funden en otras.
- Marca: C, A, F. B "tímida". D pide arte nuevo.
- Front-end: B, C, A. F frágil (segunda ventana anclada a la bandeja = Win32 fuera de GPUI). Sumó "barra de solicitud acoplada" (B-lite).

A aparece en los tres. C en dos. B y F en dos cada una, pero B es lo más parecido a hoy y F cuesta una segunda superficie.

## Elegidas
1. **Consola** (A endurecida + "el dispositivo es la tarjeta"). Barra superior tipo Clue, la PC como tarjeta-portada. La solicitud aparece como una segunda tarjeta-portada con el PIN encima. Sin sidebar.
2. **Momento** (C). Sidebar de píldoras en reposo, casi vacío y calmo. Al llegar la solicitud, la ventana entera se vuelve un escenario de PIN gigante (sin nav ni pie, con una línea de estado mínima). Autoenvío al 4.º dígito.
3. **Ajustes** (E + barra acoplada de front-end). Dos paneles como los ajustes de Clue (nav radio 26, filas radio 14). La solicitud es una barra acoplada arriba de la lista, sin modal. Es la más barata y la que mejor escala a las 9 secciones.

Diversidad: cambian la navegación (barra superior / sidebar que desaparece / sidebar fija de ajustes), el momento del PIN (tarjeta morfada / takeover de ventana / barra acoplada) y la agrupación (tarjetas / vacío+escenario / filas).

## Descartadas
- **B**: queda contenida en C (takeover) y en 3 (sidebar). Sola es "la de hoy pintada".
- **D**: suma un clic por sección y pide 8 ilustraciones.
- **F** (mini-ventana en la bandeja): la UX la puso primera, pero cuesta una segunda ventana con plumbing Win32. **Para después**: un toast nativo de Windows con la acción "Ingresar PIN" que abra la ventana en el estado de solicitud. Funciona con cualquiera de las 3.

## Hechos que limitan las 3
- El host **no** manda el nombre del dispositivo que pide emparejar (`pairing.pin_required` sin datos, `pairing.pending` es bool). El titular es una acción ("Escribí el PIN que muestra la tablet"), no un nombre. El nombre lo escribe el usuario (default "Tablet").
- No hay rechazo en el protocolo. "Ahora no" o Esc solo cierran localmente. La solicitud sigue visible como chip o píldora hasta que el host la limpie.
- **Errores sin color nuevo**: glifo relleno de advertencia en text-dim + sacudida y vaciado de las casillas + texto blanco con la causa + chip blanco 20 %. #FFB4AB queda fuera.
- **Verde #3DDC97** (del logo de Clue) solo para "en línea / listo / éxito". El punto de estado deja de usar el acento.
- Fondo con glow radial #1C3550 en todas (en GPUI se hornea como PNG).
- No se usan sombras negras. La profundidad sale del glow #E8F1FF y los degradados.

## Tokens nuevos propuestos
Ninguno. El verde #3DDC97 ya es de la marca (logo), solo cambia de rol.

## Spec de contenido compartido (las 3 lo cubren)
- PC: "PC-DE-PRUEBA", versión "2026.12.1-test", estado: conectado (verde) / sin conexión al host / versión distinta ("Esta app es más nueva que el host").
- Solicitud pendiente: "Un dispositivo quiere emparejarse. Ingresá el PIN que muestra la tablet." PIN de 4 dígitos (se puede pegar), "Nombre del dispositivo" = "Tablet", botón primario "Emparejar". Estados: escribiendo (2 dígitos), error "El PIN no coincide. Revisalo en la tablet." (pin_rejected), "No hay ninguna solicitud de emparejamiento." (no_pending_pairing), éxito "Listo, dispositivo emparejado.", ocupado.
- Sin solicitud: indicar "Esperando solicitud" y cómo empezar ("Abrí Clue en la tablet y elegí esta PC.").
- Dispositivos emparejados: "Tablet de Daniel" (chip "Conectado"), "Tele del living", "Notebook de la oficina con un nombre bastante largo" (prueba de truncado). Acciones: Renombrar (inline), Desemparejar, "Desemparejar todos" (con confirmación, nunca el botón primario).
- Vacío: "Ningún dispositivo emparejado."
- Nav futuro: Emparejar, Apps, Video, Display, Entrada, Audio, Avanzado, Logs, Mantenimiento (solo Emparejar activo, el resto visible).
- Selector "Estado de vista previa" fuera de la UI: Reposo · Solicitud · Error · Éxito · Sin conexión · Vacío.

## Spec por opción

### 1 — Consola
```
[logo] [Emparejar ●pill] [apps] [video] [display] [entrada] [audio] [⋯]      v2026.12.1 · ● En línea
┌──────────────┐  PC-DE-PRUEBA            (en solicitud aparece a la derecha:)
│ portada PC   │  [chip En línea]          ┌──────────────┐
│ glifo PC     │  2 dispositivos           │ portada      │ "Escribí el PIN…"
│ trazo+glow   │                           │ tablet + PIN │ [Nombre: Tablet]
└──────────────┘                           └──────────────┘ [Emparejar]
Emparejados: [card Tablet de Daniel ●] [card Tele del living] [card Notebook…]
                                              (Y) Opciones  (A) Emparejar
```
- Barra 72 px. Solo la píldora seleccionada tiene ícono + texto (blanco 12 %); las demás, ícono solo con tooltip. Estado de la PC a la derecha.
- Un solo elemento con trazo blanco 3 px + glow por vez: la PC en reposo, la tarjeta de la tablet en solicitud.
- Dispositivos: tarjetas chicas (card #1A2230, radio 14). Opciones: menú con Renombrar, Desemparejar y Desemparejar todos (con confirmación).
- Hints circulares abajo a la derecha como atajos de teclado (Esc / Enter).

### 2 — Momento
```
Reposo:                                   Solicitud (toda la ventana):
┌nav────┐ ┌──────────────────────────┐    ┌──────────────────────────────────┐
│ClueHost│ │ ● Esperando solicitud     │    │   (glow radial centrado)          │
│●Empar. │ │ "Abrí Clue en la tablet…" │    │   Escribí el PIN que muestra      │
│ Apps   │ │                           │    │   la tablet                       │
│ ...    │ │ Dispositivos (filas)      │    │   [ 3 ][ 3 ][ _ ][   ] gigantes   │
│        │ │                           │    │   Nombre: Tablet (fila editable)  │
└────────┘ └──────────────────────────┘    │   [Emparejar] [Ahora no]   (Esc)  │
pie: ● Conectado a PC-DE-PRUEBA · versión  │   ● PC-DE-PRUEBA · conectado      │
                                           └──────────────────────────────────┘
```
- El reposo es tranquilo: un estado grande "Esperando solicitud" con chip, y la lista de filas debajo.
- La solicitud toma la ventana. Casillas de ~96 px, radio 16, glow en la activa. Autoenvío al 4.º dígito si el nombre es válido. Error = sacudida y vaciado + glifo + texto. Éxito = check verde y vuelta al reposo.
- El estado cerrado por "Ahora no" queda como píldora pulsante "1 solicitud" en el nav para reabrir.

### 3 — Ajustes
```
┌ nav (radio 26) ┐ ┌ Emparejar ─────────────────────────────────────────┐
│ [logo] ClueHost │ │ ┌ barra de solicitud (aparece solo si hay) ──────┐ │
│ ● Emparejar     │ │ │ Escribí el PIN… [3][3][_][ ]  Nombre[Tablet] [Emparejar] │
│   Apps          │ │ └────────────────────────────────────────────────┘ │
│   Video         │ │ Estado         ● Esperando solicitud         (fila) │
│   ...           │ │ DISPOSITIVOS                                        │
│ ─────────────── │ │ [ícono] Tablet de Daniel   [Conectado]   [⋯]  (fila)│
│ ● PC-DE-PRUEBA  │ │ [ícono] Tele del living               [⋯]  (fila)   │
│   2026.12.1     │ │ Desemparejar todos                    (fila tenue)  │
└─────────────────┘ └────────────────────────────────────────────────────┘
```
- El estado de la PC sube al pie de la sidebar (sin footer global). La versión distinta aparece ahí como chip.
- Todo es fila de preferencia de 52–60 px, radio 14, blanco 8 %. Menú "⋯" con Renombrar y Desemparejar.
- La barra de solicitud entra con fundido y se colapsa al terminar. No hay modal ni trampa de foco.

## Ideas para después
- Toast nativo de Windows "Un dispositivo quiere emparejarse" con [Ingresar PIN].
- Mini-ventana junto a la bandeja (F) reusando las casillas de la opción elegida.
- Comando de proto para mandar el nombre del dispositivo solicitante y un rechazo real.
- Deshacer en 5 s al desemparejar en vez de confirmación.
