//! Modular Game Detail cards: editorial synopsis, IGDB circular rating rings, and specs/time-to-beat
//! rendered on Smoked Obsidian / Alabaster Mineral detail surfaces.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Align2, Color32, Context, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use nightjar_policy::game_info::cache::Facts;

use super::design_tokens as t;
use super::glass;
use crate::theme::{
    Look, ON_SURFACE, ON_SURFACE_VARIANT, bold, high_contrast, look, regular, semibold,
};

/// Translated labels and pre-formatted rows passed from `ui/game.rs` so the localization table
/// scanner tracks every visible string in these modular detail cards.
pub(super) struct DetailCardData<'a> {
    pub more_details: &'a str,
    pub rating_title: &'a str,
    pub member_label: &'a str,
    pub member_count: Option<String>,
    pub critic_label: &'a str,
    pub critic_count: Option<String>,
    pub synopsis_title: &'a str,
    pub spec_rows: Vec<(String, String)>,
}

const CARD_RADIUS: f32 = 20.0;
const CARD_PAD: f32 = 18.0;
const CARD_GAP: f32 = 14.0;
const RING_DIAMETER: f32 = 72.0;
const RING_STROKE: f32 = 5.5;

/// Returns whether `facts` has any content to show in the modular `More details` cards.
pub(super) fn has_detail_cards(facts: &Facts) -> bool {
    !facts.is_empty()
}

/// Formats an IGDB rating/review count compactly (e.g. `394200` -> `"394k"`, `12500` -> `"12.5k"`).
pub(super) fn format_count(count: u32) -> String {
    if count >= 1_000_000 {
        let m = count as f64 / 1_000_000.0;
        if m >= 10.0 {
            format!("{:.0}M", m)
        } else {
            format!("{:.1}M", m)
        }
    } else if count >= 100_000 {
        format!("{}k", (count + 500) / 1_000)
    } else if count >= 1_000 {
        let k = count as f64 / 1_000.0;
        let rounded = (k * 10.0).round() / 10.0;
        if (rounded - rounded.round()).abs() < 0.05 {
            format!("{:.0}k", rounded)
        } else {
            format!("{:.1}k", rounded)
        }
    } else {
        count.to_string()
    }
}

/// Semantic arc color for a 0–100 score in the active [`Look`].
pub(super) fn rating_color(score: u8) -> Color32 {
    let day = look() == Look::Day;
    if score >= 75 {
        if day {
            t::DAY_RATING_GOOD
        } else {
            t::RATING_GOOD
        }
    } else if score >= 50 {
        if day {
            t::DAY_RATING_MID
        } else {
            t::RATING_MID
        }
    } else if day {
        t::DAY_RATING_LOW
    } else {
        t::RATING_LOW
    }
}

/// Paints a modular detail card container (`DETAIL_CARD_FILL` + crisp 1 px specular rim).
fn paint_card_box(ui: &Ui, rect: Rect) {
    let ctx = ui.ctx();
    let mut out = Vec::new();
    if high_contrast() {
        glass::solid(&mut out, ctx, rect, CARD_RADIUS, t::SOLID_GROUP_FILL);
        glass::rim(&mut out, ctx, rect, CARD_RADIUS, 1.5, &|_| t::HC_COLOR_RIM);
    } else if look() == Look::Day {
        glass::solid(&mut out, ctx, rect, CARD_RADIUS, t::DAY_DETAIL_CARD_FILL);
        glass::rim(&mut out, ctx, rect, CARD_RADIUS, 1.0, &|_| {
            t::DAY_DETAIL_CARD_RIM
        });
    } else {
        glass::solid(&mut out, ctx, rect, CARD_RADIUS, t::DETAIL_CARD_FILL);
        let top_catch = Color32::from_rgba_unmultiplied(255, 255, 255, 42);
        let rim_grad = glass::gradient(
            rect,
            180.0,
            &[
                (0.0, top_catch),
                (0.35, t::DETAIL_CARD_RIM),
                (1.0, t::DETAIL_CARD_RIM),
            ],
        );
        glass::rim(&mut out, ctx, rect, CARD_RADIUS, 1.0, &rim_grad);
    }
    ui.painter().extend(out);
}

