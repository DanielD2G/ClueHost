//! Immersive full-viewport Library Search stage over a deep midnight-indigo gradient with a
//! magnified liquid-glass search capsule, controller glyph badge, and quick result summary.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Align, Color32, Frame, Id, Key, Layout, Rect, Sense, Shape, Ui, Vec2, pos2, vec2};

use super::design_tokens as t;
use super::glass::{self, Material};
use super::icons::{self, Icon};
use crate::input_source::InputSource;
use crate::theme::{
    Look, ON_SURFACE, ON_SURFACE_VARIANT, bold, high_contrast, look, regular, semibold,
};

/// Translated labels passed from `ui/library.rs` so the localization scanner tracks every string.
pub(super) struct StageLabels<'a> {
    pub title: &'a str,
    pub count: String,
    pub hint: &'a str,
}

/// Full-viewport midnight-indigo vertical gradient backdrop for the active Search stage.
pub(super) fn backdrop_shapes(screen: Rect) -> Vec<Shape> {
    if high_contrast() {
        return vec![Shape::rect_filled(screen, 0.0, *crate::theme::NIGHT)];
    }
    let (top, bottom) = match look() {
        Look::Day => (t::DAY_SEARCH_SKY_TOP, t::DAY_SEARCH_SKY_BOTTOM),
        Look::Night | Look::Oled | Look::HighContrast => (t::SEARCH_SKY_TOP, t::SEARCH_SKY_BOTTOM),
    };
    let mut mesh = Mesh::with_texture(egui::TextureId::default());
    let rows = 12usize;
    let cols = 8usize;
    let mix = |a: Color32, b: Color32, t_val: f32| -> Color32 {
        let ch =
            |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t_val).round() as u8;
        Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
    };
    let day = look() == Look::Day;
    for row in 0..=rows {
        let ty = row as f32 / rows as f32;
        for col in 0..=cols {
            let tx = col as f32 / cols as f32;
            let p = screen.min + vec2(screen.width() * tx, screen.height() * ty);
            let mut c = mix(top, bottom, ty.powf(0.85));
            // Subtle atmospheric crown glow centered near top-middle on Night/OLED.
            if !day {
                let dx = (tx - 0.5) * 1.45;
                let dy = (ty - 0.14) * 1.8;
                let glow = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0).powi(2);
                let lift = (glow * 24.0).round() as u8;
                let blue_lift = (glow * 46.0).round() as u8;
                c = Color32::from_rgb(
                    c.r().saturating_add(lift / 2),
                    c.g().saturating_add(lift),
                    c.b().saturating_add(blue_lift),
                );
            }
            mesh.vertices.push(Vertex {
                pos: p,
                uv: WHITE_UV,
                color: c,
            });
        }
    }
    let stride = (cols + 1) as u32;
    for row in 0..rows as u32 {
        for col in 0..cols as u32 {
            let a = row * stride + col;
            mesh.indices
                .extend([a, a + 1, a + stride + 1, a, a + stride + 1, a + stride]);
        }
    }
    vec![Shape::mesh(mesh)]
}

