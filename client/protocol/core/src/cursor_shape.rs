//! Host cursor shapes and positions (control messages 0x5540, 0x5541 and 0x5542), as Nightjar's
//! `docs/protocol/cursor-shape.md` defines them and its `cursor_shape.h` reads them.
//!
//! In a mode that draws the pointer on the client, the client sends a [`CursorShapeRequest`];
//! the host then leaves the cursor out of the video and sends a [`CursorShape`] whenever the
//! cursor's image or visibility changes. Both sides keep the [`CACHE_ENTRIES`] most recently
//! used ids. A v2 [`CursorShapeRequest`] with `want_position` set also opts into compact
//! unreliable [`CursorPosition`] (`0x5542`) updates whenever the host moves or hides the pointer.

use alloc::vec::Vec;

/// Control-stream message type of a [`CursorShapeRequest`] (client to host).
pub const CURSOR_SHAPE_REQUEST_MESSAGE_TYPE: u16 = 0x5540;
/// Control-stream message type of a [`CursorShape`] (host to client).
pub const CURSOR_SHAPE_MESSAGE_TYPE: u16 = 0x5541;
/// Control-stream message type of a [`CursorPosition`] (host to client).
pub const CURSOR_POSITION_MESSAGE_TYPE: u16 = 0x5542;
/// Encoded size of a version 1 [`CursorShapeRequest`].
pub const CURSOR_SHAPE_REQUEST_BYTES: usize = 4;
/// Encoded size of a version 2 [`CursorShapeRequest`] carrying `want_position`.
pub const CURSOR_SHAPE_REQUEST_V2_BYTES: usize = 5;
/// Encoded size of a [`CursorPosition`] message.
pub const CURSOR_POSITION_BYTES: usize = 12;
/// Flag bit in [`CursorPosition`]: bit 0 is set while the host cursor is visible.
pub const CURSOR_POSITION_FLAG_VISIBLE: u8 = 1 << 0;
/// Flag bit in a v2 [`CursorShapeRequest`]: bit 0 asks the host to stream [`CursorPosition`].
pub const CURSOR_REQUEST_FLAG_WANT_POSITION: u8 = 1 << 0;
/// Size of every [`CursorShape`]'s header, and of a whole `Hide`, `Default` or `Show`.
pub const CURSOR_SHAPE_HEADER_BYTES: usize = 8;
/// Size of a version 1 `Image`'s fields between the header and the pixels.
pub const CURSOR_SHAPE_IMAGE_HEADER_BYTES: usize = 12;
/// Size of a version 2 `Image`'s fields between the header and the pixels: the version 1
/// fields and the host's full extent before it shrank the image.
pub const CURSOR_SHAPE_IMAGE_HEADER_BYTES_V2: usize = 16;
/// Largest width or height an `Image` carries. 127 is the largest square that fits one
/// encrypted control message: its payload is `24 + 127 * 127 * 4` = 64,540 bytes, under the
/// stream's 65,511-byte limit, while 128 would need 65,560. A larger Windows pointer is sent
/// shrunk with [`CursorImage::original_width`] and [`CursorImage::original_height`].
pub const MAX_EDGE: u16 = 127;
/// Largest width or height a version 1 client accepts, and what a client sends unless the
/// host advertises [`SERVERINFO_VERSION`] 2.
pub const LEGACY_MAX_EDGE: u16 = 96;
/// Largest full extent an `Image` may name as its original size (the capture's own limit).
pub const MAX_ORIGINAL_EDGE: u16 = 1024;
/// Largest message: a version 2 `Image` of `MAX_EDGE` by `MAX_EDGE` pixels.
pub const MAX_PAYLOAD: usize = CURSOR_SHAPE_HEADER_BYTES
    + CURSOR_SHAPE_IMAGE_HEADER_BYTES_V2
    + MAX_EDGE as usize * MAX_EDGE as usize * 4;
