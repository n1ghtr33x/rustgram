//! What lies on a story and can be pressed: a reaction, the weather, a place,
//! a post of a channel, a link. media_stories_reactions.cpp and
//! lookupAreaHandler of media_stories_controller.cpp

use crate::{
    editor::{Edits, scene::{Body, Item, Thing}},
    kit::{anim, emoji, theme::c},
    messages::{interact::{short_count, web_address}, rich::Link},
    stories::beside::Place,
    telegram::{model::ReactionKind, requests::{reaction_kind, reaction_type}},
    ui::Rustgram,
};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, FontWeight, Hsla, PathBuilder, Pixels, Point, Stateful, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use tdlib_rs::{enums::{InputStoryAreaType, StoryAreaType}, types};

/// kSuggestedTailBig and kSuggestedTailSmall: the size, how far from the middle
/// and in which direction. All sizes are parts of the bubble.
const TAILS: [(f32, f32, f32); 2] = [(0.264, 0.464, -42.29), (0.110, 0.697, -40.87)];
/// kSuggestedReactionSize and kSuggestedWithCountSize
const ALONE: f32 = 0.7;
const COUNTED: f32 = 0.55;

/// setWeatherInCelsius
// ponytail: forgotten with the program; keep it in the layout if anybody minds.
static FAHRENHEIT: AtomicBool = AtomicBool::new(false);

/// The reactions that the author of a story may ask for
// ponytail: the reference has the whole panel here.
pub const QUICK: [&str; 6] = ["❤", "👍", "🔥", "🎉", "😁", "😢"];

/// The mouse carries the widget of a new story.
pub struct Carried;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Reaction { kind: ReactionKind, count: i32, dark: bool, flipped: bool },
    /// Degrees of Celsius, an emoji and the colour of the plate
    Weather { degrees: f64, emoji: String, color: u32 },
    Spot { latitude: f64, longitude: f64 },
    Post { chat: i64, message: i64 },
    Link(String),
}

/// A turned rectangle: its middle and its size in parts of the picture
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Degrees with the clock
    pub angle: f32,
    /// The radius of its corners in parts of the width of the picture
    pub round: f32,
    pub what: What,
}

/// Turns a point around another one.
fn turned(at: (f32, f32), around: (f32, f32), degrees: f32) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (x, y) = (at.0 - around.0, at.1 - around.1);
    (around.0 + cos * x - sin * y, around.1 + sin * x + cos * y)
}

