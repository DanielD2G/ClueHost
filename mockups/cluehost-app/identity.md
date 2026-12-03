# Identity: Clue (cliente Android) → ClueHost app nativa

Sources: ClueClient `res/values/clue_theme.xml`, `clue_launcher.xml`, drawables (`launcher_pill`, `clue_button_primary`, `clue_dialog_bg`, `clue_field_bg`, `clue_pref_row`, `clue_settings_nav`, `launcher_bg_default`, `launcher_chip`, `launcher_pc_card`, `launcher_cover_shade`, `launcher_hint_circle`), `CoverCarousel.java` (glow/stroke/motion), captura del launcher en la tablet (`ref/clue-now.png`), app actual (`ref/current.png` = task-6 shot).

## Color
bg            = #0B0F14 — fondo del launcher
bg-glow       = #1C3550 — gradiente radial sobre el fondo, centro (25 %, 30 %), radio 90 %, a transparente
surface       = #151C27 — barras, diálogos (diálogo: #151C27 al 95 % + borde 1 px blanco 16 %)
card          = #1A2230 — tarjetas
card-grad     = #26405C → #111822 a 300° — portada de PC
accent        = #7CC4FF — acento (anillo de foco del botón primario, campo enfocado, texto activo)
glow          = #E8F1FF — brillo suave alrededor del ítem enfocado/destacado
text          = #FFFFFF; text-dim = blanco 70 % (#B3FFFFFF)
row           = blanco 8 % (#14FFFFFF); divider = blanco 12 % (#1FFFFFFF)
chip          = blanco 20 % (#33FFFFFF)
pill-selected = blanco 12 %; pill-focused = blanco 25 % + borde 2 px blanco 90 %
nav-selected (settings) = blanco 14 % (#24FFFFFF)
brand-green   = #3DDC97 — del logo de Clue; único verde legítimo → usar para "en línea / OK"
icon-deep     = #1E2A52 — relleno interno del ícono de escritorio
shade         = negro 80 % → transparente (sombra inferior de portadas); scrim negro 70–85 %
No hay color de error en Clue. Propuesta mínima si hace falta: derivar de texto/acento (ver decision.md). T7 metió #FFB4AB: NO es de la identidad.

## Typography
Android usa sans-serif-medium del sistema (geométrica redondeada en la tablet). En Windows/GPUI el equivalente es Segoe UI Variable (Display para títulos, Text para cuerpo), peso 500–600 para títulos y pestañas.
Escala (sp→px): título 24, pestañas 20, nav 18, botones 17, cuerpo 15–16, chips 13.

## Shape & spacing
Radios: tarjeta 14, fila de preferencia 14, campo 16, diálogo 22, píldora de pestaña 24, nav de settings 26, botón primario 30 (píldora completa), chip 8, hint = círculo.
Bordes: divisor 1 px blanco 12 %; campo 1 px blanco 20 % (enfocado 2 px acento); foco 2 px blanco 90 %; portada destacada: trazo blanco 3 px + glow 22 px.
Espaciado: margen de borde 48, gap entre tarjetas 16, barra superior 72 alto, íconos 28 (24 viewport).
Sombras: no hay drop shadows; la profundidad es glow claro (#E8F1FF) y gradiente radial del fondo.

## Components (patrones)
- Barra superior tipo consola: íconos + píldoras con ícono+texto; seleccionada = fondo blanco 12 %.
- Botón primario: píldora BLANCA con texto oscuro (#0B0F14), presionado blanco 80 %, deshabilitado blanco 40 %, foco = anillo acento 3 px.
- Botón secundario: píldora transparente/blanco 8 % con texto blanco.
- Campo: radio 16, blanco 8 % + borde blanco 20 %.
- Fila de preferencia: radio 14, blanco 8 %, 52–60 alto.
- Chip de estado: radio 8, blanco 20 %, texto 13 ("Asleep", "Online").
- Tarjeta-portada grande con gradiente, trazo blanco y glow al estar enfocada.
- Hints de botón abajo a la derecha: círculo blanco con letra oscura + etiqueta.
- Íconos: rellenos (filled), blancos, viewport 24, estilo Material filled.

## Do / Don't
Do: oscuro profundo con glow azul; blancos con alfa en vez de grises; píldoras; mucho aire (márgenes 48); una sola cosa destacada por pantalla con glow.
Don't: grises opacos inventados, sombras negras, bordes duros de 1 px por todos lados, acento como relleno grande (es para foco/estado), emojis, íconos de línea fina.
