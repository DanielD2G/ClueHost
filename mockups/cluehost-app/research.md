# Reference research: ClueHost (shell + Pair)

Scope: STRUCTURE and INTERACTION only. The references' palettes and typefaces are ignored; the identity comes from `identity.md` (#0B0F14 background with a blue glow, pills, cover card with a white stroke, white pill primary button, circular hints at the bottom right).

## Honesty note on the method

Gallery sites (Dribbble, Behance, Mobbin) don't let the available tools see images (WebFetch returns text; the Dribbble collection only had thumbnails). So:
- What is marked **[verified]** comes from real text on the cited pages (docs, articles, support pages).
- What is marked **[knowledge]** is my knowledge of the product, not confirmed in this session. The user should open the links to see the images.
- I did not log in, download anything or fill in forms.

---

## References (11)

### 1. Sunshine (Moonlight host): PIN flow in the web UI
- URL: https://github.com/moonlight-stream/moonlight-docs/wiki/Setup-Guide (and https://github.com/LizardByte/Sunshine/pull/2042 for naming the client)
- Organization [verified]: the client (Moonlight) shows the PIN; the host gets a pairing notification that redirects to a "PIN" page in the web UI (PIN tab/button in the top bar). You type the PIN and, since a 2024 PR, a device name; without a name it stays "Unknown".
- Interaction: the PIN travels client → host. A two-field form (PIN + name), one button. It is exactly the ClueHost flow.
- States: with no request, the PIN page is still available all the same (there is no "waiting" state); on error, the docs only point to troubleshooting. That is the weak spot: it doesn't tell "nobody asked to pair" apart from "ready for PIN".
- What it solves in ClueHost: it confirms the mental model (notification on the host → PIN → name). What needs to improve over Sunshine: an explicit "waiting for request" state vs "incoming request from X".

### 2. GeForce Experience / GFE pairing dialog
- URL: https://github.com/moonlight-stream/moonlight-docs/wiki/Setup-Guide (GeForce Experience section)
- Organization [verified]: a modal dialog appears on the host asking for the PIN, and you accept; there is no permanent screen.
- Interaction: a modal moment that interrupts, resolves and goes away. If the dialog doesn't appear, the docs send you to troubleshooting (silent failure).
- What it solves: the "modal/takeover moment" pattern for when the host is in the tray. Negative lesson: the silent failure; ClueHost must be able to reopen the pending request from the tray/window.

### 3. Parsec (desktop app)
- URL: https://support.parsec.app/hc/en-us/articles/32381199341716-Parsec-App-for-Windows and https://support.parsec.app/hc/en-us/articles/32381587698196-Add-Remove-and-Manage-Friends
- Organization [verified]: left sidebar with Computers, Settings, Friends, Help, Log out. The Computers tab lists machines; your own has a "Share" button, the others "Connect". Friends: send/accept/decline requests, default permissions (new friends only with "Gamepad"), "Unfriend" from the friend's menu. A field to paste a link or peer ID at the bottom right (Linux).
- Interaction: a list with one primary action per row and destructive actions in a menu, not in view.
- States: the list has a Reload button; pending requests live in Friends with accept/decline.
- What it solves: the row pattern with a single visible action and "unpair" hidden in a "..." menu (today it is a loose button per row). Per-device permissions as a future column.

### 4. NVIDIA app (GeForce Experience replacement): sidebar + side overlay
- URL: https://www.tomshardware.com/pc-components/gpus/new-nvidia-app-unifies-geforce-experience-and-ancient-control-panel-currently-in-beta-but-for-how-long and https://www.nvidia.com/en-eu/geforce/news/nvidia-app-download-and-features/
- Organization [verified]: sidebar with home, drivers, graphics settings, Redeem, Settings; the overlay (Alt+Z) went from a full-screen menu to a narrow sidebar. Control Panel migrating into the app section by section.
- Interaction: Home as a status summary + technical sections behind it; the overlay doesn't cover everything.
- What it solves: ClueHost today has a nav with a single entry; this reference validates a "Home/Status" as the first tab and technical sections (Video, Display, Audio, Advanced) after it, and a compact/overlaid mode for the pairing moment.

