//! Win32 cursor shape and position capture for physical-monitor WGC streams
//! (`SetIsCursorCaptureEnabled(false)` + `GetCursorInfo` / `GetIconInfo`).
use super::{Cursor, RawShapeKind, decode_raw};
use std::mem::size_of;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    },
    UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo, GetIconInfo, HCURSOR, ICONINFO},
};

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned HBITMAP returned by `GetIconInfo`.
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct ScreenDcGuard(HDC);
impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was acquired from `GetDC(None)`.
            unsafe {
                let _ = ReleaseDC(Some(HWND::default()), self.0);
            }
        }
    }
}

/// Caches the decoded cursor bitmap by `HCURSOR` handle so steady-state frames
/// only call `GetCursorInfo` (no per-frame GDI allocations or `GetDIBits` copies).
#[derive(Default)]
pub(crate) struct Win32Cursor {
    last_handle: isize,
    cached: Option<Cursor>,
}

impl Win32Cursor {
    /// Captures the current OS cursor relative to `monitor_rect` (`[left, top, right, bottom]`).
    /// Returns `None` when the cursor is hidden, outside `monitor_rect`, or 100% transparent.
    pub(crate) fn snapshot(&mut self, monitor_rect: [i32; 4]) -> Option<Cursor> {
        let mut ci = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `ci` has `cbSize` initialized and is a live local.
        if unsafe { GetCursorInfo(&mut ci) }.is_err() {
            return None;
        }
        if (ci.flags.0 & CURSOR_SHOWING.0) == 0 || ci.hCursor.is_invalid() {
            return None;
        }
        let handle = ci.hCursor.0 as isize;
        if handle != self.last_handle {
            self.last_handle = handle;
            self.cached = decode_hcursor(ci.hCursor);
        }
        let base = self.cached.as_ref()?;
        if base.all_transparent {
            return None;
        }
        let position = monitor_relative_position(
            [ci.ptScreenPos.x, ci.ptScreenPos.y],
            base.hotspot,
            monitor_rect,
        )?;
        Some(Cursor {
            position,
            ..base.clone()
        })
    }
}

/// Translates virtual-desktop hotspot coordinates into monitor-local top-left
/// cursor coordinates, returning `None` if the hotspot lies outside `monitor_rect`.
fn monitor_relative_position(
    screen_pos: [i32; 2],
    hotspot: [i32; 2],
    monitor_rect: [i32; 4],
) -> Option<[i32; 2]> {
    let [left, top, right, bottom] = monitor_rect;
    if screen_pos[0] < left
        || screen_pos[0] >= right
        || screen_pos[1] < top
        || screen_pos[1] >= bottom
    {
        return None;
    }
    Some([
        screen_pos[0] - left - hotspot[0],
        screen_pos[1] - top - hotspot[1],
    ])
}

