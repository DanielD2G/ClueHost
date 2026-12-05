//! Full-screen interactive 3-step HDR display calibration HUD (`Screen::HdrCalibration`).
//!
//! Draws a minimal translucent control bar pinned to the bottom of the window so the
//! centered PQ/scRGB test pattern rendered underneath by SDL3 remains unobstructed.
//! Navigable by controller (D-pad / stick, LB/RB coarse, A next/save, B back, X reset),
//! keyboard (Arrows, Shift+Arrows / PageUp / PageDown coarse, Enter, Escape, R), and
//! mouse/touch controls.

use nightjar_policy::hdr_calibration::{CalibrationStep, format_volume_summary};

use super::*;

impl Launcher {
    /// Initializes an interactive calibration session for the current display and opens the
    /// full-screen calibration page.
    pub fn open_hdr_calibration(&mut self) {
        let existing = self.hdr_calibration_store.get(&self.current_display_id);
        self.hdr_calibration = nightjar_policy::hdr_calibration::CalibrationSession::new(existing);
        self.open(Screen::HdrCalibration);
    }

    /// Full-screen calibration overlay: handles keyboard/controller stepping and paints the
    /// translucent step header + bottom control strip over the SDL3 HDR test pattern.
    pub(super) fn hdr_calibration_overlay(
        &mut self,
        ctx: &egui::Context,
        commands: &mut Vec<Command>,
    ) {
        let (fine_delta, coarse_delta, activate, back, reset) = ctx.input(|i| {
            let shift = i.modifiers.shift;
            let mut fine = 0i32;
            let mut coarse = 0i32;
            let mut activate = false;
            let mut back = false;
            let mut reset = false;
            for event in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    ..
                } = event
                {
                    match key {
                        Key::ArrowLeft | Key::Minus => {
                            if shift {
                                coarse -= 1;
                            } else {
                                fine -= 1;
                            }
                        }
                        Key::ArrowRight | Key::Plus | Key::Equals => {
                            if shift {
                                coarse += 1;
                            } else {
                                fine += 1;
                            }
                        }
                        Key::ArrowDown | Key::PageDown => coarse -= 1,
                        Key::ArrowUp | Key::PageUp => coarse += 1,
                        Key::Enter | Key::Space => activate = true,
                        Key::Escape | Key::Backspace => back = true,
                        Key::R | Key::F2 => reset = true,
                        _ => {}
                    }
                }
            }
            (fine, coarse, activate, back, reset)
        });
        if fine_delta != 0 {
            self.hdr_calibration.step_fine(fine_delta);
            ctx.request_repaint();
        }
        if coarse_delta != 0 {
            self.hdr_calibration.step_coarse(coarse_delta);
            ctx.request_repaint();
        }
        if reset {
            self.hdr_calibration.reset_current();
            ctx.request_repaint();
        }
        let mut save_and_close = false;
        let mut clear_saved = false;
        let mut exit_calibration = false;

        if activate {
            if !self.hdr_calibration.next_step() {
                save_and_close = true;
            }
            ctx.request_repaint();
        } else if back {
            if !self.hdr_calibration.prev_step() {
                exit_calibration = true;
            }
            ctx.request_repaint();
        }

        let step = self.hdr_calibration.step;
        let volume = self.hdr_calibration.volume();
        let pattern = self.hdr_calibration.pattern();
        let has_saved = self
            .hdr_calibration_store
            .get(&self.current_display_id)
            .is_some();

        let (step_title, instruction, readout, pq10) = match step {
            CalibrationStep::MinLuminance => (
                tr("Step 1 of 3 — Minimum luminance"),
                tr("Adjust until the inner dark pattern barely disappears into the black background (0.000 nits on OLED)."),
                trf("{} nits", &[&format!("{:.3}", volume.min_nits())]),
                pattern.outer_patch.pq10,
            ),
            CalibrationStep::PeakLuminance => (
                tr("Step 2 of 3 — Peak luminance"),
                tr("Raise until the inner pattern disappears into the centered white square."),
                trf("{} nits", &[&volume.peak_nits]),
                pattern.outer_patch.pq10,
            ),
            CalibrationStep::MaxFullFrame => (
                tr("Step 3 of 3 — Full-frame brightness"),
                tr("Adjust until the inner pattern disappears into the full-screen white field."),
                trf("{} nits", &[&volume.max_fall_nits]),
                pattern.outer_patch.pq10,
            ),
        };

        let hud_bg = Color32::from_rgba_unmultiplied(12, 14, 20, 215);
        let hud_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36));
        let display_label = if self.current_display_name.is_empty() {
            tr("Current display").to_owned()
        } else {
            self.current_display_name.clone()
        };

        // Top-left compact badge: display name + SDR preview warning when OS HDR is off.
        egui::Area::new(Id::unique("hdr-cal-top"))
            .anchor(Align2::LEFT_TOP, vec2(20.0, 20.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(hud_bg)
                    .stroke(hud_stroke)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr("HDR display calibration"))
                                    .font(semibold(text::BODY))
                                    .color(Color32::WHITE),
                            );
                            ui.label(
                                RichText::new("•")
                                    .font(regular(text::CAPTION))
                                    .color(Color32::from_gray(160)),
                            );
                            ui.label(
                                RichText::new(&display_label)
                                    .font(regular(text::CAPTION))
                                    .color(Color32::from_gray(210)),
                            );
                        });
                        if !self.hdr_calibration_output_hdr {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(tr(
                                    "HDR output is off on this display — showing SDR preview. Turn on HDR in your OS display settings for accurate clip patterns.",
                                ))
                                .font(regular(text::CAPTION))
                                .color(*WARN),
                            );
                        }
                    });
            });

        // Bottom floating control bar leaving the central pattern completely unobstructed.
        egui::Area::new(Id::unique("hdr-cal-bottom"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(hud_bg)
                    .stroke(hud_stroke)
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.set_max_width(780.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(step_title)
                                    .font(semibold(text::CARD_TITLE))
                                    .color(Color32::WHITE),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(trf("PQ 10-bit: {}", &[&pq10]))
                                        .font(regular(text::CAPTION))
                                        .color(Color32::from_gray(175)),
                                );
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(&readout)
                                        .font(semibold(text::CARD_TITLE))
                                        .color(Color32::WHITE),
                                );
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(instruction)
                                .font(regular(text::CAPTION))
                                .color(Color32::from_gray(220)),
                        );
                        ui.add_space(10.0);
                        let (lo, hi) = self.hdr_calibration.current_bounds();
                        let mut raw = self.hdr_calibration.current_raw();
                        ui.horizontal(|ui| {
                            if button(ui, None, "−−", Tone::Quiet, Size::CONTROL).clicked() {
                                self.hdr_calibration.step_coarse(-1);
                            }
                            if button(ui, None, "−", Tone::Quiet, Size::CONTROL).clicked() {
                                self.hdr_calibration.step_fine(-1);
                            }
                            let slider = ui.add(
                                egui::Slider::new(&mut raw, lo..=hi)
                                    .show_value(false)
                                    .trailing_fill(true),
                            );
                            if slider.changed() {
                                self.hdr_calibration.set_current_raw(raw);
                            }
                            if button(ui, None, "+", Tone::Quiet, Size::CONTROL).clicked() {
                                self.hdr_calibration.step_fine(1);
                            }
                            if button(ui, None, "++", Tone::Quiet, Size::CONTROL).clicked() {
                                self.hdr_calibration.step_coarse(1);
                            }
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let back_label = if step == CalibrationStep::MinLuminance {
                                en("Cancel")
                            } else {
                                en("Previous")
                            };
                            if quiet_button(ui, back_label).clicked() {
                                if !self.hdr_calibration.prev_step() {
                                    exit_calibration = true;
                                }
                            }
                            if quiet_button(ui, "Reset step").clicked() {
                                self.hdr_calibration.reset_current();
                            }
                            if has_saved && quiet_button(ui, "Clear saved").clicked() {
                                clear_saved = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let next_label = if step == CalibrationStep::MaxFullFrame {
                                    en("Save calibration")
                                } else {
                                    en("Next")
                                };
                                if primary_button(ui, next_label).clicked() {
                                    if !self.hdr_calibration.next_step() {
                                        save_and_close = true;
                                    }
                                }
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(format_volume_summary(volume))
                                        .font(regular(text::CAPTION))
                                        .color(Color32::from_gray(185)),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(tr(
                                "Left/Right: fine adjust • Up/Down or LB/RB: coarse adjust • Enter/A: next or save • Esc/B: back • R/X: reset",
                            ))
                            .font(regular(text::CAPTION))
                            .color(Color32::from_gray(155)),
                        );
                    });
            });

        if save_and_close {
            let vol = self.hdr_calibration.volume();
            self.hdr_calibration_store.set(
                &self.current_display_id,
                &self.current_display_name,
                vol,
            );
            commands.push(Command::SaveHdrCalibration(vol));
            self.leave_subpage();
        } else if clear_saved {
            self.hdr_calibration_store.remove(&self.current_display_id);
            commands.push(Command::ClearHdrCalibration);
            self.leave_subpage();
        } else if exit_calibration {
            self.leave_subpage();
        }
    }
}

