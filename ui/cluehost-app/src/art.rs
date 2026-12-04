//! The library's drawn art, as the mockup builds it from tokens: the hero's glows and dot grid,
//! the monitor + tablet illustration (which changes with the state), a device's silhouette and
//! the app cover capsules. gpui has no radial gradients, masks or patterns, so each piece is a
//! small SVG written with the theme's colors and rasterized by gpui's SVG image path; images
//! are cached per variant (and per width for the full-bleed backgrounds).

use crate::theme::Theme;
use gpui::{Image, ImageFormat, Rgba};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

/// Height of the Pair / Apps hero.
pub const HERO_H: f32 = 232.;
/// Size of the illustration, drawn `ART_RIGHT` px from the hero's right edge.
pub const ART_W: f32 = 560.;
pub const ART_RIGHT: f32 = 28.;
/// Height of Settings' (and Logs', Maintenance's) hero strip.
pub const STRIP_H: f32 = 124.;

/// `#RRGGBB` of a token.
pub fn hex(c: Rgba) -> String {
    let to = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02X}{:02X}{:02X}", to(c.r), to(c.g), to(c.b))
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

fn cached(key: String, make: impl FnOnce() -> String) -> Arc<Image> {
    CACHE.with(|c| {
        c.borrow_mut()
            .entry(key)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, make().into_bytes())))
            .clone()
    })
}

/// The hero's mood: the color of its glow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    Accent,
    Warn,
    Err,
    Good,
}

/// One CSS `radial-gradient(RXpx RYpx at X% Y%, color, transparent 70%)` as an SVG gradient
/// and the rect it fills.
#[allow(clippy::too_many_arguments)]
fn glow(out: &mut String, id: &str, w: f32, h: f32, at: (f32, f32), r: (f32, f32), c: Rgba, a: f32) {
    let (cx, cy) = (w * at.0, h * at.1);
    let col = hex(c);
    let _ = write!(
        out,
        r#"<radialGradient id="{id}" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="translate({cx} {cy}) scale({} {})"><stop offset="0" stop-color="{col}" stop-opacity="{a}"/><stop offset=".7" stop-color="{col}" stop-opacity="0"/></radialGradient><rect width="{w}" height="{h}" fill="url(#{id})"/>"#,
        r.0, r.1
    );
}

/// The dot grid: 1 px dots every 16 px in `LINE2`, faded in from `from` to `to` of the width.
fn dot_grid(out: &mut String, w: f32, h: f32, from: f32, to: f32, opacity: f32) {
    let _ = write!(
        out,
        r#"<defs><pattern id="dots" width="16" height="16" patternUnits="userSpaceOnUse"><circle cx="8" cy="8" r="1.15" fill="{}" fill-opacity=".85"/></pattern><linearGradient id="fade" x1="0" y1="0" x2="1" y2="0"><stop offset="{from}" stop-color="white" stop-opacity="0"/><stop offset="{to}" stop-color="white" stop-opacity="1"/></linearGradient><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="url(#fade)"/></mask></defs><rect width="{w}" height="{h}" fill="url(#dots)" mask="url(#m)" opacity="{opacity}"/>"#,
        hex(Theme::LINE2)
    );
}

/// Widths of the full-bleed backgrounds snap to this step, so a resize redraws them now and
/// then instead of on every frame.
const WIDTH_STEP: f32 = 32.;

fn snap(w: f32) -> f32 {
    ((w / WIDTH_STEP).ceil() * WIDTH_STEP).clamp(WIDTH_STEP, 4096.)
}