/// Ids each side keeps at least.
pub const CACHE_ENTRIES: usize = 32;
/// Pixel format of an `Image`: RGBA8888, straight alpha, sRGB.
pub const FORMAT_RGBA: u8 = 1;
/// Display scales an `Image` may carry, in percent.
pub const MIN_SCALE: u16 = 100;
pub const MAX_SCALE: u16 = 400;
/// Serverinfo element: the host sends shapes.
pub const SERVERINFO_FIELD: &str = "CursorShapeVersion";
/// The serverinfo value the hosts in this build speak. Version 2 accepts a request edge above
/// [`LEGACY_MAX_EDGE`] and may send version 2 `Image`s carrying the original extent.
pub const SERVERINFO_VERSION: u16 = 2;

const VERSION: u8 = 1;
const VERSION_WITH_ORIGINAL: u8 = 2;
const REQUEST_VERSION_V2: u8 = 2;
const HIDE: u8 = 0;
const DEFAULT: u8 = 1;
const SHOW: u8 = 2;
const IMAGE: u8 = 3;

/// Client to host: start or stop shapes (and optionally cursor position sync).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorShapeRequest {
    /// Send shapes and leave the cursor out of the video; false stops both.
    pub enabled: bool,
    /// Largest width or height the client takes, 1-127. A version 1 host accepts 1-96 only, so
    /// a client sends [`LEGACY_MAX_EDGE`] unless the host advertises [`SERVERINFO_VERSION`] 2.
    pub max_edge: u16,
    /// Also stream unreliable host cursor positions (`0x5542`) when the host offers them.
    pub want_position: bool,
}

impl CursorShapeRequest {
    /// Encodes as a version 1 4-byte request (byte-identical to v1 clients).
    pub fn encode(&self) -> [u8; CURSOR_SHAPE_REQUEST_BYTES] {
        let edge = self.max_edge.to_le_bytes();
        [VERSION, u8::from(self.enabled), edge[0], edge[1]]
    }

    /// Encodes as a version 2 5-byte request carrying `want_position`.
    pub fn encode_v2(&self) -> [u8; CURSOR_SHAPE_REQUEST_V2_BYTES] {
        let edge = self.max_edge.to_le_bytes();
        let flags = if self.enabled && self.want_position {
            CURSOR_REQUEST_FLAG_WANT_POSITION
        } else {
            0
        };
        [
            REQUEST_VERSION_V2,
            u8::from(self.enabled),
            edge[0],
            edge[1],
            flags,
        ]
    }

    /// Encodes as 4-byte v1 when `want_position` is false (or disabled), or 5-byte v2 when
    /// requesting position sync, so clients that do not ask for positions stay byte-identical
    /// to v1 on the wire.
    pub fn encode_bytes(&self) -> Vec<u8> {
        if self.enabled && self.want_position {
            self.encode_v2().to_vec()
        } else {
            self.encode().to_vec()
        }
    }

    /// Parses a v1 (4-byte) or v2+ (5+ byte) request; version 0, an `enabled` other than 0 or 1
    /// and a max edge outside 1-127 reject it.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < CURSOR_SHAPE_REQUEST_BYTES || data[0] == 0 || data[1] > 1 {
            return None;
        }
        let enabled = data[1] == 1;
        let max_edge = u16::from_le_bytes([data[2], data[3]]);
        let want_position = enabled
            && data[0] >= REQUEST_VERSION_V2
            && data.len() >= CURSOR_SHAPE_REQUEST_V2_BYTES
            && (data[4] & CURSOR_REQUEST_FLAG_WANT_POSITION != 0);
        (1..=MAX_EDGE).contains(&max_edge).then_some(Self {
            enabled,
            max_edge,
            want_position,
        })
    }
}

