//! Tokens visuales de Clue (exactos, de Global Constraints del plan).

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

pub struct Theme;

// Todos los tokens del plan, aunque esta etapa no los use todos.
#[allow(dead_code)]
impl Theme {
    /// Fondo de la ventana `#0B0F14`.
    pub const BG: Rgba = hex(0x0B0F14, 0xFF);
    /// Superficie (nav, pie) `#151C27`.
    pub const SURFACE: Rgba = hex(0x151C27, 0xFF);
    /// Tarjeta `#1A2230`.
    pub const CARD: Rgba = hex(0x1A2230, 0xFF);
    /// Fila: blanco 8 % (`#14FFFFFF`).
    pub const ROW: Rgba = hex(0xFFFFFF, 0x14);
    /// Divisor: blanco 12 % (`#1FFFFFFF`).
    pub const DIVIDER: Rgba = hex(0xFFFFFF, 0x1F);
    /// Acento `#7CC4FF`.
    pub const ACCENT: Rgba = hex(0x7CC4FF, 0xFF);
    /// Texto `#FFFFFF`.
    pub const TEXT: Rgba = hex(0xFFFFFF, 0xFF);
    /// Texto tenue: blanco 70 %.
    pub const TEXT_DIM: Rgba = hex(0xFFFFFF, 0xB3);
    /// Brillo de foco `#E8F1FF`.
    pub const FOCUS_GLOW: Rgba = hex(0xE8F1FF, 0xFF);
    /// Radio de tarjeta: 14 px.
    pub const CARD_RADIUS: Pixels = px(14.);
    /// Alto de fila (rango 52–60 px del plan).
    pub const ROW_HEIGHT: Pixels = px(56.);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_the_clue_palette() {
        assert_eq!(u32::from(Theme::BG), 0x0B0F14FF);
        assert_eq!(u32::from(Theme::SURFACE), 0x151C27FF);
        assert_eq!(u32::from(Theme::CARD), 0x1A2230FF);
        assert_eq!(u32::from(Theme::ROW), 0xFFFFFF14);
        assert_eq!(u32::from(Theme::DIVIDER), 0xFFFFFF1F);
        assert_eq!(u32::from(Theme::ACCENT), 0x7CC4FFFF);
        assert_eq!(u32::from(Theme::TEXT_DIM), 0xFFFFFFB3);
        assert_eq!(u32::from(Theme::FOCUS_GLOW), 0xE8F1FFFF);
    }
}
