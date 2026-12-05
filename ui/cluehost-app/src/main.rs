// CI timing measurement: a one-line change to one Rust file. Not for merging.
//! ClueHost: desktop app that controls the host over the local pipe.
//!
//! Environment variable `CLUEHOST_PIPE`: alternate pipe name (only for tests
//! against a fake server); defaults to `cluehost_proto::PIPE_NAME`.
//!
//! `--background`: starts with only the tray icon, without showing the window (used by
//! the sign-in startup entry that `tools/clue/install.sh` adds).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod art;
mod assets;
mod form;
mod keys;
mod library;
mod logs;
mod maintenance;
mod motion;
mod pairing;
mod selection;
mod settings;
mod shell;
mod single_instance;
mod theme;
mod titlebar;
mod tray;
mod widgets;

use cluehost_client::ClientHandle;
use gpui::{
    px, size, AnyWindowHandle, App, AppContext, Bounds, QuitMode, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shell::Shell;
use single_instance::{acquire, instance_name, Instance};
use std::time::Duration;
use tray::{Tray, TrayCommand};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW,
};

const RETRY: Duration = Duration::from_secs(2);
const TRAY_POLL: Duration = Duration::from_millis(100);
const BACKGROUND_ARG: &str = "--background";

fn main() {
    let alt_pipe = std::env::var("CLUEHOST_PIPE").ok();
    let signal = match acquire(&instance_name(alt_pipe.as_deref())) {
        Instance::Primary(signal) => signal,
        // There was one already: we asked it to show itself (`acquire` did) and exit.
        Instance::Secondary => return,
    };
    let pipe = alt_pipe.unwrap_or_else(|| cluehost_proto::PIPE_NAME.into());
    let background = std::env::args().skip(1).any(|a| a == BACKGROUND_ARG);

    gpui::application()
        .with_assets(assets::AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui::init(cx);
            gpui::component::Theme::change(gpui::component::ThemeMode::Dark, None, cx);
            theme::apply_component_theme(cx);
            cx.bind_keys(keys::bindings());

            let tray = Tray::new()
                .inspect_err(|e| eprintln!("could not create the tray icon: {e}"))
                .ok();
            let (client, events) = ClientHandle::spawn(&pipe, RETRY);
            // Hide only if there is a tray: without an icon there would be no way to open it.
            let hidden = background && tray.is_some();
            let window = match open_main_window(client.clone(), events, tray.is_some(), hidden, cx)
            {
                Ok(window) => window,
                Err(e) => {
                    eprintln!("could not open the window: {e:#}");
                    cx.quit();
                    return;
                }
            };

            // Another instance asked to show itself: the thread waits on the event and tells the GPUI thread.
            let (show_tx, show_rx) = async_channel::unbounded::<()>();
            std::thread::Builder::new()
                .name("cluehost-show-signal".into())
                .spawn(move || loop {
                    signal.wait_blocking();
                    if show_tx.send_blocking(()).is_err() {
                        break;
                    }
                })
                .expect("spawn show-signal thread");
            cx.spawn(async move |cx| {
                while show_rx.recv().await.is_ok() {
                    cx.update(|cx| show_window(window, cx));
                }
            })
            .detach();

            // The tray lives inside the task (main thread) while the app runs.
            if let Some(tray) = tray {
                cx.spawn(async move |cx| {
                    'poll: loop {
                        cx.background_executor().timer(TRAY_POLL).await;
                        for command in tray.poll() {
                            if command == TrayCommand::Quit {
                                break 'poll;
                            }
                            cx.update(|cx| run_tray_command(command, window, &client, cx));
                        }
                    }
                    // Remove the icon before exiting, so no ghost is left in the tray.
                    drop(tray);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
}

/// The window's first size, and the smallest it can be: the 280 px list and a detail wide
/// enough for the hero copy and the play bar.
const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
const MIN_SIZE: (f32, f32) = (960., 640.);

fn open_main_window(
    client: ClientHandle,
    events: async_channel::Receiver<cluehost_client::ClientEvent>,
    has_tray: bool,
    hidden: bool,
    cx: &mut App,
) -> gpui::Result<AnyWindowHandle> {
    // Test-only (with `CLUEHOST_PIPE` set): open this many px wide and high (the minimum or
    // more), for captures at a given size without resizing the window by hand.
    let test_size = |name: &str, default: f32, min: f32| {
        std::env::var_os("CLUEHOST_PIPE")
            .and_then(|_| std::env::var(name).ok())
            .and_then(|v| v.parse::<f32>().ok())
            .map_or(default, |v| v.max(min))
    };
    let width = test_size("CLUEHOST_TEST_WIDTH", DEFAULT_SIZE.0, MIN_SIZE.0);
    let height = test_size("CLUEHOST_TEST_HEIGHT", DEFAULT_SIZE.1, MIN_SIZE.1);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        ))),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        // No Windows title bar: `titlebar.rs` draws it. The title stays for the taskbar
        // and Alt+Tab.
        titlebar: Some(TitlebarOptions {
            title: Some("ClueHost".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        show: !hidden,
        focus: !hidden,
        ..Default::default()
    };
    let (window, _shell) = gpui::open_window(options, cx, move |window, cx| {
        // Closing the window hides it; the app stays in the tray until "Quit".
        // Without a tray there would be no way to quit, so closing ends the app.
        window.on_window_should_close(cx, move |window, cx| {
            if !has_tray {
                cx.quit();
                return true;
            }
            set_visible(window, false);
            false
        });
        cx.new(|cx| Shell::new(client, events, window, cx))
    })?;
    Ok(window)
}

fn run_tray_command(
    command: TrayCommand,
    window: AnyWindowHandle,
    client: &ClientHandle,
    cx: &mut App,
) {
    match command {
        TrayCommand::Open => show_window(window, cx),
        TrayCommand::RestartHost => {
            let client = client.clone();
            cx.spawn(async move |_| {
                if let Err(e) = client.call("host.restart", serde_json::json!({})).await {
                    eprintln!("host.restart: {}: {}", e.code, e.message);
                }
            })
            .detach();
        }
        // "Quit" is handled by the tray loop (it drops the icon and exits).
        TrayCommand::Quit => cx.quit(),
    }
}

/// Shows the window (if it was hidden) and brings it to the front.
fn show_window(window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| {
        set_visible(window, true);
        window.activate_window();
    });
}

fn set_visible(window: &Window, visible: bool) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        // SAFETY: live HWND, of the GPUI window we have borrowed.
        unsafe { ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE }) };
    }
}

/// The window is on screen: not hidden in the tray and not minimized. Pages that poll the
/// host stop while it isn't.
pub fn window_shown(window: &Window) -> bool {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => {
            let hwnd = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            // SAFETY: live HWND, of the GPUI window we have borrowed.
            unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
        }
        _ => false,
    }
}

/// [`window_shown`] from a task: false once the window is gone.
pub fn window_handle_shown(window: AnyWindowHandle, cx: &mut gpui::AsyncApp) -> bool {
    cx.update_window(window, |_, window, _| window_shown(window))
        .unwrap_or(false)
}
