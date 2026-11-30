use super::*;

fn request(enabled: bool, max_edge: u16) -> [u8; 4] {
    CursorShapeRequest {
        enabled,
        max_edge,
        want_position: false,
    }
    .encode()
}

#[test]
fn cursor_position_streams_only_when_opted_in_and_dedups_unchanged_positions() {
    let cursor = ClientCursor::default();
    let arrow = solid(4, 4, [10, 20, 30, 255]);
    // v1 client: want_position is false, so no 0x5542 packets are ever queued.
    assert_eq!(cursor.on_request(&request(true, 96), true, 1), Some(true));
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([960, 540]),
        (1920, 1080)
    ));
    assert!(!cursor.pos_queued());
    assert_eq!(cursor.take_position(1), None);

    // v2 client opting into 0x5542: position changes queue updates even when the shape is unchanged.
    let v2 = CursorShapeRequest {
        enabled: true,
        max_edge: 96,
        want_position: true,
    }
    .encode_bytes();
    assert_eq!(cursor.on_request(&v2, true, 1), Some(true));
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([0, 0]),
        (1920, 1080)
    ));
    assert!(cursor.pos_queued());
    // Wrong owner gets nothing.
    assert_eq!(cursor.take_position(2), None);
    let first = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(
        first,
        CursorPosition {
            visible: true,
            x_norm: 0,
            y_norm: 0,
            seq: 1,
        }
    );
    assert!(!cursor.pos_queued());

    // Same shape + same position queues nothing.
    assert!(!cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([0, 0]),
        (1920, 1080)
    ));
    assert!(!cursor.pos_queued());

    // Same shape + moved position queues position only, with seq + 1.
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([1919, 1079]),
        (1920, 1080)
    ));
    let second = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(
        second,
        CursorPosition {
            visible: true,
            x_norm: 65535,
            y_norm: 65535,
            seq: 2,
        }
    );

    // Cursor hides: visible becomes false, keeping the last coordinates.
    assert!(cursor.note_with_position(None, "D1", None, (1920, 1080)));
    let hidden = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(
        hidden,
        CursorPosition {
            visible: false,
            x_norm: 65535,
            y_norm: 65535,
            seq: 3,
        }
    );
}

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Arc<[u8]> {
    rgba.repeat((width * height) as usize).into()
}

fn pointer(pixels: &Arc<[u8]>, width: u32, height: u32) -> Pointer<'_> {
    Pointer {
        width,
        height,
        hotspot: [1, 2],
        logic: false,
        pixels,
    }
}

fn scale(percent: u32) -> impl FnOnce(&str) -> Option<anyhow::Result<u32>> {
    move |_| Some(Ok(percent))
}

fn decoded(message: Option<Vec<u8>>) -> CursorShape {
    CursorShape::decode(&message.expect("a message")).expect("a valid message")
}