/// The Pair / Apps hero background: its glows and the dot grid, `w` wide.
pub fn hero_glow(tone: Tone, w: f32) -> (Arc<Image>, f32) {
    let w = snap(w);
    let h = HERO_H;
    let key = format!("hero-{tone:?}-{w}");
    let image = cached(key, || {
        let mut s = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
        );
        match tone {
            Tone::Accent => {
                glow(&mut s, "a", w, h, (0.74, 0.52), (520., 260.), Theme::ACCENT, 0.17);
                glow(&mut s, "b", w, h, (1., 0.), (900., 300.), Theme::ACCENT_2, 0.10);
            }
            Tone::Warn => {
                glow(&mut s, "a", w, h, (0.74, 0.52), (520., 260.), Theme::WARNING, 0.13);
                glow(&mut s, "b", w, h, (1., 0.), (900., 300.), Theme::ACCENT, 0.06);
            }
            Tone::Err => glow(&mut s, "a", w, h, (0.74, 0.52), (520., 260.), Theme::ERROR, 0.08),
            Tone::Good => {
                glow(&mut s, "a", w, h, (0.74, 0.52), (520., 260.), Theme::ACCENT, 0.22);
                glow(&mut s, "b", w, h, (0.88, 0.70), (500., 200.), Theme::GOOD, 0.08);
            }
        }
        dot_grid(&mut s, w, h, 0.35, 0.75, 0.55);
        s.push_str("</svg>");
        s
    });
    (image, w)
}

/// The settings hero strip's background, `w` wide.
pub fn strip_glow(w: f32) -> (Arc<Image>, f32) {
    let w = snap(w);
    let h = STRIP_H;
    let image = cached(format!("strip-{w}"), || {
        let mut s = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
        );
        glow(&mut s, "a", w, h, (0.88, 0.40), (420., 140.), Theme::ACCENT, 0.12);
        dot_grid(&mut s, w, h, 0.5, 0.9, 0.5);
        s.push_str("</svg>");
        s
    });
    (image, w)
}

/// What the illustration shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art {
    /// The PC waiting for a request: rings on the monitor.
    Ready,
    /// A request: the tablet in amber with four empty PIN boxes (the view types into them).
    Pending,
    /// A stream: a picture on both screens.
    Streaming,
    /// No host: a coral cloud on a dark monitor, no link.
    Offline,
    /// A paired device, connected or not.
    DeviceOn,
    DeviceOff,
}

/// Tablet position in the host illustration; the view overlays the PIN digits and the
/// request's pulse there.
pub const TABLET: (f32, f32) = (392., 104.);
/// The PIN boxes on the tablet: left of box `k` is `PIN_X + k * PIN_STEP`.
pub const PIN_X: f32 = TABLET.0 + 22.;
pub const PIN_Y: f32 = TABLET.1 + 38.;
pub const PIN_STEP: f32 = 26.;
pub const PIN_BOX: (f32, f32) = (20., 24.);

const CLOUD_OFF: &str = "M19.8 22.6L17.15 20H6.5q-2.3 0-3.9-1.6T1 14.5q0-1.925 1.188-3.425T5.25 9.15q.075-.2.15-.387t.15-.413L1.4 4.2l1.4-1.4l18.4 18.4zm1.8-3.850L8.05 5.225q.875-.6 1.863-.912T12 4q2.925 0 4.963 2.038T19 11q1.725.2 2.863 1.488T23 15.5q0 .975-.375 1.813T21.6 18.75";
const SCHEDULE: &str = "m15.3 16.7l1.4-1.4l-3.7-3.7V7h-2v5.4zM12 22q-2.075 0-3.9-.788t-3.175-2.137T2.788 15.9T2 12t.788-3.9t2.137-3.175T8.1 2.788T12 2t3.9.788t3.175 2.137T21.213 8.1T22 12t-.788 3.9t-2.137 3.175t-3.175 2.138T12 22";

/// The monitor + tablet illustration (or a device's silhouette), 560×232.
pub fn hero_art(art: Art) -> Arc<Image> {
    cached(format!("art-{art:?}"), || art_svg(art))
}

