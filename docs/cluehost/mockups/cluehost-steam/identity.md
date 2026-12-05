# Identity: ClueHost native app (Graphite)

## Sources

- **Theme and code:** `ui/cluehost-app/src/theme.rs`, `widgets.rs`, `shell.rs`, `pairing/mod.rs`, `settings/mod.rs`.
- **Icons:** `assets/icons/*.svg`, all collected in `icons-source.txt`.
- **Captures** (scratchpad):
  - DroidDeck layout: `restyle-shots/layout-*.png`, `restyle-real/installed-layout2.png`.
  - Failed desktop attempt: `desktop-shots/*.png`.

The palette comes from DroidDeck's "Graphite" theme. The user likes this palette and this look. They do not like:

- the controller/TV *structure*, with giant controls;
- the generic gray admin-panel structure of the desktop attempt.

The user now wants a **Steam / Steam Big Picture** feel, used on a desktop with mouse and keyboard.

## Color (theme.rs names, as CSS variables)

| Variable | Value | Role |
|---|---|---|
| `--bg` | #0A0B0D | Window background |
| `--surface` | #121417 | Panels, rail, groups, status bar |
| `--surface-variant` | #1A1D22 | Fields, chips, menus, tab strip, toggle off track |
| `--line` | #262A31 | Group border, row dividers, section hairline |
| `--line2` | #343A43 | Field, chip and tab border |
| `--text` | #F2F4F7 | Text |
| `--text-dim` | #9AA3AF | Hints, labels, section titles |
| `--accent` | #1A9FFF | Selection, focus, primary buttons, toggle on |
| `--accent-2` | #1487DB | Pressed primary, gradient end |
| `--on-accent` | #03111F | Text on accent |
| `--good` | #4CD37F | Connected, ready |
| `--warning` | #FFB547 | Needs attention |
| `--error` | #FF8A80 | Offline and destructive only |

Derived values (CSS `rgba` of the tokens above):

| Name | Value |
|---|---|
| selected | accent 14 % |
| highlight | accent 10 % |
| tab-hover | accent 16 % |
| menu-border | accent 22 % |
| danger-line | error 45 % |
| hover | white 5 % |
| hover-strong | white 7 % |
| shadow | black 55 % |
| disabled | opacity 0.45 |

## Typography

| Use | Family |
|---|---|
| Display | "Segoe UI Variable Display" (fallback "Segoe UI") |
| Text | "Segoe UI Variable Text" (fallback "Segoe UI") |
| Mono | "Cascadia Mono" (fallback Consolas) |

These are system fonts on Windows 11. No webfont is loaded.

Sizes in the current build (DroidDeck-sized, too big for a desktop):

| Element | Size |
|---|---|
| Page title | 27 px bold |
| Hero title | about 44 px bold |
| Row label | 15 px semibold |
| Hint | 12.5 px |
| Section header | 12 px semibold, UPPERCASE, tracking about 1.5 px, TEXT_DIM, followed by a LINE hairline |

Desktop guidance for the new options:

| Element | Size |
|---|---|
| Body | 13–14 px |
| Labels | 14 px semibold |
| Page titles | 20–24 px |
| Hero / Steam-style headers | up to 32–40 px, only where it is the one focal element |

## Shape and depth

- **Radii:**

  | Element | Radius |
  |---|---|
  | Group or card | 14 px |
  | Row, menu, tab strip | 12 px |
  | Field, chip, button | 10 px |
  | Menu item | 8 px |
  | Rail item | 14 px |
  | Switch | fully round |

  Desktop options may use the smaller end (8–10 px) for compact controls.
- **Borders:** 1 px LINE (groups), 1 px LINE2 (fields). Focus is a 2 px ACCENT ring.
- **Shadows:** only under menus and popovers, a big soft black 55 %. Surfaces are flat graphite.
- **Glow:** one very subtle accent glow is allowed on the Pair hero element only.

## Components available

- **Buttons:**
  - primary: ACCENT fill, ON_ACCENT bold, icon + label;
  - secondary: SURFACE_VARIANT with a LINE2 border;
  - destructive: coral text and outline (filled coral only in the final confirm);
  - icon-only square buttons.
- **Value chip / select:** SURFACE_VARIANT, LINE2 border, ▾ caret.
- **Toggle:** track ACCENT when on, SURFACE_VARIANT when off; round knob.
- **Section header with hairline. Grouped card with divided rows** (label + hint on the left, control on the right).
- **Pill tabs:** outlined; the selected tab gets ACCENT border, navy fill and a 3 px underline bar.
- **Status chip:** dot + label ("Connected", "Ready").
- **Menus:** SURFACE_VARIANT, ACCENT-22 % border, 12 px radius, soft shadow, ✓ on the checked item.
- **Confirm popover:** coral 1.5 px border, Cancel / Action text buttons.
- **Rail:** icon-only, 14 px pill, ACCENT icon when selected.

## Iconography

Material Symbols filled set (Google), 24 px viewBox, single-path SVGs in `assets/icons/` (see `icons-source.txt`).

Names: add, apps, arrowdown, arrowup, build, check, close, cloudoff, delete, description, download, edit, esports,
expand, image, info, link, linkoff, maximize, minimize, monitor, more, power, refresh, restore, search, settings,
tablet, tune, warning.

The logo is a round white mark (`clue.png`). Use `fill="currentColor"`. Missing icons come from Material Symbols
(Iconify prefix `material-symbols`).

## Motion

- Easing: cubic-bezier(0.2, 0.8, 0.2, 1).
- Hover: 200–220 ms.
- Menu: opens in 180 ms (scale from 0.94), closes in 140 ms.
- Rise: 450 ms with a 60 ms stagger.
- The selection pill glides between items.

## Voice

English, short, plain:

- "Waiting for a request"
- "Open Clue on your tablet and pick this PC."
- "Unpair all"
- "Restart the host? Any stream will end."

No emojis.

## Do / Don't

**Do:**

- Flat graphite surfaces, with one blue signal color.
- Status in green, amber and coral only.
- Uppercase tracked section headers with a hairline.
- Big type only for the single focal element.
- Real desktop affordances: hover, right-click, keyboard shortcuts, sensible density.

**Don't:**

- New hues. Steam's own navy (#1b2838) and green "Play" are **not** in this identity. Get a Steam *feel* from
  structure, scale, imagery and gradients of the existing tokens (ACCENT → ACCENT_2, BG → SURFACE), not from Steam's
  colors.
- 52 px touch controls everywhere.
- Gray admin-panel tables with dead space.
- Emojis.

## Inconsistencies found

- `CONTROL_HEIGHT` is 44 px, and DroidDeck-era sizes are hardcoded in a few page files.
- The failed desktop attempt put page actions inside the caption-button area of the title bar.
