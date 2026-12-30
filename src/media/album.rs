//! Photos and videos that were sent together, shown as one picture.

use crate::{
    telegram::model::{MediaKind, Message},
    ui::{RowContext, cell, veil},
};
use gpui::{Div, MouseButton, canvas, div, prelude::*, px};

/// historyGroupSkip
const GAP: f32 = 4.;
/// Pictures of a strange shape are cropped to one of these.
const NARROWEST: f32 = 0.67;
const WIDEST: f32 = 1.7;

/// The place of one picture: left, top, width and height
type Place = [f32; 4];

fn fits(message: &Message) -> bool {
    message.album != 0
        && message.poll.is_none()
            && message.story.is_none()
        && message
            .media
            .as_ref()
            .is_some_and(|media| matches!(media.kind, MediaKind::Photo | MediaKind::Video))
}

/// How many messages from the first one on are shown as one.
pub fn length<'a>(mut messages: impl Iterator<Item = &'a Message>) -> usize {
    let Some(first) = messages.next().filter(|message| fits(message)) else { return 1 };
    1 + messages.take_while(|m| m.album == first.album && fits(m)).count()
}

/// The message that speaks for all: the one with the caption, or the first.
/// Several captions are seen only with their pictures in the viewer:
/// GroupedMedia::itemForText.
pub fn speaker(album: &[Message]) -> Message {
    let mut captions = album.iter().filter(|message| !message.text.is_empty());
    let mut speaker = match (captions.next(), captions.next()) {
        (Some(only), None) => only.clone(),
        (Some(_), Some(_)) => Message { text: String::new(), entities: Vec::new(), ..album[0].clone() },
        _ => album[0].clone(),
    };
    if speaker.reactions.is_empty()
        && let Some(other) = album.iter().find(|message| !message.reactions.is_empty())
    {
        speaker.reactions = other.reactions.clone();
    }
    speaker.comments = album.iter().filter_map(|message| message.comments).max();
    if speaker.reply.is_none() {
        speaker.reply = album[0].reply.clone();
    }
    speaker
}

/// The messages shown together with this one, itself included.
pub fn members(messages: &[Message], id: i64) -> Vec<Message> {
    let Some(at) = messages.iter().position(|message| message.id == id) else { return Vec::new() };
    let album = messages[at].album;
    if !fits(&messages[at]) {
        return vec![messages[at].clone()];
    }
    let before = messages[..at].iter().rev().take_while(|m| m.album == album && fits(m)).count();
    let start = at - before;
    let count = length(messages[start..].iter());
    if start + count <= at {
        return vec![messages[at].clone()];
    }
    messages[start..start + count].to_vec()
}

/// All ways to put pictures into rows of one to four.
fn splits(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![Vec::new()];
    }
    (1..=count.min(4))
        .flat_map(|row| {
            splits(count - row).into_iter().map(move |mut rest| {
                rest.insert(0, row);
                rest
            })
        })
        .collect()
}

/// Places for pictures of these proportions, which fill the whole width.
fn lay(ratios: &[f32], width: f32) -> Vec<Place> {
    let ratios: Vec<f32> = ratios.iter().map(|ratio| ratio.clamp(NARROWEST, WIDEST)).collect();
    let count = ratios.len();
    // A tall picture stands beside the others.
    if (3..=4).contains(&count) && ratios[0] < 0.8 {
        let rest = &ratios[1..];
        let heights: f32 = rest.iter().map(|ratio| 1. / ratio).sum();
        let gaps = GAP * (rest.len() - 1) as f32;
        let side = (width - GAP - ratios[0] * gaps) / (ratios[0] * heights + 1.);
        let height = side * heights + gaps;
        if side > width * 0.22 && height < width * 1.4 {
            let mut places = vec![[0., 0., width - GAP - side, height]];
            let mut top = 0.;
            for ratio in rest {
                places.push([width - side, top, side, side / ratio]);
                top += side / ratio + GAP;
            }
            return places.into_iter().map(whole).collect();
        }
    }
    let wanted = width
        * match count {
            1 | 2 => 0.6,
            3 => 0.9,
            4 => 1.,
            _ => 1.25,
        };
    let height = |row: &[f32]| {
        (width - GAP * (row.len() - 1) as f32) / row.iter().sum::<f32>()
    };
    let rows = |split: &[usize]| {
        let mut start = 0;
        let parts = split.iter().map(|&len| {
            start += len;
            start - len..start
        });
        parts.collect::<Vec<_>>()
    };
    let score = |split: &Vec<usize>| {
        let heights: Vec<f32> = rows(split).into_iter().map(|row| height(&ratios[row])).collect();
        let total = heights.iter().sum::<f32>() + GAP * (heights.len() - 1) as f32;
        let mut score = (total - wanted).abs() + 10.;
        if heights.iter().any(|height| *height < 80.) {
            score *= 3.;
        }
        // Large pictures look better at the top.
        if split.windows(2).any(|pair| pair[0] > pair[1]) {
            score *= 1.3;
        }
        score
    };
    let best = splits(count).into_iter().min_by(|a, b| score(a).total_cmp(&score(b)));
    let mut places = Vec::new();
    let mut top = 0.;
    for row in rows(&best.unwrap_or_default()) {
        // One tall picture alone in a row may not be higher than wide.
        let high = height(&ratios[row.clone()]).min(width);
        let last = row.end - 1;
        let mut left = 0.;
        for at in row {
            let wide = if at == last { width - left } else { high * ratios[at] };
            places.push([left, top, wide, high]);
            left += wide + GAP;
        }
        top += high + GAP;
    }
    places.into_iter().map(whole).collect()
}