impl Area {
    pub fn new(area: &types::StoryArea) -> Option<Self> {
        let spot = |place: &types::Location| What::Spot { latitude: place.latitude, longitude: place.longitude };
        let what = match &area.r#type {
            StoryAreaType::Location(place) => spot(&place.location),
            StoryAreaType::Venue(place) => spot(&place.venue.location),
            StoryAreaType::SuggestedReaction(asked) => What::Reaction {
                kind: reaction_kind(&asked.reaction_type),
                count: asked.total_count,
                dark: asked.is_dark,
                flipped: asked.is_flipped,
            },
            StoryAreaType::Message(post) => What::Post { chat: post.chat_id, message: post.message_id },
            StoryAreaType::Link(link) => What::Link(link.url.clone()),
            StoryAreaType::Weather(weather) => What::Weather {
                degrees: weather.temperature,
                emoji: weather.emoji.clone(),
                color: weather.background_color as u32,
            },
            StoryAreaType::UpgradedGift(gift) => What::Link(format!("https://t.me/nft/{}", gift.gift_name)),
        };
        let place = &area.position;
        let part = |percent: f64| percent as f32 / 100.;
        Some(Self {
            x: part(place.x_percentage),
            y: part(place.y_percentage),
            w: part(place.width_percentage),
            h: part(place.height_percentage),
            angle: place.rotation_angle as f32,
            round: part(place.corner_radius_percentage),
            what,
        })
        .filter(|area| area.w > 0. && area.h > 0.)
    }

    /// The widget of a reaction for a new story: ItemReaction
    pub fn reaction(kind: ReactionKind) -> Self {
        let what = What::Reaction { kind, count: 0, dark: false, flipped: true };
        // Its height is a part of another side.
        Self { x: 0.75, y: 0.7, w: 0.25, h: 0.25 * 9. / 16., angle: 0., round: 0., what }
    }

    /// Puts it where the mouse is. The tail is on the side of the middle.
    pub fn carry(&mut self, x: f32, y: f32) {
        (self.x, self.y) = (x.clamp(0., 1.), y.clamp(0., 1.));
        if let What::Reaction { flipped, .. } = &mut self.what {
            *flipped = self.x > 0.5;
        }
    }

    /// Words on a photo that are an address can be pressed in its story:
    /// ItemLink. The photo, `baked` large after the editor, lies in the middle.
    pub fn links(edits: &Edits, baked: (f32, f32)) -> Vec<Self> {
        let scale = (9. / baked.0).min(16. / baked.1);
        let (w, h) = edits.turn.size(baked);
        let middle = edits.crop.map_or((w / 2., h / 2.), |crop| crop.center());
        let link = |thing: &Thing| {
            let Body::Text(text) = &thing.body else { return None };
            let url = web_address(&text.typed)?;
            let (x, y) = edits.turn.map((thing.center.0 - middle.0, thing.center.1 - middle.1));
            let angle = thing.angle + 90. * edits.turn.quarters as f32;
            Some(Self {
                x: 0.5 + x * scale / 9.,
                y: 0.5 + y * scale / 16.,
                w: thing.size.0 * scale / 9.,
                h: thing.size.1 * scale / 16.,
                angle: if edits.turn.flip { -angle } else { angle }.rem_euclid(360.),
                round: 0.02,
                what: What::Link(url),
            })
        };
        let seen = |area: &Self| (0. ..=1.).contains(&area.x) && (0. ..=1.).contains(&area.y);
        edits.items.iter().filter_map(Item::thing).filter_map(link).filter(seen).collect()
    }

    /// The same for Telegram
    pub fn sent(&self) -> Option<types::InputStoryArea> {
        let what = match &self.what {
            What::Reaction { kind, dark, flipped, .. } => {
                let reaction_type = reaction_type(kind.clone());
                InputStoryAreaType::SuggestedReaction(types::InputStoryAreaTypeSuggestedReaction {
                    reaction_type,
                    is_dark: *dark,
                    is_flipped: *flipped,
                })
            }
            What::Link(url) => InputStoryAreaType::Link(types::InputStoryAreaTypeLink { url: url.clone() }),
            _ => return None,
        };
        let percent = |part: f32| part as f64 * 100.;
        let position = types::StoryAreaPosition {
            x_percentage: percent(self.x),
            y_percentage: percent(self.y),
            width_percentage: percent(self.w.min(1.)),
            height_percentage: percent(self.h.min(1.)),
            rotation_angle: self.angle as f64,
            corner_radius_percentage: percent(self.round),
        };
        Some(types::InputStoryArea { position, r#type: what })
    }

    /// What lies on the made-up stories
    pub fn demo(id: i32) -> Vec<Self> {
        if id != 9 {
            return Vec::new();
        }
        let area = |x, y, w, h, angle, what| Self { x, y, w, h, angle, round: 0.02, what };
        let reaction = |emoji: &str, count, dark, flipped| What::Reaction {
            kind: ReactionKind::Emoji(emoji.into()),
            count,
            dark,
            flipped,
        };
        let weather = What::Weather { degrees: 21., emoji: "☀".into(), color: 0xFF2F_80ED };
        let (latitude, longitude) = crate::telegram::model::DEMO_PLACE;
        vec![
            area(0.28, 0.34, 0.28, 0.16, 0., reaction("❤", 1240, false, false)),
            area(0.74, 0.42, 0.2, 0.11, 0., reaction("🔥", 0, true, true)),
            area(0.5, 0.2, 0.36, 0.06, 0., weather),
            area(0.5, 0.62, 0.4, 0.08, 15., What::Link("https://example.com".into())),
            area(0.25, 0.75, 0.3, 0.06, 0., What::Spot { latitude, longitude }),
        ]
    }

    /// Its middle and its sides on a story of this size
    fn on(&self, (w, h): (f32, f32)) -> ((f32, f32), (f32, f32)) {
        ((self.x * w, self.y * h), (self.w * w, self.h * h))
    }

    /// Whether a point of the story is on it. A reaction is a circle.
    fn holds(&self, at: (f32, f32), whole: (f32, f32)) -> bool {
        let (middle, (w, h)) = self.on(whole);
        if let What::Reaction { .. } = self.what {
            return (at.0 - middle.0).hypot(at.1 - middle.1) < w.min(h) / 2.;
        }
        let (x, y) = turned(at, middle, -self.angle);
        (x - middle.0).abs() <= w / 2. && (y - middle.1).abs() <= h / 2.
    }

    /// The upright rectangle around it: left, top, width, height
    fn around(&self, whole: (f32, f32)) -> [f32; 4] {
        let (middle, (w, h)) = self.on(whole);
        if let What::Reaction { .. } = self.what {
            let side = w.min(h);
            return [middle.0 - side / 2., middle.1 - side / 2., side, side];
        }
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let (wide, high) = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
        [middle.0 - wide / 2., middle.1 - high / 2., wide, high]
    }
}

/// Where the middles of the tails of a bubble are, from its own middle, in
/// parts of its side: ReactionView::cacheBackground
fn tails(angle: f32, flipped: bool) -> [(f32, f32, f32); 2] {
    TAILS.map(|(size, far, turn)| {
        let turn = if flipped { 180. - turn } else { turn };
        let (x, y) = turned((far, 0.), (0., 0.), angle - turn);
        (x, y, size)
    })
}

/// ChooseWeatherFg
fn ink(color: u32) -> Hsla {
    let part = |shift: u32| (color >> shift & 0xFF) as f32 / 255.;
    let light = 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0);
    if light > 0.705 { gpui::black() } else { gpui::white() }
}

