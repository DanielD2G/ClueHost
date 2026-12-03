//! Tokens visuales de Clue y los derivados del diseño "Momento"
//! (`mockups/cluehost-app/option-2-momento.html`, `identity.md`). No hay otros colores:
//! blancos con alfa, la paleta de Clue, el verde del logo y el glow del fondo.

use gpui::{px, Pixels, Rgba};

/// `0xRRGGBB` con alfa `a` (0..=255) como `Rgba` constante.
const fn hex(rgb: u32, a: u8) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

/// Blanco con alfa `a` (0..=255).
const fn white(a: u8) -> Rgba {
    hex(0xFFFFFF, a)
}

pub struct Theme;

impl Theme {
    // Paleta de Clue.
    /// Fondo de la ventana `#0B0F14`.
    pub const BG: Rgba = hex(0x0B0F14, 0xFF);
    /// Centro del glow radial del fondo `#1C3550` (horneado en `assets/bg/*.png`).
    pub const BG_GLOW: Rgba = hex(0x1C3550, 0xFF);
    /// Superficie (nav, pie) `#151C27`.
    pub const SURFACE: Rgba = hex(0x151C27, 0xFF);
    /// Superficie de diálogo y menú: `#151C27` al 95 %.
    pub const SURFACE_95: Rgba = hex(0x151C27, 0xF2);
    /// Degradado de la tarjeta-portada, a 300°: de `#111822`…
    pub const CARD_GRAD_B: Rgba = hex(0x111822, 0xFF);
    /// …a `#26405C`.
    pub const CARD_GRAD_A: Rgba = hex(0x26405C, 0xFF);
    /// Acento `#7CC4FF` (foco, estado); no como relleno grande.
    pub const ACCENT: Rgba = hex(0x7CC4FF, 0xFF);
    /// Anillo del acento: `#7CC4FF` al 14 %.
    pub const ACCENT_RING: Rgba = hex(0x7CC4FF, 0x24);
    /// Brillo `#E8F1FF` al 45 %, alrededor de lo enfocado o destacado.
    pub const GLOW_SOFT: Rgba = hex(0xE8F1FF, 0x73);
    /// Verde del logo de Clue `#3DDC97`: solo "en línea / listo / éxito".
    pub const OK: Rgba = hex(0x3DDC97, 0xFF);

    // Blancos con alfa.
    /// Texto `#FFFFFF` (y relleno del botón primario).
    pub const TEXT: Rgba = white(0xFF);
    /// Texto tenue: blanco 70 %.
    pub const TEXT_DIM: Rgba = white(0xB3);
    /// Texto apagado (secciones que todavía no existen): blanco 45 %.
    pub const TEXT_FAINT: Rgba = white(0x73);
    /// Fila: blanco 8 %.
    pub const ROW: Rgba = white(0x14);
    /// Fila tenue ("Desemparejar todos", lista vacía): blanco 4 %.
    pub const ROW_DIM: Rgba = white(0x0A);
    /// Fila o botón secundario bajo el puntero, casilla del PIN con dígito: blanco 12 %.
    pub const ROW_HOVER: Rgba = white(0x1F);
    /// Botón de la ventana bajo el puntero: blanco 8 %.
    pub const CAPTION_HOVER: Rgba = white(0x14);
    /// Cerrar bajo el puntero: blanco 14 % (sin rojo: la identidad no tiene color de error).
    pub const CAPTION_CLOSE_HOVER: Rgba = white(0x24);
    /// Divisor: blanco 12 %.
    pub const DIVIDER: Rgba = white(0x1F);
    /// Chip de estado: blanco 20 %.
    pub const CHIP: Rgba = white(0x33);
    /// Chip bajo el puntero (píldora "1 solicitud"): blanco 26 %.
    pub const CHIP_HOVER: Rgba = white(0x42);
    /// Ítem seleccionado del nav: blanco 14 %.
    pub const NAV_SELECTED: Rgba = white(0x24);
    /// Borde de campo y casilla: blanco 20 %.
    pub const FIELD_BORDER: Rgba = white(0x33);
    /// Borde de diálogo y menú: blanco 16 %.
    pub const DIALOG_BORDER: Rgba = white(0x29);
    /// Texto sobre el botón primario blanco `#0B0F14`.
    pub const ON_PRIMARY: Rgba = hex(0x0B0F14, 0xFF);
    /// Primario bajo el puntero: blanco 90 %.
    pub const PRIMARY_HOVER: Rgba = white(0xE6);
    /// Primario presionado: blanco 80 %.
    pub const PRIMARY_PRESS: Rgba = white(0xCC);
    /// Primario deshabilitado: blanco 40 %.
    pub const PRIMARY_OFF: Rgba = white(0x66);

    // Forma.
    /// Radio de tarjeta y fila de preferencia: 14 px.
    pub const CARD_RADIUS: Pixels = px(14.);
    /// Radio de campo y casilla del PIN: 16 px.
    pub const FIELD_RADIUS: Pixels = px(16.);
    /// Radio del ítem del nav: 26 px.
    pub const NAV_RADIUS: Pixels = px(26.);
    /// Radio de botón (píldora completa): 30 px.
    pub const PILL_RADIUS: Pixels = px(30.);
    /// Radio de chip: 8 px.
    pub const CHIP_RADIUS: Pixels = px(8.);
    /// Alto de fila de preferencia.
    pub const ROW_HEIGHT: Pixels = px(56.);

    // Tipografía (Segoe UI Variable en Windows 11).
    /// Títulos.
    pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";
    /// Cuerpo.
    pub const FONT_TEXT: &str = "Segoe UI Variable Text";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_the_clue_palette() {
        assert_eq!(u32::from(Theme::BG), 0x0B0F14FF);
        assert_eq!(u32::from(Theme::SURFACE), 0x151C27FF);
        assert_eq!(u32::from(Theme::ROW), 0xFFFFFF14);
        assert_eq!(u32::from(Theme::DIVIDER), 0xFFFFFF1F);
        assert_eq!(u32::from(Theme::ACCENT), 0x7CC4FFFF);
        assert_eq!(u32::from(Theme::TEXT_DIM), 0xFFFFFFB3);
    }

    #[test]
    fn momento_tokens() {
        assert_eq!(u32::from(Theme::OK), 0x3DDC97FF);
        assert_eq!(u32::from(Theme::BG_GLOW), 0x1C3550FF);
        assert_eq!(u32::from(Theme::SURFACE_95), 0x151C27F2);
        assert_eq!(u32::from(Theme::CHIP), 0xFFFFFF33);
        assert_eq!(u32::from(Theme::NAV_SELECTED), 0xFFFFFF24);
        assert_eq!(u32::from(Theme::DIALOG_BORDER), 0xFFFFFF29);
        assert_eq!(u32::from(Theme::ON_PRIMARY), 0x0B0F14FF);
        assert_eq!(u32::from(Theme::PRIMARY_PRESS), 0xFFFFFFCC);
        assert_eq!(u32::from(Theme::PRIMARY_OFF), 0xFFFFFF66);
        assert_eq!(u32::from(Theme::CAPTION_HOVER), 0xFFFFFF14);
        assert_eq!(u32::from(Theme::CAPTION_CLOSE_HOVER), 0xFFFFFF24);
    }
}