### 5. Steam Big Picture / Steam Deck UI
- URL: https://www.pcgamer.com/at-long-last-the-steam-deck-ui-has-replaced-steams-big-picture-mode and https://gamingonlinux.com/2026/05/steam-beta-brings-big-picture-mode-tweaks-linux-improvements-and-steam-controller-fixes
- Organization [verified in headlines/summaries]: a main menu of sections (Store, Library, Downloads, Settings) with an overlaid quick access menu (notifications, friends, quick settings). May 2026 change: settings with an updated design; navigating to a settings page focuses the first setting, not the menu.
- Interaction [knowledge]: two-pane settings (list of categories on the left, preference rows on the right), button hints at the bottom, focus always visible.
- What it solves: the rule "when you open a section, focus lands on the first useful control" (for Pair: the first PIN box). And the categories + rows layout with radius 14 that is already in Clue's identity.

### 6. Playnite theme that imitates the Xbox Series X|S dashboard
- URL: https://www.windowscentral.com/gaming/xbox/series-x-s-playnite-dashboard-on-pc-handhelds
- Organization [only the headline verified; detail from knowledge]: vertical navigation bar, "recent" row, Guide overlay.
- Interaction [knowledge]: large focusable tiles in horizontal rows; a side "Guide" overlay for quick actions without losing context.
- What it solves: confirms that a console style is acceptable on Windows; source for the "hero tile + secondary row" pattern.

### 7. OrbisPro (PS4-style launcher for Windows)
- URL: https://github.com/svengdk/orbispro
- Organization [verified]: settings with Bluetooth pairing, Wi-Fi management and a status indicator.
- Interaction: a list of devices with status and action, in a console aesthetic (a look reference, archived repository).
- What it solves: an example that "paired devices" can live in a console settings screen, not as an admin table.

### 8. Apple HIG: Digit entry views (tvOS)
- URL: https://developer.apple.com/design/human-interface-guidelines/digit-entry-views.md
- Organization [verified]: a digit entry view for a 5-digit code on Apple TV; the code appears on the TV during pairing (Screen Mirroring) and is typed on the device. For AirPlay, a 4-digit PIN.
- Interaction [knowledge]: large boxes, one digit focused at a time, the number pad is the input; the view takes the whole screen (a dedicated moment), with a short title on top.
- States [knowledge]: error = the boxes shake and empty; success = the view closes.
- What it solves: the full-screen "pairing moment" with a giant PIN, and the error animation.

### 9. Homey: pincode view for pairing
- URL: https://apps.developer.homey.app/the-basics/devices/pairing/system-views/pincode
- Organization [verified]: title ("Enter pincode:"), optional hint below, a field of N boxes (4 by default, number pad). If correct, it moves on to the next view by itself.
- Interaction: no confirm button; validation happens when the last box is filled. The docs don't define error or lockout.
- What it solves: "auto-submit on completing 4 digits" (the Pair button stays for the name) and a reminder that the error and the retry have to be designed.

### 10. Screenly: pairing codes
- URL: https://www.screenly.io/docs/screens/reference/pairing-codes/
- Organization [verified]: the device shows an 8-character code, another person types it in the panel. It expires after 30 days; an alphabet without confusable characters (0/o, 1/l/i, m/n). Three listed rejection reasons: expired or misread, wrong workspace, no free license.
- Interaction: errors with a concrete cause and a suggested action ("restart and read the current code"), not "error".
- What it solves: actionable error messages in ClueHost ("Wrong or expired PIN: look at the PIN on the client again") and showing expiry.

### 11. Dribbble / SaaS Frame: code and device screens (galleries)
- URLs: https://dribbble.com/krisQT/collections/4922580-Pairing-Devices (shot "Connecting New Devices", Qubstudio, https://dribbble.com/shots/5906738-Connecting-New-Devices), https://dribbble.com/Supriya_224/tags/otp-screen, https://dribbble.com/mustafa_mahmoud/tags/otp, https://www.saasframe.io/examples/unkey-verification
- Organization [verified from listings; image not seen except Unkey]: the collection groups device connection screens (scanning, connecting, connected). Unkey: near-black background with a soft glow on top and six centered boxes.
- Interaction [verified Unkey]: a single centered focus, nothing else competes. Dribbble has a lot of "dribbble-ware": take the composition, not the data.
- What it solves: the "single element with a glow" composition for the PIN screen, which matches the identity's rule (one highlighted thing per screen).

---

## Cross-cutting patterns observed

