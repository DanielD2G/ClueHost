//! Reusable inverted crisp-white popover menu and dropdown trigger pill.
//!
//! Uses `POPOVER_*` design tokens (crisp white with deep ink on Night/OLED, deep obsidian with
//! crisp white ink on Day, pure white/black in High Contrast) with full keyboard and gamepad
//! Up/Down/Enter/Escape navigation.

use egui::{
    Align, Align2, Color32, Context, CornerRadius, Id, Key, Order, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::design_tokens as t;
use super::feedback_hook;
use super::glass::{self, Material};
use super::icons::{self, Icon};
use super::store_badges::{self, StoreKind};
use crate::theme::{Look, ON_SURFACE, high_contrast, look, regular, semibold};

/// Resolved palette for the inverted popover surface in the active [`Look`].
#[derive(Clone, Copy, Debug)]
pub struct PopoverPalette {
    pub fill: Color32,
    pub ink: Color32,
    pub ink_secondary: Color32,
    pub selected_fill: Color32,
    pub selected_ink: Color32,
    pub hover_fill: Color32,
    pub separator: Color32,
    pub shadow: Color32,
}

impl PopoverPalette {
    pub fn current() -> Self {
        match look() {
            Look::HighContrast => Self {
                fill: t::HC_POPOVER_FILL,
                ink: t::HC_POPOVER_INK,
                ink_secondary: t::HC_POPOVER_INK_SECONDARY,
                selected_fill: t::HC_POPOVER_SELECTED_FILL,
                selected_ink: t::HC_POPOVER_SELECTED_INK,
                hover_fill: Color32::from_gray(232),
                separator: Color32::BLACK,
                shadow: Color32::TRANSPARENT,
            },
            Look::Day => Self {
                fill: t::DAY_POPOVER_FILL,
                ink: t::DAY_POPOVER_INK,
                ink_secondary: t::DAY_POPOVER_INK_SECONDARY,
                selected_fill: t::DAY_POPOVER_SELECTED_FILL,
                selected_ink: t::DAY_POPOVER_SELECTED_INK,
                hover_fill: Color32::from_rgb(28, 32, 43),
                separator: t::DAY_POPOVER_SEPARATOR,
                shadow: Color32::from_black_alpha(96),
            },
            Look::Night | Look::Oled => Self {
                fill: t::POPOVER_FILL,
                ink: t::POPOVER_INK,
                ink_secondary: t::POPOVER_INK_SECONDARY,
                selected_fill: t::POPOVER_SELECTED_FILL,
                selected_ink: t::POPOVER_SELECTED_INK,
                hover_fill: Color32::from_rgb(242, 244, 249),
                separator: t::POPOVER_SEPARATOR,
                shadow: t::POPOVER_SHADOW,
            },
        }
    }
}

/// Optional leading graphic on a popover item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverLeading {
    None,
    Icon(Icon),
    Store(StoreKind),
}

/// One selectable entry inside an inverted popover menu.
#[derive(Clone, Debug)]
pub struct PopoverItem {
    pub id: String,
    pub label: String,
    pub count: Option<usize>,
    pub selected: bool,
    pub leading: PopoverLeading,
}

/// Draws a filter/sort dropdown trigger pill.
///
/// When `open` or `inverted` is true, renders as a crisp inverted pill (`POPOVER_FILL` +
/// `POPOVER_INK`); otherwise renders as a frosted liquid-glass pill with a luminous rim.
pub fn trigger(
    ui: &mut Ui,
    id: Id,
    label: &str,
    count: Option<usize>,
    open: bool,
    inverted: bool,
) -> Response {
    let palette = PopoverPalette::current();
    let use_inverted = open || inverted;
    let ink = if use_inverted {
        palette.ink
    } else {
        *ON_SURFACE
    };
    let font = semibold(14.0);
    let text = match count {
        Some(n) => format!("{label} ({n})"),
        None => label.to_owned(),
    };
    let galley = ui.painter().layout_no_wrap(text, font, ink);
    let height = 38.0;
    let width = (galley.size().x + 48.0).max(110.0);
    let (slot, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let response = ui.interact(slot, id, Sense::click());
    let feel = glass::feel(ui.ctx(), &response, t::FOCUS_SCALE_CONTROL, 1.0);
    let rect = glass::scaled_rect(slot, feel.scale);
    let r = rect.height() / 2.0;

    let mut shapes = Vec::new();
    if use_inverted {
        if !high_contrast() {
            glass::soft(
                &mut shapes,
                ui.ctx(),
                rect.translate(vec2(0.0, 4.0)),
                r,
                16.0,
                palette.shadow.gamma_multiply(0.5),
            );
        }
        glass::solid(&mut shapes, ui.ctx(), rect, r, palette.fill);
        if high_contrast() {
            glass::rim(&mut shapes, ui.ctx(), rect, r, 2.0, &|_| Color32::BLACK);
        }
    } else {
        glass::without_backdrop(&mut shapes, ui.ctx(), rect, r, Material::Chip);
        let lift = if feel.pressed {
            crate::theme::shade::PRESS_FILL_LIFT.get()
        } else if feel.hovered {
            crate::theme::shade::HOVER_FILL_LIFT.get()
        } else {
            Color32::TRANSPARENT
        };
        if lift.a() > 0 {
            glass::solid(&mut shapes, ui.ctx(), rect, r, lift);
        }
    }
    if feel.focused {
        glass::focus(&mut shapes, ui.ctx(), rect, r, false);
    }

    let text_pos = pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0);
    shapes.push(Shape::galley(text_pos, galley, ink));
    let chevron_rect =
        Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(14.0, 14.0));
    let chevron = if open { Icon::Up } else { Icon::Down };
    shapes.extend(icons::shapes(chevron, chevron_rect, ink));

    if feel.focused {
        glass::defer_focused(ui, shapes);
    } else {
        ui.painter().extend(shapes);
    }
    if response.clicked() {
        feedback_hook::report(
            ui.ctx(),
            nightjar_policy::ui_feedback_contract::Event::Confirm,
        );
    }
    response
}

