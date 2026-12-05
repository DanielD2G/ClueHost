# Decision: ClueHost desktop redesign with a Steam feel

## Debate summary

The three critics (product/UX, brand, front-end) independently picked the same set: **Library**, **Big Picture
Home** and **Friends column**. They also agreed on what to drop.

**Dropped:**
- **Settings window as the whole shell.** It is the gray admin panel the user already rejected, and it buries
  pairing. Its category-column pattern is still used *inside* Settings in every option.
- **Hero tabs.** It is too close to the current DroidDeck layout (big title plus pill tabs) and wastes vertical
  space on dense pages.

**Key points from the critics:**
- **UX critic.**
  - A hero must carry live state and the primary action, or it is decoration.
  - A pending request should auto-focus an inline PIN field.
  - Management actions (Rename, Unpair) must stay visible, never hover-only.
  - Shelves with 1–5 items look sparse.
- **Brand critic.**
  - A top UPPERCASE text nav with an accent underline is the quickest Steam signal.
  - An ACCENT→ACCENT_2 gradient button plays the role of Steam's green PLAY, so no new hue is needed.
  - Hover feedback is brightness, border and scale, never a lift shadow.
  - No blur or glass.
- **Engineer.**
  - Title-bar nav must not sit in the window drag area. Put it in a row under the caption strip, or opt it out of hit
    testing.
  - Fixed-size slots for growing capsules, so the layout doesn't jitter.
  - Hint labels only for shortcuts that really work.
  - Existing pieces map well: `render_hero` + `beacon`, `cover_art`, `chip`/`dot`/`badge`, `group_rows`,
    `confirm_popover`, `section_header`.
- **All three proposed the same missing element:** a **Steam-style bottom status strip** (like Steam's downloads
  strip). It shows host status, the active stream ("Tablet de Daniel · 1080p60 HEVC · 24 Mbps"), the pending-request
  count, and a "Pair a device" button. All options share it, so the shells differ but this live-state home is common.
  Big Picture Home merges it with its key-hint bar.

**Proposed new tokens:** none. Gradients use existing tokens only.

**For later:**
- A global **Ctrl+K command palette** to jump to any of the ~40 settings or run actions. The Library option shows it
  as a search entry in its top bar.
- Right-click menus are not in the current widgets. They are shown in the mockups as a desktop affordance, with
  "⋯" kept for discoverability.

## Shared content spec (every option covers all of it)

**Host:**
- Name: **PC-DE-PRUEBA**
- Version: **2026.12.1**
- Status: Connected, Ready
- Stream state: either "Not streaming", or "Streaming to Tablet de Daniel · 1920x1200 · 120 fps · HEVC Main10 ·
  40 Mbps"

