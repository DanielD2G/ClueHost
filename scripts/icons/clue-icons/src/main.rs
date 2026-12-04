//! Generates every icon and logo ClueHost ships, from the Clue monogram.
//!
//! The monogram is the Clue client's launcher foreground
//! (`ClueClient/app/src/main/res/drawable/ic_clue_foreground.xml` in DanielD2G/Clue):
//! a 9-unit round-capped arc of radius 22 open to the right, and a 4.5-unit dot, both
//! `#3DDC97`, on a 108x108 grid. The dark round plate comes from the client's
//! `clue_logo_plate.xml` (fill `#0F1720` like the launcher background, `#262A31` ring).
//!
//! The tray states keep upstream's idea (same mark, a different glyph in the middle)
//! and add a color per state so they still read at 16 px:
//! idle = the logo, playing = green play, pausing = amber pause, locked = blue padlock.
//!
//! File names are upstream's (`apollo*.ico`, `logo-apollo*.png`, ...): build scripts,
//! the installer, the tray and the web UI load them by those paths, so only the
//! pictures change.
//!
//! Usage, from the repository root:
//!     cargo run --release --manifest-path scripts/icons/clue-icons/Cargo.toml

use resvg::{tiny_skia, usvg};
use std::fs;
use std::path::Path;

const GREEN: &str = "#3DDC97";
const AMBER: &str = "#FFB547";
const BLUE: &str = "#1A9FFF";
const PLATE: &str = "#0F1720";
const RING: &str = "#262A31";

/// Sizes packed in every `.ico` (Windows picks per DPI: 16/20/24 small, 32/40/48 large,
/// 64-256 for Explorer views and high DPI).
const ICO_SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// What sits inside the arc.
#[derive(Clone, Copy)]
enum Center {
    Dot,
    Play,
    Pause,
    Lock,
}

/// One mark: plate, arc and center glyph on the 108 grid. The monogram is drawn 1.5x
/// around the center so it fills the plate the way it fills the Android launcher mask.
fn mark_svg(arc: &str, center: Center, comment: &str) -> String {
    let glyph = match center {
        Center::Dot => format!(r#"<circle cx="54" cy="54" r="4.5" fill="{arc}"/>"#),
        // Coordinates below are in the 1.5x-scaled group, so they stay inside the arc.
        Center::Play => format!(
            r#"<path d="M49.5 47.5 L49.5 60.5 L61 54 Z" fill="{arc}" stroke="{arc}" stroke-width="2.5" stroke-linejoin="round"/>"#
        ),
        Center::Pause => format!(
            r#"<rect x="47.5" y="46" width="5" height="16" rx="1.6" fill="{arc}"/><rect x="55.5" y="46" width="5" height="16" rx="1.6" fill="{arc}"/>"#
        ),
        Center::Lock => format!(
            r#"<path d="M50.5 52.5 V49.5 A3.5 3.5 0 0 1 57.5 49.5 V52.5" fill="none" stroke="{arc}" stroke-width="2.4" stroke-linecap="round"/><rect x="47.5" y="52" width="13" height="10" rx="2" fill="{arc}"/>"#
        ),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="108" height="108">
  <!-- {comment} -->
  <circle cx="54" cy="54" r="52" fill="{PLATE}" stroke="{RING}" stroke-width="2"/>
  <g transform="translate(54 54) scale(1.5) translate(-54 -54)">
    <path d="M70.85 39.86 A22 22 0 1 0 70.85 68.14" fill="none" stroke="{arc}" stroke-width="9" stroke-linecap="round"/>
    {glyph}
  </g>
</svg>
"#
    )
}

fn render(svg: &str, size: u32) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("parse svg");
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap
}

fn png(svg: &str, size: u32) -> Vec<u8> {
    render(svg, size).encode_png().expect("encode png")
}