/// Builds the anti-aliased circular arc ring gauge shapes for a `0..=100` score.
pub(super) fn rating_ring_shapes(
    ctx: &Context,
    center: Pos2,
    diameter: f32,
    stroke_w: f32,
    score: u8,
) -> Vec<Shape> {
    let mut out = Vec::new();
    let clamped = score.min(100);
    let radius = (diameter - stroke_w) / 2.0;
    let track = if high_contrast() {
        t::HC_COLOR_RIM.gamma_multiply(0.35)
    } else if look() == Look::Day {
        t::DAY_RATING_RING_TRACK
    } else {
        t::RATING_RING_TRACK
    };
    out.push(Shape::circle_stroke(
        center,
        radius,
        Stroke::new(stroke_w, track),
    ));

    if clamped > 0 {
        let color = rating_color(clamped);
        let sweep = (f32::from(clamped) / 100.0) * TAU;
        let steps = ((sweep / TAU * 64.0).ceil() as usize).max(8);
        let start_a = -FRAC_PI_2;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start_a + sweep * (i as f32 / steps as f32);
                center + vec2(radius * a.cos(), radius * a.sin())
            })
            .collect();
        let cap_r = stroke_w * 0.48;
        if let Some(&first) = pts.first() {
            out.push(Shape::circle_filled(first, cap_r, color));
        }
        if let Some(&last) = pts.last() {
            out.push(Shape::circle_filled(last, cap_r, color));
        }
        out.push(Shape::line(pts, Stroke::new(stroke_w, color)));
    }

    let galley = ctx.fonts_mut(|f| f.layout_no_wrap(clamped.to_string(), bold(22.0), *ON_SURFACE));
    out.push(Shape::galley(
        center - galley.size() / 2.0,
        galley,
        *ON_SURFACE,
    ));
    out
}

/// Paints the `More details` heading and modular obsidian detail cards in `area`.
/// Returns the bottom y coordinate reached.
pub(super) fn paint_more_details(
    ui: &Ui,
    facts: &Facts,
    data: &DetailCardData<'_>,
    left: f32,
    right: f32,
    mut y: f32,
) -> f32 {
    if !has_detail_cards(facts) {
        return y;
    }
    let width = (right - left).max(160.0);

    // Section heading in Figtree Bold.
    let heading = ui.painter().layout_no_wrap(
        data.more_details.to_owned(),
        bold(t::TYPE_SECTION_SIZE),
        *ON_SURFACE,
    );
    ui.painter()
        .galley(pos2(left, y), heading.clone(), *ON_SURFACE);
    y += heading.size().y + 12.0;

    // 1. IGDB Ratings card with circular arc ring gauges.
    if facts.rating.is_some() || facts.aggregated_rating.is_some() {
        y = paint_ratings_card(ui, facts, data, left, width, y) + CARD_GAP;
    }

    // 2. Editorial Synopsis card.
    if let Some(summary) = facts
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        y = paint_synopsis_card(ui, data.synopsis_title, summary, left, width, y) + CARD_GAP;
    }

    // 3. Specs & Time to Beat card.
    if !data.spec_rows.is_empty() {
        y = paint_specs_card(ui, &data.spec_rows, left, width, y) + CARD_GAP;
    }

    y
}

fn paint_ratings_card(
    ui: &Ui,
    facts: &Facts,
    data: &DetailCardData<'_>,
    left: f32,
    width: f32,
    top: f32,
) -> f32 {
    let ctx = ui.ctx();
    let title = ui
        .painter()
        .layout_no_wrap(data.rating_title.to_owned(), bold(16.0), *ON_SURFACE);
    let source =
        ui.painter()
            .layout_no_wrap("IGDB.com".to_owned(), regular(12.5), *ON_SURFACE_VARIANT);

    let header_h = title.size().y.max(source.size().y);
    let gauge_block_h = RING_DIAMETER + 42.0;
    let card_h = CARD_PAD + header_h + 16.0 + gauge_block_h + CARD_PAD;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, card_h));
    paint_card_box(ui, rect);

    let title_y = rect.top() + CARD_PAD;
    ui.painter()
        .galley(pos2(rect.left() + CARD_PAD, title_y), title, *ON_SURFACE);
    ui.painter().galley(
        pos2(rect.right() - CARD_PAD - source.size().x, title_y + 2.0),
        source,
        *ON_SURFACE_VARIANT,
    );

    let mut gauges: Vec<(u8, String, Option<String>)> = Vec::new();
    if let Some(score) = facts.rating {
        gauges.push((
            score,
            data.member_label.to_owned(),
            data.member_count.clone(),
        ));
    }
    if let Some(score) = facts.aggregated_rating {
        gauges.push((
            score,
            data.critic_label.to_owned(),
            data.critic_count.clone(),
        ));
    }

    let inner_w = width - 2.0 * CARD_PAD;
    let col_w = inner_w / gauges.len().max(1) as f32;
    let ring_cy = title_y + header_h + 16.0 + RING_DIAMETER / 2.0;
    for (idx, (score, label, sub)) in gauges.into_iter().enumerate() {
        let cx = rect.left() + CARD_PAD + col_w * (idx as f32 + 0.5);
        let shapes = rating_ring_shapes(ctx, pos2(cx, ring_cy), RING_DIAMETER, RING_STROKE, score);
        ui.painter().extend(shapes);

        let label_y = ring_cy + RING_DIAMETER / 2.0 + 10.0;
        ui.painter().text(
            pos2(cx, label_y),
            Align2::CENTER_TOP,
            label,
            semibold(13.5),
            *ON_SURFACE,
        );
        if let Some(sub) = sub {
            ui.painter().text(
                pos2(cx, label_y + 18.0),
                Align2::CENTER_TOP,
                sub,
                regular(12.0),
                *ON_SURFACE_VARIANT,
            );
        }
    }

    rect.bottom()
}

