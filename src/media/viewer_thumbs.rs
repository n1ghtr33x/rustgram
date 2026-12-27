//! The row of small pictures under a photo or video of an album, as
//! media_view_group_thumbs of Telegram Desktop.

use crate::{
    kit::anim,
    media::viewer::{Shot, Viewer},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, MouseButton, ObjectFit, Window, div, img, prelude::*, px};
use std::{ops::Range, rc::Rc, time::Instant};

/// mediaviewGroupHeight, mediaviewGroupWidth, mediaviewGroupWidthMax
const HEIGHT: f32 = 80.;
const WIDTH: f32 = 56.;
const WIDEST: f32 = 160.;
/// mediaviewGroupSkip, mediaviewGroupSkipCurrent
const GAP: f32 = 3.;
const GAP_SHOWN: f32 = 12.;
/// kThumbDuration
const MOVE: u64 = 150;

/// A small picture: its message, how far it is from the shown one, its
/// left edge counted from the middle, its width and how well it is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Thumb {
    message: i64,
    away: isize,
    left: f32,
    width: f32,
    seen: f32,
}

/// The row as it was when the shown picture changed, and as it becomes.
#[derive(Clone, Default)]
pub(super) struct Strip {
    from: Rc<Vec<Thumb>>,
    to: Rc<Vec<Thumb>>,
    since: Option<Instant>,
}

impl Strip {
    /// How far the row has come, from 0 to 1.
    fn passed(&self) -> f32 {
        let passed = |since: Instant| since.elapsed().as_secs_f32() / anim::span(MOVE).as_secs_f32();
        self.since.map_or(1., passed).min(1.)
    }

    /// The row at this moment; what has left it fades where it was.
    fn now(&self) -> Vec<Thumb> {
        let t = self.passed();
        let between = |a: f32, b: f32| a + (b - a) * t;
        let old = |thumb: &Thumb| self.from.iter().find(|old| old.message == thumb.message);
        let stay = self.to.iter().map(|thumb| match old(thumb) {
            Some(old) => Thumb {
                left: between(old.left, thumb.left),
                width: between(old.width, thumb.width),
                seen: between(old.seen, thumb.seen),
                ..*thumb
            },
            None => Thumb { seen: between(0., thumb.seen), ..*thumb },
        });
        let new = |thumb: &&Thumb| self.to.iter().all(|new| new.message != thumb.message);
        let leave = self.from.iter().filter(new).map(|thumb| Thumb { seen: between(thumb.seen, 0.), ..*thumb });
        stay.chain(leave).filter(|thumb| thumb.seen > 0.).collect()
    }
}

/// How wide a picture is shown at the height of the row.
fn wide(shot: &Shot) -> f32 {
    let (w, h) = (shot.media.width.max(1.), shot.media.height.max(1.));
    (w * HEIGHT / h).floor().clamp(1., WIDEST)
}

/// Lays an album out around its shown picture, which is as wide as it is;
/// the others are narrow and paler.
fn lay(shots: &[Shot], shown: usize) -> Vec<Thumb> {
    let full = wide(&shots[shown]);
    let thumb = |at: usize, left: f32, width: f32| Thumb {
        message: shots[at].message,
        away: at as isize - shown as isize,
        left,
        width,
        seen: if at == shown { 1. } else { 0.7 },
    };
    let mut row = vec![thumb(shown, -(full / 2.).floor(), full)];
    let (mut left, mut right) = (row[0].left, row[0].left + full);
    for step in 1..shots.len() {
        let gap = GAP + if step == 1 { GAP_SHOWN } else { GAP };
        if let Some(at) = shown.checked_sub(step) {
            left -= gap + WIDTH;
            row.push(thumb(at, left, WIDTH));
        }
        if shown + step < shots.len() {
            row.push(thumb(shown + step, right + gap, WIDTH));
            right += gap + WIDTH;
        }
    }
    row
}

/// How many small pictures fit on each side of the shown one (ComputeThumbsLimit).
fn limit(width: f32) -> isize {
    let (one, shown) = (WIDTH + 2. * GAP, WIDEST + 2. * GAP_SHOWN);
    (((width - shown - 2. * one) / (2. * one)).floor() as isize).max(1)
}

impl Viewer {
    /// The pictures that were sent together with the shown one, itself included.
    pub(super) fn album(&self) -> Range<usize> {
        let id = self.albums.get(self.at).copied().unwrap_or(0);
        let same = |at: &usize| self.albums.get(*at) == Some(&id);
        if id == 0 {
            return self.at..self.at + 1;
        }
        let start = (0..self.at).rev().take_while(same).last().unwrap_or(self.at);
        let end = (self.at + 1..self.shots.len()).take_while(same).last().unwrap_or(self.at);
        start..end + 1
    }
}

