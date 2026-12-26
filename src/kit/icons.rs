//! Telegram Desktop's icon masks, tinted and resampled for the display scale.
//!
//! The source PNGs are masks: the blue channel is the opacity, as in
//! Telegram Desktop's `colorizeImage`.

use gpui::{Hsla, Img, RenderImage, Rgba, Styled, img, px};
use image::{Frame, RgbaImage, imageops::FilterType};
use smallvec::SmallVec;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

include!(concat!(env!("OUT_DIR"), "/icon_table.rs"));

type Key = (&'static str, [u8; 4], u32);

thread_local! {
    static CACHE: RefCell<HashMap<Key, (Arc<RenderImage>, f32, f32)>> = RefCell::default();
}

fn bytes(name: &str) -> Option<&'static [u8]> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

fn decode(name: &str) -> Option<RgbaImage> {
    Some(image::load_from_memory(bytes(name)?).ok()?.to_rgba8())
}

/// An icon at its natural Telegram size, tinted with `color`.
pub fn icon(name: &'static str, color: Hsla, scale: f32) -> Img {
    let rgba = Rgba::from(color);
    let tint = [rgba.r, rgba.g, rgba.b, rgba.a].map(|v| (v * 255.).round() as u8);
    let key = (name, tint, (scale * 100.) as u32);
    let (image, w, h) = CACHE.with_borrow_mut(|cache| {
        cache.entry(key).or_insert_with(|| render(name, tint, scale)).clone()
    });
    img(image).w(px(w)).h(px(h)).flex_none()
}

fn render(name: &str, tint: [u8; 4], scale: f32) -> (Arc<RenderImage>, f32, f32) {
    let base = decode(name).unwrap_or_else(|| panic!("missing icon {name}"));
    let (w, h) = base.dimensions();
    let target = (
        (w as f32 * scale).round() as u32,
        (h as f32 * scale).round() as u32,
    );
    let mask = if target == (w, h) {
        base
    } else {
        // Use the smallest source that is at least as large as the target.
        let source = if scale <= 2. { "@2x" } else { "@3x" };
        let large = decode(&format!("{name}{source}")).unwrap_or(base);
        image::imageops::resize(&large, target.0, target.1, FilterType::Triangle)
    };
    let mut out = mask;
    for pixel in out.pixels_mut() {
        let alpha = pixel[2] as u32 * tint[3] as u32 / 255;
        // GPUI expects BGRA.
        pixel.0 = [tint[2], tint[1], tint[0], alpha as u8];
    }
    let frames: SmallVec<[Frame; 1]> = SmallVec::from_elem(Frame::new(out), 1);
    (Arc::new(RenderImage::new(frames)), w as f32, h as f32)
}