fn degrees(celsius: f64, fahrenheit: bool) -> String {
    match fahrenheit {
        true => format!("{}°F", (celsius * 9. / 5. + 32.).round()),
        false => format!("{}°C", celsius.round()),
    }
}

impl Rustgram {
    /// A press on what lies on the story. `at` is a place of the window.
    fn story_area(&mut self, which: usize, at: Point<Pixels>, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let inside = (at.x.as_f32() - place.left, at.y.as_f32() - place.top);
        let area = self.story_about().and_then(|about| about.areas.get(which)).cloned();
        let Some(area) = area.filter(|area| area.holds(inside, (place.w, place.h))) else {
            return self.story_tap(inside.0 < place.w / 3., window, cx);
        };
        if !self.story_tapped() {
            return;
        }
        match area.what {
            What::Reaction { kind, .. } => {
                if let Some(watching) = &mut self.story {
                    watching.burst = Some((which, Instant::now()));
                }
                let same = self.story_about().is_some_and(|about| about.reaction.as_ref() == Some(&kind));
                if !same {
                    self.story_react(Some(kind), cx);
                }
                cx.notify();
            }
            What::Weather { .. } => {
                FAHRENHEIT.fetch_xor(true, Ordering::Relaxed);
                cx.notify();
            }
            What::Spot { latitude, longitude } => {
                self.open_address(&format!("https://maps.google.com/maps?q={latitude:.6},{longitude:.6}&z=16"), cx)
            },
            What::Link(url) => self.follow(Link::Hidden(url), window, cx),
            What::Post { chat, message } => {
                self.close_story(window, cx);
                self.show_message(chat, message, window, cx);
            }
        }
    }