1. The PIN is a moment, not a permanent form (GFE, Apple TV, Homey). Today ClueHost treats it as an always-visible form.
2. Explicit states: Sunshine fails to tell "idle" apart from "ready". Screenly shows errors with a cause.
3. Code entry: separate boxes, auto-advance, auto-submit on completion, pasting 4 digits (Apple, Homey, Unkey).
4. Device lists: one visible primary action per row and the destructive ones in a menu (Parsec); the bulk action ("Unpair all") separate and with confirmation.
5. Shell: sidebar with a Home/status first, technical sections after (NVIDIA, Parsec, Steam).
6. Focus and hints: when entering a section, focus lands on the first control; key hints at the bottom (Steam).

---

## Candidate structural directions (shell + Pair screen)

### A. "Console with a PC hero" (top bar)
- Refs: Clue Android (clue-now.png), Xbox/Playnite, OrbisPro, Steam Deck UI.
- Changes vs today: the sidebar is removed. A 72 px top bar with icons + pills (Home, Pair, Apps, Video, ... "More"). Home = a huge cover card with a gradient and white stroke that IS "this PC" (name TEST-PC, version, "Online" chip, number of devices) and below it a row of paired device cards. Circular hints at the bottom right.
- Problem it solves: an identity identical to Clue and the console feel; it replaces the admin panel look. Risk: 9 sections don't fit as pills in 1000 px (needs a "More" overflow).

### B. "Sidebar + status header + PIN takeover"
- Refs: NVIDIA app, Parsec, GFE (modal dialog).
- Changes: the sidebar stays but with pills (12 % white selection) and a fixed status header (PC, version, chip). Pair shows the device list as the main screen; when a request comes in, a 22 px radius panel/dialog with a 70 % scrim overlays with the PIN and the requesting device's name.
- Problem it solves: the key moment stops competing with the list; it scales well to 9 sections; it is the cheapest change to implement.

### C. "Two states: calm / full-screen pairing moment"
- Refs: Apple HIG digit entry, Unkey (one focus with a glow), Homey.
- Changes: the window has two modes. Rest: PC status and device list, almost empty, calm. With a request (or when pressing "Pair new"): it takes the whole window with a giant four-box PIN with a glow, the requesting device's name on top, auto-submit on completion, error and success animations, and exit with Esc. When the request arrives with the window in the tray, it opens directly in this mode.
- Problem it solves: the central question "what do I do now?" has a single visible answer. Risk: it hides the rest of the app while it lasts; it has to be cancelable.

### D. "Card dashboard"
- Refs: NVIDIA app Home, Parsec Computers, Xbox dashboard.
- Changes: Home is a grid of focusable cards (PC status, Pair with a "2 devices / 1 request" counter, Apps, Video, Display, Audio, Logs, Maintenance). Pressing one opens its screen with a Back button (circle with a "B" hint). No persistent nav.
- Problem it solves: discoverability of the future sections and an at-a-glance summary; the Pair card can pulse with a glow when there is a request. Cost: one more click to reach each setting; bad for mouse users who switch sections a lot.

### E. "Two-pane console settings"
- Refs: Steam Deck UI (categories + rows), Clue settings nav (radius 26), OrbisPro.
- Changes: on the left, a short list of categories with a selected pill; on the right, 52–60 px preference rows (radius 14, 8 % white). Pair stops being a form card and becomes rows: "Request PIN" (a row that expands into boxes), "Device name" (a row with a field), each paired device as a row with a "Connected" chip and a "..." menu. Focus on the first control on entering.
- Problem it solves: total consistency with the rest of the future settings (Video, Audio, Advanced will be the same kind of rows) and keyboard/controller navigation. Less dramatic at the PIN moment than A or C.

### F. "Tray first": pairing mini-window + full app
- Refs: GFE (dialog on the host), Steam quick access overlay, NVIDIA overlay (Alt+Z).
- Changes: two surfaces. A compact card (~420x300) anchored next to the tray that appears by itself when a request comes in, with the device name, the PIN and Pair / Decline; the large 1000x720 window is left for maintenance, with a status Home + sections.
- Problem it solves: the real case of the window hidden in the tray; the user doesn't have to open the whole app for a 4-digit PIN. Cost: two surfaces to maintain and test.

### Suggested combinations
- B + C (pill sidebar with a status header, and the pairing moment as a giant PIN takeover) covers 90 % of the problem with little risk.
- A is the most faithful to Clue but needs to solve the pill overflow.
- F is orthogonal and can be added to any of them.
