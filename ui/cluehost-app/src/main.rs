//! ClueHost: app de escritorio que controla el host por el pipe local.
//!
//! Variable de entorno `CLUEHOST_PIPE`: nombre de pipe alternativo (solo para pruebas
//! contra un servidor falso); por defecto `cluehost_proto::PIPE_NAME`.
//!
//! `--background`: arranca solo con el ícono de la bandeja, sin mostrar la ventana (lo usa
//! la entrada de inicio de sesión que pone `tools/clue/install.sh`).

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
        // Ya había una: le pedimos que se muestre (lo hizo `acquire`) y salimos.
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
            // Oculta solo si hay bandeja: sin ícono no habría forma de abrirla.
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

            // Otra instancia pidió mostrarse: el hilo espera el evento y avisa al hilo de GPUI.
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

            // La bandeja vive dentro de la tarea (hilo principal) mientras corra la app.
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
                    // Sacar el ícono antes de salir, para que no quede un fantasma en la bandeja.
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
        // Sin la barra de Windows: la dibuja `titlebar.rs`. El título queda para la barra
        // de tareas y Alt+Tab.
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
        // Cerrar la ventana la oculta; la app sigue en la bandeja hasta "Salir".
        // Sin bandeja no habría forma de salir, así que cerrar termina la app.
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
        // "Salir" lo resuelve el bucle de la bandeja (suelta el ícono y sale).
        TrayCommand::Quit => cx.quit(),
    }
}

/// Muestra la ventana (si estaba oculta) y la trae al frente.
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
        // SAFETY: HWND vivo, de la ventana de GPUI que tenemos prestada.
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
            // SAFETY: HWND vivo, de la ventana de GPUI que tenemos prestada.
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
