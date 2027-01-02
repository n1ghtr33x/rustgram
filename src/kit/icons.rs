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

/// How opaque an icon is in a square of that side, for those who draw without GPUI
pub fn opacity(name: &str, side: u32) -> Option<Vec<u8>> {
    let whole = image::imageops::resize(&decode(name)?, side, side, FilterType::Lanczos3);
    Some(whole.pixels().map(|pixel| pixel[2]).collect())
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
    let base = decode(name).unwrap_or_else(|| {
        // The test below reads the names in the sources. A name that it cannot
        // see leaves an empty place instead of ending the program.
        if cfg!(debug_assertions) {
            panic!("missing icon {name}");
        }
        log::error!("missing icon {name}");
        RgbaImage::new(1, 1)
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings and events of mini apps that begin like the names of icons
    const OTHER: [&str; 23] = [
        "chat_background",
        "chat_folder_chosen_chat_count_max",
        "chat_folder_count_max",
        "chat_set_theme",
        "chat_types",
        "chats_collapsed",
        "chats_width",
        "color_key",
        "emoji_status",
        "emoji_status_access_requested",
        "emoji_status_failed",
        "emoji_status_set",
        "inline_bot_buttons",
        "inline_bots",
        "photo_file_size",
        "pinned_archived_chat_count_max",
        "pinned_chat_count_max",
        "pinned_gift_count_max",
        "profile_badge",
        "profile_music",
        "profile_pictures",
        "settings_button_pressed",
        "simple_web_view",
    ];
    /// What is given the name of an icon among other things
    const HELPERS: [&str; 5] = ["icon(", "menu_item(", "page_row(", "play_circle(", "top_button("];

    /// Whether it is written like the name of an icon: `menu_boosts`
    fn named(word: &str) -> bool {
        word.contains('_') && word.bytes().all(|b| b == b'_' || b.is_ascii_lowercase() || b.is_ascii_digit())
    }

    fn family(name: &str) -> &str {
        name.split('_').next().unwrap()
    }

    #[test]
    fn every_icon_named_in_the_sources_exists() {
        // All of them at once: a new family of icons can bring many at a time.
        let mut missing = Vec::new();
        let mut exists = |name: &str, file: &str| {
            if bytes(name).is_none() {
                missing.push(format!("{name} in {file}"));
            }
        };
        let families: Vec<&str> = ICONS.iter().map(|(name, _)| family(name)).collect();
        // This file names no icons, only the words to look for.
        let sources = crate::app::hidden::sources().into_iter().filter(|(file, _)| file != "icons.rs");
        for (file, text) in sources {
            for (at, call) in text.match_indices("icon(\"") {
                let name = text[at + call.len()..].split('"').next().unwrap();
                // `folder_icon` is given the name that Telegram has for a folder.
                if !text[..at].ends_with("folder_") {
                    exists(name, &file);
                }
            }
            // The strings of a call up to its first bracket; the others are ids, labels and colours.
            for call in HELPERS.iter().flat_map(|helper| text.split(helper).skip(1)) {
                let given = call.split(')').next().unwrap();
                given.split('"').skip(1).step_by(2).filter(|word| named(word)).for_each(|name| exists(name, &file));
            }
            // Most names pass through closures, tables and `match`, so every string
            // that begins like the icons of some family has to be one of them.
            for word in text.split('"').filter(|word| named(word) && !OTHER.contains(word)) {
                if families.contains(&family(word)) {
                    exists(word, &file);
                }
            }
        }
        assert!(missing.is_empty(), "no such icons, or add what is not an icon to OTHER: {missing:?}");
    }
}
