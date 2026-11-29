use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use image::{Rgba, RgbaImage};
use nightjar_core::control::events::CursorShape;
use rubylight_protocol::cursor_shape::CursorPosition;
use sdl3_sys::everything::*;

/// How long a hide from the PC waits for a show that cancels it. Windows hides the cursor for a
/// moment while it changes it, and hiding at once made it flicker. Moonlight V+'s
/// `REMOTE_CURSOR_HIDE_DEBOUNCE_MS` (https://github.com/qiin2333/moonlight-qt, GPL-3.0).
pub const HIDE_DELAY: Duration = Duration::from_millis(150);

/// Converts straight-alpha RGBA bytes to premultiplied RGBA in place so GPU bilinear scaling
/// does not darken transparent edges and `ui_pq` encodes cursors identically to egui's textures.
fn premultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
        px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
        px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
    }
}

/// One cached cursor image for overlay sprite rendering in Captured mouse (relative) mode,
/// where SDL hides the OS cursor during `SDL_SetWindowRelativeMouseMode(true)`.
struct OverlaySprite {
    width: u32,
    height: u32,
    hotspot: (f32, f32),
    scale_percent: u16,
    rgba: Vec<u8>,
    texture: *mut SDL_Texture,
}

impl OverlaySprite {
    fn new(
        width: u32,
        height: u32,
        hotspot: (f32, f32),
        scale_percent: u16,
        mut rgba: Vec<u8>,
    ) -> Self {
        premultiply_rgba(&mut rgba);
        Self {
            width,
            height,
            hotspot,
            scale_percent: scale_percent.max(1),
            rgba,
            texture: std::ptr::null_mut(),
        }
    }

    fn draw_rect(&self, wx: f32, wy: f32, dpi: f32) -> SDL_FRect {
        let scale = dpi * 100.0 / f32::from(self.scale_percent.max(1));
        SDL_FRect {
            x: wx - self.hotspot.0 * scale,
            y: wy - self.hotspot.1 * scale,
            w: self.width as f32 * scale,
            h: self.height as f32 * scale,
        }
    }

    fn destroy(&mut self) {
        if !self.texture.is_null() {
            // SAFETY: texture was created by SDL_CreateTexture on the stream's renderer.
            unsafe { SDL_DestroyTexture(self.texture) };
            self.texture = std::ptr::null_mut();
        }
    }

    /// Ensures the premultiplied RGBA bitmap is uploaded to `renderer` and returns the texture, or null.
    unsafe fn ensure_texture(&mut self, renderer: *mut SDL_Renderer) -> *mut SDL_Texture {
        if !self.texture.is_null() || self.width == 0 || self.height == 0 {
            return self.texture;
        }
        let tex = unsafe {
            SDL_CreateTexture(
                renderer,
                SDL_PIXELFORMAT_RGBA32,
                SDL_TEXTUREACCESS_STATIC,
                self.width as i32,
                self.height as i32,
            )
        };
        if tex.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            SDL_SetTextureBlendMode(tex, SDL_BLENDMODE_BLEND_PREMULTIPLIED);
            if !SDL_UpdateTexture(
                tex,
                std::ptr::null(),
                self.rgba.as_ptr().cast(),
                (self.width * 4) as i32,
            ) {
                SDL_DestroyTexture(tex);
                return std::ptr::null_mut();
            }
        }
        self.texture = tex;
        tex
    }
}