    /// What lies on the story: `place` is where the story stands.
    pub fn story_areas(&self, place: Place, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (Some(watching), Some(about)) = (&self.story, self.story_about()) else { return Vec::new() };
        let whole = (place.w, place.h);
        let areas = about.areas.iter().enumerate().map(|(which, area)| {
            let [left, top, w, h] = area.around(whole);
            let look = match &area.what {
                What::Reaction { kind, count, dark, flipped } => {
                    let count = *count + i32::from(about.reaction.as_ref() == Some(kind));
                    Some(self.story_bubble(watching.burst.filter(|burst| burst.0 == which), area, (kind, count), (*dark, *flipped), w, scale))
                }
                What::Weather { degrees: celsius, emoji: symbol, color } => {
                    let words = degrees(*celsius, FAHRENHEIT.load(Ordering::Relaxed));
                    Some(plate(area, words, symbol, *color, whole, scale))
                }
                _ => None,
            };
            div()
                .id(("story-area", which))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .cursor_pointer()
                .children(look)
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    // What lies under it does not leaf, nor hears of the end of the press.
                    cx.stop_propagation();
                    this.story_hold(false, cx);
                    this.story_area(which, event.position(), place, window, cx)
                }))
                .into_any_element()
        });
        areas.collect()
    }

    /// The reaction on the picture of a new story, which the mouse carries, and
    /// under the picture the choice of it
    pub fn story_widget(&self, area: Option<&Area>, (w, h): (f32, f32), scale: f32, cx: &mut Context<Self>) -> (Option<Stateful<Div>>, Div) {
        let chosen = area.and_then(|area| match &area.what {
            What::Reaction { kind, .. } => Some(kind.clone()),
            _ => None,
        });
        let bubble = area.zip(chosen.as_ref()).map(|(area, kind)| {
            let [left, top, side, _] = area.around((w, h));
            let What::Reaction { flipped, .. } = area.what else { unreachable!() };
            div()
                .id("story-widget")
                .absolute()
                .left(px(left))
                .top(px(top))
                .size(px(side))
                .cursor_grab()
                .child(self.story_bubble(None, area, (kind, 0), (false, flipped), side, scale))
                .on_drag(Carried, |_, _, _, cx| cx.new(|_| gpui::Empty))
        });
        let row = div().mt(px(8.)).flex().justify_center().gap(px(4.)).children(QUICK.into_iter().map(|symbol| {
            let kind = ReactionKind::Emoji(symbol.into());
            let on = chosen.as_ref() == Some(&kind);
            div()
                .id(symbol)
                .size(px(30.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |el| el.bg(c("windowBgOver")))
                .hover(|el| el.bg(c("windowBgOver")))
                .children(self.reaction_icon(&kind, 22., false, scale))
                .on_click(cx.listener(move |this, _, _, cx| this.story_widget_chosen((!on).then_some(kind.clone()), cx)))
        }));
        (bubble, row)
    }

    /// A reaction in a bubble with two tails: ReactionView. `side` is that of
    /// the bubble.
    // ponytail: the emoji in a turned bubble stands upright, GPUI cannot turn a
    // picture; the bubble and its tails are turned.
    fn story_bubble(
        &self,
        burst: Option<(usize, Instant)>,
        area: &Area,
        (kind, count): (&ReactionKind, i32),
        (dark, flipped): (bool, bool),
        side: f32,
        scale: f32,
    ) -> AnyElement {
        let bg = if dark { gpui::black().opacity(0.5) } else { gpui::white() };
        let fg = if dark { gpui::white() } else { gpui::black() };
        let tails = tails(area.angle, flipped);
        let shape = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let mut disc = |x: f32, y: f32, part: f32| {
                    let at = bounds.center() + point(bounds.size.width * x, bounds.size.width * y);
                    let wide = bounds.size.width * part;
                    let place = Bounds::centered_at(at, size(wide, wide));
                    window.paint_quad(fill(place, bg).corner_radii(wide / 2.));
                };
                disc(0., 0., 1.);
                tails.into_iter().for_each(|(x, y, part)| disc(x, y, part));
            },
        );
        let part = if count > 0 { COUNTED } else { ALONE };
        let picture = self.reaction_icon(kind, side * part, false, scale);
        let sparks = burst.and_then(|(_, start)| self.story_sparks(kind, start, side, scale));
        div()
            .relative()
            .size_full()
            .rounded_full()
            .when(!dark, |el| el.shadow(crate::kit::shadow::plate()))
            .child(shape.absolute().size_full())
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .children(picture)
                    .when(count > 0, |el| {
                        // storiesLikeCountStyle, which is as large in the picture of an emoji of 112
                        let high = side * COUNTED * 32. / 112.;
                        el.child(
                            div()
                                .text_size(px(high))
                                .line_height(px(high * 1.2))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(short_count(count)),
                        )
                    }),
            )
            .children(sparks)
            .into_any_element()
    }
}

