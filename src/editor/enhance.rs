//! Makes the light of a photo even and its colours stronger.
//! editor_enhance.cpp of Telegram Desktop.

use image::RgbImage;

/// The photo has so many tiles on every side, each with a curve of its own.
const TILES: usize = 4;

/// The light of a tile after its histogram was made flat, from 0 to 1
fn curve(photo: &RgbImage, (left, top): (u32, u32), (w, h): (u32, u32)) -> [f32; 256] {
    let mut counts = [0u32; 256];
    for y in top..top + h {
        for x in left..left + w {
            counts[photo.get_pixel(x, y).0.into_iter().max().unwrap_or(0) as usize] += 1;
        }
    }
    let area = w * h;
    let limit = ((1.25 * area as f32 / 256.) as u32).max(1);
    let excess: u32 = counts.iter().map(|count| count.saturating_sub(limit)).sum();
    let mut sum = 0;
    let levels = std::array::from_fn(|at| {
        sum += counts[at].min(limit) + excess / 256 + u32::from((at as u32) < excess % 256);
        (255. * sum as f32 / area as f32).min(255.).floor()
    });
    let least = levels.into_iter().find(|level| *level > 0.).unwrap_or(0.);
    let range = levels[255] - least;
    levels.map(|level| if range > 0. { (level - least) / range } else { level / 255. })
}

/// The tile before a place between 0 and 1, and how far it is to the next
fn between(at: f32) -> (usize, f32) {
    let at = (at.clamp(0.125, 0.87499) - 0.125) * TILES as f32;
    let tile = (at as usize).min(TILES - 2);
    (tile, at - tile as f32)
}

/// `amount` goes from 0 to 100.
pub fn enhance(photo: &RgbImage, amount: u8) -> RgbImage {
    let (w, h) = photo.dimensions();
    let tile = (w / TILES as u32, h / TILES as u32);
    let mut better = photo.clone();
    if amount == 0 || tile.0 * tile.1 == 0 {
        return better;
    }
    let corner = |at: usize| ((at % TILES) as u32 * tile.0, (at / TILES) as u32 * tile.1);
    let curves: Vec<_> = (0..TILES * TILES).map(|at| curve(photo, corner(at), tile)).collect();
    let mix = |from: f32, to: f32, part: f32| from + (to - from) * part;
    let amount = amount.min(100) as f32 / 100.;
    let row = w as usize * 3;
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get());
    let rows = (h as usize).div_ceil(threads);
    std::thread::scope(|scope| {
        for (number, part) in better.chunks_mut(row * rows).enumerate() {
            let curves = &curves;
            scope.spawn(move || {
                for (y, line) in part.chunks_mut(row).enumerate() {
                    let (tile_y, far_y) = between(((number * rows + y) as f32 + 0.5) / h as f32);
                    for (x, point) in line.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let (tile_x, far_x) = between((x as f32 + 0.5) / w as f32);
                        let most = point[0].max(point[1]).max(point[2]);
                        let light = |x: usize, y: usize| curves[(tile_y + y) * TILES + tile_x + x][most as usize];
                        let light = mix(mix(light(0, 0), light(1, 0), far_x), mix(light(0, 1), light(1, 1), far_x), far_y);
                        let value = most as f32 / 255.;
                        let delta = value - point[0].min(point[1]).min(point[2]) as f32 / 255.;
                        let strong = if delta > 0. { delta / value } else { 0. };
                        let new_value = mix(value, (light * 1.1).clamp(0., 1.), amount);
                        let new_strong = mix(strong, (strong * 1.2).min(1.), amount);
                        for part in point {
                            // Each part stays as far between the largest and the
                            // least one as it was: this keeps the hue.
                            let far = if delta > 0. { (value - *part as f32 / 255.) / delta } else { 0. };
                            *part = (new_value * (1. - new_strong * far) * 255.).round() as u8;
                        }
                    }
                }
            });
        }
    });
    better
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn a_dull_photo_gets_more_light_and_keeps_its_hues() {
        // Everything is between 80 and 143, more blue than red.
        let dull = RgbImage::from_fn(64, 64, |x, y| {
            let light = 80 + ((x + y) / 2) as u8;
            Rgb([light / 2, light / 4 * 3, light])
        });
        assert_eq!(enhance(&dull, 0), dull);
        let (half, whole) = (enhance(&dull, 50), enhance(&dull, 100));
        let range = |photo: &RgbImage| {
            let blues = || photo.pixels().map(|point| point[2]);
            blues().max().unwrap() - blues().min().unwrap()
        };
        assert!(range(&dull) < range(&half) && range(&half) < range(&whole), "{} {}", range(&half), range(&whole));
        assert!(whole.pixels().all(|point| point[0] <= point[1] && point[1] <= point[2]));
        // Too small for its tiles
        assert_eq!(enhance(&RgbImage::new(3, 3), 100), RgbImage::new(3, 3));
    }
}
