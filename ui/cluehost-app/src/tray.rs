//! Ícono de la bandeja del sistema. Se crea en el hilo principal de GPUI y sus eventos
//! se leen con `poll` desde un timer de 100 ms (tray-icon los deja en canales globales).

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// El PNG del launcher de Clue (el mismo que va en `clue.ico`).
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
    /// Debe llamarse en el hilo principal (el de la ventana).
    pub fn new() -> Result<Self, String> {
        let open = MenuItem::new("Abrir", true, None);
        let restart = MenuItem::new("Reiniciar host", true, None);
        let quit = MenuItem::new("Salir", true, None);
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

    /// Vacía los canales de tray-icon y devuelve lo que pidió el usuario.
    /// Un clic izquierdo (o doble clic) en el ícono equivale a "Abrir".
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
