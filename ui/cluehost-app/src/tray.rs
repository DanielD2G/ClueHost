//! System tray icon. It is created on the GPUI main thread and its events
//! are read with `poll` from a 100 ms timer (tray-icon leaves them in global channels).

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Clue's launcher PNG (the same one that goes in `clue.ico`).
const ICON_PNG: &[u8] = include_bytes!("../assets/clue.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    RestartHost,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    open: MenuId,
    restart: MenuId,
    quit: MenuId,
}

impl Tray {
    /// Must be called on the main thread (the window's).
    pub fn new() -> Result<Self, String> {
        let open = MenuItem::new("Open", true, None);
        let restart = MenuItem::new("Restart host", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &restart, &PredefinedMenuItem::separator(), &quit])
            .map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("ClueHost")
            .with_icon(load_icon()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray {
            _icon: icon,
            open: open.id().clone(),
            restart: restart.id().clone(),
            quit: quit.id().clone(),
        })
    }

    /// Drains the tray-icon channels and returns what the user asked for.
    /// A left click (or double click) on the icon is the same as "Open".
    pub fn poll(&self) -> Vec<TrayCommand> {
        let mut out = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.open {
                out.push(TrayCommand::Open);
            } else if event.id == self.restart {
                out.push(TrayCommand::RestartHost);
            } else if event.id == self.quit {
                out.push(TrayCommand::Quit);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => out.push(TrayCommand::Open),
                _ => {}
            }
        }
        out
    }
}

fn load_icon() -> Result<Icon, String> {
    let img = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_icon_decodes() {
        super::load_icon().expect("clue.png must decode into a tray icon");
    }
}