fn art_svg(mode: Art) -> String {
    let (bg, sv, line2, text, dim) = (
        hex(Theme::BG),
        hex(Theme::SURFACE_VARIANT),
        hex(Theme::LINE2),
        hex(Theme::TEXT),
        hex(Theme::TEXT_DIM),
    );
    let (accent, accent2, warning, error, surface) = (
        hex(Theme::ACCENT),
        hex(Theme::ACCENT_2),
        hex(Theme::WARNING),
        hex(Theme::ERROR),
        hex(Theme::SURFACE),
    );
    let acc = match mode {
        Art::Offline => line2.clone(),
        Art::Pending => warning.clone(),
        _ => accent.clone(),
    };
    let scr_op = if mode == Art::Streaming { ".55" } else { ".28" };
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="560" height="232" viewBox="0 0 560 232"><defs><linearGradient id="scr" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{accent}" stop-opacity="{scr_op}"/><stop offset="1" stop-color="{bg}"/></linearGradient><linearGradient id="body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{line2}"/><stop offset="1" stop-color="{sv}"/></linearGradient><linearGradient id="tscr" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{acc}" stop-opacity=".5"/><stop offset="1" stop-color="{bg}"/></linearGradient></defs>"#
    );
    let host = matches!(mode, Art::Ready | Art::Pending | Art::Streaming | Art::Offline);
    if host {
        let screen = if mode == Art::Offline { bg.clone() } else { "url(#scr)".into() };
        let _ = write!(
            s,
            r#"<rect x="96" y="34" width="290" height="176" rx="12" fill="url(#body)" stroke="{line2}"/><rect x="108" y="46" width="266" height="148" rx="6" fill="{screen}"/>"#
        );
        match mode {
            Art::Streaming => {
                let _ = write!(
                    s,
                    r#"<g opacity=".9"><rect x="124" y="150" width="120" height="6" rx="3" fill="{text}" opacity=".7"/><rect x="124" y="162" width="70" height="5" rx="2.5" fill="{dim}" opacity=".7"/><path d="M108 132 L170 104 L220 120 L290 84 L374 110 L374 194 L108 194Z" fill="{accent2}" opacity=".35"/></g>"#
                );
            }
            Art::Offline => {
                let _ = write!(
                    s,
                    r#"<g transform="translate(217 96) scale(2)"><path fill="{error}" opacity=".8" d="{CLOUD_OFF}"/></g>"#
                );
            }
            _ => {
                let _ = write!(
                    s,
                    r#"<circle cx="241" cy="120" r="22" fill="none" stroke="{accent}" stroke-opacity=".5"/><circle cx="241" cy="120" r="38" fill="none" stroke="{accent}" stroke-opacity=".22"/><circle cx="241" cy="120" r="5" fill="{accent}"/>"#
                );
            }
        }
        let _ = write!(
            s,
            r#"<path d="M216 210h50l8 14h-66z" fill="{sv}" stroke="{line2}"/>"#
        );
        let (tx, ty) = TABLET;
        if mode != Art::Offline {
            let _ = write!(
                s,
                r#"<path d="M380 120 C 400 120, 404 136, {} 140" fill="none" stroke="{acc}" stroke-width="2" stroke-linecap="round" stroke-dasharray="4 6"/>"#,
                tx + 6.
            );
        }
        let tstroke = if mode == Art::Pending { &warning } else { &line2 };
        let tfill = if mode == Art::Offline { bg.clone() } else { "url(#tscr)".into() };
        let _ = write!(
            s,
            r#"<rect x="{tx}" y="{ty}" width="144" height="100" rx="12" fill="{surface}" stroke="{tstroke}" stroke-width="1.5"/><rect x="{}" y="{}" width="128" height="84" rx="5" fill="{tfill}"/>"#,
            tx + 8.,
            ty + 8.
        );
        if mode == Art::Pending {
            for k in 0..4 {
                let _ = write!(
                    s,
                    r#"<rect x="{}" y="{PIN_Y}" width="{}" height="{}" rx="4" fill="{bg}" stroke="{warning}" stroke-opacity=".7"/>"#,
                    PIN_X + k as f32 * PIN_STEP,
                    PIN_BOX.0,
                    PIN_BOX.1
                );
            }
        } else if mode == Art::Streaming {
            let _ = write!(
                s,
                r#"<path d="M{} {} L{} {} L{} {} L{} {} L{} {} L{} {} L{} {}Z" fill="{accent2}" opacity=".45"/>"#,
                tx + 8., ty + 70., tx + 40., ty + 54., tx + 66., ty + 62., tx + 100., ty + 42.,
                tx + 136., ty + 58., tx + 136., ty + 92., tx + 8., ty + 92.
            );
        }
    } else {
        // A device: the big tablet silhouette (the host doesn't say what kind of device).
        let on = mode == Art::DeviceOn;
        let stroke = if on { &accent } else { &line2 };
        if on {
            let _ = write!(
                s,
                r#"<circle cx="330" cy="116" r="96" fill="none" stroke="{accent}" stroke-opacity=".12"/><circle cx="330" cy="116" r="70" fill="none" stroke="{accent}" stroke-opacity=".2"/>"#
            );
        }
        let screen = if on { "url(#scr)".to_owned() } else { bg.clone() };
        let _ = write!(
            s,
            r#"<rect x="222" y="44" width="216" height="146" rx="16" fill="url(#body)" stroke="{stroke}" stroke-opacity=".7" stroke-width="1.5"/><rect x="234" y="56" width="192" height="122" rx="7" fill="{screen}"/>"#
        );
        if on {
            let _ = write!(
                s,
                r#"<path d="M234 150 L290 120 L330 134 L380 100 L426 124 L426 178 L234 178Z" fill="{accent2}" opacity=".35"/>"#
            );
        } else {
            let _ = write!(
                s,
                r#"<g transform="translate(306 92) scale(2)"><path fill="{line2}" d="{SCHEDULE}"/></g>"#
            );
        }
    }
    s.push_str("</svg>");
    s
}

