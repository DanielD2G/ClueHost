# Structural research: Steam and Steam Big Picture for a desktop host app

## Method

I ran web searches and combined them with direct knowledge of the current Steam desktop client (the 2023+ redesign)
and of Big Picture mode (the Steam Deck UI on desktop). I did not open the Dribbble shots in a browser this run. The
structures below are well documented, publicly visible patterns.

Only structure and interaction are mined here. Steam's colors (navy #1b2838, green Play) are **out of scope**. The
palette stays Graphite.

## References

### 1. Steam desktop client: Library

Source: the official client; coverage at https://www.nme.com/news/steam-ui-gets-a-visual-overhaul-and-is-available-in-new-beta-3007283

- **Structure:**
  - A top-level text nav in UPPERCASE across the top (STORE · LIBRARY · COMMUNITY · profile).
  - Under it, the Library: a narrow left list of games (search + filter on top, grouped "Recent", "All"), and a big
    right detail pane.
  - The detail pane leads with a **full-width hero banner** (game art fading into the background). Below it: a toolbar
    row with a big primary **PLAY** button on the left, stat chips ("Last played", "Play time"), and icon buttons
    (gear, info, star) on the right.
  - Below the toolbar, a content feed (activity, achievements, friends).
- **Interaction:** select in the list → the detail pane updates. Right-click a game for a context menu (Play,
  Properties, Manage). Hover shows a tooltip card. Keyboard: arrows in the list, Enter plays.
- **States:** an empty library shows a large illustration and a button to the store. A game that is not installed
  shows INSTALL instead of PLAY. Updating shows a progress bar in the toolbar.
- **Solves for us:** a natural master–detail for Pair (the device list is the "library") and Apps (the app list with
  a cover hero), plus one obvious primary action per screen.

### 2. Steam desktop client: Library Home

Same client.

- **Structure:**
  - Horizontal **shelves** of capsule art ("Recent games" with big capsules, "What's new" cards).
  - Each shelf has an uppercase title and "See all" on the right.
  - The shelves scroll horizontally with arrow buttons on hover.
- **Interaction:** hover lifts a capsule and reveals a Play button. Click opens the detail.
- **Solves for us:** the Apps grid as a shelf, and Pair as "Recent devices" capsules.

### 3. Steam Big Picture: Home and main menu

Sources: https://www.pcgamer.com/at-long-last-the-steam-deck-ui-has-replaced-steams-big-picture-mode and
https://liliputing.com/steams-new-big-picture-mode-is-basically-the-steam-deck-ui-for-desktop-computers/

- **Structure:**
  - A slim top bar (search, notifications, clock).
  - The home screen is one large "Recent" shelf with a hero capsule (the focused item is bigger), a big title, and
    tabs below (What's New / Friends / Recommended).
  - The main menu is a left drawer (Home, Library, Store, Downloads, Settings, Power) that slides over the content.
  - A persistent **bottom hint bar** shows button prompts on the right ("A Select", "B Back", "≡ Options").
- **Interaction:**
  - The focused element grows and gets a bright outline; focus moves with arrows.
  - The drawer opens with the Steam button.
  - Everything is reachable by keyboard.
- **States:** focus is always visible. Loading shows a centered spinner over a dim background.
- **Solves for us:** the "TV" drama and focus feedback the user liked about DroidDeck, made mouse-friendly: hover
  equals focus, and the hint bar shows keyboard shortcuts instead of gamepad glyphs.

### 4. Steam Settings (desktop window and Big Picture)

Source: https://help.steampowered.com/faqs/view/3725-76D3-3F31-FB63, plus the client itself.

- **Structure:** a left category column (Account, Friends & Chat, Family, Security, Notifications, Interface,
  Library, Downloads, Storage, In Game, Controller, Audio/Voice…) with a scrolling right panel.
- **Rows:** a label on the left, the control on the right (toggle or dropdown), the description in dim text under
  the label, and thin dividers. Section titles are plain uppercase.
- **Interaction:** click a category to scroll or switch. A search box at the top of the category column. Changes
  apply immediately; a few show a "restart required" note.
- **Solves for us:** dense, scannable settings with many categories. Our five settings tabs map directly onto it.

### 5. Steam Friends list window

Behance concept: https://www.behance.com/gallery/18931105/Steam-Redesign-Concept puts it front and center.

- **Structure:** a persistent right-side panel with your status on top, then grouped people ("In game",
  "Online", "Offline") with avatars and status dots.
- **Interaction:** right-click a person for a menu. Double-click opens chat.
- **Solves for us:** an always-visible "who's connected" column of paired devices and pending requests, while the
  main area shows Settings or Apps.

### 6. Steam Redesign concepts (Dribbble)

- https://dribbble.com/shots/24375038-Steam-Redesign-Pt-1: unifies the Deck, desktop and mobile design languages.
- https://dribbble.com/shots/19332605-Steam-Redesign

Recurring ideas in both:

- an icon sidebar on the left plus a wide hero;
- glass and blur over art;
- large section titles with small uppercase eyebrows;
- pill tabs.

Glass and blur over art can't be done in gpui. A gradient of the existing tokens over cover art does the same job.

## Candidate structural directions

1. **"Library"** (refs 1 and 4)
   - Top uppercase text nav (PAIR · APPS · SETTINGS · LOGS · MAINTENANCE) in the custom title bar, Steam-desktop
     style.
   - Each page is master–detail:
     - Pair: device list on the left; on the right, a hero for the selected device or for the host status, with a big
       primary action.
     - Apps: app list on the left; on the right, a cover-art hero with LAUNCH-style emphasis, plus properties.
     - Settings: a Steam settings category column.
   - Fixes: the generic look (a hero per detail), touch sizes (a compact list), and dead space (detail fills the
     width).
2. **"Big Picture Home"** (refs 2 and 3)
   - A home-first shell. A slim top bar holds the logo, section tabs, search and the status dot.
   - The Pair home is a big status hero, a "Paired devices" shelf of capsules (the focused one grows), and a
     "Your apps" shelf of covers.
   - Settings stays a category column plus rows.
   - A bottom hint bar shows keyboard hints (Ctrl+F Search, Esc Back, F5 Refresh) and the connection status.
   - Fixes: it keeps the console drama the user liked while adding mouse and keyboard desktop affordances.
3. **"Settings window"** (ref 4)
   - The whole app is one Steam-style settings window. A left column lists every destination as categories grouped
     under uppercase headers:
     - HOST: Status / Pairing, Devices
     - STREAMING: Video, Display, Input, Audio
     - APPS: Applications
     - SYSTEM: Advanced, Logs, Maintenance
   - The right panel is dense rows.
   - Fixes: one consistent mental model, and very desktop. Risk: it looks like the generic admin panel again unless
     the Pair panel has a strong hero.
4. **"Friends column"** (refs 5 and 1)
   - A left icon or text nav, the main page area, and a persistent right column for devices and requests (status on
     top, then "Streaming now", "Paired", "Pending" with right-click menus).
   - Fixes: the connection state is always visible. Pairing requests get a home that isn't a modal scene.
5. **"Hero tabs"** (refs 3 and 6)
   - Each section opens with a big hero band (art and gradient, a large title, an uppercase eyebrow, a primary
     action) and pill tabs under the hero for sub-pages (Settings: Video/Display/…; Pair: Devices/Requests).
   - Content goes in cards below.
   - Fixes: strong identity per page. Risk: wasted vertical space on a desktop.