/// Crisp built-in 12x18 white arrow with black outline, used in overlay mode when the host
/// asks for `Default` or before the first `Image` arrives.
fn default_arrow_sprite() -> OverlaySprite {
    const ROWS: [&str; 18] = [
        "B...........",
        "BB..........",
        "BWB.........",
        "BWWB........",
        "BWWWB.......",
        "BWWWWB......",
        "BWWWWWB.....",
        "BWWWWWWB....",
        "BWWWWWWWB...",
        "BWWWWWWWWB..",
        "BWWWWWWWWWB.",
        "BWWWWBBBBBBB",
        "BWWBWWB.....",
        "BWB.BWWB....",
        "BB..BWWB....",
        "B....BWWB...",
        ".....BWWB...",
        "......BB....",
    ];
    let (w, h) = (12u32, ROWS.len() as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in ROWS {
        for ch in row.bytes() {
            match ch {
                b'B' => rgba.extend_from_slice(&[0, 0, 0, 255]),
                b'W' => rgba.extend_from_slice(&[255, 255, 255, 255]),
                _ => rgba.extend_from_slice(&[0, 0, 0, 0]),
            }
        }
    }
    OverlaySprite::new(w, h, (0.0, 0.0), 100, rgba)
}

#[derive(Default)]
pub struct Cursor {
    cache: VecDeque<(u32, *mut SDL_Cursor)>,
    overlay_cache: VecDeque<(u32, OverlaySprite)>,
    default_sprite: Option<OverlaySprite>,
    /// Active cached shape id in overlay mode (`None` draws the built-in default arrow).
    overlay_current: Option<u32>,
    /// Cursor ids whose image creation failed, so later `Show { id }` falls back quietly to default.
    failed: HashSet<u32>,
    pub enabled: bool,
    /// Render the host cursor as a lightweight SDL overlay sprite (Captured mouse / relative mode)
    /// rather than modifying the OS cursor.
    pub overlay_mode: bool,
    /// Whether this cursor session opted into host cursor position sync (`0x5542`).
    pub want_position: bool,
    /// Latest authoritative host cursor position (`0x5542`), when `want_position` is active.
    pub host_position: Option<CursorPosition>,
    /// Whether the host hid the cursor in overlay mode (after `HIDE_DELAY`).
    overlay_hidden: bool,
    /// When a hide from the PC takes effect, unless a show comes first.
    hide_at: Option<Instant>,
}

/// What a hide from the PC does: when it takes effect, if it waits for one.
fn hide_due(pending: Option<Instant>, visible: bool, now: Instant) -> Option<Instant> {
    match pending {
        Some(at) => Some(at),
        None if visible => Some(now + HIDE_DELAY),
        None => None,
    }
}

impl Cursor {
    /// Applies a host cursor shape (`0x5541`). Returns `Ok(true)` when overlay rendering needs a
    /// redraw (only in `overlay_mode`).
    pub fn apply(&mut self, shape: CursorShape) -> Result<bool, String> {
        if !self.enabled {
            return Ok(false);
        }
        if !matches!(shape, CursorShape::Hide) {
            self.hide_at = None;
        }
        if self.overlay_mode {
            return self.apply_overlay(shape);
        }
        unsafe {
            match shape {
                CursorShape::Hide => {
                    self.hide_at = hide_due(self.hide_at, SDL_CursorVisible(), Instant::now());
                }
                CursorShape::Default => {
                    self.default_cursor();
                }
                CursorShape::Show { id } => {
                    if self.failed.contains(&id) {
                        self.default_cursor();
                        return Ok(false);
                    }
                    let Some(index) = self.cache.iter().position(|(key, _)| *key == id) else {
                        self.default_cursor();
                        return Err("The PC referenced an unknown cursor.".into());
                    };
                    let entry = self.cache.remove(index).unwrap();
                    SDL_SetCursor(entry.1);
                    SDL_ShowCursor();
                    self.cache.push_back(entry);
                }
                CursorShape::Image {
                    id,
                    width,
                    height,
                    hotspot_x,
                    hotspot_y,
                    scale_percent,
                    rgba,
                } => {
                    let remove_stale = |this: &mut Self| {
                        if let Some(index) = this.cache.iter().position(|(key, _)| *key == id) {
                            let (_, old) = this.cache.remove(index).unwrap();
                            SDL_DestroyCursor(old);
                        }
                    };
                    let width = u32::from(width);
                    let height = u32::from(height);
                    let (w, h, x, y) = geometry(width, height, hotspot_x, hotspot_y, scale_percent);
                    let source =
                        RgbaImage::from_raw(width, height, rgba).expect("validated cursor image");
                    let mut pixels = scale(source, w, h);
                    let surface = SDL_CreateSurfaceFrom(
                        w as i32,
                        h as i32,
                        SDL_PIXELFORMAT_RGBA32,
                        pixels.as_mut_ptr().cast(),
                        (w * 4) as i32,
                    );
                    if surface.is_null() {
                        remove_stale(self);
                        self.failed.insert(id);
                        self.default_cursor();
                        return Err(crate::sdl::error());
                    }
                    let cursor = SDL_CreateColorCursor(surface, x as i32, y as i32);
                    SDL_DestroySurface(surface);
                    if cursor.is_null() {
                        remove_stale(self);
                        self.failed.insert(id);
                        self.default_cursor();
                        return Err(crate::sdl::error());
                    }
                    self.failed.remove(&id);
                    SDL_SetCursor(cursor);
                    SDL_ShowCursor();
                    remove_stale(self);
                    self.cache.push_back((id, cursor));
                    if self.cache.len() > 32 {
                        let (_, old) = self.cache.pop_front().unwrap();
                        SDL_DestroyCursor(old);
                    }
                }
            }
        }
        Ok(false)
    }

    fn apply_overlay(&mut self, shape: CursorShape) -> Result<bool, String> {
        match shape {
            CursorShape::Hide => {
                self.hide_at = hide_due(self.hide_at, !self.overlay_hidden, Instant::now());
                Ok(false)
            }
            CursorShape::Default => {
                self.overlay_hidden = false;
                self.overlay_current = None;
                Ok(true)
            }
            CursorShape::Show { id } => {
                self.overlay_hidden = false;
                if self.failed.contains(&id) {
                    self.overlay_current = None;
                    return Ok(true);
                }
                let Some(index) = self.overlay_cache.iter().position(|(key, _)| *key == id) else {
                    self.overlay_current = None;
                    return Err("The PC referenced an unknown cursor.".into());
                };
                let entry = self.overlay_cache.remove(index).unwrap();
                self.overlay_cache.push_back(entry);
                self.overlay_current = Some(id);
                Ok(true)
            }
            CursorShape::Image {
                id,
                width,
                height,
                hotspot_x,
                hotspot_y,
                scale_percent,
                rgba,
            } => {
                self.overlay_hidden = false;
                let width = u32::from(width);
                let height = u32::from(height);
                let hx = f32::from(hotspot_x).min(width.saturating_sub(1) as f32);
                let hy = f32::from(hotspot_y).min(height.saturating_sub(1) as f32);
                if let Some(index) = self.overlay_cache.iter().position(|(key, _)| *key == id) {
                    let (_, mut old) = self.overlay_cache.remove(index).unwrap();
                    old.destroy();
                }
                self.failed.remove(&id);
                self.overlay_cache.push_back((
                    id,
                    OverlaySprite::new(width, height, (hx, hy), scale_percent, rgba),
                ));
                if self.overlay_cache.len() > 32 {
                    let (_, mut old) = self.overlay_cache.pop_front().unwrap();
                    old.destroy();
                }
                self.overlay_current = Some(id);
                Ok(true)
            }
        }
    }

    /// Resets the cursor back to the default arrow. Returns `true` when overlay mode cleared
    /// state and needs a redraw.
    pub fn default_cursor(&mut self) -> bool {
        if self.overlay_mode {
            self.overlay_current = None;
            self.overlay_hidden = false;
            self.hide_at = None;
            return true;
        }
        self.hide_at = None;
        unsafe {
            SDL_SetCursor(SDL_GetDefaultCursor());
            SDL_ShowCursor();
        }
        false
    }

    /// Whether [`Self::draw_overlay`] will issue a texture draw this frame.
    pub fn draws_overlay(&self) -> bool {
        self.enabled
            && self.overlay_mode
            && !self.overlay_hidden
            && self.host_position.is_some_and(|p| p.visible)
    }

    /// How long until a hide from the PC takes effect, for the loop's wait.
    pub fn hide_in(&self, now: Instant) -> Option<Duration> {
        self.hide_at.map(|at| at.saturating_duration_since(now))
    }

    /// Hides the cursor once a hide from the PC has waited out [`HIDE_DELAY`]. Returns `true`
    /// when overlay mode hid its sprite and needs a redraw.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.hide_at.is_some_and(|at| at <= now) {
            self.hide_at = None;
            if self.overlay_mode {
                self.overlay_hidden = true;
                return true;
            }
            unsafe { SDL_HideCursor() };
        }
        false
    }

    /// Records an authoritative host cursor position (`0x5542`) while position sync is active.
    /// Returns `true` when overlay rendering needs a redraw.
    pub fn apply_position(&mut self, pos: CursorPosition) -> bool {
        if !self.enabled || !self.want_position {
            return false;
        }
        let visual_changed = self.host_position.is_none_or(|prev| {
            prev.visible != pos.visible || prev.x_norm != pos.x_norm || prev.y_norm != pos.y_norm
        });
        self.host_position = Some(pos);
        self.overlay_mode && visual_changed
    }

    /// Maps the synced host cursor position onto the video destination rectangle `(x, y, w, h)`
    /// when visible.
    pub fn synced_window_point(&self, dest: (f32, f32, f32, f32)) -> Option<(f32, f32)> {
        let pos = self.host_position.filter(|p| p.visible)?;
        let (x, y, w, h) = dest;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some((
            x + f32::from(pos.x_norm) / f32::from(u16::MAX) * w,
            y + f32::from(pos.y_norm) / f32::from(u16::MAX) * h,
        ))
    }

    /// Draws the synced host cursor sprite onto `renderer` inside `dst` when Captured mouse
    /// (relative) mode is active and the host cursor is visible (e.g. an in-game pause/inventory
    /// menu while SDL hides the OS cursor). On Linux HDR10 PQ video-only frames, `render_state`
    /// carries the PQ UI state so SDL encodes the cursor into the PQ target without dropping it.
    pub fn draw_overlay(
        &mut self,
        renderer: *mut SDL_Renderer,
        dst: &SDL_FRect,
        render_state: *mut SDL_GPURenderState,
    ) {
        if !self.enabled || !self.overlay_mode || self.overlay_hidden || renderer.is_null() {
            return;
        }
        let Some((wx, wy)) = self.synced_window_point((dst.x, dst.y, dst.w, dst.h)) else {
            return;
        };
        let dpi = unsafe {
            let window = SDL_GetRenderWindow(renderer);
            if window.is_null() {
                1.0
            } else {
                SDL_GetWindowDisplayScale(window).clamp(1.0, 4.0)
            }
        };
        let sprite = match self.overlay_current {
            Some(id) => self
                .overlay_cache
                .iter_mut()
                .find(|(key, _)| *key == id)
                .map(|(_, s)| s),
            None => None,
        };
        let sprite = match sprite {
            Some(s) => s,
            None => self.default_sprite.get_or_insert_with(default_arrow_sprite),
        };
        // SAFETY: `renderer` is live on the main rendering thread.
        unsafe {
            let tex = sprite.ensure_texture(renderer);
            if tex.is_null() {
                return;
            }
            let rect = sprite.draw_rect(wx, wy, dpi);
            if !render_state.is_null() {
                SDL_SetGPURenderState(renderer, render_state);
            }
            SDL_RenderTexture(renderer, tex, std::ptr::null(), &rect);
            if !render_state.is_null() {
                SDL_SetGPURenderState(renderer, std::ptr::null_mut());
            }
        }
    }

    pub fn clear(&mut self) {
        self.hide_at = None;
        let was_overlay = self.overlay_mode;
        self.overlay_mode = false;
        if !was_overlay {
            self.default_cursor();
        }
        for (_, cursor) in self.cache.drain(..) {
            unsafe { SDL_DestroyCursor(cursor) };
        }
        for (_, mut sprite) in self.overlay_cache.drain(..) {
            sprite.destroy();
        }
        if let Some(mut sprite) = self.default_sprite.take() {
            sprite.destroy();
        }
        self.overlay_current = None;
        self.overlay_hidden = false;
        self.failed.clear();
        self.enabled = false;
        self.want_position = false;
        self.host_position = None;
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        self.clear();
    }
}

