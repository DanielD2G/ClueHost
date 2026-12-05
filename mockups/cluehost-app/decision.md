# Decision — ClueHost native app (shell + Pair)

## Critics' votes (top 3 from each)
- UX: F, B, A (hardened). C and E merge into others.
- Brand: C, A, F. B "timid". D asks for new art.
- Front-end: B, C, A. F fragile (a second window anchored to the tray = Win32 outside GPUI). Added a "docked request bar" (B-lite).

A shows up in all three. C in two. B and F in two each, but B is the closest to today and F costs a second surface.

## Chosen
1. **Console** (hardened A + "the device is the card"). A Clue-style top bar, the PC as a cover card. The request appears as a second cover card with the PIN on top. No sidebar.
2. **Moment** (C). A pill sidebar at rest, almost empty and calm. When the request arrives, the whole window becomes a giant PIN stage (no nav or footer, with a minimal status line). Auto-submit on the 4th digit.
3. **Settings** (E + the front-end's docked bar). Two panes like Clue's settings (nav radius 26, rows radius 14). The request is a bar docked above the list, no modal. It is the cheapest and the one that scales best to the 9 sections.

Diversity: they change the navigation (top bar / sidebar that disappears / fixed settings sidebar), the PIN moment (morphed card / window takeover / docked bar) and the grouping (cards / empty+stage / rows).

## Discarded
- **B**: contained in C (takeover) and in 3 (sidebar). On its own it is "today's, repainted".
- **D**: adds a click per section and asks for 8 illustrations.
- **F** (mini-window in the tray): UX put it first, but it costs a second window with Win32 plumbing. **For later**: a native Windows toast with an "Enter PIN" action that opens the window in the request state. Works with any of the 3.

## Facts that constrain all 3
- The host does **not** send the name of the device asking to pair (`pairing.pin_required` without data, `pairing.pending` is a bool). The headline is an action ("Type the PIN the tablet shows"), not a name. The user types the name (default "Tablet").
- There is no decline in the protocol. "Not now" or Esc only close locally. The request stays visible as a chip or pill until the host clears it.
- **Errors without a new color**: filled warning glyph in text-dim + shake and emptying of the boxes + white text with the cause + 20 % white chip. #FFB4AB stays out.
- **Green #3DDC97** (from the Clue logo) only for "online / ready / success". The status dot stops using the accent.
- Background with a #1C3550 radial glow in all of them (in GPUI it is baked as a PNG).
- No black shadows are used. Depth comes from the #E8F1FF glow and the gradients.

## Proposed new tokens
None. The green #3DDC97 is already part of the brand (logo), only its role changes.

## Shared content spec (all 3 cover it)
- PC: "TEST-PC", version "2026.12.1-test", status: connected (green) / no connection to the host / different version ("This app is newer than the host").
- Pending request: "A device wants to pair. Enter the PIN the tablet shows." 4-digit PIN (can be pasted), "Device name" = "Tablet", primary button "Pair". States: typing (2 digits), error "The PIN doesn't match. Check it on the tablet." (pin_rejected), "There is no pairing request." (no_pending_pairing), success "Done, device paired.", busy.
- No request: show "Waiting for request" and how to start ("Open Clue on the tablet and choose this PC.").
- Paired devices: "Daniel's tablet" ("Connected" chip), "Living room TV", "Office notebook with a rather long name" (truncation test). Actions: Rename (inline), Unpair, "Unpair all" (with confirmation, never the primary button).
- Empty: "No paired devices."
- Future nav: Pair, Apps, Video, Display, Input, Audio, Advanced, Logs, Maintenance (only Pair active, the rest visible).
- "Preview state" selector outside the UI: Idle · Request · Error · Success · Offline · Empty.

## Spec per option

### 1 — Console
```
[logo] [Pair ●pill] [apps] [video] [display] [input] [audio] [⋯]      v2026.12.1 · ● Online
┌──────────────┐  TEST-PC            (on request it appears on the right:)
│ PC cover     │  [Online chip]            ┌──────────────┐
│ PC glyph     │  2 devices                │ cover        │ "Type the PIN…"
│ stroke+glow  │                           │ tablet + PIN │ [Name: Tablet]
└──────────────┘                           └──────────────┘ [Pair]
Paired: [card Daniel's tablet ●] [card Living room TV] [card Office notebook…]
                                              (Y) Options  (A) Pair
```
- 72 px bar. Only the selected pill has icon + text (12 % white); the others, icon only with a tooltip. PC status on the right.
- A single element with a 3 px white stroke + glow at a time: the PC at rest, the tablet card on request.
- Devices: small cards (card #1A2230, radius 14). Options: menu with Rename, Unpair and Unpair all (with confirmation).
- Circular hints at the bottom right as keyboard shortcuts (Esc / Enter).

### 2 — Moment
```
Idle:                                     Request (whole window):
┌nav────┐ ┌──────────────────────────┐    ┌──────────────────────────────────┐
│ClueHost│ │ ● Waiting for request     │    │   (centered radial glow)          │
│●Pair   │ │ "Open Clue on the tablet…"│    │   Type the PIN the tablet         │
│ Apps   │ │                           │    │   shows                           │
│ ...    │ │ Devices (rows)            │    │   [ 3 ][ 3 ][ _ ][   ] giant      │
│        │ │                           │    │   Name: Tablet (editable row)     │
└────────┘ └──────────────────────────┘    │   [Pair] [Not now]         (Esc)  │
footer: ● Connected to TEST-PC · version │ ● TEST-PC · connected     │
                                           └──────────────────────────────────┘
```
- The idle state is calm: a large "Waiting for request" status with a chip, and the list of rows below.
- The request takes the window. ~96 px boxes, radius 16, glow on the active one. Auto-submit on the 4th digit if the name is valid. Error = shake and emptying + glyph + text. Success = green check and back to idle.
- The state closed with "Not now" stays as a pulsing "1 request" pill in the nav to reopen it.

### 3 — Settings
```
┌ nav (radius 26) ┐ ┌ Pair ──────────────────────────────────────────────┐
│ [logo] ClueHost │ │ ┌ request bar (appears only if there is one) ────┐ │
│ ● Pair          │ │ │ Type the PIN… [3][3][_][ ]  Name[Tablet] [Pair] │ │
│   Apps          │ │ └────────────────────────────────────────────────┘ │
│   Video         │ │ Status         ● Waiting for request         (row)  │
│   ...           │ │ DEVICES                                             │
│ ─────────────── │ │ [icon] Daniel's tablet   [Connected]   [⋯]  (row)   │
│ ● TEST-PC  │ │ [icon] Living room TV                 [⋯]  (row)    │
│   2026.12.1     │ │ Unpair all                            (dim row)     │
└─────────────────┘ └────────────────────────────────────────────────────┘
```
- The PC status moves up to the sidebar footer (no global footer). The different version appears there as a chip.
- Everything is a 52–60 px preference row, radius 14, 8 % white. "⋯" menu with Rename and Unpair.
- The request bar fades in and collapses when done. There is no modal or focus trap.

## Ideas for later
- Native Windows toast "A device wants to pair" with [Enter PIN].
- Mini-window next to the tray (F) reusing the boxes from the chosen option.
- Proto command to send the requesting device's name and a real decline.
- Undo within 5 s when unpairing instead of a confirmation.
