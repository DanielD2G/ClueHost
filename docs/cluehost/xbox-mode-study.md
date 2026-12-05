# Study: turning on Windows "Xbox mode" from ClueHost

Date: 2026-12-04 · Branch: `feat/xbox-mode-study-129542` (based on `origin/master` `0f226c53d`) · Status: **feasibility study; the first implementation is in [§11](#11-implementation) and its test with a real stream in [§11.1](#111-test-with-a-stream-2026-12-04)**. The research was read-only; afterwards, with Daniel's approval, test T1 was run (entering and exiting the mode twice, [§8](#8-live-test)).

Names: Microsoft launched it in 2025 as "Xbox full screen experience" (FSE) and renamed it "Xbox mode" on 2026-04-30. Internally, Windows still calls it `GamingFullScreenExperience` and `GamingPosture`. In this document "Xbox mode" and "FSE" mean the same thing.

How to read the evidence tags:

- **[LOCAL]** I read it on this PC on 2026-12-04, read-only (registry, packages, strings inside binaries, query calls).
- **[MS]** Microsoft says so (Learn, support, blogs, or an SDK header).
- **[COMMUNITY]** reverse engineering or third-party code.
- **[TESTED]** I saw it in the live test of 2026-12-04 ([§8](#8-live-test)).
- **[UNTESTED]** my own inference; needs the pending tests in [§8.3](#83-pending-tests).

## Verdict in 30 seconds

- **It is possible, with no tricks.** Windows ships a Win32 API to enter and exit the mode: `SetGamingFullScreenExperience(TRUE/FALSE)`, declared in the SDK's public header `gamingexperience.h`. No need to simulate Win+F11, touch the registry, or use feature flags.
- **On this PC the mode is already available out of the box.** Windows 11 26H2 (build 26300.9974) ships it natively. The API queries return: supported = yes, active = no, can be changed = yes.
- **It is the same call the Xbox app and Game Bar use** for their enter and exit button: both installed binaries import that function **[LOCAL]**.
- **Tested live on this PC:** the call enters in under 0.1 s and exits in about 0.2 s, returns success, shows no dialog, and works the same from a non-elevated process. Explorer keeps running; the other windows are hidden, not closed ([§8.1](#81-t1-result)).
- **Exiting does not leave the desktop as it was:** Windows minimizes every window that was open and leaves the Xbox app open. The helper executable has to remember the windows and restore them ([§8.2](#82-side-effects-of-exiting)).
- **Still to test with a stream:** that the mode shows on the virtual display at the tablet's resolution, that it works when launched by the host, and the controller. Needs the tablet ([§8.3](#83-pending-tests)).
- **It fits without touching the C++ host for the MVP:** one more app in `apps.json` whose prep command enters the mode and whose undo command exits it. All that is needed is a small Rust executable that makes the call.
- **Difficulty: low.** MVP in 1 to 2 days; polished version (option in the app, detection, recovery after a hang) in 4 to 6 days.
- **Right expectation:** on a desktop PC, Xbox mode is an interface change, not a performance one. The memory savings Microsoft advertises apply to handhelds that boot straight into the mode.

---

## 1. State on this PC

### 1.1 Versions [LOCAL]

| What | Value |
|---|---|
| Windows | Windows 11 Pro, version **26H2**, build **26300.9974** |
| Channel | Not enrolled in Insider (`HKLM\SOFTWARE\Microsoft\WindowsSelfHost\Applicability` empty) |
| Xbox app (`Microsoft.GamingApp`) | 2612.1001.25.0 |
| Gaming Services | 39.119.25001.0 |
| Game Bar (`Microsoft.XboxGamingOverlay`) | 7.326.11042.0 |
| `gamemode.dll` (implements the API) | 10.0.26100.9818 |
| Machine | ASUS desktop (chassis type 3), NVIDIA GeForce RTX 5080 |
| Installed Windows SDK | 10.0.26100.0, includes `gamingexperience.h` |

Build 26300 **is not an Insider build**: it is version 26H2. It was in the Dev/Experimental channel from January to July 2026 and moved to Release Preview on 2026-08-27 ([Flight Hub](https://learn.microsoft.com/en-us/windows-insider/flight-hub/), updated 2026-11-20) **[MS]**. The press puts general availability between 2026-09-29 and 2026-10-21.

### 1.2 Does the mode show up? [LOCAL]

| Signal | Result |
|---|---|
| `IsGamingFullScreenExperienceSupported()` | **1** (supported) |
| `IsGamingFullScreenExperienceActive()` | **0** (not active right now) |
| `CanSetGamingFullScreenExperience()` | **1** (can be changed) |
| Settings page | Exists: `SettingsPageGamingPosture`, identifier `gaming-fullscreen` |
| `HKCU\…\GamingConfiguration\ShowOnDesktopSwitcher` | `1`. Judging by the name, it is "Show Xbox mode in Task View" (inference) |
| `HKCU\…\GamingConfiguration\SystemDialogResults` | `EnterGamingPostureConfirmation_NoReboot = 1`, `ExitGamingPostureConfirmation_Minimal = 1` |
| `GamingHomeApp`, `StartupToGamingHome` | Do not exist (they belong to the handheld edition) |
| `DeviceForm` in `HKLM\…\Windows NT\CurrentVersion\OEM` | Does not exist: Windows does not treat this PC as a handheld |
| Forced flags (58989070, 59765208, 52580392, 50902630) | None: the mode arrived through the official route |
| `DisableGamingFullScreenExperience` policy | Not configured |

I ran the three queries from PowerShell, as your user, in your session (session 1), elevated. They are argument-less functions that only read state.

**I did not open** Settings, Task View or Game Bar to see it with my own eyes, and I did not try Win+F11. So "it shows up in Settings → Gaming" is a conclusion drawn from the API and the registry, not a screenshot. What I did see, in the test, is the mode working and the Xbox app's "Exit XBOX mode" button.

The two `SystemDialogResults` values suggest that **you have already entered and exited the mode by hand at some point** and answered the confirmation dialogs. This is an inference. It matters because no dialog appeared in the test: on a PC where nobody has answered them yet, the first entry might show one.

### 1.3 Does Microsoft enable it on desktop PCs?

Yes, officially **[MS]**:

- **2025-10-20:** ships for handhelds (support article [KB5070297](https://support.microsoft.com/en-us/topic/windows-gaming-full-screen-experience-67fb8d12-5467-4a95-8adf-0a10789576ab)).
- **2025-11-21:** preview for laptops, desktops and tablets in Insider build 26220.7271 ([Windows Insider Blog](https://blogs.windows.com/windows-insider/2025/11/21/full-screen-experience-expands-to-more-windows-11-pc-form-factors-for-windows-insiders/)).
- **2026-04-30:** renamed "Xbox mode", and the stable rollout begins on Windows 11 24H2 and 25H2 ([Xbox Wire](https://news.xbox.com/en-us/2026/04/30/xbox-mode-pc-windows-11/)).
- **26H2 (build 26300):** ships natively across the whole line.

Microsoft publishes two requirements: Windows 11 24H2 or later, and being in a "supported market". It does not publish the list of markets, nor minimum Xbox app versions, nor does it require a particular controller or GPU. The rollout is gradual: the latest change to the mode (KB5132057, 2026-11-13) is still under "Gradual rollout".

Consequence for ClueHost: **you cannot assume the mode exists based on the build number**. The API has to be asked on each PC.

### 1.4 Desktop edition versus handheld edition [MS]

| | Desktop (this PC) | Handheld |
|---|---|---|
| Options in Settings | "Enable Xbox mode", "Show Xbox mode in Task View" | "Choose home app", "Enter Xbox mode on startup" |
| Home app | The Xbox app, fixed | Selectable (Xbox, Armoury Crate, etc.) |
| Boot straight into the mode | No | Yes |
| Deferred startup apps, limited background processes | Not documented | Yes, when booting into the mode |

---

## 2. How it is actually turned on

### 2.1 What Windows does on entering

- **It is a shell "posture", not a different shell.** The controller lives in `twinui.pcshell.dll`, an Explorer module (`pcshell\twinui\gamingposture\lib\gamingposturecontroller.cpp`, internal class `Windows.Internal.GamingExperiences.Posture.GamingPostureController`) **[LOCAL]**.
- **Explorer keeps running [TESTED].** The same `explorer.exe` process (same PID) before, during and after. The taskbar and desktop are hidden (`DWMWA_CLOAKED = 1`) and so are the other windows (`DWMWA_CLOAKED = 2`): they are neither closed nor minimized on entering. The claim that it "replaces Explorer" is repeated by the press without evidence.
- **New processes start [TESTED]:** `XboxPcApp`, `GameBar`, `GameBarFTServer` and `XboxGameBarWidgets`.
- **It launches the home app full screen.** The default AUMID is written inside the binary: `Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App` **[LOCAL]**.
- **It notifies Game Bar** with `ms-gamebar://launch/?gamingFullScreen=shellReady` **[LOCAL]**. This is an internal shell notification, not a way to enter.
- **It changes the window rules [MS]:** the taskbar is hidden, only one window is visible at a time, apps go full screen when they can, those that cannot sit on a black background, and minimize and maximize do nothing.
- **It changes the controller's Guide button [MS]:** Windows takes it exclusively. A short press opens Game Bar, a long press opens Task View.
- **Startup apps:** `HKCU\…\GamingConfiguration\Startup` exists (empty here) **[LOCAL]**. The "start when exiting to the desktop" option is only documented for handhelds that boot into the mode **[MS]**. On a desktop you enter with the session already signed in, so startup apps have already run.

### 2.2 The API (the recommended route)

`C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\um\gamingexperience.h`, contract `api-ms-win-gaming-experience-l1-1-*`, implemented in `System32\gamemode.dll` **[LOCAL]**:

```c
BOOL    IsGamingFullScreenExperienceSupported();
BOOL    IsGamingFullScreenExperienceActive();
BOOL    CanSetGamingFullScreenExperience();
HRESULT SetGamingFullScreenExperience(_In_ BOOL active);
HRESULT RegisterGamingFullScreenExperienceChangeNotification(routine, context, &registration);
VOID    UnregisterGamingFullScreenExperienceChangeNotification(registration);
```

What is backed by whom:

| Part | Backing |
|---|---|
| The six functions exist and have this signature | **[MS]** SDK header and [win32metadata PR #2354](https://github.com/microsoft/win32metadata/pull/2354) (2026-10-05) |
| `IsGamingFullScreenExperienceActive` and the two notification functions | **[MS]** explained in [GDK: Game launchers and handhelds](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/handheld/handheld-launchers?view=gdk-2510) |
| What exactly `Set…` does, what it returns, who can call it | **Undocumented.** Microsoft declares it but does not describe it |
| Game Bar uses it for its button | **[LOCAL]** `GameBar.exe` contains `ToggleFullScreenExperience: HRESULT: 0x%X, FSE %i -> %i` and imports `SetGamingFullScreenExperience` |
| The Xbox app uses it | **[LOCAL]** `XboxPcAppCE.exe` has `WindowsFullScreenExperienceController` and loads all six functions |
| A plain exe, unpackaged and unprivileged, can call it | **[TESTED]** from non-elevated PowerShell it returned `S_OK`. **[COMMUNITY]** [DockSense](https://github.com/rozx/DockSense) and [AnyFSE](https://github.com/ashpynov/AnyFSE) do the same |

Known behaviors of `SetGamingFullScreenExperience(TRUE)` **[COMMUNITY]**:

- **It can show a confirmation dialog and block** until the user answers. If they choose "stay on the desktop" it returns `0x80004004` (`E_ABORT`).
- **The answer is saved** in `HKCU\…\GamingConfiguration\SystemDialogResults`. The value names change between builds: AnyFSE uses `EnterGamingPostureConfirmation`; this PC has `EnterGamingPostureConfirmation_NoReboot`.
- **On handhelds that boot into the mode** it can return `ERROR_FAIL_NOACTION_REBOOT` ("applies on restart"). Does not apply to a desktop.

### 2.3 Every route I looked at

| Route | Does it enter the mode? | Backing |
|---|---|---|
| `SetGamingFullScreenExperience(TRUE)` | **Yes** | Header **[MS]**, semantics **[COMMUNITY]** and **[LOCAL]** |
| Win+F11 | Yes, but it **toggles**: you need to know the state first | **[MS]** |
| Task View (Win+Tab) → "Xbox mode" | Yes, UI only | **[MS]** |
| Game Bar → Settings → button | Yes, UI only | **[MS]** |
| Button in the Xbox app | Yes, UI only | Press |
| Long press of the Xbox button | Opens Task View, you enter from there | **[MS]** |
| `ms-settings:gaming-fullscreen` | No, it only opens the Settings page | **[COMMUNITY]** and **[LOCAL]** |
| `ms-gamebar:`, `ms-gamingoverlay:` | No. Microsoft: "Game Bar currently doesn't support URI activation" | **[MS]** |
| `xbox:`, `msxbox:`, `msgamingapp:`, `msgamepass:`, `msgamelaunch:` | I found none that enters. Only `msxbox://game/?productId=…` is documented | **[LOCAL]** manifest |
| Xbox app arguments or AUMID | None starts it in the mode | No source |
| `windows.gaming:///home` | Activates the home app; unclear whether it enters the mode | **[COMMUNITY]**, a single source |
| WinRT or COM | Internal classes only (`Windows.Internal.GamingExperiences.Posture.*`). Do not use | **[LOCAL]** |
| Registry (`GamingHomeApp`, `StartupToGamingHome`) | Not live: they are read when the shell starts, and they belong to the handheld edition | **[MS]** unattend, **[COMMUNITY]** |
| Scheduled tasks | There are none | **[LOCAL]** |

Simulating Win+F11 stays as a last resort. Since it toggles, a blind send can take you out of the mode instead of into it. Also, `SendInput` does not get through the lock screen or UAC.

### 2.4 Detecting the state [MS]

`IsGamingFullScreenExperienceActive()` to query and `RegisterGamingFullScreenExperienceChangeNotification()` to learn about changes. This is the best-documented part.

---

## 3. If a PC does not ship with it

None of this is needed on this PC. I am leaving it here for other PCs where ClueHost runs.

| Method | What it changes | Risk | How to revert |
|---|---|---|---|
| Turn on "Get the latest updates as soon as they're available" in Windows Update | Moves the gradual rollout forward | None, it is official **[MS]** | Turn the option off |
| `vivetool /enable /id:58989070,59765208` and restart | Forces two feature flags | Medium. Unsupported. The identifiers changed three times in one year | `vivetool /disable /id:58989070,59765208` |
| `DeviceForm = 0x2e` in `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\OEM` | Makes Windows believe the PC is a handheld. Today it only serves to unlock "Choose home app" and booting into the mode | High. Changes how the on-screen keyboard behaves; the community tool installs a simulated-touch patch to compensate | Delete the value and restart |
| Faking the panel size (`physpanel`, or a kernel driver) | Only needed on old builds (earlier than 26100.8328, 26200.8328, 26300.7674) | High. Undocumented APIs or a kernel driver | Delete the scheduled task |
| [XboxFullScreenExperienceTool](https://github.com/8bit2qubit/XboxFullScreenExperienceTool) | Automates all of the above | Its own README warns of instability and a possible reinstall | "Disable & Restore" button |

Everything except the first row is **[COMMUNITY]**. **I found no source saying whether the flags or `DeviceForm` survive Windows updates.** Given the history of identifier changes, I would assume they do not.

Recommendation: **ClueHost should not force any of this on a user's PC.** If the API says "not supported", the mode is not offered, and that is that.

---

## 4. How to exit

### 4.1 Programmatically

`SetGamingFullScreenExperience(FALSE)`. This is what AnyFSE and DockSense do **[COMMUNITY]**. On PCs, exiting happens live, without a restart **[MS]**.

In the test **[TESTED]** it returned `S_OK` in about 0.2 s, with no dialog, and `IsActive` went to 0 right away. But the desktop does not come back as it was: Windows minimizes the windows that were open and leaves the Xbox app open. Details in [§8.2](#82-side-effects-of-exiting).

This PC's `ExitGamingPostureConfirmation_Minimal` value suggests that there is an exit dialog that had already been answered here. It might appear on another PC **[UNTESTED]**.

### 4.2 By hand (for when something fails)

- Win+F11.
- Win+Tab → "Windows desktop". On new builds Task View has a bar with "Exit to Desktop" **[MS]**.
- Long press of the controller's Xbox button → Task View → exit. **This can be done from the tablet with the controller.**
- Game Bar → Settings.
- Restart: on a desktop the mode does not persist across restarts, because there is no "enter on startup".

### 4.3 If the streaming session drops with the mode active

The mode is local PC state. It does not depend on a client being connected: **if the stream drops, the PC stays in Xbox mode.** What happens next depends on how the session ends on the host:

| How it ends | What the host does today | Effect on the mode |
|---|---|---|
| "Quit app" from Clue | `/cancel` → `proc_t::terminate()` (`src/process.cpp:3318`) runs the undo commands right away | Exits immediately |
| Network drop or abrupt close | `proc_t::pause()` (`src/process.cpp:3153`): the app and its prep commands **stay alive** so the session can be resumed | **Stays in Xbox mode** |
| Nobody resumes | The watchdog in `src/clue_idle_session.cpp:25-52` calls `terminate()` after 10 minutes (`dd_paused_virtual_display_timeout_secs`, 600 by default) | Exits after 10 minutes |
| `Sunshine.exe` hangs | The undo commands live only in memory: **they are lost** | Stays in Xbox mode until someone exits by hand or restarts |

The abrupt-drop case is consistent with what already happens today: with the default layout (`exclusive`) the physical monitors also stay off until the session ends. Xbox mode does not make that worse.

The hang case does need work: see [§5.5](#55-recovery-if-the-host-hangs).

---

## 5. Fit with ClueHost

### 5.1 Can the service (SYSTEM) trigger something in the user's session?

Yes, and the infrastructure already exists:

- `ClueHostService` (`tools/sunshinesvc.cpp`) runs in session 0, but launches `Sunshine.exe` **inside the interactive session**, with SYSTEM identity (`sunshinesvc.cpp:103-125` and `:452-474`). I confirmed it live: `sunshine.exe` is in session 1 as `NT AUTHORITY\SYSTEM` **[LOCAL]**.
- `platf::run_command` (`src/platform/windows/misc.cpp:1509-1615`) launches processes **with the user's token** (`WTSQueryUserToken` + `CreateProcessAsUserW`). This is how non-elevated prep and undo commands run today.

The API is per user, so it has to be called with the user's token. Two ways:

| Way | Precedent in the code | Risk |
|---|---|---|
| **A. Helper executable** launched with `platf::run_command` | The end-of-stream hotkey helper (`src/platform/windows/end_stream_hotkey.cpp:114-170`) | Low. It is the same thing DockSense does |
| **B. Call inside `Sunshine.exe` impersonating the user** | The screensaver state (`misc.cpp:250-279`) | I don't know whether the API honors thread impersonation **[UNTESTED]** |

I recommend **A**. It also follows the house rule of keeping the host's C++ to a minimum.

**Asking `cluehost-app` to do it does not work:** the `\\.\pipe\ClueHost.Control` channel only goes from the app to the host, the host cannot ask the app for anything, and I found nothing that starts the app at sign-in, so it may not be open during a stream.

### 5.2 Where it fits as a mode

Today the closest concept is "Steam Big Picture when streaming": the `steam_big_picture_on_stream` option, the class `src/steam_big_picture_stream_policy.h`, which opens in `process.cpp:2817-2825` and closes in `:3437-3441`.

Three ways to add Xbox mode, from least to most work:

| Option | What it is | C++ changes |
|---|---|---|
| **1. App in `apps.json`** | An "Xbox mode" app with no `cmd` (like "Desktop"), with prep command `cluehost-fse enter` and undo command `cluehost-fse exit` | **None** |
| **2. Global option** `xbox_mode_on_stream` | Copies the Big Picture pattern: enters when any app launches, exits in `terminate()` | Small: `config.cpp`, `process.cpp`, and the schema in `tools/clue/gen_settings_schema.py` (the Rust app draws it on its own) |
| **3. Per-app checkbox** | "Launch in Xbox mode" in the app editor | Medium: `process_context.h`, `parse()`, `control_apps.cpp`, `apps_store_json.cpp`, and `apps/model.rs` + `apps/mod.rs` in Rust |

Option 1 comes straight out of the existing format. This is what the entry would look like, modeled on the Big Picture one that ships in `src_assets/windows/assets/apps.json`:

```json
{
  "name": "Xbox Mode",
  "prep-cmd": [
    { "do": "C:\\ClueHost\\tools\\cluehost-fse.exe enter",
      "undo": "C:\\ClueHost\\tools\\cluehost-fse.exe exit",
      "elevated": false }
  ],
  "image-path": "xbox.png"
}
```

> **Note:** the `cluehost-app` app editor only handles name, command and working directory (`ui/cluehost-app/src/apps/model.rs:70-78`). Prep and undo commands can only be edited today in the old web UI or by hand in `C:\ClueHost\config\apps.json`. For the MVP it is enough to add the entry by hand or in the seed file.

### 5.3 Virtual display and client resolution

The startup order is already right (`src/nvhttp.cpp`):

1. The virtual display is created with the client's resolution and refresh rate (`:5978`).
2. The display helper applies the topology (`:6062-6091`).
3. Only then does `execute()` run → prep commands → `cmd` (`:6248`, `process.cpp:2571-2601`).

And on shutdown, the undo commands run **before** the virtual display is removed (`process.cpp:3528-3546`). In other words: the mode is entered with the display already set up and exited before it is torn down.

- **`exclusive` layout (the default):** the virtual display is the only active one. Xbox mode has nowhere else to go, and shows at the client's resolution **[UNTESTED, but it is the favorable case]**.
- **`extended…` layouts:** a risk. The press (May 2026) reports that the mode uses the primary display and **blanks the others**. With `extended_primary` the virtual display is the primary, so it should be fine; with plain `extended`, the mode would show on the physical monitor.
- **No data:** what happens if the resolution or topology changes with the mode active (for example, when resuming from another client). A community tool waits 5 seconds after a display change before touching the mode, which suggests it is delicate.

### 5.4 User session, controller and keyboard

- **A signed-in session is required.** The mode belongs to the user's shell. The host already defers the launch if nobody is signed in (`process.cpp:2405-2426`). I don't know what happens with the PC locked **[UNTESTED]**.
- **The virtual controller is created after entering the mode.** Controllers are created when the client's "controller connected" packet arrives (`src/input.cpp:1265-1306`), with the stream already running. To the Xbox app it is like plugging in a controller with the mode already open. Microsoft does not require a controller to enter.
- **The Guide button no longer reaches the game.** In the mode, a short press opens Game Bar and a long press opens Task View. This affects ClueHost's Guide emulation (`back_button_timeout`, `guide_button_key`). Upside: from the tablet you can exit the mode with just the controller.
- **Controller types:** `x360`, `vhf_xbox` and `vhf_xbox_one` are the natural ones. No data on a virtual DualSense inside the mode.
- **Keyboard:** if Clue sends Win+F11, it toggles the mode. The host does not intercept that combination.
- **With only keyboard and mouse** the mode is awkward to use, according to the press.

### 5.5 Recovery if the host hangs

What is needed:

1. On entering, the helper writes to a file that **ClueHost** was the one that entered (and only if the mode was not already active).
2. On exiting, it deletes the marker. If the mode was already active before the session, it leaves it alone.
3. When the host starts, `cluehost-fse revert-pending` exits the mode if it finds the marker.

The branch `feat/playnite-study-4bd7e7` has the same pattern for something else (`cluehost-optimize revert-pending`, commit `aa5681474`). It is not in `master`; I cite it only as a model.

A safety net that already exists with no work: a restart brings back the normal desktop.

### 5.6 The helper executable

`cluehost-fse.exe`, a small crate in `ui/`, with four commands: `status`, `enter`, `exit`, `revert-pending`.

- `ui/cluehost-app` uses `windows-sys 0.59`, which does not include these functions yet (the metadata was added on 2026-10-05). They have to be declared by hand, or better, **loaded at runtime** (`LoadLibraryExW` + `GetProcAddress` on `api-ms-win-gaming-experience-l1-1-0.dll`), so the exe does not fail on a Windows that lacks them.
- Before entering: `IsSupported` and `CanSet`. If either returns false, exit with an error and a clear message in the log.
- `Set…(TRUE)` can block on the dialog: the helper needs a timeout. The host waits for each prep command, so a hung helper would stall the launch.
- After `Set…`, confirm with `IsActive` (with a few retries).
- **On entering, save the list of open, non-minimized windows; on exiting, restore them in the same order.** Without this, every session leaves the desktop with everything minimized ([§8.2](#82-side-effects-of-exiting)).
- On exiting, decide what to do with the Xbox app window, which stays open. The sensible choice: close it only if it was not open before entering.

---

## 6. Alternatives if it can't be done

| Alternative | Enter | Exit | Notes |
|---|---|---|---|
| **Steam Big Picture** | `steam://open/bigpicture` | `steam://close/bigpicture` | **Already in ClueHost**: seed app and `steam_big_picture_on_stream` option. Known problems: it opens on the physical monitor if the virtual display is not the primary ([Apollo #387](https://github.com/ClassicOldSong/Apollo/issues/387)); duplicate controllers with Steam Input |
| **Playnite Fullscreen** | `Playnite.FullscreenApp.exe --startfullscreen --hidesplashscreen` | `--shutdown` | Documented ([Playnite arguments](https://api.playnite.link/docs/manual/advanced/cmdlineArguments.html)). The host already has `playnite-fullscreen` (`process.cpp:2756-2794`) |
| **Xbox app as a window** | `explorer.exe shell:AppsFolder\Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App` | No clean close command | There is no way to force full screen or compact mode: I found no registry key, settings file or argument. Compact mode is a button inside the app |
| **Game Bar** | Only Win+G or the Xbox button | — | Does not support URI activation **[MS]** |
| **Replacing the shell** (GamesDows and similar) | Changes `Winlogon\Shell` | Another registry change and signing out | Ruled out: it applies at sign-in, affects the whole machine, and if Explorer does not start you get a black screen |

If Xbox mode did not work, **Big Picture is the equivalent you already have**, and option 1 in [§5.2](#52-where-it-fits-as-a-mode) is exactly how it is defined today.

One fact that applies to any combination: inside Xbox mode, Playnite Fullscreen (and, according to the report, the Xbox app too) can start black until its window is selected ([issue #38](https://github.com/8bit2qubit/XboxFullScreenExperienceTool/issues/38)).

---

## 7. Verdict

**Possible.** With no tricks on this PC: a Microsoft API in the public SDK, the mode supported out of the box, no flags or registry. The only caveat is that Microsoft declares the function but does not document how it behaves, so the fine-grained behavior has to be confirmed by testing.

**Difficulty: low.**

### Risks

| Risk | Severity | Mitigation |
|---|---|---|
| `Set…` is undocumented: Microsoft may change it | Medium | Its own apps use it and it has been in the official metadata since October 2026. Load it at runtime and degrade if missing |
| Confirmation dialog that blocks the first entry | Medium | Timeout in the helper; ask the user to enter once by hand. Do **not** write `SystemDialogResults`: the names change between builds |
| Not available on every PC (gradual rollout, markets) | Medium | Offer the mode only if `IsSupported` and `CanSet` return true |
| The mode stays active if the host hangs | Medium | Marker on disk + `revert-pending` at startup ([§5.5](#55-recovery-if-the-host-hangs)) |
| Exiting leaves all windows minimized and the Xbox app open **[TESTED]** | Medium | The helper saves the windows on entering and restores them on exiting. In the test, restoring them by hand worked |
| Some windows come back at a different size **[TESTED]** (NVIDIA App and Task Manager, 1.5 times larger) | Low | Also save position and size, and restore them |
| Secondary displays blanked with `extended` layouts | Medium | Document it; recommend `exclusive` |
| Resolution or topology change with the mode active | Unknown | Test it ([§8.3](#83-pending-tests), T5) |
| The Guide button does not reach the game | Low | Document it. It is Windows behavior |
| Extra game windows (launchers, anti-cheat) hidden or black | Low to medium | It is the mode's "one window at a time" rule |
| No reports of anyone using the mode with Sunshine, Apollo or Moonlight | — | Absence of reports is not evidence that it works or that it fails. We would be the first to document it |

### Minimal implementation plan

This was the plan before implementing. What was finally done, as a launch mode rather than an app, is in [§11](#11-implementation).

1. **Tests with a stream** ([§8.3](#83-pending-tests)): T2 to T6, with the tablet. Half an hour. The no-stream part (T1) already passed.
2. **`cluehost-fse.exe`** in `ui/` (Rust): `status`, `enter`, `exit`, with dynamic loading, timeout, verification, and saving and restoring windows. One to one and a half days.
3. **"Xbox mode" app** in `apps.json` with prep and undo commands. No C++ changes. One hour. **The MVP ends here.**
4. **Recovery:** marker on disk + `revert-pending` when the host starts (a small change in `main.cpp`). Half a day.
5. **Product:** global option `xbox_mode_on_stream` copying the Big Picture pattern, or a per-app checkbox. The Rust app shows the option only if the API says it is supported. 2 to 4 days depending on which of the two.

---

## 8. Live test

### 8.1 T1 result

Run on 2026-12-04 at 13:27, with Daniel's approval. One 3840×2160 physical monitor, no virtual display and **no active stream**: the host reported a stream a minute earlier, but its log shows that client disconnected on its own at 13:26:46, 39 seconds before the test. The host log recorded nothing during the test.

Two runs, each one enters, waits and exits:

| | Run 1 (elevated PowerShell) | Run 2 (non-elevated PowerShell) |
|---|---|---|
| `CanSet…()` before | 1 | 1 |
| `Set…(1)` | `0x00000000` (`S_OK`) in 93 ms | `0x00000000` in 76 ms |
| `IsActive()` after entering | 1, immediately | 1, immediately |
| Confirmation dialog | Did not appear | Did not appear |
| Time in the mode | 20 s | 12 s |
| `Set…(0)` | `0x00000000` in 164 ms | `0x00000000` in 215 ms |
| `IsActive()` after exiting | 0, immediately | 0, immediately |

Run 2 was launched with `runas /trustlevel:0x20000`, which is the closest thing to how the host launches a non-elevated prep command.

What was seen with the mode active:

- **The Xbox app full screen** (3840×2160), in the foreground, with its library and an "Exit XBOX mode" button at the top right.
- **`explorer.exe` with the same PID** (12568) before, during and after.
- **Taskbar and desktop hidden** (`DWMWA_CLOAKED = 1`). **The other ten open windows hidden** (`DWMWA_CLOAKED = 2`), neither minimized nor closed.
- **New processes:** `XboxPcApp`, `GameBar`, `GameBarFTServer`, `XboxGameBarWidgets`.

### 8.2 Side effects of exiting

`Set…(0)` gives the desktop back, but not as it was:

- **Every window that was open ends up minimized.** After the first exit only the ClueHost window was spared; after the second, none.
- **The Xbox app stays open**, with its window and its processes (`XboxPcApp`, `GameBar` and company). Before the test only `XboxPcAppFT` was running in the background.
- **A Settings window appeared** that had been hidden before. AnyFSE kills `SystemSettings.exe` before exiting precisely because of this.
- **Two windows changed size:** NVIDIA App went from 1706×927 to 2559×1391 and Task Manager from 1381×844 to 2072×1266. That is a factor of 1.5, the same as the monitor's scaling.

What I did to put things back: I restored the ten windows with `ShowWindow(SW_RESTORE)`, from bottom to top according to the earlier snapshot. They returned to their position and order. **Left unreverted:** the size of NVIDIA App and Task Manager, and the Xbox app and Settings, which are still open and minimized.

Design takeaway: the helper executable has to save windows, positions and sizes on entering and restore them on exiting ([§5.6](#56-the-helper-executable)).

### 8.3 Pending tests

They need the tablet connected, so I can't run them on my own. They really enter the mode: it shows on the tablet and covers the desktop.

#### What changes and how to revert it

- **Changes:** the shell state of your session (desktop ↔ Xbox mode). On exiting, windows end up minimized ([§8.2](#82-side-effects-of-exiting)).
- **Does not change:** feature flags, `HKLM` keys, startup apps. No restart.
- **Revert**, in order of preference: step 3 below; the Xbox app's "Exit XBOX mode" button; Win+F11; Win+Tab → "Windows desktop"; sign out or restart.

#### How to call the API by hand

Open PowerShell **non-elevated** and paste the definition block:

```powershell
Add-Type -Namespace W -Name Fse -MemberDefinition @'
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int IsGamingFullScreenExperienceActive();
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int CanSetGamingFullScreenExperience();
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int SetGamingFullScreenExperience(int active);
'@
```

1. Query (changes nothing): `[W.Fse]::CanSetGamingFullScreenExperience()` should return `1`.
2. Enter: `'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(1)`. Note the returned value, whether a dialog appeared, and how long it took.
3. Exit: `'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(0)`. Since the mode covers the window, it is best to put steps 2 and 3 on a single line with a wait in between:

```powershell
'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(1); Start-Sleep 30; '{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(0)
```

#### What is left to check

| Test | Question it answers |
|---|---|
| ~~**T1.** No stream~~ | **Done**, see [§8.1](#81-t1-result) |
| ~~**T2.** The same with an active stream to the tablet (`exclusive` layout)~~ | **Done** with the mode already implemented, see [§11.1](#111-test-with-a-stream-2026-12-04) |
| ~~**T3.** As the prep and undo command of a test app~~ | **Done** with the mode already implemented, see [§11.1](#111-test-with-a-stream-2026-12-04) |
| **T4.** Controller from the tablet | Does the Xbox app see the virtual controller? Does a short Guide press open Game Bar and a long one Task View? Can you exit with just the controller? |
| **T5.** Drop the stream (airplane mode on the tablet) and resume | Is the mode still there? Does it survive the topology change? Does it exit after 10 minutes? Disconnecting and resuming already passed ([§11.1](#111-test-with-a-stream-2026-12-04)); the network drop and the 10 minutes are still missing. |
| **T6.** Lock the PC (Win+L) with the mode active | What is shown on unlocking? |
| **T7.** (Optional) The same call impersonating the user from a SYSTEM process | Only if way B of [§5.1](#51-can-the-service-system-trigger-something-in-the-users-session) were wanted |
| **T8.** On a PC (or another user) that has never entered the mode | Does the confirmation dialog appear on the first entry? What does `Set…` return while it waits? |

---

## 9. What I could not confirm

- **Nothing from December 2026.** The newest sources are from 2026-11-13 and 2026-11-20.
- **The list of supported markets:** Microsoft does not publish it.
- **Official semantics of `SetGamingFullScreenExperience`:** no documentation exists.
- **Whether the API works under impersonation or from session 0:** no source. I assume not from session 0.
- **Persistence of forced flags** across updates: no source.
- **Pages that could not be opened:** the Windows Central article on dual monitors, LTT Labs' "We Tried Xbox Mode", the Valve wiki (the Steam arguments come from search excerpts) and the Reddit threads.
- **Community projects:** I read the AnyFSE code. For DockSense, only the README and one PR. OmniConsole does not publish the part that makes the call.

## 10. Main sources

Microsoft:

- [Support: Xbox mode / Windows Gaming full screen experience (KB5070297)](https://support.microsoft.com/en-us/topic/windows-gaming-full-screen-experience-67fb8d12-5467-4a95-8adf-0a10789576ab)
- [GDK: Game launchers and handhelds](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/handheld/handheld-launchers?view=gdk-2510)
- [win32metadata PR #2354: Add gaming full-screen experience APIs](https://github.com/microsoft/win32metadata/pull/2354)
- [Xbox Wire, 2026-04-30: Xbox mode on Windows 11 PCs](https://news.xbox.com/en-us/2026/04/30/xbox-mode-pc-windows-11/)
- [Windows Insider Blog, 2025-11-21](https://blogs.windows.com/windows-insider/2025/11/21/full-screen-experience-expands-to-more-windows-11-pc-form-factors-for-windows-insiders/)
- [Flight Hub](https://learn.microsoft.com/en-us/windows-insider/flight-hub/) and [KB5132057 notes](https://learn.microsoft.com/en-us/windows-insider/release-notes/release-preview-24h2-25h2/build-26200-10066-26300-10066)
- [Unattend: Microsoft-Windows-Gaming-Configuration](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/unattend/microsoft-windows-gaming-configuration)
- [Policy CSP – Games (`DisableGamingFullScreenExperience`)](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-games)
- [Game Bar: XboxGameBarWidgetControl (URI activation limit)](https://learn.microsoft.com/en-us/gaming/game-bar/api/xgb-widgetcontrol)

Community:

- [AnyFSE](https://github.com/ashpynov/AnyFSE) ([GamingExperience.cpp](https://raw.githubusercontent.com/ashpynov/AnyFSE/main/src/App/GamingExperience.cpp)), [DockSense](https://github.com/rozx/DockSense), [OmniConsole](https://github.com/8bit2qubit/OmniConsole)
- [XboxFullScreenExperienceTool](https://github.com/8bit2qubit/XboxFullScreenExperienceTool), [fse-multimonitor](https://github.com/dizzi1222/fse-multimonitor)
- [Windows Latest, 2026-05-02](https://windowslatest.com/2026/05/02/how-to-force-enable-xbox-mode-in-windows-11-and-why-microsoft-hides-it-explained), [Pureinfotech, 2026-08-13](https://pureinfotech.com/windows-11-enable-xbox-full-screen-experience-any-pc/)
- [KitGuru, 2026-05-10 (secondary monitors)](https://www.kitguru.net/gaming/joao-silva/early-xbox-mode-testing-reveals-single-monitor-limitation-for-windows-gamers/), [XDA, 2026-06-08](https://www.xda-developers.com/xbox-mode-is-perfect-for-handhelds-but-pc-gamers-should-skip-it/)
- [AutoHotkey gist "XBOX FSE + Moonlight"](https://gist.github.com/smromain/a1e722f05958d82e87aacfe94d35acf5) (the only precedent involving streaming; it uses Win+F11 with fixed waits)

The full notes from the web research, with all the citations, were left in the session group's shared notes folder (`xbox-mode-study/`). The logs, screenshots and the two scripts from test T1 are there too (`xbox-mode-study/prueba-t1/`).

## 11. Implementation

On top of this study and the launch modes work (`src/launch_modes.h`), the **Xbox mode** was built:

- **Host.** It is a fourth launch mode, with fixed ID `2147483623`. It uses the same display as Desktop (virtual, `exclusive` layout). The host publishes it only if the display driver is healthy, if `cluehost-xbox-mode.exe` sits next to `sunshine.exe`, and if `IsGamingFullScreenExperienceSupported()` says yes (`src/platform/windows/xbox_mode.cpp`).
- **Helper.** `ui/cluehost-xbox-mode` (Rust) has three commands: `status`, `enter` and `exit`. The host runs `enter` as the last preparation step of the session and `exit` as the first step on shutdown, both with the user's token and non-elevated. This reuses the life cycle of the prep commands from [§5.2](#52-where-it-fits-as-a-mode): the display is already set up on entering, a disconnect does not exit the mode, and the idle timeout does.
- **Windows.** `enter` saves the open windows (position, size, order) in `%LOCALAPPDATA%\ClueHost\xbox-mode.json`. `exit` puts them back after exiting, and closes the Xbox app if it was not open before: it asks it to close if it is visible and, if Windows already minimized it or it did not close within 2 seconds, terminates its process. Since it runs non-elevated, it cannot restore windows of programs running as administrator: those stay minimized. This is the answer to the effects in [§8.2](#82-side-effects-of-exiting).
- **If the mode was already on** before the session, `exit` leaves it on.
- **If the host hangs** with the mode active, the mode stays on and so does the saved file. When it starts again, the host undoes it ([§11.2](#112-recovery-when-the-host-starts)).
- **If Windows asks for confirmation** and nobody answers within 20 seconds, `enter` fails and the mode launch fails with it: the client is not showing the display yet at that point.
- **Client.** Clue shows the mode as a green button right after Desktop, in the modes row (`LaunchModes.XBOX_ID`).

### 11.1 Test with a stream (2026-12-04)

With Daniel's approval, this branch's host was installed in `C:\ClueHost` and the `feat/xbox-mode` APK on the tablet (TB323FU, 3040×1904), and a full Xbox mode session was run. Everything below comes from the host log, the helper (`status`), and screenshots of the desktop and the tablet.

| Step | Result |
|---|---|
| The host publishes the mode | Yes. `IsGamingFullScreenExperienceSupported()` answers correctly from the host, which runs as SYSTEM in the user's session. Clue shows Desktop / Xbox mode / Second screen / Mirror. |
| Enter | The host created the virtual display (3040×1904, replaces the monitor) and then ran `cluehost-xbox-mode.exe enter` non-elevated. From that command to "launch complete" took 0.8 s. No dialog appeared. |
| What is shown | The tablet shows the Xbox mode home full screen, at its resolution. The Xbox app is in front and the rest of the windows are hidden. |
| Disconnect (Quick Menu → Disconnect) | The mode stays active and the virtual display stays in place. Clue shows "Xbox mode is running". |
| Resume | Tapping Xbox mode again resumes in 1 s. The host does not run `enter` again. |
| Quit (Quick Menu → Quit Session) | The host ran `cluehost-xbox-mode.exe exit` before removing the virtual display. After 1.4 s it was already removing the display. |
| Afterwards | Mode inactive, monitor back (`\\.\DISPLAY1`, 3840×2160), no extra minimized windows, same positions and sizes as before, state file deleted. The Xbox app was already open before the session and stayed open, minimized as it was. |

Two minor differences on coming back:

- **Window order.** The Steam window ended up on top of the others and the ClueHost window, which was the active one, ended up behind. The rest kept their order. It is not known whether the helper or the apps themselves cause it when the monitor comes back.
- **Riot Client** ended up shifted by 16 px (from `5,0` to `-11,-11`), with the same size.

This answers T2, T3 and the first half of T5 from [§8.3](#83-pending-tests). Still untested:

- **T4:** the controller. None was connected to the tablet.
- **T5, second half:** that the idle timeout exits the mode after 10 minutes, and a real network drop (Disconnect was tested).
- **T6:** locking the PC with the mode active.
- **T8:** the confirmation dialog on the first entry. It no longer appears on this PC.
- That `exit` closes the Xbox app when it was not open before, and that it respects a mode that was already on. Both are covered only by the helper's unit tests.

### 11.2 Recovery when the host starts

This is point 3 of [§5.5](#55-recovery-if-the-host-hangs). The helper has a fourth command, `recover`, and the host runs it at startup, as the user, before accepting clients (`platf::xbox_mode::recover()`, called from `src/main.cpp`). The host waits for it to finish, with a 35-second cap, so that no new session starts in the middle.

What `recover` does depending on what it finds:

| Saved file | Xbox mode | What it does |
|---|---|---|
| None | Active or not | Nothing. If the mode is active, the user turned it on. |
| Present, from a session that entered the mode | Active | The same as `exit`: exits the mode, restores the windows and deletes the file. |
| Present, from a session that entered the mode | Inactive | Only deletes the file. The user already exited by hand or the PC restarted, and the windows are where they left them. |
| Present, and it says the mode was already on before the session | Active or not | Only deletes the file. |

Other details:

- **With no signed-in user** (the host starts at the sign-in screen), the host cannot run the helper and moves on. At that point Windows is not in Xbox mode. If an old file was left behind, a later host start deletes it or the next Xbox mode session replaces it.
- **Windows from another boot.** Each saved window now carries its process start time, in addition to the ID. A window handle that Windows reused for another process is left alone.
- **Sizes.** Positions are saved with the virtual display already in place. If the host hangs and the display goes back to the monitor before recovery, windows that were not maximized keep the size they had on the virtual display.
- **Not covered:** a PC configured to start Windows in Xbox mode that restarts in the middle of a session. When recovering, the host cannot tell that mode apart from the one the session set, and exits it.

Tested:

- Helper unit tests for the four cases in the table and for the reused handle.
- On this PC, by hand, the rows that don't touch the desktop: no file (does nothing) and an old file with no active mode (deletes it and moves nothing).
- With the host installed, the row that exits the mode and the host's call at startup ([§11.3](#113-live-test-of-the-whole-set-2026-12-04)).

### 11.3 Live test of the whole set (2026-12-04)

A build with the launch modes, Xbox mode and recovery together was installed in `C:\ClueHost` and tested from the tablet (TB323FU). There were four rounds: the first three found bugs, which were fixed before reinstalling. What follows is the result of the last one, except where noted.

| Test | Result |
|---|---|
| Desktop, Second screen, Mirror | Each one leaves the expected displays on the PC and the monitor comes back on Quit Session. |
| An app from the list (Clue Bitrate Test) | Opens on the virtual display, the tablet shows it, and on Quit Session it closes and the monitor comes back. |
| Xbox mode: enter, disconnect, resume, quit | Enters in under 1 s. Disconnect leaves the mode active; resuming does not run `enter` again. Quit Session runs `exit` and 1.2 s later the host is already removing the virtual display. The mode ends up inactive, the open window visible, the Xbox app closed and the state file deleted. |
| Killing the host with the mode active (`taskkill /F` on `sunshine.exe`, 3 runs) | The service brings the host back up in 3 s, the host runs `recover` (2 s), and 10 s after the kill the monitor comes back. The mode ends up inactive, the open window visible, the Xbox app closed and the state file deleted. |

The bugs that showed up in the earlier rounds, all in the helper:

- **The Xbox app stayed open.** With the app visible, its window sits inside an `ApplicationFrameHost.exe` frame, and the helper was looking for it by process. Also, Windows usually minimizes it when exiting the mode, and a minimized Store app does not respond to the close request. Now the helper asks it to close if it is visible and, if it is minimized or did not close within 2 seconds, terminates its process.
- **A window stayed hidden after killing the host.** It was not minimized, but Windows did not draw it until it was selected in the taskbar. It happened once, when the helper restored the window while Windows was still exiting the mode. Now the helper repeats the restore, with a 5-second cap, until the windows are visible, and activates those that are still hidden. In the three runs of the last round it did not happen again.
- **A fix that had to be undone.** In the first round a window stayed minimized after killing the host, and the startup order was changed to remove the virtual display before `recover`. The cause was something else (the first limit below), and the new order left windows at the virtual display's size. The original order was restored: `recover` first, then the display cleanup.

Known limits:

- **Windows of programs running as administrator.** The helper runs non-elevated and Windows does not let it move those windows: after an Xbox mode session they may stay minimized. It was decided not to elevate the helper, because it would be an elevated program reading a file the user can write.
- **Window size.** In any session that replaces the monitor (Desktop, an app, Xbox mode), Windows enlarges Notepad to fill the virtual display, and afterwards it stays filling the monitor. It happens without the helper. It was seen only with Notepad.

Still untested is the same as in [§11.1](#111-test-with-a-stream-2026-12-04), except for closing the Xbox app: the controller, the idle timeout, a real network drop, locking the PC with the mode active, and the confirmation dialog on the first entry.
