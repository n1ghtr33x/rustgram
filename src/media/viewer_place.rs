//! Where the picture of the viewer lies: its usual place, the steps of
//! zooming and how far it can be dragged, as in Telegram Desktop.

/// kZoomToScreenLevel: as large as the room allows.
pub const FIT: i32 = 1024;
/// kMaxZoomLevel: eight times larger or smaller at most.
const MOST: i32 = 7;

/// How many times larger a level shows the picture: 1 is twice, -1 a half.
fn times(level: f32) -> f32 {
    if level >= 0. { level + 1. } else { 1. / (1. - level) }
}

/// The level at which a picture touches a room from inside (countZoomFor).
fn fitting(size: (f32, f32), room: (f32, f32)) -> f32 {
    let ratio = (room.0 / size.0.max(1.)).min(room.1 / size.1.max(1.));
    if ratio >= 1. { ratio - 1. } else { 1. - 1. / ratio }
}

/// The next larger level; `full` is the level that fits the room.
pub fn larger(level: i32, full: f32) -> i32 {
    let now = level as f32;
    if level == FIT {
        let next = full.ceil() as i32;
        if next <= MOST { next } else { FIT }
    } else if now < full && (now + 1. > full || (full > MOST as f32 && level == MOST)) {
        FIT
    } else {
        (level + 1).min(MOST)
    }
}

pub fn smaller(level: i32, full: f32) -> i32 {
    let now = level as f32;
    if level == FIT {
        let next = full.floor() as i32;
        if next >= -MOST { next } else { FIT }
    } else if now > full && (now - 1. < full || (full < -MOST as f32 && level == -MOST)) {
        FIT
    } else {
        (level - 1).max(-MOST)
    }
}

/// The zoom and the left top corner of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub level: i32,
    pub x: f32,
    pub y: f32,
}

/// The window and what is kept free in it.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub view: (f32, f32),
    /// What the panel of a film takes at the bottom
    pub below: f32,
    /// A film on the whole screen
    pub full: bool,
}

impl Room {
    /// The top and height of what a picture of this size is centred in (recountSkipTop).
    fn free(&self, size: (f32, f32)) -> (f32, f32) {
        if self.full {
            return (0., self.view.1);
        }
        // mediaviewCaptionMargin
        let top = (self.view.1 - size.1 - self.below).max(11.).min(self.below);
        (top, self.view.1 - self.below - top)
    }

    fn full_level(&self, size: (f32, f32)) -> f32 {
        fitting(size, (self.view.0, self.free(size).1))
    }

    fn times(&self, size: (f32, f32), level: i32) -> f32 {
        times(if level == FIT { self.full_level(size) } else { level as f32 })
    }

    fn centre(&self, size: (f32, f32), level: i32) -> Place {
        let times = self.times(size, level);
        let (top, height) = self.free(size);
        let (w, h) = ((size.0 * times).round(), (size.1 * times).round());
        Place { level, x: ((self.view.0 - w) / 2.).round(), y: (top + (height - h) / 2.).round() }
    }

    /// Where a picture lies before it is zoomed or moved: as it is if it
    /// fits, otherwise as large as the room.
    pub fn usual(&self, size: (f32, f32)) -> Place {
        let (_, height) = self.free(size);
        let fits = size.0 <= self.view.0 && size.1 <= height && !self.full;
        self.centre(size, if fits { 0 } else { FIT })
    }

    /// Left, top, width and height on the screen.
    pub fn rect(&self, size: (f32, f32), place: Place) -> (f32, f32, f32, f32) {
        let times = self.times(size, place.level);
        (place.x, place.y, (size.0 * times).round(), (size.1 * times).round())
    }

    /// A picture leaves its middle only as far as it is larger than the window (snapXY).
    pub fn kept(&self, size: (f32, f32), place: Place) -> Place {
        let (_, _, w, h) = self.rect(size, place);
        let middle = self.centre(size, place.level);
        let x = place.x.clamp((self.view.0 - w).min(middle.x), middle.x.max(0.));
        let y = place.y.clamp((self.view.1 - h).min(middle.y), middle.y.max(0.));
        Place { x, y, ..place }
    }