/// Renders an open inverted popover menu anchored under `anchor`.
///
/// Returns `Some(index)` when the user selects an item, and updates `*open` to `false` on select,
/// Escape, or outside click. Supports keyboard and gamepad Up/Down/Enter/Escape navigation.
pub fn menu(
    ctx: &Context,
    id: Id,
    anchor: Rect,
    items: &[PopoverItem],
    open: &mut bool,
) -> Option<usize> {
    if !*open || items.is_empty() {
        return None;
    }
    let palette = PopoverPalette::current();
    let screen = ctx.content_rect();
    let row_h = 40.0;
    let row_gap = 2.0;
    let pad_y = 8.0;
    let pad_x = 8.0;
    let width = anchor.width().max(236.0).min(screen.width() - 24.0);
    let max_h = (screen.height() - 48.0).max(row_h * 3.0);
    let content_h =
        items.len() as f32 * row_h + (items.len().saturating_sub(1) as f32) * row_gap + pad_y * 2.0;
    let height = content_h.min(max_h);

    let x = anchor
        .left()
        .clamp(12.0, (screen.right() - width - 12.0).max(12.0));
    let below_y = anchor.bottom() + 8.0;
    let y = if below_y + height <= screen.bottom() - 12.0 {
        below_y
    } else {
        (anchor.top() - height - 8.0).max(12.0)
    };
    let popup_rect = Rect::from_min_size(pos2(x, y), vec2(width, height));

    let init_id = id.with("init-focus");
    let needs_init = ctx.data(|d| !d.get_temp::<bool>(init_id).unwrap_or(false));
    let item_ids: Vec<Id> = items
        .iter()
        .enumerate()
        .map(|(i, item)| id.with(("row", i, &item.id)))
        .collect();

    if needs_init {
        let focus_idx = items.iter().position(|it| it.selected).unwrap_or(0);
        ctx.memory_mut(|m| m.request_focus(item_ids[focus_idx]));
        ctx.data_mut(|d| d.insert_temp(init_id, true));
    }

    // Escape dismisses cleanly and returns focus to trigger.
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        *open = false;
        ctx.data_mut(|d| d.remove::<bool>(init_id));
        ctx.memory_mut(|m| m.request_focus(id));
        feedback_hook::report(ctx, nightjar_policy::ui_feedback_contract::Event::Back);
        return None;
    }

    // Intercept Up / Down inside the popover so keyboard & gamepad stay strictly within the menu.
    let focused_idx = ctx
        .memory(|m| m.focused())
        .and_then(|f| item_ids.iter().position(|candidate| *candidate == f));
    if let Some(cur) = focused_idx {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
            let next = (cur + 1) % item_ids.len();
            ctx.memory_mut(|m| m.request_focus(item_ids[next]));
            feedback_hook::report(ctx, nightjar_policy::ui_feedback_contract::Event::FocusTick);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
            let prev = if cur == 0 {
                item_ids.len() - 1
            } else {
                cur - 1
            };
            ctx.memory_mut(|m| m.request_focus(item_ids[prev]));
            feedback_hook::report(ctx, nightjar_policy::ui_feedback_contract::Event::FocusTick);
        }
    }

    let mut chosen = None;
    let area = egui::Area::new(id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(popup_rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_min_size(popup_rect.size());
            ui.set_max_size(popup_rect.size());
            let r = 18.0;
            let mut bg = Vec::new();
            if !high_contrast() {
                glass::soft(
                    &mut bg,
                    ui.ctx(),
                    popup_rect.translate(vec2(0.0, 12.0)),
                    r,
                    32.0,
                    palette.shadow,
                );
            }
            glass::solid(&mut bg, ui.ctx(), popup_rect, r, palette.fill);
            let border_w = if high_contrast() { 2.0 } else { 1.0 };
            glass::rim(&mut bg, ui.ctx(), popup_rect, r, border_w, &|_| {
                palette.separator
            });
            ui.painter().extend(bg);

            let inner = popup_rect.shrink2(vec2(pad_x, pad_y));
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (idx, item) in items.iter().enumerate() {
                            let row_w = ui.available_width();
                            let (row_rect, _) =
                                ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());
                            let row_id = item_ids[idx];
                            let resp = ui.interact(row_rect, row_id, Sense::click());
                            let focused = resp.has_focus();
                            let hovered = resp.hovered();

                            let fill = if item.selected {
                                Some(palette.selected_fill)
                            } else if hovered || focused {
                                Some(palette.hover_fill)
                            } else {
                                None
                            };
                            if let Some(bg_fill) = fill {
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(12), bg_fill);
                            }
                            if focused {
                                let ring_color = palette.ink;
                                ui.painter().rect_stroke(
                                    row_rect.shrink(1.0),
                                    CornerRadius::same(12),
                                    Stroke::new(
                                        if high_contrast() { 3.0 } else { 2.0 },
                                        ring_color,
                                    ),
                                    StrokeKind::Inside,
                                );
                            }

                            let ink = if item.selected {
                                palette.selected_ink
                            } else {
                                palette.ink
                            };
                            let mut cursor_x = row_rect.left() + 12.0;
                            match item.leading {
                                PopoverLeading::None => {}
                                PopoverLeading::Icon(ic) => {
                                    let r = Rect::from_center_size(
                                        pos2(cursor_x + 8.0, row_rect.center().y),
                                        vec2(16.0, 16.0),
                                    );
                                    icons::paint(ui.painter(), ic, r, ink);
                                    cursor_x += 26.0;
                                }
                                PopoverLeading::Store(kind) => {
                                    let r = Rect::from_center_size(
                                        pos2(cursor_x + 8.0, row_rect.center().y),
                                        vec2(16.0, 16.0),
                                    );
                                    store_badges::paint_glyph(ui.painter(), r, kind, ink);
                                    cursor_x += 26.0;
                                }
                            }

                            let right_pad = if item.selected { 32.0 } else { 12.0 };
                            let count_w = if let Some(n) = item.count {
                                let g = ui.painter().layout_no_wrap(
                                    n.to_string(),
                                    regular(13.0),
                                    palette.ink_secondary,
                                );
                                let w = g.size().x;
                                ui.painter().galley(
                                    pos2(
                                        row_rect.right() - right_pad - w,
                                        row_rect.center().y - g.size().y / 2.0,
                                    ),
                                    g,
                                    palette.ink_secondary,
                                );
                                w + 10.0
                            } else {
                                0.0
                            };

                            if item.selected {
                                let check_rect = Rect::from_center_size(
                                    pos2(row_rect.right() - 16.0, row_rect.center().y),
                                    vec2(14.0, 14.0),
                                );
                                icons::paint(ui.painter(), Icon::Check, check_rect, ink);
                            }

                            let label_font = if item.selected {
                                semibold(14.0)
                            } else {
                                regular(14.0)
                            };
                            let max_label_w =
                                (row_rect.right() - right_pad - count_w - cursor_x).max(40.0);
                            let mut job = egui::text::LayoutJob::single_section(
                                item.label.clone(),
                                egui::TextFormat::simple(label_font, ink),
                            );
                            job.wrap = egui::text::TextWrapping {
                                max_width: max_label_w,
                                max_rows: 1,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let galley = ui.painter().layout_job(job);
                            ui.painter().galley(
                                pos2(cursor_x, row_rect.center().y - galley.size().y / 2.0),
                                galley,
                                ink,
                            );

                            let activated = resp.clicked()
                                || (focused
                                    && ctx.input_mut(|i| {
                                        i.consume_key(egui::Modifiers::NONE, Key::Enter)
                                            || i.consume_key(egui::Modifiers::NONE, Key::Space)
                                    }));
                            if activated {
                                chosen = Some(idx);
                            }
                        }
                    });
            });
        });

    if chosen.is_some() {
        *open = false;
        ctx.data_mut(|d| d.remove::<bool>(init_id));
        ctx.memory_mut(|m| m.request_focus(id));
        feedback_hook::report(ctx, nightjar_policy::ui_feedback_contract::Event::Confirm);
        return chosen;
    }

    // Click outside closes the popover cleanly.
    let clicked_outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
    });
    if clicked_outside {
        *open = false;
        ctx.data_mut(|d| d.remove::<bool>(init_id));
    }

    let _ = (Align::Center, Align2::LEFT_CENTER);
    None
}

/// Resets cached popover focus initialization when closing programmatically.
pub fn reset_focus_state(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove::<bool>(id.with("init-focus")));
}