/// Edges on whole pixels, so that the gaps look alike.
fn whole([x, y, w, h]: Place) -> Place {
    let (left, top) = (x.round(), y.round());
    [left, top, (x + w).round() - left, (y + h).round() - top]
}

fn places(album: &[Message], width: f32) -> Vec<Place> {
    let ratio = |message: &Message| {
        message.media.as_ref().map_or(1., |media| media.width / media.height.max(1.))
    };
    lay(&album.iter().map(ratio).collect::<Vec<_>>(), width)
}

fn bottom(places: &[Place]) -> f32 {
    places.iter().map(|[_, y, _, h]| y + h).fold(0., f32::max)
}

/// The height of the pictures together.
pub fn height(album: &[Message], width: f32) -> f32 {
    bottom(&places(album, width))
}

/// `radii` begins at the left top corner and goes clockwise. `whole` speaks for
/// the album.
pub fn mosaic(whole: &Message, album: &[Message], width: f32, radii: [f32; 4], context: &RowContext) -> Div {
    let places = places(album, width);
    let height = bottom(&places);
    let pictures = album.iter().zip(&places).filter_map(|(message, &[x, y, w, h])| {
        let near = |a: f32, b: f32| (a - b).abs() < 1.;
        let (left, right) = (near(x, 0.), near(x + w, width));
        let (top, below) = (near(y, 0.), near(y + h, height));
        let corners = [left && top, right && top, right && below, left && below];
        let round = std::array::from_fn(|i| if corners[i] { radii[i] } else { 0. });
        // Films in the small places stand (fullFeaturedGrouped).
        let picture = cell(message.id, message.media.as_ref()?, context, (w, h), round, true, left && right);
        let picture = picture.children(crate::stars::post::cover(whole, message.id, context));
        let (view, whole, part) = (context.view.clone(), whole.clone(), message.clone());
        // Without its whole album it is chosen alone.
        let veiled = context.chosen.as_ref().is_some_and(|ids| ids.contains(&part.id));
        let picture = picture.when(veiled, |el| el.child(veil(round)));
        // PointState::GroupPart: the menu is about this picture.
        let picture = picture.on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.open_menu(event.position, whole.clone(), Some(part.clone()), cx));
        });
        let (view, id) = (context.view.clone(), message.id);
        let place = canvas(
            move |bounds, _, cx| {
                let _ = view.read_with(cx, |this, _| this.bar.shown.parts.borrow_mut().insert(id, bounds));
            },
            |_, _, _, _| {},
        );
        Some(picture.child(place.absolute().inset_0()).absolute().left(px(x)).top(px(y)))
    });
    div().relative().flex_none().w(px(width)).h(px(height)).children(pictures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model;

    fn picture(id: i64, album: i64, text: &str) -> Message {
        let media = Some(model::demo_media(MediaKind::Photo));
        Message { id, album, text: text.into(), media, ..Message::default() }
    }

    #[test]
    fn pictures_fill_the_width_without_overlapping() {
        for count in 2..=10 {
            for shape in 0..4 {
                let ratios: Vec<f32> = (0..count)
                    .map(|i| [1.5, 0.6, 1., [0.5, 1.8, 1.2][i % 3]][shape])
                    .collect();
                let places = lay(&ratios, 400.);
                assert_eq!(places.len(), count);
                let area: f32 = places.iter().map(|[_, _, w, h]| w * h).sum();
                let height = bottom(&places);
                assert!(height < 700., "{count} {shape} {height}");
                // Only the gaps are left.
                assert!(area / (400. * height) > 0.93, "{count} {shape} {places:?}");
                for (i, a) in places.iter().enumerate() {
                    assert!(a[0] >= 0. && a[0] + a[2] <= 400. && a[2] > 30. && a[3] > 30.);
                    for b in &places[..i] {
                        let apart = a[0] >= b[0] + b[2]
                            || b[0] >= a[0] + a[2]
                            || a[1] >= b[1] + b[3]
                            || b[1] >= a[1] + a[3];
                        assert!(apart, "{places:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn only_pictures_of_one_album_go_together() {
        let messages = [
            picture(1, 0, ""),
            picture(2, 7, ""),
            picture(3, 7, "подпись"),
            picture(4, 7, ""),
            picture(5, 8, "раз"),
            picture(6, 8, "два"),
        ];
        assert_eq!(length(messages.iter()), 1);
        assert_eq!(length(messages[1..].iter()), 3);
        assert_eq!(length(messages[4..].iter()), 2);
        let ids = |id| members(&messages, id).iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids(4), [2, 3, 4]);
        assert_eq!(ids(1), [1]);
        assert_eq!(ids(6), [5, 6]);
        assert_eq!(speaker(&messages[1..4]).id, 3);
        // Of two captions none belongs to the whole album.
        let two = speaker(&messages[4..]);
        assert_eq!((two.id, two.text.as_str()), (5, ""));
    }
}