/// `source` at `w` by `h`. The colours are premultiplied by their alpha for the filter, so the
/// colour of fully transparent pixels (black, mostly) does not bleed into the edges and darken
/// them; SDL takes straight alpha again. Moonlight V+'s scaling of host cursors.
fn scale(source: RgbaImage, w: u32, h: u32) -> RgbaImage {
    if source.dimensions() == (w, h) {
        return source;
    }
    let premultiplied = image::Rgba32FImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, a] = source.get_pixel(x, y).0.map(|c| f32::from(c) / 255.0);
        Rgba([r * a, g * a, b * a, a])
    });
    let scaled =
        image::imageops::resize(&premultiplied, w, h, image::imageops::FilterType::Triangle);
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b, a] = scaled.get_pixel(x, y).0;
        if a <= 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        Rgba([byte(r / a), byte(g / a), byte(b / a), byte(a)])
    })
}

fn geometry(width: u32, height: u32, x: u16, y: u16, scale: u16) -> (u32, u32, u32, u32) {
    let scale = u32::from(scale);
    let w = ((width * 100 + scale / 2) / scale).max(1);
    let h = ((height * 100 + scale / 2) / scale).max(1);
    (
        w,
        h,
        (u32::from(x) * 100 / scale).min(w - 1),
        (u32::from(y) * 100 / scale).min(h - 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_size_uses_host_scale_and_keeps_hotspot_inside() {
        assert_eq!(geometry(64, 48, 63, 47, 200), (32, 24, 31, 23));
        assert_eq!(geometry(1, 1, 0, 0, 400), (1, 1, 0, 0));
        assert_eq!(geometry(32, 32, 5, 7, 100), (32, 32, 5, 7));
    }

    #[test]
    fn scaling_keeps_the_edges_of_a_cursor_their_colour() {
        // A white cursor on fully transparent black, halved: the edge pixels mix the two.
        let source = RgbaImage::from_fn(8, 8, |x, _| {
            if x < 4 {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let scaled = scale(source, 4, 4);
        for pixel in scaled.pixels() {
            if pixel[3] > 0 {
                assert_eq!(&pixel.0[..3], &[255, 255, 255], "{pixel:?}");
            }
        }
        let edge = scaled.get_pixel(2, 1);
        assert!(edge[3] > 0 && edge[3] < 255, "{edge:?}");
        // A cursor at its size stays as it came.
        let same = RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8, y as u8, 9, 100]));
        assert_eq!(scale(same.clone(), 3, 2), same);
    }

    #[test]
    fn a_hide_waits_and_a_second_hide_does_not_put_it_off() {
        let now = Instant::now();
        assert_eq!(hide_due(None, true, now), Some(now + HIDE_DELAY));
        let pending = Some(now + HIDE_DELAY);
        assert_eq!(hide_due(pending, true, now + HIDE_DELAY / 2), pending);
        // Already hidden: nothing to wait for.
        assert_eq!(hide_due(None, false, now), None);
    }

    #[test]
    fn a_show_before_the_hide_is_due_keeps_the_cursor() {
        let _sdl = crate::sdl::TEST_LOCK.lock().unwrap();
        let mut cursor = Cursor::default();
        cursor.enabled = true;
        let now = Instant::now();
        cursor.hide_at = Some(now + HIDE_DELAY);
        assert_eq!(cursor.hide_in(now), Some(HIDE_DELAY));
        assert_eq!(cursor.hide_in(now + HIDE_DELAY * 2), Some(Duration::ZERO));
        cursor.tick(now);
        assert!(cursor.hide_at.is_some(), "not yet due");
        // The PC's own arrow (or any shape) cancels the hide.
        cursor.apply(CursorShape::Default).unwrap();
        assert_eq!(cursor.hide_in(now), None);
        cursor.hide_at = Some(now);
        cursor.tick(now);
        assert_eq!(cursor.hide_at, None);
        cursor.hide_at = Some(now + HIDE_DELAY);
        cursor.clear();
        assert_eq!(cursor.hide_in(now), None);
    }

    #[test]
    fn host_position_maps_onto_video_rect_when_visible_and_opted_in() {
        let _sdl = crate::sdl::TEST_LOCK.lock().unwrap();
        let mut cursor = Cursor::default();
        let pos = CursorPosition {
            visible: true,
            x_norm: 32768,
            y_norm: 65535,
            seq: 1,
        };
        // Ignored until enabled with want_position.
        cursor.apply_position(pos);
        assert_eq!(cursor.host_position, None);
        cursor.enabled = true;
        cursor.want_position = true;
        cursor.apply_position(pos);
        let (x, y) = cursor
            .synced_window_point((100.0, 50.0, 1000.0, 500.0))
            .unwrap();
        assert!((x - 600.0).abs() < 0.05, "x={x}");
        assert!((y - 550.0).abs() < 0.05, "y={y}");
        cursor.apply_position(CursorPosition {
            visible: false,
            ..pos
        });
        assert_eq!(
            cursor.synced_window_point((100.0, 50.0, 1000.0, 500.0)),
            None
        );
        cursor.clear();
        assert!(!cursor.want_position);
        assert_eq!(cursor.host_position, None);
    }

    #[test]
    fn overlay_mode_caches_sprites_debounces_hide_and_signals_redraws() {
        let mut cursor = Cursor::default();
        cursor.enabled = true;
        cursor.overlay_mode = true;
        cursor.want_position = true;
        assert!(!cursor.draws_overlay(), "no host position yet");
        let rgba = [200u8, 100, 50, 128].repeat(4 * 4);
        assert!(
            cursor
                .apply(CursorShape::Image {
                    id: 7,
                    width: 4,
                    height: 4,
                    hotspot_x: 1,
                    hotspot_y: 2,
                    scale_percent: 200,
                    rgba,
                })
                .unwrap()
        );
        assert_eq!(cursor.overlay_current, Some(7));
        assert_eq!(cursor.overlay_cache.len(), 1);
        let sprite = &cursor.overlay_cache[0].1;
        // Native host resolution is preserved and scaled at draw time by `dpi * 100 / scale_percent`.
        assert_eq!(
            (sprite.width, sprite.height, sprite.scale_percent),
            (4, 4, 200)
        );
        // Uploaded RGBA is premultiplied for `SDL_BLENDMODE_BLEND_PREMULTIPLIED` and `ui_pq`.
        assert_eq!(&sprite.rgba[..4], &[100, 50, 25, 128]);
        let r1 = sprite.draw_rect(100.0, 200.0, 1.0);
        assert_eq!((r1.x, r1.y, r1.w, r1.h), (99.5, 199.0, 2.0, 2.0));
        let r2 = sprite.draw_rect(100.0, 200.0, 2.0);
        assert_eq!((r2.x, r2.y, r2.w, r2.h), (99.0, 198.0, 4.0, 4.0));
        assert!(!cursor.overlay_hidden);

        let pos = CursorPosition {
            visible: true,
            x_norm: 16384,
            y_norm: 32768,
            seq: 1,
        };
        assert!(cursor.apply_position(pos));
        assert!(cursor.draws_overlay());
        // Duplicate position does not force a redraw.
        assert!(!cursor.apply_position(CursorPosition { seq: 2, ..pos }));

        // Hide debounces via hide_at, then hides on tick and signals a redraw.
        assert!(!cursor.apply(CursorShape::Hide).unwrap());
        assert!(!cursor.overlay_hidden);
        assert!(cursor.hide_at.is_some());
        let due = cursor.hide_at.unwrap();
        assert!(cursor.tick(due));
        assert!(cursor.overlay_hidden);
        assert!(!cursor.draws_overlay());

        // `default_cursor` (e.g. on `CursorShapeRejected`) resets overlay sprite, hidden flag, and pending hide.
        cursor.hide_at = Some(Instant::now() + HIDE_DELAY);
        assert!(cursor.default_cursor());
        assert_eq!(cursor.overlay_current, None);
        assert!(!cursor.overlay_hidden);
        assert_eq!(cursor.hide_at, None);
        assert!(cursor.draws_overlay());

        // Show cached id brings it back immediately.
        assert!(cursor.apply(CursorShape::Show { id: 7 }).unwrap());
        assert!(!cursor.overlay_hidden);
        cursor.clear();
        assert!(!cursor.overlay_mode);
        assert!(cursor.overlay_cache.is_empty());
        assert!(!cursor.draws_overlay());
    }
}