/// An app's cover capsule when it has no image: the mockup's gradients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cover {
    /// Desktop: graphite.
    Desk,
    /// Signal blue (Steam in the mockup).
    Signal,
    /// Deep blue into the background.
    Deep,
    /// A graphite glow.
    Glow,
    /// Remote input: graphite with a blue glyph.
    Remote,
}

impl Cover {
    /// The cover a plain app gets, picked from its name so it stays put.
    pub fn for_name(name: &str) -> Cover {
        const PLAIN: [Cover; 3] = [Cover::Signal, Cover::Deep, Cover::Glow];
        let sum: usize = name.bytes().map(usize::from).sum();
        PLAIN[sum % PLAIN.len()]
    }

    /// The glyph or letters' color on it.
    pub fn ink(self) -> Rgba {
        match self {
            Cover::Desk => Theme::TEXT_DIM,
            Cover::Remote => Theme::ACCENT,
            _ => Theme::TEXT,
        }
    }
}

/// A cover's background, square (the view sizes it), with the capsule's top sheen when
/// `sheen`.
pub fn cover(c: Cover, sheen: bool) -> Arc<Image> {
    cached(format!("cover-{c:?}-{sheen}"), || {
        let (bg, surface, sv, line2, accent, accent2, on) = (
            hex(Theme::BG),
            hex(Theme::SURFACE),
            hex(Theme::SURFACE_VARIANT),
            hex(Theme::LINE2),
            hex(Theme::ACCENT),
            hex(Theme::ACCENT_2),
            hex(Theme::ON_ACCENT),
        );
        // CSS angles: 160deg runs from the top (slightly left) to the bottom.
        let lin = |deg: f32, stops: &[(f32, &str)]| {
            let rad = (deg - 90.).to_radians();
            let (dx, dy) = (rad.cos() * 0.5, rad.sin() * 0.5);
            let mut g = format!(
                r#"<linearGradient id="g" x1="{}" y1="{}" x2="{}" y2="{}">"#,
                0.5 - dx,
                0.5 - dy,
                0.5 + dx,
                0.5 + dy
            );
            for (o, c) in stops {
                let _ = write!(g, r#"<stop offset="{o}" stop-color="{c}"/>"#);
            }
            g.push_str("</linearGradient>");
            g
        };
        let grad = match c {
            Cover::Desk => lin(160., &[(0., &sv), (1., &bg)]),
            Cover::Signal => lin(150., &[(0., &accent), (0.45, &accent2), (1., &on)]),
            Cover::Deep => lin(200., &[(0., &accent2), (0.55, &on), (1., &bg)]),
            Cover::Glow => format!(
                r#"<radialGradient id="g" cx=".3" cy=".2" r=".9"><stop offset="0" stop-color="{line2}"/><stop offset=".55" stop-color="{surface}"/><stop offset="1" stop-color="{bg}"/></radialGradient>"#
            ),
            Cover::Remote => lin(160., &[(0., &surface), (1., &sv)]),
        };
        let mut s = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="132" height="176" viewBox="0 0 132 176" preserveAspectRatio="none"><defs>{grad}<linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="white" stop-opacity=".10"/><stop offset=".4" stop-color="white" stop-opacity="0"/></linearGradient></defs><rect width="132" height="176" fill="url(#g)"/>"#
        );
        if sheen {
            s.push_str(r#"<rect width="132" height="176" fill="url(#sheen)"/>"#);
        }
        s.push_str("</svg>");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_of_tokens() {
        assert_eq!(hex(Theme::ACCENT), "#1A9FFF");
        assert_eq!(hex(Theme::BG), "#0A0B0D");
    }

    #[test]
    fn art_uses_only_tokens() {
        let palette: Vec<String> = [
            Theme::BG,
            Theme::SURFACE,
            Theme::SURFACE_VARIANT,
            Theme::LINE,
            Theme::LINE2,
            Theme::TEXT,
            Theme::TEXT_DIM,
            Theme::ACCENT,
            Theme::ACCENT_2,
            Theme::ON_ACCENT,
            Theme::GOOD,
            Theme::WARNING,
            Theme::ERROR,
        ]
        .map(hex)
        .into();
        let arts = [Art::Ready, Art::Pending, Art::Streaming, Art::Offline, Art::DeviceOn, Art::DeviceOff];
        for a in arts {
            let svg = art_svg(a);
            for (i, _) in svg.match_indices('#') {
                let tail = &svg[i..];
                if tail.starts_with("#scr") {
                    continue;
                }
                let color = &tail[..7.min(tail.len())];
                if color.chars().skip(1).all(|c| c.is_ascii_hexdigit()) {
                    assert!(palette.iter().any(|p| p == color), "{a:?}: {color}");
                }
            }
        }
    }

    #[test]
    fn pending_shows_amber_boxes_and_offline_has_no_link() {
        let pending = art_svg(Art::Pending);
        assert_eq!(pending.matches(r#"rx="4""#).count(), 4);
        assert!(pending.contains(&hex(Theme::WARNING)));
        assert!(!art_svg(Art::Offline).contains("stroke-dasharray"));
        assert!(art_svg(Art::Ready).contains("stroke-dasharray"));
    }

    #[test]
    fn backgrounds_snap_their_width() {
        assert_eq!(snap(1000.), 1024.);
        assert_eq!(snap(1024.), 1024.);
        assert_eq!(snap(0.), WIDTH_STEP);
    }

    #[test]
    fn a_plain_app_keeps_its_cover() {
        assert_eq!(Cover::for_name("Hades"), Cover::for_name("Hades"));
        assert!(!matches!(Cover::for_name("x"), Cover::Desk | Cover::Remote));
    }
}