fn paint_synopsis_card(
    ui: &Ui,
    title_text: &str,
    summary: &str,
    left: f32,
    width: f32,
    top: f32,
) -> f32 {
    let inner_w = (width - 2.0 * CARD_PAD).max(80.0);
    let title = ui
        .painter()
        .layout_no_wrap(title_text.to_owned(), bold(16.0), *ON_SURFACE);
    let format = egui::TextFormat {
        font_id: regular(14.5),
        color: *ON_SURFACE_VARIANT,
        line_height: Some(21.0),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::single_section(summary.to_owned(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: inner_w,
        max_rows: 6,
        break_anywhere: false,
        overflow_character: Some('\u{2026}'),
    };
    let body = ui.painter().layout_job(job);
    let card_h = CARD_PAD + title.size().y + 10.0 + body.size().y + CARD_PAD;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, card_h));
    paint_card_box(ui, rect);

    let title_y = rect.top() + CARD_PAD;
    ui.painter().galley(
        pos2(rect.left() + CARD_PAD, title_y),
        title.clone(),
        *ON_SURFACE,
    );
    ui.painter().galley(
        pos2(rect.left() + CARD_PAD, title_y + title.size().y + 10.0),
        body,
        *ON_SURFACE_VARIANT,
    );
    rect.bottom()
}

fn paint_specs_card(ui: &Ui, rows: &[(String, String)], left: f32, width: f32, top: f32) -> f32 {
    let inner_w = (width - 2.0 * CARD_PAD).max(80.0);
    let mut laid = Vec::with_capacity(rows.len());
    let mut content_h = 0.0;
    for (idx, (k, v)) in rows.iter().enumerate() {
        let key_g = ui
            .painter()
            .layout_no_wrap(k.clone(), semibold(12.5), *ON_SURFACE_VARIANT);
        let val_g = ui
            .painter()
            .layout(v.clone(), semibold(14.5), *ON_SURFACE, inner_w);
        let row_h = key_g.size().y + 3.0 + val_g.size().y;
        if idx > 0 {
            content_h += 12.0;
        }
        content_h += row_h;
        laid.push((key_g, val_g, row_h));
    }
    let card_h = CARD_PAD + content_h + CARD_PAD;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, card_h));
    paint_card_box(ui, rect);

    let mut cur_y = rect.top() + CARD_PAD;
    for (idx, (key_g, val_g, row_h)) in laid.into_iter().enumerate() {
        if idx > 0 {
            ui.painter().hline(
                rect.left() + CARD_PAD..=rect.right() - CARD_PAD,
                cur_y - 6.0,
                Stroke::new(1.0, crate::theme::shade::TINT_SEPARATOR.get()),
            );
        }
        let key_h = key_g.size().y;
        ui.painter().galley(
            pos2(rect.left() + CARD_PAD, cur_y),
            key_g,
            *ON_SURFACE_VARIANT,
        );
        ui.painter().galley(
            pos2(rect.left() + CARD_PAD, cur_y + key_h + 3.0),
            val_g,
            *ON_SURFACE,
        );
        cur_y += row_h + 12.0;
    }

    rect.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_rating_counts_compactly() {
        assert_eq!(format_count(42), "42");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1k");
        assert_eq!(format_count(12_500), "12.5k");
        assert_eq!(format_count(394_200), "394k");
        assert_eq!(format_count(1_450_000), "1.4M");
    }

    #[test]
    fn rating_colors_follow_thresholds() {
        crate::theme::own_palette();
        assert_eq!(rating_color(92), t::RATING_GOOD);
        assert_eq!(rating_color(75), t::RATING_GOOD);
        assert_eq!(rating_color(64), t::RATING_MID);
        assert_eq!(rating_color(38), t::RATING_LOW);
    }

    #[test]
    fn rating_ring_shapes_stay_within_diameter() {
        crate::theme::own_palette();
        let ctx = Context::default();
        let center = pos2(120.0, 120.0);
        let mut shapes = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            shapes = rating_ring_shapes(ui.ctx(), center, 72.0, 5.5, 88);
        });
        out.textures_delta.clear();
        assert!(shapes.len() >= 4, "track, caps, arc, and score text");
        let box_rect = Rect::from_center_size(center, vec2(72.0, 72.0)).expand(2.0);
        for shape in shapes {
            let b = shape.visual_bounding_rect();
            assert!(
                box_rect.contains_rect(b),
                "ring spilled: {b:?} vs {box_rect:?}"
            );
        }
    }
}