**Pairing:**
- Idle state copy: "Waiting for a request" / "Open Clue on your tablet and pick this PC."
- **Pending request** state: device "Galaxy Tab S9", "wants to pair", and a 4-digit PIN entry ("Enter the PIN shown
  on the tablet") with buttons **Pair** and **Not now**.
- Offline state copy: "Not connected to the host" / "Check that the ClueHost service is running on this PC."

**Paired devices (3):**

| Device | Status |
|---|---|
| Tablet de Daniel | Connected / streaming |
| Tele del living | Paired, last seen yesterday |
| Notebook de la oficina con un nombre bastante largo | Paired, last seen 12 days ago |

- Per-device actions: Rename, Unpair (coral, with confirm).
- Global action: Unpair all (destructive, with confirm "Unpair all devices? They will need to pair again.").

**Apps (5):**

| App | Command | Notes |
|---|---|---|
| Desktop | — | System badge |
| Steam Big Picture | `steam://open/bigpicture` | |
| Cyberpunk 2077 | `"C:\Program Files (x86)\Steam\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe"` | |
| Hades | `C:\Games\Hades\x64\Hades.exe` | |
| Remote Input | — | System badge |

- Actions: Add app, Edit (name, command, working folder, cover), Delete.
- Covers: no real images. Use a tinted letter tile or icon on a token gradient.

**Settings:** the five categories Video, Display, Input, Audio, Advanced. Real fields are listed in
`settings-content.txt`. Show at least:
- the Video category in full (Codecs: HEVC support, AV1 support; Bitrate: Maximum bitrate);
- a Display or Input category with toggles and selects;
- search across categories (query "hdr" matches Display › HDR, Advanced › HDR requested by the client, Advanced ›
  HDR 10-bit workaround…).

Descriptions are real text, about 2 lines.

**Other sections:** Logs and Maintenance appear in the nav only. These mockups cover the shell, Pair and Settings.

**Keyboard:** Ctrl+1…5 switch sections, Ctrl+F search, F5 refresh, Esc back or close, Enter confirms.

**States to show:** a "Preview state" switcher, outside the product UI, with:
1. Idle
2. Pending request
3. Streaming
4. Offline

Plus page switching between **Pair** and **Settings** (both pages must be fully built). Clicking the nav switches
pages.

**Window:** the custom title bar (logo at the left, min/max/close glyphs at the right, 40 px tall), designed at
1440×900.

## Option 1: Library (Steam desktop client)

```
┌ title bar 40: ◉ ClueHost                                       – □ × ┐
├ top nav 48: PAIR  APPS  SETTINGS  LOGS  MAINTENANCE   [⌕ Search  Ctrl+K] ●┤
├─────────────────┬────────────────────────────────────────────────────┤
│ ⌕ filter        │ HERO 220 (BG→SURFACE gradient, faint accent glow)  │
│ THIS PC         │  THIS PC · READY        (eyebrow)                  │
│ ● PC-DE-PRUEBA  │  PC-DE-PRUEBA           (32-36 px bold)            │
│ PENDING (1)     │  Waiting for a request / subtitle                  │
│ ◆ Galaxy Tab S9 │ ┌toolbar: [▶ PAIR A DEVICE] (accent gradient 40px) │
│ PAIRED (3)      │ │ chips: Paired 3 · Not streaming     [⟳] [⋯]      │
│ ▢ Tablet de D.. │ ─ content: PAIRED DEVICES rows / activity          │
│ ▢ Tele del liv. │                                                    │
├─────────────────┴────────────────────────────────────────────────────┤
│ status strip 32: ● Connected · PC-DE-PRUEBA · 2026.12.1 | stream bar │
└──────────────────────────────────────────────────────────────────────┘
```

- **Nav:** UPPERCASE text nav, 13 px semibold, tracking 1.5 px. The active item is TEXT with a 2 px ACCENT
  underline. Inactive items are TEXT_DIM. It sits in a row under the caption strip.
- **Pair page = Steam Library master–detail.**
  - The left list is 280 px with groups THIS PC / PENDING / PAIRED, 40 px rows (dot or icon tile, name, last
    seen).
  - Selecting "This PC" shows the host hero. Selecting a device shows a device hero with inline Rename, Unpair
    (coral outline), last seen and the stream info.
  - A pending request auto-selects and shows a PIN field inline in the hero, with [Pair] and [Not now].
  - Right-click on a row opens a context menu.
- **Settings page.**
  - The left column (same 280 px slot) holds the categories, with a search box on top.
  - The right side has a small hero strip (eyebrow "SETTINGS", category title at 28 px), then grouped rows with
    the label and 2-line description on the left and the control on the right.
  - Search results are grouped by category.
- **The one idea:** Pair reads like a game page in Steam. The host or device is the "game", and "Pair a device" is
  the PLAY button.

## Option 2: Big Picture Home

```
┌ title bar 40 ─────────────────────────────────────────────── – □ × ┐
├ top bar 52: [≡] ◉  Home  Settings        [⌕ Ctrl+F]   ● PC-DE-PRUEBA ┤
├──────────────────────────────────────────────────────────────────────┤
│ HERO capsule (full width, 240): eyebrow · big title · subtitle ·     │
│   primary action; inline PIN when pending; stream stats when live    │
│ PAIRED DEVICES ─────────────────────────────── See all               │
│ [capsule 200×128] [capsule] [capsule] [+ Pair a device]              │
│ YOUR APPS ────────────────────────────────────── See all             │
│ [cover 3:4 ~150w] [cover] [cover] [cover] [cover]                    │
├──────────────────────────────────────────────────────────────────────┤
│ hint bar 36: ● Connected · Not streaming    Ctrl+F Search  F5 Refresh│
│                                              Esc Back  Enter Select  │
└──────────────────────────────────────────────────────────────────────┘
```

- **Menu:** a left drawer opens from ≡. It holds Home, Apps, Settings, Logs, Maintenance and Restart host. It
  slides over the content at 280 px, with a 180 ms ease.
- **Home** is the Pair page and status-first. Capsules have a fixed slot. On hover or focus they scale to 1.03 with a
  2 px ACCENT ring, and **Rename / Unpair icon buttons always show on the focused capsule**. Arrow keys move focus.
- **Settings:** a category column on the left, with large focus rows on the right in Big Picture style. Rows are
  48 px, the focused row gets the ACCENT-10 % fill and a left accent bar, and the value is shown on the right with ‹ ›
  steppers for selects. Desktop sized: 14 px labels.
- **Hint bar:** keycaps (SURFACE_VARIANT, Cascadia Mono 11 px) for real shortcuts only. Its left side holds the
  status strip.
- **The one idea:** the console drama the user liked, with hover as focus and visible keyboard hints, at desktop
  density.

## Option 3: Friends column

```
┌ title bar 40 ────────────────────────────────────────────── – □ × ┐
├──────────┬─────────────────────────────────────┬───────────────────┤
│ nav 200  │ page header 56: title + actions      │ DEVICES 300       │
│ ◉ClueHost│                                     │ ◉ PC-DE-PRUEBA    │
│ Pair     │ Pair page = host overview:           │   ● Ready         │
│ Apps     │  status card (beacon, title, sub)    │ PENDING (1) ▾     │
│ Settings │  "How to pair" 3 steps               │  Galaxy Tab S9    │
│ Logs     │  Network / host info rows            │  [PIN ____][Pair] │
│ Maint.   │                                     │ STREAMING NOW     │
│          │ Settings page = category pills +     │  Tablet de Daniel │
│          │  rows, search                        │ PAIRED (2) ▾      │
│          │                                     │  Tele del living  │
│          │                                     │ [+ Pair a device] │
├──────────┴─────────────────────────────────────┴───────────────────┤
│ status strip 28                                                      │
└──────────────────────────────────────────────────────────────────────┘
```

- **Left nav:** icon + label, 36 px items, ACCENT-14 % pill.
- **Right column = Steam Friends list.** It shows the host status header, then groups with uppercase hairline
  headers and counts: PENDING (amber), STREAMING NOW (green), PAIRED. A pending request has the PIN inline right in
  the column. Rows open a right-click or "⋯" menu (Rename, Unpair). "Pair a device" is pinned at the bottom. The
  column collapses to a "3 devices" pill under 1100 px.
- **Pair page** (center): the host overview, with a status card, the 3 steps of how to pair, and host and network
  info. It doesn't duplicate the device list.
- **Settings** (center): compact pill category tabs (32 px), search, and rows in two columns: a 220 px label column
  plus the control.
- **The one idea:** live device state is always visible from every page, the way Steam's friends list is.