/// Host to client (0x5542): where the host OS cursor sits across the streamed picture,
/// normalized to `0..=65535` along each axis. Sent unreliably only to clients that opted in
/// with a v2 [`CursorShapeRequest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorPosition {
    /// Whether the host cursor is currently visible.
    pub visible: bool,
    /// Hotspot X normalized to `0..=65535` across the picture width.
    pub x_norm: u16,
    /// Hotspot Y normalized to `0..=65535` across the picture height.
    pub y_norm: u16,
    /// Monotonically increasing sequence number for dropping out-of-order unreliable packets.
    pub seq: u32,
}

impl CursorPosition {
    /// Maps a pixel coordinate within `0..extent` to `0..=65535`, clamping out-of-bounds values.
    pub fn normalize(coord: i32, extent: u32) -> u16 {
        if extent <= 1 {
            return 0;
        }
        let max = (extent - 1) as i64;
        let clamped = i64::from(coord).clamp(0, max) as u64;
        let denom = max as u64;
        ((clamped * u64::from(u16::MAX) + denom / 2) / denom) as u16
    }

    pub fn encode(&self) -> [u8; CURSOR_POSITION_BYTES] {
        let mut out = [0u8; CURSOR_POSITION_BYTES];
        out[0] = VERSION;
        out[1] = if self.visible {
            CURSOR_POSITION_FLAG_VISIBLE
        } else {
            0
        };
        out[2..4].copy_from_slice(&self.x_norm.to_le_bytes());
        out[4..6].copy_from_slice(&self.y_norm.to_le_bytes());
        out[8..12].copy_from_slice(&self.seq.to_le_bytes());
        out
    }

    /// Parses a position message; version 0 or a payload shorter than 12 bytes rejects it.
    /// Trailing bytes from newer versions are ignored.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < CURSOR_POSITION_BYTES || data[0] == 0 {
            return None;
        }
        Some(Self {
            visible: data[1] & CURSOR_POSITION_FLAG_VISIBLE != 0,
            x_norm: u16::from_le_bytes([data[2], data[3]]),
            y_norm: u16::from_le_bytes([data[4], data[5]]),
            seq: u32::from_le_bytes([data[8], data[9], data[10], data[11]]),
        })
    }
}

/// An `Image`'s picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    pub width: u16,
    pub height: u16,
    pub hotspot_x: u16,
    pub hotspot_y: u16,
    /// The host display's scale in percent, 100-400.
    pub scale: u16,
    /// The host's full width before it shrank the image to `width`, or 0 when it did not
    /// shrink. Set only for a client that asked for more than [`LEGACY_MAX_EDGE`].
    pub original_width: u16,
    /// The host's full height before it shrank the image to `height`, or 0.
    pub original_height: u16,
    /// `width * height` RGBA pixels, rows top to bottom.
    pub pixels: Vec<u8>,
}

impl CursorImage {
    fn original(&self) -> Option<(u16, u16)> {
        (self.original_width != 0 || self.original_height != 0)
            .then_some((self.original_width, self.original_height))
    }

    fn valid(&self) -> bool {
        let original = self.original();
        (1..=MAX_EDGE).contains(&self.width)
            && (1..=MAX_EDGE).contains(&self.height)
            && self.hotspot_x < self.width
            && self.hotspot_y < self.height
            && (MIN_SCALE..=MAX_SCALE).contains(&self.scale)
            && original.is_none_or(|(width, height)| {
                width >= self.width
                    && height >= self.height
                    && width <= MAX_ORIGINAL_EDGE
                    && height <= MAX_ORIGINAL_EDGE
            })
            && self.pixels.len() == usize::from(self.width) * usize::from(self.height) * 4
    }
}

/// Host to client: what the pointer looks like now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorShape {
    /// The host cursor is hidden.
    Hide,
    /// Draw the client's own default pointer.
    Default,
    /// Draw the image cached under `id`.
    Show { id: u32 },
    /// Cache this image under `id` and draw it.
    Image { id: u32, image: CursorImage },
}