/// Renders the magnified liquid-glass Search capsule and header row at the top of the Search stage.
///
/// Returns `true` if the user clicked the circular close button to exit search.
pub(super) fn stage_bar(
    ui: &mut Ui,
    query: &mut String,
    labels: &StageLabels<'_>,
    source: InputSource,
    swap_face_buttons: bool,
    blocked: bool,
) -> bool {
    let mut close_clicked = false;
    let ctx = ui.ctx().clone();
    let max_w = ui.available_width();
    let bar_w = max_w.min(760.0);

    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.spacing_mut().item_spacing.x = 12.0;

        // Circular frosted glass close button.
        let (close_slot, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
        let close_resp = ui.interact(
            close_slot,
            Id::unique("stage-search-close"),
            if blocked {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let feel = glass::feel(&ctx, &close_resp, 1.0, 1.0);
        let r = close_slot.height() / 2.0;
        let mut shapes = Vec::new();
        glass::without_backdrop(&mut shapes, &ctx, close_slot, r, Material::Chrome);
        super::lift_shapes(&mut shapes, &ctx, close_slot, r, feel.hovered, feel.pressed);
        shapes.extend(icons::shapes(
            Icon::Close,
            Rect::from_center_size(close_slot.center(), Vec2::splat(16.0)),
            *ON_SURFACE,
        ));
        if feel.focused {
            glass::focus(&mut shapes, &ctx, close_slot, r, false);
        }
        ui.painter().extend(shapes);
        if close_resp.clicked() {
            close_clicked = true;
        }

        ui.label(
            egui::RichText::new(labels.title)
                .font(bold(26.0))
                .color(*ON_SURFACE),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(&labels.count)
                    .font(semibold(13.0))
                    .color(*ON_SURFACE_VARIANT),
            );
        });
    });

    ui.add_space(12.0);

    // Magnified liquid-glass search capsule.
    let pill_h = 54.0;
    let (pill_rect, _) = ui.allocate_exact_size(vec2(bar_w, pill_h), Sense::hover());
    let r = pill_h / 2.0;
    let mut bg = Vec::new();
    glass::without_backdrop(&mut bg, &ctx, pill_rect, r, Material::Chrome);
    if !high_contrast() {
        // Extra crisp top catchlight for the magnified hero capsule.
        let glow_rim = glass::gradient(
            pill_rect,
            180.0,
            &[
                (0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 76)),
                (0.45, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
                (1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14)),
            ],
        );
        glass::rim(&mut bg, &ctx, pill_rect, r, 1.25, &glow_rim);
    }
    ui.painter().extend(bg);

    let icon_rect = Rect::from_center_size(
        pos2(pill_rect.left() + 28.0, pill_rect.center().y),
        Vec2::splat(21.0),
    );
    icons::paint(ui.painter(), Icon::Search, icon_rect, *ON_SURFACE);

    // Right-side badge: controller glyph pill + optional clear button.
    let mut right_edge = pill_rect.right() - 14.0;
    let badge_w = 34.0;
    let badge_rect = Rect::from_center_size(
        pos2(right_edge - badge_w / 2.0, pill_rect.center().y),
        vec2(badge_w, 30.0),
    );
    let mut badge_shapes = Vec::new();
    glass::control(&mut badge_shapes, &ctx, badge_rect, 15.0);
    ui.painter().extend(badge_shapes);
    match source {
        InputSource::Pad(_) => {
            ui.scope_builder(egui::UiBuilder::new().max_rect(badge_rect), |ui| {
                ui.centered_and_justified(|ui| {
                    crate::glyphs::show(ui, &source.more(swap_face_buttons));
                });
            });
        }
        _ => {
            icons::paint(
                ui.painter(),
                Icon::Controller,
                Rect::from_center_size(badge_rect.center(), Vec2::splat(16.0)),
                *ON_SURFACE_VARIANT,
            );
        }
    }
    right_edge = badge_rect.left() - 8.0;

    if !query.is_empty() && !blocked {
        let clear_rect = Rect::from_center_size(
            pos2(right_edge - 14.0, pill_rect.center().y),
            Vec2::splat(28.0),
        );
        let clear_resp = ui.interact(clear_rect, Id::unique("stage-search-clear"), Sense::click());
        let feel = glass::feel(&ctx, &clear_resp, 1.0, 1.0);
        if feel.hovered || feel.pressed {
            let mut hl = Vec::new();
            super::lift_shapes(&mut hl, &ctx, clear_rect, 14.0, feel.hovered, feel.pressed);
            ui.painter().extend(hl);
        }
        icons::paint(
            ui.painter(),
            Icon::Close,
            Rect::from_center_size(clear_rect.center(), Vec2::splat(14.0)),
            *ON_SURFACE_VARIANT,
        );
        if clear_resp.clicked() {
            query.clear();
        }
        right_edge = clear_rect.left() - 8.0;
    }

    let field_rect = Rect::from_min_max(
        pos2(icon_rect.right() + 12.0, pill_rect.top() + 2.0),
        pos2(
            right_edge.max(icon_rect.right() + 60.0),
            pill_rect.bottom() - 2.0,
        ),
    );
    let field_id = Id::unique("stage-search-input");
    let edit = egui::TextEdit::singleline(query)
        .id(field_id)
        .interactive(!blocked)
        .frame(Frame::NONE)
        .hint_text(super::widgets::hint(labels.hint, regular(18.0)))
        .font(regular(18.0))
        .text_color(*ON_SURFACE)
        .margin(egui::Margin::ZERO)
        .align(egui::Align2::LEFT_CENTER)
        .min_size(field_rect.size())
        .desired_width(field_rect.width());
    let resp = ui.put(field_rect, edit);
    if resp.has_focus() {
        super::widgets::paint_focus_ring(ui.painter(), pill_rect, r as u8);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
            ui.memory_mut(|m| m.surrender_focus(field_id));
        }
    }

    ui.add_space(14.0);
    close_clicked
}
