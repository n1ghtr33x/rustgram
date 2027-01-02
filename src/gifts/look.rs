//! What is drawn around a gift: the round gradient behind a collectible one,
//! its symbol strewn over it, and the ribbon over the corner.

use crate::{media::motion, ui::Files};
use gpui::{Hsla, Image, ImageFormat, Img, RenderImage, Rgba, div, img, prelude::*, px};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, sync::Arc};
use tdlib_rs::types;

/// A symbol in a colour, by its file
type Tinted = HashMap<(PathBuf, u32), Arc<RenderImage>>;

thread_local! {
    static TINTED: RefCell<Tinted> = RefCell::default();
}

/// PatternBgPoints: where a symbol is, as parts of the sides, how large it is
/// and how much of it is seen
const POINTS: [(f32, f32, bool, f32); 18] = [
    (0.5, 0.066, false, 0.2),
    (0.177, 0.168, false, 0.2),
    (0.822, 0.168, false, 0.2),
    (0.37, 0.168, true, 0.3),
    (0.63, 0.168, true, 0.3),
    (0.277, 0.308, false, 0.3),
    (0.723, 0.308, false, 0.3),
    (0.13, 0.42, false, 0.2),
    (0.87, 0.42, false, 0.2),
    (0.27, 0.533, true, 0.3),
    (0.73, 0.533, true, 0.3),
    (0.2, 0.73, false, 0.2),
    (0.8, 0.73, false, 0.2),
    (0.302, 0.825, true, 0.3),
    (0.698, 0.825, true, 0.3),
    (0.5, 0.876, true, 0.2),
    (0.144, 0.936, false, 0.2),
    (0.856, 0.936, false, 0.2),
];

/// A colour as Telegram writes it
pub fn color(value: i32) -> Hsla {
    gpui::rgb(value as u32 & 0xff_ffff).into()
}

fn hex(color: Hsla) -> (String, f32) {
    let Rgba { r, g, b, a } = color.into();
    let [r, g, b] = [r, g, b].map(|part| (part * 255.).round() as u8);
    (format!("#{r:02x}{g:02x}{b:02x}"), a)
}

fn svg(body: &str, (w, h): (f32, f32)) -> Img {
    let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>"#);
    img(Arc::new(Image::from_bytes(ImageFormat::Svg, text.into_bytes()))).w(px(w)).h(px(h))
}

/// CreateTopBgGradient: from the middle to the edge at half of the height
fn gradient((w, h): (f32, f32), colors: &types::UpgradedGiftBackdropColors) -> Img {
    let [center, edge] = [colors.center_color, colors.edge_color].map(|value| hex(color(value)).0);
    let (x, y) = (w / 2., h / 2.);
    let body = format!(
        r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="{x}" cy="{y}" r="{y}"><stop offset="0" stop-color="{center}"/><stop offset="1" stop-color="{edge}"/></radialGradient><rect width="{w}" height="{h}" fill="url(#g)"/>"#
    );
    svg(&body, (w, h))
}

/// The symbol of a gift in the colour of its backdrop. The small picture of
/// the sticker is enough for it; where there is none, one of its frames is.
fn symbol(sticker: &types::Sticker, value: i32, files: &Files, motions: &motion::Motions) -> Option<Arc<RenderImage>> {
    const SIDE: u32 = 72;
    let still = sticker.thumbnail.as_ref().and_then(|small| files.get(&small.file.id));
    let path = still.or_else(|| files.get(&sticker.sticker.id))?;
    let key = (path.clone(), value as u32);
    if let Some(known) = TINTED.with_borrow(|all| all.get(&key).cloned()) {
        return Some(known);
    }
    let Rgba { r, g, b, .. } = color(value).into();
    let tint = [r, g, b, 1.].map(|part| (part * 255.).round() as u8);
    let drawn = crate::stickers::moods::tint(path, tint, SIDE).or_else(|| {
        let frame = motions.show(sticker.sticker.id, path, (SIDE as f32, SIDE as f32))?;
        Some(crate::stickers::moods::dyed(motion::rgba(&frame)?, tint))
    })?;
    // ponytail: never emptied; a symbol takes 20 KB, to be bounded if somebody
    // scrolls through thousands of them.
    TINTED.with_borrow_mut(|all| all.insert(key, drawn.clone()));
    Some(drawn)
}

/// The backdrop of a collectible gift with its symbol: PaintBgPoints. It fills
/// a place of this size; `scale` is that of the symbols, 1 in a large place.
pub fn backdrop(
    size: (f32, f32),
    round: f32,
    colors: &types::UpgradedGiftBackdropColors,
    sign: &types::Sticker,
    (files, motions): (&Files, &motion::Motions),
    scale: f32,
) -> gpui::Div {
    // The points go a twelfth of the width beyond the edges.
    let out = size.0 / 12.;
    let (wide, high) = (size.0 + 2. * out, size.1 + 2. * out);
    let sign = symbol(sign, colors.symbol_color, files, motions);
    let signs = sign.into_iter().flat_map(move |sign| {
        POINTS.map(move |(x, y, large, shown)| {
            // kLarge and kSmall of a large custom emoji
            let side = 24. * if large { 0.85 } else { 0.7 } * scale;
            img(sign.clone())
                .absolute()
                .left(px(x * wide - out - side / 2.))
                .top(px(y * high - out - side / 2.))
                .size(px(side))
                .opacity(shown)
        })
    });
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(px(size.0))
        .h(px(size.1))
        .rounded(px(round))
        .overflow_hidden()
        .child(gradient(size, colors).absolute().left_0().top_0().rounded(px(round)))
        .children(signs)
}

/// The ribbon over the right upper corner: ValidateRotatedBadge. `wide` is how
/// much the words take at the size of messages.
pub fn ribbon(words: &str, wide: f32, [from, to]: [Hsla; 2], ink: Hsla, small: bool) -> Img {
    // giftBoxGiftBadgeFont and msgServiceGiftBoxBadgeFont
    let size = if small { 10. } else { 11. };
    let line = if small { 14. } else { 15. };
    let (wide, high) = (wide * size / 13. + 6., line + if small { 0. } else { 4. });
    let skip = wide / std::f32::consts::SQRT_2;
    let side = wide + line * 2.;
    let ((from, seen), (to, _), (ink, _)) = (hex(from), hex(to), hex(ink));
    let words = words.replace('&', "&amp;").replace('<', "&lt;");
    let body = format!(
        r#"<linearGradient id="r" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="{wide}" y2="0"><stop offset="0" stop-color="{from}"/><stop offset="1" stop-color="{to}"/></linearGradient><g transform="translate({} {}) rotate(45)"><rect x="{}" y="0" width="{}" height="{high}" fill="url(#r)" fill-opacity="{seen}"/><text x="{}" y="{}" text-anchor="middle" font-family="Open Sans, Segoe UI" font-weight="600" font-size="{size}" fill="{ink}">{words}</text></g>"#,
        side - skip,
        if small { 0. } else { 2. },
        -5. * wide,
        12. * wide,
        wide / 2.,
        high / 2. + size * 0.36,
    );
    svg(&body, (side, side)).absolute().right_0().top_0()
}
