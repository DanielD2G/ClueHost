//! ClueHost: app de escritorio que controla el host por el pipe local.
//!
//! Variable de entorno `CLUEHOST_PIPE`: nombre de pipe alternativo (solo para pruebas
//! contra un servidor falso); por defecto `cluehost_proto::PIPE_NAME`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod pairing;
mod shell;
mod single_instance;
mod theme;
mod tray;
mod widgets;

use cluehost_client::ClientHandle;
use gpui::{
    px, size, AnyWindowHandle, App, AppContext, Bounds, QuitMode, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shell::Shell;
use single_instance::{acquire, Instance, APP_MUTEX};
use std::time::Duration;
use tray::{Tray, TrayCommand};
use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOW};

const RETRY: Duration = Duration::from_secs(2);
const TRAY_POLL: Duration = Duration::from_millis(100);

fn main() {
    let signal = match acquire(APP_MUTEX) {
        Instance::Primary(signal) => signal,
        // Ya había una: le pedimos que se muestre (lo hizo `acquire`) y salimos.
        Instance::Secondary => return,
    };
    let pipe = std::env::var("CLUEHOST_PIPE").unwrap_or_else(|_| cluehost_proto::PIPE_NAME.into());

    gpui::application()
        .with_assets(assets::AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui::init(cx);
            gpui::component::Theme::change(gpui::component::ThemeMode::Dark, None, cx);

            let tray = Tray::new()
                .inspect_err(|e| eprintln!("no se pudo crear el ícono de la bandeja: {e}"))
                .ok();
            let (client, events) = ClientHandle::spawn(&pipe, RETRY);
            let window = match open_main_window(client.clone(), events, tray.is_some(), cx) {
                Ok(window) => window,
                Err(e) => {
                    eprintln!("no se pudo abrir la ventana: {e:#}");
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

fn open_main_window(
    client: ClientHandle,
    events: async_channel::Receiver<cluehost_client::ClientEvent>,
    has_tray: bool,
    cx: &mut App,
) -> gpui::Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1000.), px(720.)),
            cx,
        ))),
        window_min_size: Some(size(px(800.), px(560.))),
        titlebar: Some(TitlebarOptions {
            title: Some("ClueHost".into()),
            ..Default::default()
        }),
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
