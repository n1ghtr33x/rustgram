//! The photos of the authors in a group: one for the messages that an author
//! wrote in a row. It stands at the bottom of the last of them and comes
//! along with the lower edge of the chat while they are scrolled.

use crate::{
    messages::history::Spots,
    telegram::model::ChatKind,
    ui::{Row, Rustgram, avatar, show_sender},
};
use gpui::{AnyElement, Canvas, Context, canvas, point, prelude::*, px, size};

/// msgPhotoSize
const SIDE: f32 = 33.;
/// historyPhotoLeft
const LEFT: f32 = 14.;

/// A row that is drawn, as the photos see it
struct Seen {
    row: usize,
    top: f32,
    bottom: f32,
    /// What the row leaves free over its message: msgMargin.top or nothing
    above: f32,
    /// The next message is of the same author and goes on from this one
    joined: bool,
    /// It is a message whose author is shown
    face: bool,
}

/// HistoryInner::enumerateUserpics: the rows whose authors are shown, and
/// the upper edges of their photos. A photo stands at the bottom of the last
/// message of its author, not below the lower edge of the list, which is
/// `bottom`, and not above the first of these messages that is seen.
fn placed(seen: &[Seen], bottom: f32) -> Vec<(usize, f32)> {
    let mut found = Vec::new();
    let mut first: Option<f32> = None;
    for row in seen {
        if !row.face {
            first = None;
            continue;
        }
        let top = *first.get_or_insert(row.top + row.above);
        if !row.joined || row.bottom >= bottom {
            // msgMargin.bottom is under a message, and under the last one
            // that the list shows.
            let low = (row.bottom - 2.).min(bottom - 2.);
            found.push((row.row, low.max(top + SIDE) - SIDE));
        }
        if !row.joined {
            first = None;
        }
    }
    found
}

impl Rustgram {
    /// The photos of the authors over the rows of an open group. It lies
    /// over the list and learns from its rows where they are; a click opens
    /// the profile.
    pub fn faces_layer(&self, cx: &mut Context<Self>) -> Option<Canvas<Vec<AnyElement>>> {
        let chat = self.selected.and_then(|id| self.chat(id))?;
        // hasFromPhoto and canHaveFromUserpics
        let wide = self.bar.shown.wide.get();
        if chat.kind != ChatKind::Group && (!wide || chat.kind == ChatKind::Channel) {
            return None;
        }
        let me = self.people.get(&self.me).map(|person| person.name.clone());
        let (rows, spots): (_, Spots) = (self.rows.clone(), self.bar.shown.spots.clone());
        let view = cx.weak_entity();
        let layer = canvas(
            move |bounds, window, cx| {
                let seen: Vec<Seen> = spots
                    .borrow()
                    .iter()
                    .map(|(ix, spot)| {
                        let (above, joined, face) = match rows.get(*ix) {
                            Some(Row::Message { message, first, last, .. }) => {
                                (if *first { 6. } else { 0. }, !last, (wide || !message.out) && message.service.is_none())
                            }
                            _ => (0., false, false),
                        };
                        Seen { row: *ix, top: spot.top().as_f32(), bottom: spot.bottom().as_f32(), above, joined, face }
                    })
                    .collect();
                let mut photos = Vec::new();
                for (ix, top) in placed(&seen, bounds.bottom().as_f32()) {
                    let Some(Row::Message { message, face, .. }) = rows.get(ix) else { continue };
                    let name = me.as_ref().filter(|_| message.out).unwrap_or(&message.sender);
                    let photo = avatar(message.sender_id, name, face.as_ref(), SIDE)
                        .id(("face", message.id as u64))
                        .cursor_pointer()
                        .on_click(show_sender(message.sender_id, &view));
                    let mut photo = photo.into_any_element();
                    let at = point(bounds.left() + px(LEFT), px(top));
                    photo.prepaint_as_root(at, size(px(SIDE), px(SIDE)).into(), window, cx);
                    photos.push(photo);
                }
                photos
            },
            |_, mut photos, window, cx| {
                for photo in &mut photos {
                    photo.paint(window, cx);
                }
            },
        );
        Some(layer.absolute().inset_0())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(rows: &[(f32, f32, bool, bool)]) -> Vec<Seen> {
        let row = |(row, &(top, bottom, joined, face)): (usize, &(f32, f32, bool, bool))| {
            Seen { row, top, bottom, above: 6., joined, face }
        };
        rows.iter().enumerate().map(row).collect()
    }

    #[test]
    fn a_photo_comes_along_with_the_edge_of_the_chat() {
        // Three messages of one author and one of another, all in sight.
        let whole = seen(&[(0., 60., true, true), (60., 120., true, true), (120., 180., false, true), (180., 240., false, true)]);
        assert_eq!(placed(&whole, 400.), [(2, 145.), (3, 205.)]);
        // The list ends in the second message: the photo waits at its edge.
        assert_eq!(placed(&whole[..2], 100.), [(1, 65.)]);
        // It does not go above the first message of its author that is seen.
        assert_eq!(placed(&whole[..1], 20.), [(0, 6.)]);
        // Own messages and dates have none, and end the run of an author.
        let mixed = seen(&[(0., 60., true, true), (60., 100., false, false), (100., 160., false, true)]);
        assert_eq!(placed(&mixed, 400.), [(2, 125.)]);
    }
}