/// Without an offered enable nothing is noted, sent or left out of the video; a disable
/// ends the session.
#[test]
fn only_an_offered_enable_starts_a_session() {
    let cursor = ClientCursor::default();
    let arrow = solid(4, 4, [10, 20, 30, 255]);
    let now = Instant::now();
    assert_eq!(cursor.on_request(&request(true, 96), false, 1), None);
    assert_eq!(cursor.on_request(&[1, 2, 96, 0], true, 1), None);
    assert_eq!(cursor.on_request(&request(true, 128)[..], true, 1), None);
    assert!(!cursor.active());
    assert!(!cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    assert_eq!(cursor.take(1, now, scale(100)), None);
    assert_eq!(cursor.on_request(&request(true, 96), true, 1), Some(true));
    assert!(cursor.active());
    assert!(cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    // Another control peer on the session gets nothing.
    assert_eq!(cursor.take(2, now, scale(100)), None);
    assert!(matches!(
        decoded(cursor.take(1, now, scale(100))),
        CursorShape::Image { .. }
    ));
    // A disable is taken after the offer went too.
    assert_eq!(
        cursor.on_request(&request(false, 96), false, 1),
        Some(false)
    );
    assert!(!cursor.active());
    assert!(!cursor.note(None, "D1"));
    assert_eq!(cursor.take(1, now + INTERVAL, scale(100)), None);
    // Only the peer that enabled it ends the session, by a disable or when it goes.
    cursor.on_request(&request(true, 96), true, 1);
    assert_eq!(cursor.on_request(&request(false, 96), true, 2), Some(false));
    cursor.end(2);
    assert!(cursor.active());
    cursor.end(1);
    assert!(!cursor.active());
}

/// A shape is sent once a session and shown again by id; it is sent again after it
/// dropped out of the device's 32 most recent, and after a fresh enable.
#[test]
fn shapes_are_cached_by_id() {
    let cursor = ClientCursor::default();
    let mut now = Instant::now();
    cursor.on_request(&request(true, 96), true, 1);
    let shapes: Vec<Arc<[u8]>> = (0..=CACHE_ENTRIES as u8)
        .map(|n| solid(2, 3, [n, 0, 0, 255]))
        .collect();
    let show = |pixels: &Arc<[u8]>, now: Instant| {
        assert!(cursor.note(Some(pointer(pixels, 2, 3)), "D1"));
        decoded(cursor.take(1, now, scale(150)))
    };
    let CursorShape::Image { id: first, image } = show(&shapes[0], now) else {
        panic!("first shape not defined");
    };
    assert_eq!(
        (
            image.width,
            image.height,
            image.hotspot_x,
            image.hotspot_y,
            image.scale
        ),
        (2, 3, 1, 2, 150)
    );
    assert_eq!(image.pixels, shapes[0].to_vec());
    now += INTERVAL;
    assert!(matches!(show(&shapes[1], now), CursorShape::Image { .. }));
    now += INTERVAL;
    // A copy of the first shape in another allocation is the same image.
    let copy: Arc<[u8]> = shapes[0].to_vec().into();
    assert_eq!(show(&copy, now), CursorShape::Show { id: first });
    // 32 other shapes push the first out of the device's cache.
    for shape in &shapes[1..] {
        now += INTERVAL;
        show(shape, now);
    }
    now += INTERVAL;
    assert!(matches!(show(&shapes[0], now), CursorShape::Image { id, .. } if id == first));
    now += INTERVAL;
    assert!(matches!(
        show(&shapes[CACHE_ENTRIES], now),
        CursorShape::Show { .. }
    ));
    // A fresh enable forgets what the device cached.
    cursor.on_request(&request(true, 96), true, 1);
    now += INTERVAL;
    assert!(matches!(
        show(&shapes[CACHE_ENTRIES], now),
        CursorShape::Image { .. }
    ));
}

/// The first change is sent at once, then the newest at most every interval; the same
/// pointer noted again or a change back to what the device shows sends nothing.
#[test]
fn changes_are_coalesced() {
    let cursor = ClientCursor::default();
    let start = Instant::now();
    cursor.on_request(&request(true, 96), true, 1);
    assert_eq!(cursor.next_due(), None);
    let arrow = solid(4, 4, [1, 1, 1, 255]);
    let beam = solid(4, 4, [2, 2, 2, 255]);
    let hand = solid(4, 4, [3, 3, 3, 255]);
    assert!(cursor.note(None, "D1"));
    assert_eq!(
        decoded(cursor.take(1, start, scale(100))),
        CursorShape::Hide
    );
    assert!(!cursor.note(None, "D1"));
    assert!(cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    assert!(!cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    assert_eq!(cursor.next_due(), Some(start + INTERVAL));
    assert_eq!(cursor.take(1, start + INTERVAL / 2, scale(100)), None);
    assert!(cursor.note(Some(pointer(&beam, 4, 4)), "D1"));
    assert!(cursor.note(Some(pointer(&hand, 4, 4)), "D1"));
    let CursorShape::Image { image, .. } = decoded(cursor.take(1, start + INTERVAL, scale(100)))
    else {
        panic!("newest shape not sent");
    };
    assert_eq!(image.pixels, hand.to_vec());
    assert_eq!(cursor.next_due(), None);
    assert_eq!(cursor.take(1, start + INTERVAL * 3, scale(100)), None);
    // Hidden and back within an interval: the device already shows the hand.
    assert!(cursor.note(None, "D1"));
    assert!(cursor.note(Some(pointer(&hand, 4, 4)), "D1"));
    assert_eq!(cursor.take(1, start + INTERVAL * 4, scale(100)), None);
}

/// The scale is read once a display, and a failed read sends 100%.
#[test]
fn the_scale_is_read_per_display() {
    let cursor = ClientCursor::default();
    let mut now = Instant::now();
    cursor.on_request(&request(true, 96), true, 1);
    let a = solid(4, 4, [1, 1, 1, 255]);
    let b = solid(4, 4, [2, 2, 2, 255]);
    let scale_of = |shape: CursorShape| match shape {
        CursorShape::Image { image, .. } => image.scale,
        other => panic!("{other:?}"),
    };
    cursor.note(Some(pointer(&a, 4, 4)), "D1");
    assert_eq!(scale_of(decoded(cursor.take(1, now, scale(250)))), 250);
    cursor.note(Some(pointer(&b, 4, 4)), "D1");
    now += INTERVAL;
    assert_eq!(
        scale_of(decoded(cursor.take(1, now, |_| panic!("read again")))),
        250
    );
    cursor.note(Some(pointer(&a, 4, 4)), "D2");
    now += INTERVAL;
    assert_eq!(
        scale_of(decoded(
            cursor.take(1, now, |_| Some(Err(anyhow::anyhow!("gone"))))
        )),
        100
    );
    cursor.note(Some(pointer(&b, 4, 4)), "D3");
    now += INTERVAL;
    assert_eq!(
        scale_of(decoded(cursor.take(1, now, scale(900)))),
        MAX_SCALE
    );
}

#[test]
fn a_shape_waits_while_its_display_scale_is_read_elsewhere() {
    let cursor = ClientCursor::default();
    let now = Instant::now();
    cursor.on_request(&request(true, 96), true, 1);
    let a = solid(4, 4, [1, 1, 1, 255]);
    cursor.note(Some(pointer(&a, 4, 4)), "D1");
    // The control thread never waits for the lookup: the shape stays pending,
    // with no deadline that would spin the loop meanwhile.
    assert_eq!(cursor.take(1, now, |_| None), None);
    assert_eq!(cursor.next_due(), None);
    assert_eq!(cursor.take(1, now, |_| None), None);
    match decoded(cursor.take(1, now, scale(150))) {
        CursorShape::Image { image, .. } => assert_eq!(image.scale, 150),
        other => panic!("{other:?}"),
    }
    // Hiding the pointer needs no scale.
    cursor.note(None, "D2");
    assert_eq!(
        decoded(cursor.take(1, now + INTERVAL, |_| panic!("no scale needed"))),
        CursorShape::Hide
    );
    // A display change after a sent shape: its deadline has passed, yet while the
    // new display's scale is read the loop gets no deadline to spin on.
    cursor.note(Some(pointer(&a, 4, 4)), "D3");
    assert_eq!(cursor.next_due(), Some(now + INTERVAL * 2));
    assert_eq!(cursor.take(1, now + INTERVAL * 3, |_| None), None);
    assert_eq!(cursor.next_due(), None);
    // The next take after the reader's wake sends it.
    assert!(matches!(
        decoded(cursor.take(1, now + INTERVAL * 3, scale(125))),
        CursorShape::Image { .. } | CursorShape::Show { .. }
    ));
    assert_eq!(cursor.next_due(), None);
}

fn converted(noted: Noted, max_edge: u16, scale: u16) -> CursorImage {
    match image(&noted, max_edge, scale, false) {
        Converted::Image(image) => image,
        Converted::Hidden => panic!("hidden"),
        Converted::Unusable(why) => panic!("{why}"),
    }
}

fn noted(width: u32, height: u32, logic: bool, pixels: Vec<u8>) -> Noted {
    Noted {
        width,
        height,
        hotspot: [0, 0],
        logic,
        pixels: pixels.into(),
        output: "D1".into(),
    }
}

/// Inverting pixels become black with a white outline, a transparent XOR is left out, and
/// opaque logic pixels keep their color.
#[test]
fn inverting_pixels_become_black_with_a_white_outline() {
    // A 3x3 monochrome shape: one inverting pixel in the middle, a no-op XOR at the top
    // left, an opaque red one at the bottom right.
    let mut pixels = vec![0u8; 9 * 4];
    pixels[4 * 4..4 * 4 + 4].copy_from_slice(&[255, 255, 255, 128]);
    pixels[..4].copy_from_slice(&[0, 0, 0, 128]);
    pixels[8 * 4..].copy_from_slice(&[255, 0, 0, 255]);
    let image = converted(noted(3, 3, true, pixels), 96, 100);
    let at = |n: usize| &image.pixels[n * 4..n * 4 + 4];
    assert_eq!(at(4), [0, 0, 0, 255]);
    for outline in [0, 1, 2, 3, 5, 6, 7] {
        assert_eq!(at(outline), [255, 255, 255, 255], "{outline}");
    }
    assert_eq!(at(8), [255, 0, 0, 255]);
    // A color shape keeps its straight alpha.
    let glass = converted(noted(1, 1, false, vec![9, 8, 7, 100]), 96, 100);
    assert_eq!(glass.pixels, [9, 8, 7, 100]);
}

/// Windows' inverted schemes draw an opaque black border (`AND=0, XOR=0`) around an inverting
/// body (`AND=1, XOR=1`). The white outline belongs outside that border, not under it, or the
/// whole cursor is a plain black silhouette on a dark desktop (issue 192).
#[test]
fn an_inverted_scheme_cursor_is_outlined_around_its_black_border() {
    // A 7x7 cursor: a transparent margin, a two-pixel black border, an inverting 3x3 body.
    let mut pixels = vec![0u8; 7 * 7 * 4];
    for y in 1..6 {
        for x in 1..6 {
            let at = y * 7 + x;
            let body = (3..=5).contains(&x) && (3..=5).contains(&y);
            let pixel = if body {
                [255, 255, 255, 128]
            } else {
                [0, 0, 0, 255]
            };
            pixels[at * 4..at * 4 + 4].copy_from_slice(&pixel);
        }
    }
    let image = converted(noted(7, 7, true, pixels), 127, 300);
    let at = |x: usize, y: usize| &image.pixels[(y * 7 + x) * 4..][..4];
    // The body and its whole border stay black, as the host draws them.
    for (x, y) in [(4, 4), (1, 1), (5, 5), (3, 1), (1, 4)] {
        assert_eq!(at(x, y), [0, 0, 0, 255], "{x},{y}");
    }
    // The outline is on the outside of the border, where it can be seen.
    for (x, y) in [
        (0, 0),
        (2, 0),
        (6, 0),
        (0, 2),
        (6, 4),
        (0, 6),
        (3, 6),
        (6, 6),
    ] {
        assert_eq!(at(x, y), [255, 255, 255, 255], "{x},{y}");
    }
}

/// Windows Black scheme cursors are masked (`logic = true`) with an opaque black body and an
/// opaque white border, and no inverting pixels: `outline` must leave them untouched.
#[test]
fn windows_black_scheme_without_inverting_pixels_is_not_outlined() {
    let mut pixels = vec![0u8; 5 * 5 * 4];
    for y in 1..=3 {
        for x in 1..=3 {
            let at = y * 5 + x;
            let pixel = if (x, y) == (2, 2) {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            };
            pixels[at * 4..at * 4 + 4].copy_from_slice(&pixel);
        }
    }
    let image = converted(noted(5, 5, true, pixels), 127, 100);
    let at = |x: usize, y: usize| &image.pixels[(y * 5 + x) * 4..][..4];
    assert_eq!(at(2, 2), [0, 0, 0, 255]);
    assert_eq!(at(1, 1), [255, 255, 255, 255]);
    for (x, y) in [(0, 0), (2, 0), (4, 0), (0, 2), (4, 2), (0, 4), (4, 4)] {
        assert_eq!(at(x, y), [0, 0, 0, 0], "{x},{y}");
    }
}

/// Opaque colored pixels touching an inverting pixel keep their color and are not expanded
/// into the white outline's black-glyph flood fill.
#[test]
fn masked_colored_pixels_touching_an_inverting_pixel_are_not_outlined() {
    let mut pixels = vec![0u8; 5 * 5 * 4];
    // Center pixel is inverting; its right neighbor is opaque red.
    pixels[(2 * 5 + 2) * 4..(2 * 5 + 2) * 4 + 4].copy_from_slice(&[255, 255, 255, 128]);
    pixels[(2 * 5 + 3) * 4..(2 * 5 + 3) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
    let image = converted(noted(5, 5, true, pixels), 127, 100);
    let at = |x: usize, y: usize| &image.pixels[(y * 5 + x) * 4..][..4];
    assert_eq!(at(2, 2), [0, 0, 0, 255]);
    assert_eq!(at(3, 2), [255, 0, 0, 255]);
    // Transparent neighbors of the inverting pixel get the white outline.
    for (x, y) in [(1, 1), (2, 1), (3, 1), (1, 2), (1, 3), (2, 3), (3, 3)] {
        assert_eq!(at(x, y), [255, 255, 255, 255], "{x},{y}");
    }
    // Transparent neighbors of only the red pixel stay transparent.
    for (x, y) in [(4, 1), (4, 2), (4, 3)] {
        assert_eq!(at(x, y), [0, 0, 0, 0], "{x},{y}");
    }
}

/// A shape past the device's edge is shrunk with its hotspot and scale; an invisible one
/// hides the pointer and a malformed one is not sent.
#[test]
fn large_and_unusable_shapes() {
    let mut big = noted(128, 64, false, [0, 0, 255, 255].repeat(128 * 64));
    big.hotspot = [127, 32];
    let image = converted(big.clone(), 96, 200);
    assert_eq!((image.width, image.height), (96, 48));
    assert_eq!((image.hotspot_x, image.hotspot_y), (95, 24));
    assert_eq!(image.scale, 150);
    assert!(
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0, 0, 255, 255])
    );
    // Shrunk below 100% the scale stays at the least the protocol takes.
    let image = converted(big, 32, 100);
    assert_eq!((image.width, image.height, image.scale), (32, 16, 100));
    // Half transparent: the color is weighted by alpha.
    let mut pixels = [0u8; 8];
    pixels[..4].copy_from_slice(&[200, 100, 50, 255]);
    let image = converted(noted(2, 1, false, pixels.to_vec()), 1, 100);
    assert_eq!(image.pixels, [200, 100, 50, 128]);
    assert!(matches!(
        image_of(noted(2, 2, false, vec![0; 16])),
        Converted::Hidden
    ));
    assert!(matches!(
        image_of(noted(2, 2, true, [0, 0, 0, 128].repeat(4))),
        Converted::Hidden
    ));
    assert!(matches!(
        image_of(noted(2, 2, false, vec![255; 12])),
        Converted::Unusable(_)
    ));
    assert!(matches!(
        image_of(noted(0, 2, false, Vec::new())),
        Converted::Unusable(_)
    ));
    // Hidden shapes are sent as HIDE, malformed ones as DEFAULT.
    let cursor = ClientCursor::default();
    cursor.on_request(&request(true, 96), true, 1);
    let clear: Arc<[u8]> = vec![0; 16].into();
    cursor.note(Some(pointer(&clear, 2, 2)), "D1");
    let now = Instant::now();
    assert_eq!(decoded(cursor.take(1, now, scale(100))), CursorShape::Hide);
    let short: Arc<[u8]> = vec![255; 12].into();
    cursor.note(Some(pointer(&short, 2, 2)), "D1");
    assert_eq!(
        decoded(cursor.take(1, now + INTERVAL, scale(100))),
        CursorShape::Default
    );
}

fn image_of(noted: Noted) -> Converted {
    image(&noted, 96, 100, false)
}

/// A client that asked for more than 96 px a side gets the host's full extent, so the desktop
/// can draw a shrunk pointer at the size the host drew it (issue 232).
#[test]
fn a_cursor_past_127_keeps_its_original_extent_for_a_v2_client() {
    let mut big = noted(256, 256, false, [0, 0, 255, 255].repeat(256 * 256));
    big.hotspot = [200, 100];
    let Converted::Image(shrunk) = image(&big, 127, 400, true) else {
        panic!("not an image");
    };
    assert_eq!((shrunk.width, shrunk.height), (127, 127));
    assert_eq!((shrunk.original_width, shrunk.original_height), (256, 256));
    assert_eq!(shrunk.scale, 198, "400% shrunk by 127/256");
    assert_eq!((shrunk.hotspot_x, shrunk.hotspot_y), (99, 50));
    // A version 1 client gets the legacy edge and no original extent.
    let Converted::Image(old) = image(&big, 96, 400, false) else {
        panic!("not an image");
    };
    assert_eq!((old.width, old.height), (96, 96));
    assert_eq!((old.original_width, old.original_height), (0, 0));
    assert_eq!(old.scale, 150);
}

/// A client that asked for the version 1 edge gets version 1 images: a pre-change Nightjar
/// rejects version 2, so a new host must never send it there.
#[test]
fn an_old_client_gets_version_1_images_within_its_96_edge() {
    let cursor = ClientCursor::default();
    cursor.on_request(&request(true, 96), true, 1);
    let big = solid(256, 256, [30, 40, 50, 255]);
    cursor.note(Some(pointer(&big, 256, 256)), "D1");
    let wire = cursor.take(1, Instant::now(), scale(400)).expect("a shape");
    assert_eq!(wire[0], 1, "version 1 to a client that asked for 96");
    let CursorShape::Image { image, .. } = CursorShape::decode(&wire).expect("a valid shape")
    else {
        panic!("not an image");
    };
    assert_eq!((image.width, image.height), (96, 96));
    assert_eq!((image.original_width, image.original_height), (0, 0));
    assert_eq!(image.scale, 150);
}

/// A pointer the video thread notes after the control loop's look is sent on
/// its next one, and the gate stays set while a coalesced shape waits out its
/// window.
#[test]
fn a_pointer_noted_after_the_loops_look_is_sent_on_the_next_one() {
    let cursor = ClientCursor::default();
    let arrow = solid(4, 4, [10, 20, 30, 255]);
    let other = solid(4, 4, [40, 50, 60, 255]);
    let now = Instant::now();
    cursor.on_request(&request(true, 96), true, 1);
    // A quiet pass: the gate the control loop reads says nothing waits, and
    // the wait's own deadline is none either.
    assert!(!cursor.queued());
    assert_eq!(cursor.take(1, now, scale(100)), None);
    assert_eq!(cursor.next_due(), None);
    // The video thread notes a change after the look above.
    assert!(cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    assert!(cursor.queued(), "the next pass sees the shape");
    assert_eq!(cursor.next_due(), None, "the first shape is not coalesced");
    assert!(matches!(
        decoded(cursor.take(1, now, scale(100))),
        CursorShape::Image { .. }
    ));
    assert!(!cursor.queued());
    assert_eq!(cursor.next_due(), None, "nothing waits");
    // A change inside the 16 ms window: nothing goes out now, but the gate
    // stays set, and the wait reports when the newest shape is due.
    assert!(cursor.note(Some(pointer(&other, 4, 4)), "D1"));
    assert!(cursor.queued());
    assert_eq!(
        cursor.take(1, now + Duration::from_millis(8), scale(100)),
        None,
        "coalesced"
    );
    assert!(cursor.queued(), "the newest shape still waits");
    assert_eq!(cursor.next_due(), Some(now + INTERVAL));
    assert!(matches!(
        decoded(cursor.take(1, now + INTERVAL, scale(100))),
        CursorShape::Image { .. }
    ));
    assert!(!cursor.queued(), "the last shape cleared the gate");
}

#[test]
fn follow_output_recomputes_scale_after_monitor_switch() {
    let cursor = ClientCursor::default();
    let arrow = solid(4, 4, [10, 20, 30, 255]);
    let now = Instant::now();
    // No active cursor session or hidden pointer -> no-op.
    assert!(!cursor.follow_output("D2"));
    cursor.on_request(&request(true, 96), true, 1);
    assert!(cursor.note(None, "D1"));
    assert!(!cursor.follow_output("D2"));
    let _ = cursor.take(1, now, scale(100));

    assert!(cursor.note(Some(pointer(&arrow, 4, 4)), "D1"));
    assert!(matches!(
        decoded(cursor.take(1, now + INTERVAL, |out| {
            assert_eq!(out, "D1");
            Some(Ok(100))
        })),
        CursorShape::Image { ref image, .. } if image.scale == 100
    ));
    // Following the same output is a no-op; switching to D2 queries D2's scale.
    assert!(!cursor.follow_output("D1"));
    assert!(cursor.follow_output("D2"));
    assert!(cursor.queued());
    assert!(matches!(
        decoded(cursor.take(1, now + INTERVAL * 2, |out| {
            assert_eq!(out, "D2");
            Some(Ok(200))
        })),
        CursorShape::Image { ref image, .. } if image.scale == 200
    ));
}

#[test]
fn cursor_position_seq_stays_monotonic_across_disable_and_reenable() {
    let cursor = ClientCursor::default();
    let arrow = solid(4, 4, [10, 20, 30, 255]);
    let enable = CursorShapeRequest {
        enabled: true,
        max_edge: 96,
        want_position: true,
    }
    .encode_bytes();
    let disable = CursorShapeRequest {
        enabled: false,
        max_edge: 96,
        want_position: false,
    }
    .encode_bytes();

    assert_eq!(cursor.on_request(&enable, true, 1), Some(true));
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([100, 100]),
        (1920, 1080),
    ));
    let first = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(first.seq, 1);

    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([200, 150]),
        (1920, 1080),
    ));
    let second = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(second.seq, 2);

    // Disable and re-enable (and also re-enable directly without disabling):
    // seq must stay strictly greater than prior packets so in-flight unreliable
    // 0x5542 packets cannot poison the client's monotonic filter.
    assert_eq!(cursor.on_request(&disable, true, 1), Some(false));
    assert_eq!(cursor.on_request(&enable, true, 1), Some(true));
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([300, 200]),
        (1920, 1080),
    ));
    let third = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(third.seq, 3);

    assert_eq!(cursor.on_request(&enable, true, 1), Some(true));
    assert!(cursor.note_with_position(
        Some(pointer(&arrow, 4, 4)),
        "D1",
        Some([400, 250]),
        (1920, 1080),
    ));
    let fourth = CursorPosition::decode(&cursor.take_position(1).unwrap()).unwrap();
    assert_eq!(fourth.seq, 4);
}
