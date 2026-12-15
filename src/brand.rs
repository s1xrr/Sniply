//! The in-app Sniply mark comes from the same ICO as both executables.
use crate::draw::{Canvas, Image, R};
use std::cell::RefCell;

const MARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark.png"));

pub fn mark(side: i32) -> Image {
    let mut image = Image::new(side, side, 0);
    let area = image.area();
    if !image.paint().draw_png(MARK, area) {
        image.paint().mid(area, "S", side * 3 / 4, 0xffff9147);
    }
    image
}

pub fn draw(canvas: &Canvas<'_>, area: R, scale: f32) {
    // Reuse a single raster at the current display scale. Drop it on a DPI change.
    thread_local! { static ICON: RefCell<Option<Image>> = const { RefCell::new(None) }; }
    let side = (area.w as f32 * scale).round().max(1.) as i32;
    ICON.with_borrow_mut(|slot| {
        if slot.as_ref().is_some_and(|im| im.w != side) {
            *slot = None;
        }
        canvas.image(slot.get_or_insert_with(|| mark(side)), area);
    });
}

#[test]
fn fold_mark_at_ui_sizes() {
    crate::draw::start();
    for size in [16, 24, 30, 36, 48, 60, 96] {
        let icon = mark(size);
        assert_eq!(icon.get((0, 0)) >> 24, 0);
        let sample = |x, y| icon.get((size * x / 100, size * y / 100));
        // The folded ribbon has open sides and three solid, warm-colored bands.
        for (x, y) in [(12, 16), (87, 83), (18, 59), (81, 40)] {
            assert!(sample(x, y) >> 24 < 32, "gap at {x},{y} at {size}px");
        }
        for y in [20, 50, 80] {
            let pixel = sample(50, y);
            assert!(pixel >> 24 > 245, "opacity at {y} at {size}px");
            assert!((pixel >> 16 & 255) > 200 && (pixel & 255) < 150);
        }
        let green = |y| sample(50, y) >> 8 & 255;
        assert!(green(20) > green(50), "fold shading at {size}px");
    }
}
