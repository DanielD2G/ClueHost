# Identity: Clue (Android client) → ClueHost native app

Sources: ClueClient `res/values/clue_theme.xml`, `clue_launcher.xml`, drawables (`launcher_pill`, `clue_button_primary`, `clue_dialog_bg`, `clue_field_bg`, `clue_pref_row`, `clue_settings_nav`, `launcher_bg_default`, `launcher_chip`, `launcher_pc_card`, `launcher_cover_shade`, `launcher_hint_circle`), `CoverCarousel.java` (glow/stroke/motion), screenshot of the launcher on the tablet (`ref/clue-now.png`), current app (`ref/current.png` = task-6 shot).

## Color
bg            = #0B0F14 — launcher background
bg-glow       = #1C3550 — radial gradient over the background, center (25 %, 30 %), radius 90 %, to transparent
surface       = #151C27 — bars, dialogs (dialog: #151C27 at 95 % + 1 px 16 % white border)
card          = #1A2230 — cards
card-grad     = #26405C → #111822 at 300° — PC cover
accent        = #7CC4FF — accent (primary button focus ring, focused field, active text)
glow          = #E8F1FF — soft glow around the focused/highlighted item
text          = #FFFFFF; text-dim = 70 % white (#B3FFFFFF)
row           = 8 % white (#14FFFFFF); divider = 12 % white (#1FFFFFFF)
chip          = 20 % white (#33FFFFFF)
pill-selected = 12 % white; pill-focused = 25 % white + 2 px 90 % white border
nav-selected (settings) = 14 % white (#24FFFFFF)
brand-green   = #3DDC97 — from the Clue logo; the only legitimate green → use for "online / OK"
icon-deep     = #1E2A52 — inner fill of the desktop icon
shade         = 80 % black → transparent (bottom shade of covers); 70–85 % black scrim
There is no error color in Clue. Minimal proposal if needed: derive from text/accent (see decision.md). T7 added #FFB4AB: it is NOT part of the identity.

## Typography
Android uses the system sans-serif-medium (rounded geometric on the tablet). On Windows/GPUI the equivalent is Segoe UI Variable (Display for titles, Text for body), weight 500–600 for titles and tabs.
Scale (sp→px): title 24, tabs 20, nav 18, buttons 17, body 15–16, chips 13.

## Shape & spacing
Radii: card 14, preference row 14, field 16, dialog 22, tab pill 24, settings nav 26, primary button 30 (full pill), chip 8, hint = circle.
Borders: divider 1 px 12 % white; field 1 px 20 % white (focused 2 px accent); focus 2 px 90 % white; highlighted cover: 3 px white stroke + 22 px glow.
Spacing: edge margin 48, gap between cards 16, top bar 72 tall, icons 28 (24 viewport).
Shadows: there are no drop shadows; depth is a light glow (#E8F1FF) and the background's radial gradient.

## Components (patterns)
- Console-style top bar: icons + pills with icon+text; selected = 12 % white background.
- Primary button: WHITE pill with dark text (#0B0F14), pressed 80 % white, disabled 40 % white, focus = 3 px accent ring.
- Secondary button: transparent/8 % white pill with white text.
- Field: radius 16, 8 % white + 20 % white border.
- Preference row: radius 14, 8 % white, 52–60 tall.
- Status chip: radius 8, 20 % white, text 13 ("Asleep", "Online").
- Large cover card with a gradient, white stroke and glow when focused.
- Button hints at the bottom right: white circle with a dark letter + label.
- Icons: filled, white, viewport 24, Material filled style.

## Do / Don't
Do: deep dark with a blue glow; whites with alpha instead of grays; pills; lots of air (48 margins); a single highlighted thing per screen with a glow.
Don't: invented opaque grays, black shadows, hard 1 px borders everywhere, accent as a large fill (it is for focus/status), emojis, thin line icons.