    /// Another level, with the point under `anchor` staying where it is.
    pub fn zoomed(
        &self,
        size: (f32, f32),
        place: Place,
        level: i32,
        anchor: Option<(f32, f32)>,
    ) -> Place {
        if self.full && level != FIT {
            return place;
        }
        let (old, new) = (self.times(size, place.level), self.times(size, level));
        let (ax, ay) = anchor.unwrap_or((self.view.0 / 2., self.free(size).1 / 2.));
        let x = ((place.x - ax) / old * new + ax).round();
        let y = ((place.y - ay) / old * new + ay).round();
        self.kept(size, Place { level, x, y })
    }

    pub fn larger(&self, size: (f32, f32), place: Place, anchor: Option<(f32, f32)>) -> Place {
        self.zoomed(size, place, larger(place.level, self.full_level(size)), anchor)
    }

    pub fn smaller(&self, size: (f32, f32), place: Place, anchor: Option<(f32, f32)>) -> Place {
        let level = smaller(place.level, self.full_level(size));
        // Never thinner than a point.
        let thin = level != FIT && level < 0 && (1 - level) as f32 > size.0.min(size.1);
        self.zoomed(size, place, if thin { place.level } else { level }, anchor)
    }

    /// From its own size to the size of the room and back (zoomReset).
    pub fn reset(&self, size: (f32, f32), place: Place) -> Place {
        if self.full {
            return place;
        }
        let full = self.full_level(size);
        let whole = full.fract() == 0. && full.abs() <= MOST as f32;
        let level = match place.level {
            0 if whole => full as i32,
            0 => FIT,
            _ => 0,
        };
        self.centre(size, level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room { view: (1000., 800.), below: 0., full: false };

    #[test]
    fn small_pictures_keep_their_size_and_large_ones_fit() {
        assert_eq!(ROOM.usual((400., 200.)), Place { level: 0, x: 300., y: 300. });
        let place = ROOM.usual((2000., 800.));
        assert_eq!(ROOM.rect((2000., 800.), place), (0., 200., 1000., 400.));
        // A film leaves room for its panel, above as much as below.
        let film = Room { below: 84., ..ROOM };
        assert_eq!(film.rect((640., 360.), film.usual((640., 360.))), (180., 220., 640., 360.));
        // On the whole screen it grows.
        let full = Room { full: true, ..film };
        assert_eq!(full.rect((500., 200.), full.usual((500., 200.))), (0., 200., 1000., 400.));
    }

    #[test]
    fn zooming_goes_through_the_size_of_the_room() {
        // A picture that is shown at 2.5 times its size when it fills the room
        let full = 1.5;
        let up: Vec<i32> = std::iter::successors(Some(0), |&l| Some(larger(l, full))).take(5).collect();
        assert_eq!(up, [0, 1, FIT, 2, 3]);
        let down: Vec<i32> =
            std::iter::successors(Some(3), |&l| Some(smaller(l, full))).take(6).collect();
        assert_eq!(down, [3, 2, FIT, 1, 0, -1]);
        assert_eq!(larger(MOST, 0.5), MOST);
        assert_eq!(smaller(-MOST, 0.5), -MOST);
        // A picture larger than the room: its own size comes after the fitting one.
        assert_eq!(larger(FIT, -0.5), 0);
        assert_eq!(smaller(0, -0.5), FIT);
        assert_eq!(smaller(FIT, -0.5), -1);
    }

    #[test]
    fn the_point_under_the_mouse_stays_and_the_picture_stays_inside() {
        let size = (800., 600.);
        let place = ROOM.usual(size);
        assert_eq!(place, Place { level: 0, x: 100., y: 100. });
        // Twice as large around its right bottom corner
        let grown = ROOM.zoomed(size, place, 1, Some((900., 700.)));
        assert_eq!(ROOM.rect(size, grown), (-600., -400., 1600., 1200.));
        // It cannot be dragged away from the edges.
        let dragged = ROOM.kept(size, Place { x: 50., y: -900., ..grown });
        assert_eq!((dragged.x, dragged.y), (0., -400.));
        // Narrower than the window: only up and down.
        let tall = ROOM.kept((400., 2000.), Place { level: 0, x: 0., y: -100. });
        assert_eq!((tall.x, tall.y), (300., -100.));
        // The middle button: the size of the room, then its own again.
        let whole = ROOM.reset(size, place);
        assert_eq!(whole.level, FIT);
        assert_eq!(ROOM.rect(size, whole), (0., 25., 1000., 750.));
        assert_eq!(ROOM.reset(size, whole), place);
    }
}
