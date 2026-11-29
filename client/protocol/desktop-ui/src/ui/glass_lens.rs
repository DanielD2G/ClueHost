//! Edge refraction band hook (disabled in Nightjar 7.0 "Obsidian Ruby" for restrained Smoked
//! Obsidian surfaces with zero heavy lens refraction).

use egui::{Context, Shape};

use super::glass::{Material, Recipe, Tier};

/// Width factor retained for API compatibility with callers.
#[allow(dead_code)]
pub const WIDTH_FACTOR: f32 = 2.25;
#[allow(dead_code)]
pub const EDGE_STRENGTH: f32 = 0.0;
#[allow(dead_code)]
pub const SIDE_SHARE: f32 = 0.0;

/// Restrained Obsidian Ruby surfaces use crisp 1 px hairlines with zero refracted lens band.
#[allow(dead_code)]
pub fn band(_material: Material, _tier: Tier) -> Option<(f32, f32)> {
    None
}

/// No-op in Obsidian Ruby (zero heavy lens refraction).
pub fn paint(
    _out: &mut Vec<Shape>,
    _ctx: &Context,
    _rect: egui::Rect,
    _r: f32,
    _material: Material,
    _tier: Tier,
    _recipe: &Recipe,
) {
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{own_look, Look};

    #[test]
    fn obsidian_ruby_disables_lens_refraction_for_every_material_and_tier() {
        for look in [Look::Night, Look::Day, Look::Oled, Look::HighContrast] {
            own_look(look);
            for material in [Material::Chrome, Material::Panel, Material::Menu, Material::Chip] {
                for tier in [Tier::Lens, Tier::Live, Tier::Baked, Tier::Solid] {
                    assert_eq!(band(material, tier), None, "{look:?} {material:?} on {tier:?}");
                }
            }
        }
        crate::theme::own_palette();
    }

    #[test]
    fn paint_emits_no_lens_shapes() {
        crate::theme::own_palette();
        let ctx = Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(40.0, 20.0), egui::vec2(400.0, 48.0));
        let recipe = super::super::glass::recipe(Material::Chrome, Tier::Lens);
        let mut out = Vec::new();
        paint(&mut out, &ctx, rect, 24.0, Material::Chrome, Tier::Lens, &recipe);
        paint(&mut out, &ctx, rect, 24.0, Material::Panel, Tier::Lens, &recipe);
        assert!(out.is_empty(), "Obsidian Ruby paints zero lens refraction bands");
    }
}