impl CursorShape {
    /// The wire form, or `None` for id 0 on `Show` or `Image` or an image out of bounds.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let (kind, id) = match self {
            Self::Hide => (HIDE, 0),
            Self::Default => (DEFAULT, 0),
            Self::Show { id } => (SHOW, *id),
            Self::Image { id, .. } => (IMAGE, *id),
        };
        if matches!(kind, SHOW | IMAGE) && id == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(CURSOR_SHAPE_HEADER_BYTES);
        if let Self::Image { image, .. } = self
            && !image.valid()
        {
            return None;
        }
        let original = match self {
            Self::Image { image, .. } => image.original(),
            _ => None,
        };
        let version = if original.is_some() {
            VERSION_WITH_ORIGINAL
        } else {
            VERSION
        };
        out.extend_from_slice(&[version, kind, 0, 0]);
        out.extend_from_slice(&id.to_le_bytes());
        if let Self::Image { image, .. } = self {
            for field in [image.width, image.height, image.hotspot_x, image.hotspot_y] {
                out.extend_from_slice(&field.to_le_bytes());
            }
            out.extend_from_slice(&[FORMAT_RGBA, 0]);
            out.extend_from_slice(&image.scale.to_le_bytes());
            if let Some((width, height)) = original {
                out.extend_from_slice(&width.to_le_bytes());
                out.extend_from_slice(&height.to_le_bytes());
            }
            out.extend_from_slice(&image.pixels);
        }
        Some(out)
    }

    /// Parses a shape. An unknown version or kind, a non-zero id on `Hide` or `Default`, id 0
    /// on `Show` or `Image`, and an image out of bounds, in another format or of any length
    /// but its header + width * height * 4 reject it. `Image` version 2 carries the original
    /// extent the host shrank from; older messages are version 1.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < CURSOR_SHAPE_HEADER_BYTES
            || !matches!(data[0], VERSION | VERSION_WITH_ORIGINAL)
            || data[2] != 0
            || data[3] != 0
        {
            return None;
        }
        let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let id = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let mut image_header = CURSOR_SHAPE_IMAGE_HEADER_BYTES;
        match data[1] {
            HIDE if data[0] == VERSION && id == 0 && data.len() == CURSOR_SHAPE_HEADER_BYTES => {
                Some(Self::Hide)
            }
            DEFAULT if data[0] == VERSION && id == 0 && data.len() == CURSOR_SHAPE_HEADER_BYTES => {
                Some(Self::Default)
            }
            SHOW if data[0] == VERSION && id != 0 && data.len() == CURSOR_SHAPE_HEADER_BYTES => {
                Some(Self::Show { id })
            }
            IMAGE if id != 0 => {
                let original = data[0] == VERSION_WITH_ORIGINAL;
                if original {
                    image_header = CURSOR_SHAPE_IMAGE_HEADER_BYTES_V2;
                }
                let header = CURSOR_SHAPE_HEADER_BYTES + image_header;
                if data.len() < header || data[16] != FORMAT_RGBA || data[17] != 0 {
                    return None;
                }
                let scale = u16_at(18);
                let (original_width, original_height) = if original {
                    (u16_at(20), u16_at(22))
                } else {
                    (0, 0)
                };
                let image = CursorImage {
                    width: u16_at(8),
                    height: u16_at(10),
                    hotspot_x: u16_at(12),
                    hotspot_y: u16_at(14),
                    scale,
                    original_width,
                    original_height,
                    pixels: data[header..].to_vec(),
                };
                image.valid().then_some(Self::Image { id, image })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> CursorImage {
        CursorImage {
            width: 2,
            height: 3,
            hotspot_x: 1,
            hotspot_y: 2,
            scale: 150,
            original_width: 0,
            original_height: 0,
            pixels: (0..24).collect(),
        }
    }

    #[test]
    fn constants_match_the_document() {
        // docs/protocol/cursor-shape.md, version 1 (the values the client's header held)
        // plus 0x5542 cursor position sync and version 2's original extent.
        assert_eq!(CURSOR_SHAPE_REQUEST_MESSAGE_TYPE, 0x5540);
        assert_eq!(CURSOR_SHAPE_MESSAGE_TYPE, 0x5541);
        assert_eq!(CURSOR_POSITION_MESSAGE_TYPE, 0x5542);
        assert_eq!(VERSION, 1);
        assert_eq!(VERSION_WITH_ORIGINAL, 2);
        assert_eq!(SERVERINFO_VERSION, 2);
        assert_eq!(LEGACY_MAX_EDGE, 96);
        assert_eq!(CURSOR_SHAPE_REQUEST_BYTES, 4);
        assert_eq!(CURSOR_SHAPE_REQUEST_V2_BYTES, 5);
        assert_eq!(CURSOR_POSITION_BYTES, 12);
        assert_eq!(MAX_EDGE, 127);
        assert_eq!(CURSOR_SHAPE_HEADER_BYTES, 8);
        assert_eq!(CURSOR_SHAPE_IMAGE_HEADER_BYTES, 12);
        assert_eq!(CURSOR_SHAPE_IMAGE_HEADER_BYTES_V2, 16);
        // The largest message the document names, under one control message's 65,511 bytes.
        assert_eq!(MAX_PAYLOAD, 64_540);
    }

    #[test]
    fn requests_round_trip() {
        let request = CursorShapeRequest {
            enabled: true,
            max_edge: 96,
            want_position: false,
        };
        assert_eq!(request.encode(), [1, 1, 96, 0]);
        assert_eq!(request.encode_bytes(), [1, 1, 96, 0]);
        assert_eq!(CursorShapeRequest::decode(&request.encode()), Some(request));
        let with_pos = CursorShapeRequest {
            enabled: true,
            max_edge: 64,
            want_position: true,
        };
        assert_eq!(with_pos.encode_v2(), [2, 1, 64, 0, 1]);
        assert_eq!(with_pos.encode_bytes(), [2, 1, 64, 0, 1]);
        assert_eq!(
            CursorShapeRequest::decode(&with_pos.encode_bytes()),
            Some(with_pos)
        );
        // A disabled v2 request clears want_position and encodes as v1.
        let stop = CursorShapeRequest {
            enabled: false,
            max_edge: 1,
            want_position: false,
        };
        assert_eq!(CursorShapeRequest::decode(&stop.encode()), Some(stop));
        assert_eq!(CursorShapeRequest::decode(&[2, 0, 1, 0, 1]), Some(stop));
        assert_eq!(
            CursorShapeRequest::decode(&[1, 1, 127, 0]),
            Some(CursorShapeRequest {
                enabled: true,
                max_edge: 127,
                want_position: false,
            })
        );
        for data in [[1, 1, 0, 0], [1, 1, 128, 0], [1, 2, 127, 0], [0, 1, 127, 0]] {
            assert_eq!(CursorShapeRequest::decode(&data), None, "{data:?}");
        }
        assert_eq!(CursorShapeRequest::decode(&[1, 1, 96]), None);
    }

    #[test]
    fn cursor_position_round_trips_and_normalizes() {
        let pos = CursorPosition {
            visible: true,
            x_norm: 0x4000,
            y_norm: 0xC000,
            seq: 0x0102_0304,
        };
        let wire = pos.encode();
        assert_eq!(wire, [1, 1, 0x00, 0x40, 0x00, 0xC0, 0, 0, 4, 3, 2, 1]);
        assert_eq!(CursorPosition::decode(&wire), Some(pos));
        let hidden = CursorPosition {
            visible: false,
            x_norm: 0,
            y_norm: 65535,
            seq: 99,
        };
        assert_eq!(CursorPosition::decode(&hidden.encode()), Some(hidden));
        // Trailing bytes from a newer version are ignored; version 0 or short payloads fail.
        let mut extended = wire.to_vec();
        extended.extend_from_slice(&[0xAA, 0xBB]);
        assert_eq!(CursorPosition::decode(&extended), Some(pos));
        assert_eq!(CursorPosition::decode(&wire[..11]), None);
        assert_eq!(CursorPosition::decode(&[0; 12]), None);

        assert_eq!(CursorPosition::normalize(-10, 1920), 0);
        assert_eq!(CursorPosition::normalize(0, 1920), 0);
        assert_eq!(CursorPosition::normalize(1919, 1920), 65535);
        assert_eq!(CursorPosition::normalize(5000, 1920), 65535);
        assert_eq!(CursorPosition::normalize(960, 1921), 32768);
        assert_eq!(CursorPosition::normalize(0, 1), 0);
    }

    #[test]
    fn shapes_match_the_documented_bytes() {
        assert_eq!(
            CursorShape::Hide.encode().unwrap(),
            [1, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            CursorShape::Default.encode().unwrap(),
            [1, 1, 0, 0, 0, 0, 0, 0]
        );
        let show = CursorShape::Show { id: 0x0102_0304 };
        assert_eq!(show.encode().unwrap(), [1, 2, 0, 0, 4, 3, 2, 1]);
        let shape = CursorShape::Image {
            id: 7,
            image: image(),
        };
        let wire = shape.encode().unwrap();
        assert_eq!(wire.len(), 20 + 2 * 3 * 4);
        assert_eq!(wire[..8], [1, 3, 0, 0, 7, 0, 0, 0]);
        assert_eq!(wire[8..20], [2, 0, 3, 0, 1, 0, 2, 0, 1, 0, 150, 0]);
        assert_eq!(wire[20..], image().pixels[..]);
        for shape in [CursorShape::Hide, CursorShape::Default, show, shape] {
            assert_eq!(CursorShape::decode(&shape.encode().unwrap()), Some(shape));
        }
        // A shrunk image names the host's full extent and uses the version 2 header.
        let shrunk = CursorShape::Image {
            id: 9,
            image: CursorImage {
                original_width: 4,
                original_height: 6,
                ..image()
            },
        };
        let wire = shrunk.encode().unwrap();
        assert_eq!(wire[..8], [2, 3, 0, 0, 9, 0, 0, 0]);
        assert_eq!(wire[20..24], [4, 0, 6, 0]);
        assert_eq!(wire.len(), 24 + 2 * 3 * 4);
        assert_eq!(CursorShape::decode(&wire), Some(shrunk));
        let largest = CursorShape::Image {
            id: 1,
            image: CursorImage {
                width: 127,
                height: 127,
                hotspot_x: 126,
                hotspot_y: 126,
                scale: 400,
                original_width: 256,
                original_height: 256,
                pixels: alloc::vec![0xFF; 127 * 127 * 4],
            },
        };
        assert_eq!(largest.encode().unwrap().len(), MAX_PAYLOAD);
    }

    #[test]
    fn bad_shapes_are_refused() {
        assert_eq!(CursorShape::Show { id: 0 }.encode(), None);
        let with = |change: fn(&mut CursorImage)| {
            let mut image = image();
            change(&mut image);
            CursorShape::Image { id: 1, image }
        };
        for shape in [
            with(|i| i.width = 0),
            with(|i| i.height = 128),
            with(|i| i.hotspot_x = 2),
            with(|i| i.hotspot_y = 3),
            with(|i| i.scale = 99),
            with(|i| i.scale = 401),
            with(|i| {
                i.original_width = 1;
                i.original_height = 0;
            }),
            with(|i| {
                i.original_width = 1;
                i.original_height = 3;
            }),
            with(|i| {
                i.original_width = MAX_ORIGINAL_EDGE + 1;
                i.original_height = 4;
            }),
            with(|i| {
                i.pixels.pop();
            }),
        ] {
            assert_eq!(shape.encode(), None, "{shape:?}");
        }
        assert_eq!(
            CursorShape::Image {
                id: 0,
                image: image()
            }
            .encode(),
            None
        );

        assert_eq!(
            CursorShape::decode(&[1, 0, 0, 0, 1, 0, 0, 0]),
            None,
            "HIDE with an id"
        );
        assert_eq!(
            CursorShape::decode(&[1, 1, 0, 0, 1, 0, 0, 0]),
            None,
            "DEFAULT with an id"
        );
        assert_eq!(
            CursorShape::decode(&[1, 2, 0, 0, 0, 0, 0, 0]),
            None,
            "SHOW without one"
        );
        assert_eq!(
            CursorShape::decode(&[1, 4, 0, 0, 1, 0, 0, 0]),
            None,
            "unknown kind"
        );
        assert_eq!(
            CursorShape::decode(&[0, 0, 0, 0, 0, 0, 0, 0]),
            None,
            "version 0"
        );
        assert_eq!(CursorShape::decode(&[1, 0, 0, 0, 0, 0, 0]), None, "short");
        let wire = CursorShape::Image {
            id: 7,
            image: image(),
        }
        .encode()
        .unwrap();
        let mut longer = wire.clone();
        longer.push(0);
        assert_eq!(CursorShape::decode(&longer), None, "one byte too many");
        assert_eq!(
            CursorShape::decode(&wire[..wire.len() - 1]),
            None,
            "one byte short"
        );
        let mut format = wire.clone();
        format[16] = 2;
        assert_eq!(CursorShape::decode(&format), None, "not RGBA");
        assert_eq!(CursorShape::decode(&wire[..19]), None, "header cut short");
        assert_eq!(
            CursorShape::decode(&[2, 0, 0, 0, 0, 0, 0, 0]),
            None,
            "version 2 only for IMAGE"
        );
        // Non-zero reserved header bytes data[2..4] are rejected across all kinds.
        assert_eq!(
            CursorShape::decode(&[1, 0, 1, 0, 0, 0, 0, 0]),
            None,
            "reserved header byte 2 on HIDE"
        );
        assert_eq!(
            CursorShape::decode(&[1, 1, 0, 1, 0, 0, 0, 0]),
            None,
            "reserved header byte 3 on DEFAULT"
        );
        let mut reserved_image = wire.clone();
        reserved_image[2] = 0xFF;
        assert_eq!(
            CursorShape::decode(&reserved_image),
            None,
            "reserved header byte on IMAGE"
        );
        // Trailing bytes on HIDE/DEFAULT/SHOW are rejected.
        assert_eq!(
            CursorShape::decode(&[1, 0, 0, 0, 0, 0, 0, 0, 0]),
            None,
            "trailing byte on HIDE"
        );
        assert_eq!(
            CursorShape::decode(&[1, 1, 0, 0, 0, 0, 0, 0, 0]),
            None,
            "trailing byte on DEFAULT"
        );
        assert_eq!(
            CursorShape::decode(&[1, 2, 0, 0, 5, 0, 0, 0, 0]),
            None,
            "trailing byte on SHOW"
        );
        // Version 2 IMAGE with original_width == 0 && original_height == 0 (unshrunk) is valid.
        let mut v2_unshrunk = alloc::vec![2, 3, 0, 0, 7, 0, 0, 0];
        v2_unshrunk.extend_from_slice(&[2, 0, 3, 0, 1, 0, 2, 0, 1, 0, 150, 0, 0, 0, 0, 0]);
        v2_unshrunk.extend_from_slice(&image().pixels);
        assert_eq!(
            CursorShape::decode(&v2_unshrunk),
            Some(CursorShape::Image {
                id: 7,
                image: image(),
            })
        );
        let mut unknown = wire.clone();
        unknown[0] = 3;
        assert_eq!(CursorShape::decode(&unknown), None, "unknown version");
    }
}