/// WeatherView: a plate with an emoji and the temperature
fn plate(area: &Area, words: String, symbol: &str, color: u32, whole: (f32, f32), scale: f32) -> AnyElement {
    let (_, (w, h)) = area.on(whole);
    let (angle, round) = (area.angle, area.round * whole.0);
    let (letters, skip) = ((h * 2. / 3.).round(), (h / 5.).floor());
    let bg: Hsla = gpui::rgba(color.rotate_left(8)).into();
    let shape = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            if angle.abs() < 1. {
                return window.paint_quad(fill(bounds, bg).corner_radii(px(round)));
            }
            // ponytail: a turned plate has sharp corners and upright words.
            let middle = (bounds.center().x.as_f32(), bounds.center().y.as_f32());
            let corner = |x: f32, y: f32| {
                let (x, y) = turned((middle.0 + x * w / 2., middle.1 + y * h / 2.), middle, angle);
                point(px(x), px(y))
            };
            let mut path = PathBuilder::fill();
            path.add_polygon(&[corner(-1., -1.), corner(1., -1.), corner(1., 1.), corner(-1., 1.)], true);
            if let Ok(path) = path.build() {
                window.paint_path(path, bg);
            }
        },
    );
    let picture = emoji::isolated(symbol).map(|found| emoji::picture(found[0], letters - skip, scale));
    div()
        .relative()
        .size_full()
        .child(shape.absolute().size_full())
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(skip / 2.))
                .whitespace_nowrap()
                .text_size(px(letters))
                .line_height(px(h))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink(color))
                .children(picture)
                .child(words),
        )
        .children(anim::shield())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_area_is_pressed_where_it_lies() {
        let area = Area { x: 0.5, y: 0.5, w: 0.6, h: 0.1, angle: 90., round: 0., what: What::Link(String::new()) };
        let whole = (100., 100.);
        // It lies along the height now.
        assert!(area.holds((50., 25.), whole) && !area.holds((25., 50.), whole));
        let [left, top, w, h] = area.around(whole);
        assert!((left - 45.).abs() < 0.01 && (top - 20.).abs() < 0.01 && (w - 10.).abs() < 0.01 && (h - 60.).abs() < 0.01);
        let kind = ReactionKind::Paid;
        let bubble = Area { what: What::Reaction { kind, count: 0, dark: false, flipped: false }, ..area };
        assert!(bubble.holds((54., 50.), whole) && !bubble.holds((56., 50.), whole));
        // The tail is to the right below, and to the left when the bubble is flipped.
        let [(x, y, _), _] = tails(0., false);
        assert!(x > 0.3 && y > 0.3);
        let [(x, y, _), _] = tails(0., true);
        assert!(x < -0.3 && y > 0.3, "{x} {y}");
    }

    #[test]
    fn words_with_an_address_become_a_link() {
        let text = |typed: &str, center| {
            let words = crate::editor::scene::Text {
                text: String::new(),
                typed: typed.into(),
                color: 0,
                size: 10.,
                look: crate::editor::scene::Look::Opaque,
                face: crate::editor::scene::Face::Default,
                align: crate::editor::scene::Align::Center,
            };
            Item::Thing(Thing { center, size: (90., 16.), angle: 10., flip: false, faint: false, body: Body::Text(words) })
        };
        // A photo of 180 to 160 becomes one of 90 to 160 in the middle of the story.
        let mut edits = Edits { items: vec![text("example.com", (100., 40.)), text("hello", (100., 40.))], ..Edits::default() };
        edits.crop = Some(crate::editor::frame::Rect::new(90., 0., 90., 160.));
        let links = Area::links(&edits, (90., 160.));
        let [link] = &links[..] else { panic!("{links:?}") };
        let near = |a: f32, b: f32| (a - b).abs() < 0.001;
        assert!(near(link.x, 0.5 - 35. / 90.) && near(link.y, 0.25) && near(link.w, 1.) && near(link.h, 0.1));
        assert_eq!(link.what, What::Link("http://example.com".into()));
        // Turned once with the clock, it lies on its side, higher and to the right.
        edits.turn.quarters = 1;
        let link = &Area::links(&edits, (160., 90.))[0];
        assert!(link.x > 0.5 && link.y < 0.5 && near(link.angle, 100.));
        assert!(link.sent().is_some() && Area::reaction(ReactionKind::Paid).sent().is_some());
    }

    #[test]
    fn the_weather_can_be_read() {
        assert_eq!((degrees(21.4, false), degrees(0., true)), ("21°C".into(), "32°F".into()));
        assert_eq!((ink(0xFFFF_FFFF), ink(0xFF10_2030)), (gpui::black(), gpui::white()));
    }
}