/// Straight (not premultiplied) RGBA rows, top to bottom.
fn rgba(pixmap: &tiny_skia::Pixmap) -> Vec<[u8; 4]> {
    pixmap
        .pixels()
        .iter()
        .map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// A 32-bit BMP icon frame: BITMAPINFOHEADER (double height), BGRA bottom-up, AND mask.
fn bmp_frame(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    let (w, h) = (pixmap.width(), pixmap.height());
    let px = rgba(pixmap);
    let mask_stride = ((w + 31) / 32 * 4) as usize;
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((h * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    let image_size = w * h * 4 + mask_stride as u32 * h;
    out.extend_from_slice(&image_size.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // resolution, palette
    for y in (0..h).rev() {
        for x in 0..w {
            let [r, g, b, a] = px[(y * w + x) as usize];
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_stride];
        for x in 0..w {
            if px[(y * w + x) as usize][3] == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

/// A multi-size `.ico`: BMP frames below 256 (what NSIS, csc /win32icon and old
/// loaders expect), a PNG frame at 256.
fn ico(svg: &str) -> Vec<u8> {
    let frames: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&s| {
            let pixmap = render(svg, s);
            let data = if s >= 256 { pixmap.encode_png().unwrap() } else { bmp_frame(&pixmap) };
            (s, data)
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * frames.len() as u32;
    for (s, data) in &frames {
        let dim = if *s >= 256 { 0u8 } else { *s as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        out.extend_from_slice(data);
    }
    out
}

/// A PNG-only `.icns` (ic08 256, ic09 512, ic10 1024), so the macOS file is not stale.
fn icns(svg: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for (tag, size) in [(b"ic08", 256u32), (b"ic09", 512), (b"ic10", 1024)] {
        let data = png(svg, size);
        body.extend_from_slice(tag);
        body.extend_from_slice(&((data.len() + 8) as u32).to_be_bytes());
        body.extend_from_slice(&data);
    }
    let mut out = b"icns".to_vec();
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

fn write(path: &str, data: impl AsRef<[u8]>) {
    let p = Path::new(path);
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(p, data).unwrap_or_else(|e| panic!("write {path}: {e}"));
    println!("wrote {path}");
}

fn main() {
    assert!(
        Path::new("ui/cluehost-app").is_dir(),
        "run from the repository root"
    );

    let logo = mark_svg(GREEN, Center::Dot, "Clue logo. Generated by scripts/icons/clue-icons.");
    let states = [
        ("playing", mark_svg(GREEN, Center::Play, "Clue tray: streaming. Generated by scripts/icons/clue-icons.")),
        ("pausing", mark_svg(AMBER, Center::Pause, "Clue tray: paused. Generated by scripts/icons/clue-icons.")),
        ("locked", mark_svg(BLUE, Center::Lock, "Clue tray: PIN needed. Generated by scripts/icons/clue-icons.")),
    ];

    // Repository root: CMake's PROJECT_ICON_PATH (sunshine.exe and the tools), the
    // installer/uninstaller bootstrapper and the macOS bundle.
    write("apollo.svg", &logo);
    write("apollo.png", png(&logo, 1024));
    write("apollo.ico", ico(&logo));
    write("apollo.icns", icns(&logo));

    // Native desktop app: exe resource, window, title-bar mark and tray.
    write("ui/cluehost-app/assets/clue.svg", &logo);
    write("ui/cluehost-app/assets/clue.png", png(&logo, 256));
    write("ui/cluehost-app/assets/clue.ico", ico(&logo));

    // Web UI (current and legacy): favicon, header logo, host tray icons, WiX ARP icon,
    // Playnite plugin icon.
    for web in [
        "src_assets/common/assets/web/public/images",
        "src_assets/common/assets/web-legacy/public/images",
    ] {
        write(&format!("{web}/apollo.ico"), ico(&logo));
        write(&format!("{web}/logo-apollo.svg"), &logo);
        write(&format!("{web}/logo-apollo-16.png"), png(&logo, 16));
        write(&format!("{web}/logo-apollo-45.png"), png(&logo, 45));
        for (name, svg) in &states {
            write(&format!("{web}/apollo-{name}.svg"), svg);
            write(&format!("{web}/apollo-{name}.ico"), ico(svg));
            write(&format!("{web}/apollo-{name}.png"), png(svg, 1024));
            write(&format!("{web}/apollo-{name}-16.png"), png(svg, 16));
            write(&format!("{web}/apollo-{name}-45.png"), png(svg, 45));
        }
    }

    // Contact sheet for review (not shipped): every mark at every .ico size, shown 4x
    // with nearest-neighbor so the real pixels are visible, on a light and a dark strip.
    if let Ok(path) = std::env::var("CLUE_ICONS_PREVIEW") {
        let marks: Vec<&String> = std::iter::once(&logo).chain(states.iter().map(|(_, s)| s)).collect();
        let cell = 4 * 64 + 16; // 64 px at 4x, plus a gap
        let small = [16u32, 20, 24, 32, 48, 64];
        let width = cell * small.len() as u32;
        let height = cell * marks.len() as u32 * 2;
        let mut sheet = tiny_skia::Pixmap::new(width, height).unwrap();
        for (band, bg) in [(0u32, (243u8, 244u8, 246u8)), (1, (32, 32, 32))] {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(bg.0, bg.1, bg.2, 255);
            let y0 = band * cell * marks.len() as u32;
            let rect = tiny_skia::Rect::from_xywh(0.0, y0 as f32, width as f32, (cell * marks.len() as u32) as f32).unwrap();
            sheet.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
            for (row, svg) in marks.iter().enumerate() {
                for (col, &s) in small.iter().enumerate() {
                    let icon = render(svg, s);
                    let zoom = 4.0;
                    let pp = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..Default::default() };
                    let x = col as u32 * cell + 8;
                    let y = y0 + row as u32 * cell + 8;
                    sheet.draw_pixmap(0, 0, icon.as_ref(), &pp,
                        tiny_skia::Transform::from_scale(zoom, zoom).post_translate(x as f32, y as f32), None);
                }
            }
        }
        write(&path, sheet.encode_png().unwrap());
    }
}