impl Rustgram {
    /// Notes which of the pictures were sent together.
    pub(super) fn viewer_index(&mut self) {
        let Some(viewer) = &self.viewer else { return };
        let album = |shot: &Shot| match shot.message {
            // The photos of a profile are one row.
            ..=0 => -1,
            _ => self.shot_message(shot).map_or(0, |message| message.album),
        };
        let albums = viewer.shots.iter().map(album).collect();
        if let Some(viewer) = &mut self.viewer {
            viewer.albums = Rc::new(albums);
        }
    }

    /// Another picture is shown: the row moves to it from where it is.
    pub(super) fn viewer_strip_moved(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let album = viewer.album();
        let to = match album.len() {
            1 => Vec::new(),
            _ => lay(&viewer.shots[album.clone()], viewer.at - album.start),
        };
        if *viewer.strip.to != to {
            let from = viewer.strip.now();
            viewer.strip = Strip { from: Rc::new(from), to: Rc::new(to), since: Some(Instant::now()) };
        }
        let small: Vec<i32> = viewer.shots[album].iter().map(|shot| shot.media.thumb).collect();
        self.want_files(&small, cx);
    }

    /// The row of the album at the bottom, `room` wide in the middle.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn viewer_strip(
        &self,
        viewer: &Viewer,
        room: f32,
        seen: f32,
        (vw, vh): (f32, f32),
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let row = viewer.strip.now();
        if row.is_empty() {
            return None;
        }
        if viewer.strip.passed() < 1. {
            window.request_animation_frame();
        }
        let most = limit(room);
        let thumbs = row.into_iter().filter(|thumb| thumb.away.abs() <= most).filter_map(|thumb| {
            let shot = viewer.shots.iter().find(|shot| shot.message == thumb.message)?;
            let media = &shot.media;
            let path = [media.thumb, media.file, media.full].iter().find_map(|file| self.files.get(file));
            let picture = path.map(|path| img(path.clone())).or(media.preview.clone().map(img))?;
            let message = thumb.message;
            Some(
                div()
                    .id(("thumb", message as u64))
                    .absolute()
                    .left(px(room / 2. + thumb.left))
                    .top(px(14.)) // mediaviewGroupPadding
                    .w(px(thumb.width))
                    .h(px(HEIGHT))
                    .overflow_hidden()
                    .opacity(thumb.seen * seen)
                    .child(picture.size_full().object_fit(ObjectFit::Cover))
                    .when(thumb.away != 0, |el| {
                        el.cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.viewer_go(message, cx);
                                this.viewer_wake(cx);
                            }))
                    }),
            )
        });
        Some(
            div()
                .absolute()
                .left(px(((vw - room) / 2.).floor()))
                .top(px(vh - super::viewer::STRIP))
                .w(px(room))
                .h(px(super::viewer::STRIP))
                .overflow_hidden()
                .children(thumbs)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::{self, MediaKind};

    fn shot(message: i64, width: f32, height: f32) -> Shot {
        let media = model::Media { width, height, ..model::demo_media(MediaKind::Photo) };
        Shot { chat: 1, message, title: String::new(), date: 0, caption: String::new(), media, vanishes: false }
    }

    #[test]
    fn the_shown_picture_is_wide_and_the_others_stand_beside_it() {
        // Upright, lying and very wide
        let shots = [shot(1, 600., 900.), shot(2, 900., 600.), shot(3, 3000., 600.), shot(4, 800., 800.)];
        let row = lay(&shots, 1);
        let at = |message| *row.iter().find(|thumb| thumb.message == message).unwrap();
        assert_eq!(at(2), Thumb { message: 2, away: 0, left: -60., width: 120., seen: 1. });
        // 15 beside the shown one, 6 between the others
        assert_eq!((at(1).left, at(1).width, at(1).seen), (-60. - 15. - 56., 56., 0.7));
        assert_eq!((at(3).left, at(4).left), (60. + 15., 60. + 15. + 56. + 6.));
        // A panorama is not wider than the widest.
        assert_eq!(lay(&shots, 2)[0].width, 160.);
        assert_eq!((limit(1000.), limit(100.)), (5, 1));
    }

    #[test]
    fn the_row_moves_to_the_next_picture_and_drops_what_left() {
        let shots = [shot(1, 800., 800.), shot(2, 800., 800.), shot(3, 800., 800.)];
        let from = Rc::new(lay(&shots[..2], 0));
        let to = Rc::new(lay(&shots[1..], 0));
        let done = Strip { from: from.clone(), to: to.clone(), since: None };
        assert_eq!(done.now(), *to);
        let start = Strip { from, to, since: Some(Instant::now() + std::time::Duration::from_secs(60)) };
        // At the very beginning the old row is still there, and the new picture is not seen yet.
        let row = start.now();
        assert_eq!(row.iter().map(|thumb| thumb.message).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(row[0].left, 40. + 15.);
    }
}
