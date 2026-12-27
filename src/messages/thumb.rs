//! The small picture that stands for a photo or a film until it has come:
//! blurred as Telegram Desktop blurs it.

use crate::telegram::model::Media;
use gpui::{Image, ImageFormat};
use image::{ImageFormat as Format, RgbaImage};
use std::{cell::RefCell, collections::HashMap, io::Cursor, sync::Arc};

/// Images::Blur: its radius of three is a stack of seven pixels with these
/// weights out of sixteen, first along the rows and then along the columns.
const WEIGHTS: [u32; 7] = [1, 2, 3, 4, 3, 2, 1];

thread_local! {
    /// The blurred pictures by the numbers of the small ones
    static SOFT: RefCell<HashMap<u64, Arc<Image>>> = RefCell::default();
}

/// One pass of the blur over lines of `len` pixels: `at` finds a pixel of a
/// line. Past the ends of a line its last pixel counts.
fn pass(pixels: &mut RgbaImage, along_rows: bool) {
    let (width, height) = pixels.dimensions();
    let (lines, len) = if along_rows { (height, width) } else { (width, height) };
    let place = |line: u32, at: u32| if along_rows { (at, line) } else { (line, at) };
    let source = pixels.clone();
    for line in 0..lines {
        for at in 0..len {
            let mut sum = [0u32; 4];
            for (step, weight) in WEIGHTS.iter().enumerate() {
                let from = (at + step as u32).saturating_sub(3).min(len - 1);
                let (x, y) = place(line, from);
                for (sum, part) in sum.iter_mut().zip(source.get_pixel(x, y).0) {
                    *sum += part as u32 * weight;
                }
            }
            let (x, y) = place(line, at);
            pixels.put_pixel(x, y, image::Rgba(sum.map(|sum| (sum >> 4) as u8)));
        }
    }
}

/// The picture blurred. One that is too small for the stack stays as it is,
/// as in Images::Blur.
fn blur(mut pixels: RgbaImage) -> RgbaImage {
    if pixels.width() > WEIGHTS.len() as u32 && pixels.height() > WEIGHTS.len() as u32 {
        pass(&mut pixels, true);
        pass(&mut pixels, false);
    }
    pixels
}

fn soft(small: &Arc<Image>) -> Arc<Image> {
    SOFT.with_borrow_mut(|soft| {
        // ponytail: everything goes when there are too many; an order of use
        // if chats with thousands of pictures show them blurred again.
        if soft.len() > 2000 {
            soft.clear();
        }
        soft.entry(small.id()).or_insert_with(|| blurred(small).unwrap_or_else(|| small.clone())).clone()
    })
}

fn blurred(small: &Image) -> Option<Arc<Image>> {
    let pixels = blur(image::load_from_memory(small.bytes()).ok()?.to_rgba8());
    // Images::Prepare stretches it smoothly after the blur. Most of that is
    // done here: stretched from its forty pixels in the window, the picture
    // would fade out along its edges, by half a pixel of its own.
    let (width, height) = (pixels.width() * LARGER, pixels.height() * LARGER);
    let pixels = image::imageops::resize(&pixels, width, height, image::imageops::FilterType::Triangle);
    let mut bytes = Vec::new();
    pixels.write_to(&mut Cursor::new(&mut bytes), Format::Png).ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

/// How many times larger the blurred picture is kept than the small one
const LARGER: u32 = 8;

/// The media of a message with its small picture blurred, if it has one.
pub fn softened(media: &Media) -> Option<Media> {
    let preview = Some(soft(media.preview.as_ref()?));
    Some(Media { preview, ..media.clone() })
}

/// A small sharp picture for a made-up photo that never comes: a sun over
/// two hills, 40 by 27, as large as the ones that Telegram sends along.
pub fn made_up() -> Arc<Image> {
    let pixels = RgbaImage::from_fn(40, 27, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let sun = (x - 28.).hypot(y - 8.) < 4.5;
        let hill = y > 12. + (x - 12.).abs() * 0.7 || y > 16. + (x - 30.).abs() * 0.5;
        image::Rgba(match (sun, hill) {
            (true, _) => [255, 236, 170, 255],
            (false, true) => [38, 34, 74, 255],
            (false, false) => [200, 120 + (y * 4.) as u8, 150, 255],
        })
    });
    let mut bytes = Vec::new();
    pixels.write_to(&mut Cursor::new(&mut bytes), Format::Png).expect("a picture in memory");
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blur_spreads_a_point_as_the_stack_does() {
        let mut pixels = RgbaImage::new(9, 9);
        pixels.put_pixel(4, 4, image::Rgba([160, 0, 0, 255]));
        let soft = blur(pixels);
        // Four sixteenths twice in the middle, one sixteenth twice in a corner of the stack.
        assert_eq!(soft.get_pixel(4, 4).0[0], 10);
        assert_eq!(soft.get_pixel(1, 4).0[0], 2);
        assert_eq!(soft.get_pixel(0, 4).0[0], 0);
        // An even colour stays what it is, also at the edges.
        let even = blur(RgbaImage::from_pixel(9, 9, image::Rgba([80, 80, 80, 255])));
        assert!(even.pixels().all(|pixel| pixel.0 == [80, 80, 80, 255]));
        // What is smaller than the stack is left alone.
        let small = RgbaImage::from_pixel(5, 5, image::Rgba([1, 2, 3, 4]));
        assert_eq!(blur(small.clone()), small);
    }
}