fn bitmap_info(handle: HBITMAP) -> Option<BITMAP> {
    if handle.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a live `BITMAP` struct whose size matches `size_of::<BITMAP>()`.
    let copied = unsafe {
        GetObjectW(
            HGDIOBJ(handle.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        )
    };
    (copied > 0 && bm.bmWidth > 0 && bm.bmHeight > 0).then_some(bm)
}

fn read_1bpp_mask(dc: HDC, mask: HBITMAP, width: u32, height: u32) -> Option<(u32, Vec<u8>)> {
    let pitch = width.div_ceil(32).saturating_mul(4);
    let len = usize::try_from(u64::from(pitch).checked_mul(u64::from(height))?).ok()?;
    let mut bytes = vec![0u8; len];
    #[repr(C)]
    struct MonoBitmapInfo {
        header: BITMAPINFOHEADER,
        colors: [u32; 2],
    }
    let mut bmi = MonoBitmapInfo {
        header: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 1,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        colors: [0x0000_0000, 0x00FF_FFFF],
    };
    // SAFETY: `bytes` has exact `pitch * height` capacity and `bmi` has room for 2 palette entries.
    let lines = unsafe {
        GetDIBits(
            dc,
            mask,
            0,
            height,
            Some(bytes.as_mut_ptr().cast()),
            (&mut bmi as *mut MonoBitmapInfo).cast::<BITMAPINFO>(),
            DIB_RGB_COLORS,
        )
    };
    (lines > 0).then_some((pitch, bytes))
}

fn decode_hcursor(hcursor: HCURSOR) -> Option<Cursor> {
    let mut info = ICONINFO::default();
    // SAFETY: `hcursor` is a valid cursor handle and `info` is a live local.
    if unsafe { GetIconInfo(hcursor.into(), &mut info) }.is_err() {
        return None;
    }
    let _mask_guard = BitmapGuard(info.hbmMask);
    let _color_guard = BitmapGuard(info.hbmColor);
    let hotspot = [info.xHotspot as i32, info.yHotspot as i32];

    // SAFETY: `GetDC(None)` returns a screen DC released by `ScreenDcGuard`.
    let dc = ScreenDcGuard(unsafe { GetDC(None) });
    if dc.0.is_invalid() {
        return None;
    }

    if !info.hbmColor.is_invalid() {
        let bm = bitmap_info(info.hbmColor)?;
        let width = u32::try_from(bm.bmWidth).ok()?;
        let height = u32::try_from(bm.bmHeight).ok()?;
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return None;
        }
        let pitch = width.checked_mul(4)?;
        let len = usize::try_from(u64::from(pitch).checked_mul(u64::from(height))?).ok()?;
        let mut bgra = vec![0u8; len];
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `bgra` has `width * height * 4` bytes and `bmi` is a live local.
        let lines = unsafe {
            GetDIBits(
                dc.0,
                info.hbmColor,
                0,
                height,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines <= 0 {
            return None;
        }
        let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
        if !has_alpha && !info.hbmMask.is_invalid() {
            // Legacy 32-bit RGB color cursor without alpha channel: apply the 1bpp AND mask.
            if let Some((mask_pitch, mask_bytes)) = read_1bpp_mask(dc.0, info.hbmMask, width, height)
            {
                let mut pixels = Vec::with_capacity(len);
                let mut has_xor = false;
                for y in 0..height as usize {
                    for x in 0..width as usize {
                        let p = &bgra[y * pitch as usize + x * 4..];
                        let and =
                            (mask_bytes[y * mask_pitch as usize + x / 8] & (0x80 >> (x % 8))) != 0;
                        let alpha = if and {
                            if p[0] == 0 && p[1] == 0 && p[2] == 0 {
                                0
                            } else {
                                has_xor = true;
                                128
                            }
                        } else {
                            255
                        };
                        pixels.extend([p[2], p[1], p[0], alpha]);
                    }
                }
                let mut cursor = Cursor::from_pixels(width, height, has_xor, pixels.into());
                cursor.hotspot = hotspot;
                return Some(cursor);
            }
        }
        let shape = decode_raw(RawShapeKind::Alpha, width, height, pitch, &bgra).ok()?;
        let mut cursor =
            Cursor::from_pixels(shape.width, shape.height, shape.logic, shape.pixels.into());
        cursor.hotspot = hotspot;
        return Some(cursor);
    }

    // Monochrome cursor: `hbmMask` holds AND mask on top and XOR mask on bottom (`height = 2 * h`).
    let bm = bitmap_info(info.hbmMask)?;
    let width = u32::try_from(bm.bmWidth).ok()?;
    let raw_height = u32::try_from(bm.bmHeight).ok()?;
    if width == 0 || raw_height < 2 || raw_height % 2 != 0 || width > 1024 || raw_height > 2048 {
        return None;
    }
    let (pitch, bytes) = read_1bpp_mask(dc.0, info.hbmMask, width, raw_height)?;
    let shape = decode_raw(RawShapeKind::Monochrome, width, raw_height, pitch, &bytes).ok()?;
    let mut cursor =
        Cursor::from_pixels(shape.width, shape.height, shape.logic, shape.pixels.into());
    cursor.hotspot = hotspot;
    Some(cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_relative_position_translates_and_clips_bounds() {
        let rect = [1920, 0, 3840, 1080];
        assert_eq!(
            monitor_relative_position([2000, 100], [4, 6], rect),
            Some([76, 94])
        );
        assert_eq!(monitor_relative_position([1919, 100], [0, 0], rect), None);
        assert_eq!(monitor_relative_position([3840, 100], [0, 0], rect), None);
        assert_eq!(monitor_relative_position([2000, 1080], [0, 0], rect), None);
    }
}