/// Summary text shown beside the "HDR display calibration" action row in Settings → Video.
pub(super) fn summary_for_display(
    store: &nightjar_policy::hdr_calibration::CalibrationStore,
    display_id: &str,
) -> String {
    match store.get(display_id) {
        Some(vol) => format_volume_summary(vol),
        None => tr("Not calibrated").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Profiles, Settings};
    use crate::stream_types::Display;
    use nightjar_policy::hdr_calibration::HdrCalibrationVolume;

    #[test]
    fn summary_formats_saved_and_uncalibrated_displays() {
        let mut store = nightjar_policy::hdr_calibration::CalibrationStore::default();
        assert_eq!(summary_for_display(&store, "external:tv"), "Not calibrated");
        store.set(
            "external:tv",
            "OLED TV",
            HdrCalibrationVolume {
                min_millinits: 0,
                peak_nits: 1400,
                max_fall_nits: 350,
            },
        );
        assert_eq!(
            summary_for_display(&store, "external:tv"),
            "0.000 / 1400 / 350 nits"
        );
    }

    #[test]
    fn open_hdr_calibration_loads_saved_display_volume_and_sets_screen() {
        let mut launcher = Launcher::new(
            Settings::default(),
            Profiles::default(),
            crate::shortcuts::Shortcuts::default(),
            Display {
                width: 1920,
                height: 1080,
                refresh_hz: 60.0,
                refresh_reported: true,
            },
        );
        launcher.current_display_id = "external:oled".into();
        launcher.current_display_name = "OLED TV".into();
        let saved = HdrCalibrationVolume {
            min_millinits: 5,
            peak_nits: 1600,
            max_fall_nits: 420,
        };
        launcher
            .hdr_calibration_store
            .set("external:oled", "OLED TV", saved);
        launcher.open_hdr_calibration();
        assert_eq!(launcher.screen, Screen::HdrCalibration);
        assert_eq!(launcher.hdr_calibration.volume(), saved);
        assert_eq!(launcher.hdr_calibration.step, CalibrationStep::MinLuminance);
    }
}
