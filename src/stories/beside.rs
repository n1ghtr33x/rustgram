//! Where an open story stands, the stories of the neighbours on both sides of
//! it with the arrows that lead there, and what is loaded before it is asked
//! for: media_stories_controller.cpp and media_stories_sibling.cpp.

use crate::{
    people::profile::Person,
    kit::{anim, emoji, icons::icon, lang::t, theme::c},
    stories::story::{Watching, demo_story},
    telegram::{model::Media, requests::{entities, story_media}, written::Written},
    ui::{Rustgram, avatar, measure},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, ObjectFit, Pixels, Point, Stateful, Window, div, img, prelude::*, px,
};
use std::rc::Rc;
use tdlib_rs::enums::StoryContent;

/// storiesControlSize: the arrows are so wide and stand right beside the story.
pub const ARROW: f32 = 64.;
/// storiesRadius
pub const RADIUS: f32 = 8.;
/// storiesFieldMargin around the field of storiesAttach, 42 high
pub const FIELD_TOP: f32 = 18.;
const FIELD: f32 = FIELD_TOP + 42. + FIELD_BOTTOM;
const FIELD_BOTTOM: f32 = 12.;
/// storiesHeaderMargin, the photo and the bars above it
const HEADER: f32 = 59.;
/// storiesMaxSize
const MOST: (f32, f32) = (540., 960.);
/// kSiblingOutsidePart: how much of a neighbour may be out of the window
const OUTSIDE: f32 = 0.24;
/// mediaviewFadeDuration
const OVER: u64 = 150;
/// kPreloadNextMediaCount (the last of the three is not loaded) and
/// kPreloadPreviousMediaCount
const NEXT: usize = 2;
const PREVIOUS: usize = 1;
/// kDefaultPreloadPrefix
const HEAD: i64 = 4 * 1024 * 1024;

/// What the mouse is over beside the story
#[derive(Clone, Copy, PartialEq)]
pub enum Over {
    /// An arrow, the right one if true
    Arrow(bool),
    /// The story of a neighbour
    Side(bool),
}

/// What a story has in it, known before it is shown
#[derive(Clone)]
pub struct Near {
    pub media: Option<Media>,
    pub caption: Written,
    /// How many bytes of its film are loaded before it is shown
    pub head: i64,
}

/// Where the story stands in the window
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f32,
    pub top: f32,
    pub w: f32,
    pub h: f32,
    /// The name and the bars are above the story and not in it.
    pub outside: bool,
}

/// initLayout
pub fn place(vw: f32, vh: f32) -> Place {
    let outside = vh >= FIELD_BOTTOM + HEADER + MOST.1 + FIELD;
    let top = FIELD_BOTTOM + if outside { HEADER } else { 0. };
    let free = (vh - top - FIELD).max(1.);
    let (mut w, mut h) = ((free.min(MOST.1) * MOST.0 / MOST.1).round(), free.min(MOST.1));
    // storiesSideSkip on both sides
    let most = (vw - 2. * 145.).max(1.);
    if w > most {
        (w, h) = (most, (most * MOST.1 / MOST.0).round());
    }
    Place { left: ((vw - w) / 2.).floor(), top: top + ((free - h) / 2.).floor(), w, h, outside }
}

/// SiblingLayout
#[derive(Clone, Copy, Debug, PartialEq)]
struct Side {
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    /// How much of it is out of the window
    out: f32,
    photo: f32,
    font: f32,
}

fn side(vw: f32, vh: f32, place: &Place, right: bool) -> Side {
    let widest = (vw - place.w - 2. * FIELD_BOTTOM) / (2. * (1. - OUTSIDE));
    // kSiblingMultiplierDefault, storiesSiblingWidthMin, kSiblingMultiplierMax
    let part = (200. / place.w).clamp(0.448, 0.72).min(widest / place.w).max(0.);
    let (w, h) = ((place.w * part).floor(), (place.h * part).floor());
    let free = place.left - w;
    let left = (free / 3.).min(free - ARROW).max(-(w * OUTSIDE).round()).floor();
    Side {
        left: if right { vw - w - left } else { left },
        top: ((vh - h) / 2.).floor(),
        w,
        h,
        out: -left.min(0.),
        photo: (w * 0.3).round(), // kSiblingUserpicSize
        font: (17. * place.h / MOST.1).floor().max(13.), // storiesMaxNameFontSize
    }
}

/// namePosition: a name `wide` px wide is in the middle of the card, but as far
/// from its edges, or from that of the window, as its letters are high.
fn name_left(side: &Side, right: bool, wide: f32) -> f32 {
    let (big, small) = (side.font + side.out, side.font);
    let (from, to) = if right { (small, side.w - big) } else { (big, side.w - small) };
    ((side.w - wide) / 2.).min(to - wide).max(from)
}

/// PeerData::shortName
fn short_name<'a>(person: Option<&'a Person>, title: &'a str) -> &'a str {
    let names = person.into_iter().flat_map(|person| [&*person.first, &*person.last]);
    names.chain([title]).find(|name| !name.is_empty()).unwrap_or_default()
}

impl Watching {
    /// Keeps what is known of a story near, unless it was asked for by an
    /// earlier watching.
    fn found(&mut self, number: u64, key: (i64, i32), near: Near) -> bool {
        let ours = self.number == number;
        if ours {
            Rc::make_mut(&mut self.near).insert(key, near);
        }
        ours
    }

    /// The neighbour before or after the one who is watched
    fn beside(&self, right: bool) -> Option<usize> {
        self.who.checked_add_signed(if right { 1 } else { -1 }).filter(|who| *who < self.all.len())
    }

    /// The story that the neighbour shows
    fn story_of(&self, who: usize) -> (i64, i32) {
        (self.all[who].chat, self.all[who].ids[self.last[who]])
    }
}

impl Rustgram {
    /// Finds out what is in the stories that may come next, and loads it.
    pub fn story_near(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        let ids = &watching.all[watching.who].ids;
        let from = watching.at.saturating_sub(PREVIOUS);
        let to = (watching.at + NEXT + 1).min(ids.len());
        let chat = watching.all[watching.who].chat;
        let own = ids[from..to].iter().map(|id| ((chat, *id), true));
        let sides = [false, true].into_iter().filter_map(|right| watching.beside(right));
        let sides = sides.map(|who| (watching.story_of(who), false));
        let wanted: Vec<_> = own.chain(sides).collect();
        let (number, known) = (watching.number, watching.near.clone());
        for (key, film) in wanted {
            if known.contains_key(&key) {
                self.story_load(key, film, cx);
                continue;
            }
            let Some(client) = self.td.as_ref().map(|td| td.client) else {
                let story = demo_story(key.0, key.1, self.me);
                let caption = crate::stories::caption::demo(key.1);
                self.story_found(number, key, film, Near { media: story.media, caption, head: 0 }, cx);
                continue;
            };
            cx.spawn(async move |this, cx| {
                let found = tdlib_rs::functions::get_story(key.0, key.1, false, client).await;
                let tdlib_rs::enums::Story::Story(story) = match found {
                    Ok(story) => story,
                    Err(error) => return eprintln!("TDLib: {} {}", error.code, error.message),
                };
                let caption =
                    Written { text: story.caption.text.clone(), entities: entities(&story.caption) };
                // ChoosePreloadPrefix
                let head = match &story.content {
                    StoryContent::Video(content) if content.video.preload_prefix_size > 0 => {
                        content.video.preload_prefix_size.into()
                    }
                    _ => HEAD,
                };
                let near = Near { media: story_media(&story.content), caption, head };
                let _ = this.update(cx, |this, cx| this.story_found(number, key, film, near, cx));
            })
            .detach();
        }
    }

    fn story_found(&mut self, number: u64, key: (i64, i32), film: bool, near: Near, cx: &mut Context<Self>) {
        let caption = near.caption.clone();
        if !self.story.as_mut().is_some_and(|watching| watching.found(number, key, near)) {
            return;
        }
        self.story_load(key, film, cx);
        self.story_emoji(&caption, cx);
        cx.notify();
    }

    /// Loads the picture of a story, and the beginning of its film if it may
    /// come next: VideoPreload. The whole film is asked for once it is shown.
    fn story_load(&mut self, key: (i64, i32), film: bool, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        let Some(Near { media: Some(media), head, .. }) = watching.near.get(&key) else { return };
        // The one that is watched is loaded whole, and TDLib would stop at the head.
        let film = media.clip.filter(|_| film && watching.now() != key).map(|clip| clip.file);
        let (picture, head) = (media.file, *head);
        self.want_files(&[picture], cx);
        let Some(film) = film.filter(|film| !self.files.contains_key(film)) else { return };
        let Some(client) = self.client() else { return };
        cx.spawn(async move |_, _| {
            if let Err(error) = tdlib_rs::functions::download_file(film, 1, 0, head, false, client).await {
                eprintln!("TDLib: {} {}", error.code, error.message);
            }
        })
        .detach();
    }

    /// jumpFor: on to the neighbour
    fn story_jump(&mut self, right: bool, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        if let Some(who) = watching.beside(right) {
            let at = watching.last[who];
            self.go_story(who, at, cx);
        }
    }

    fn story_over(&mut self, over: Over, on: bool, cx: &mut Context<Self>) {
        if let Some(watching) = &mut self.story {
            if on {
                watching.over = Some(over);
            } else if watching.over == Some(over) {
                watching.over = None;
            }
            cx.notify();
        }
    }

    /// closeByClickAt: a click beside the story and its arrows closes it.
    pub fn story_click_out(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let view = window.viewport_size();
        let place = place(view.width.as_f32(), view.height.as_f32());
        let x = at.x.as_f32();
        if x < place.left - ARROW || x > place.left + place.w + ARROW {
            self.close_story(window, cx);
        }
    }

    /// The arrow that leads to the story before or after
    pub fn story_arrow(&self, right: bool, place: &Place, vh: f32, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        // subjumpAvailable
        let within = match right {
            true => watching.at + 1 < watching.all[watching.who].ids.len(),
            false => watching.at > 0,
        };
        if !within && watching.beside(right).is_none() {
            return None;
        }
        let over = Over::Arrow(right);
        let name = if right { "stories_next" } else { "stories_next_flipped" };
        // mediaviewHeaderTop from the top and the bottom
        let arrow = div()
            .id(if right { "story-right" } else { "story-left" })
            .absolute()
            .left(px(if right { place.left + place.w } else { place.left - ARROW }))
            .top(px(47.))
            .w(px(ARROW))
            .h(px((vh - 2. * 47.).max(0.)))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(name, c("mediaviewControlFg"), scale))
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.story_over(over, *on, cx)))
            .on_click(cx.listener(move |this, _, window, cx| this.leaf_story(if right { 1 } else { -1 }, window, cx)));
        let to = f32::from(watching.over == Some(over));
        // kStoriesNavOpacity and kStoriesNavOverOpacity
        let look = |el: Stateful<Div>, [over]: [f32; 1]| el.opacity(0.3 + 0.4 * over);
        Some(anim::follow(("story-arrow", usize::from(right)), [to], OVER, arrow, look).into_any_element())
    }

    /// The story of a neighbour, smaller and darker than the one that is
    /// watched. It comes a little nearer under the mouse.
    pub fn story_side(&self, right: bool, place: &Place, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        let key = watching.story_of(watching.beside(right)?);
        let view = window.viewport_size();
        let side = side(view.width.as_f32(), view.height.as_f32(), place, right);
        if side.w < 1. {
            return None;
        }
        let chat = key.0;
        let title = self.chat_name(chat);
        let photo = match self.people.get(&chat).filter(|_| chat == self.me) {
            Some(me) => self.files.get(&me.photo).cloned(),
            None => self.chat(chat).and_then(|chat| chat.photo.clone()),
        };
        let name = match chat == self.me {
            true => t("lng_stories_my_name"),
            false => short_name(self.people.get(&chat), &title),
        };
        let name = name.to_string();
        let media = watching.near.get(&key).and_then(|near| near.media.as_ref());
        let blurred = media.and_then(|media| media.preview.clone());
        let picture = media.and_then(|media| self.files.get(&media.file)).cloned();
        let most = side.w - 2. * side.font - side.out;
        let wide = (measure(&name, 4000., FontWeight::SEMIBOLD, window).0 * side.font / 13.).ceil().min(most.max(0.));
        let name_left = name_left(&side, right, wide);

        let over = Over::Side(right);
        let card = div()
            .id(("story-side", chat as u64))
            .absolute()
            .cursor_pointer()
            .overflow_hidden()
            .bg(c("mediaviewVideoBg"))
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.story_over(over, *on, cx)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.story_jump(right, cx);
            }));
        let look = move |el: Stateful<Div>, [over]: [f32; 1]| {
            // kSiblingScaleOver, around the middle of the card
            let near = 1. + 0.05 * over;
            let layer = |image: gpui::Img| {
                image.absolute().left_0().top_0().size_full().rounded(px(RADIUS * near)).object_fit(ObjectFit::Cover)
            };
            // kInnerHeightMultiplier: the photo and the name below it
            let inner = side.photo * 1.6;
            let top = (side.h - inner) / 2.;
            // kSiblingFade and kSiblingFadeOver
            let shade = div().absolute().inset_0().rounded(px(RADIUS * near));
            el.left(px(side.left - side.w * (near - 1.) / 2.))
                .top(px(side.top - side.h * (near - 1.) / 2.))
                .w(px(side.w * near))
                .h(px(side.h * near))
                .rounded(px(RADIUS * near))
                .children(blurred.map(|blurred| layer(img(blurred))))
                .children(picture.map(|picture| layer(img(picture))))
                .child(shade.bg(gpui::black().opacity(0.5 - 0.1 * over)))
                .child(
                    avatar(chat, &title, photo.as_ref(), side.photo * near)
                        .absolute()
                        .left(px((side.w - side.photo) / 2. * near))
                        .top(px(top * near)),
                )
                .child(
                    // kSiblingNameOpacity and kSiblingNameOpacityOver
                    div()
                        .absolute()
                        .left(px(name_left * near))
                        .top(px((top + inner - side.font * 1.4) * near))
                        .w(px((wide + 1.) * near))
                        .truncate()
                        .text_size(px(side.font * near))
                        .line_height(px(side.font * 1.4 * near))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::white().opacity(0.8 + 0.2 * over))
                        .child(emoji::text(&name)),
                )
        };
        let to = f32::from(watching.over == Some(over));
        // The id has the chat, so a new neighbour does not begin with the old one's size.
        Some(anim::follow(("story-near", chat as u64), [to], OVER, card, look).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stories::story::Stories;

    #[test]
    fn answers_to_an_earlier_watching_are_dropped() {
        let all = vec![Stories { chat: 3, order: 1, read: 0, ids: vec![1, 2] }];
        let mut watching = Watching::new(7, all, 0, 0);
        let near = || Near { media: None, caption: Written::default(), head: HEAD };
        assert!(!watching.found(6, (3, 1), near()));
        assert!(watching.near.is_empty());
        assert!(watching.found(7, (3, 2), near()));
        assert!(watching.near.contains_key(&(3, 2)));
    }

    #[test]
    fn people_have_short_names() {
        let person = |first: &str, last: &str| Person { first: first.into(), last: last.into(), ..Person::default() };
        assert_eq!(short_name(Some(&person("Anna", "Wind")), "Anna Wind"), "Anna");
        assert_eq!(short_name(Some(&person("", "Wind")), "Wind"), "Wind");
        assert_eq!(short_name(None, "Board games"), "Board games");
    }

    #[test]
    fn a_story_and_its_neighbours_have_room() {
        // A window of 1536x824: the header is in the story, whose height
        // leaves room for the field.
        let middle = place(1536., 824.);
        assert_eq!(middle, Place { left: 560., top: 12., w: 416., h: 740., outside: false });
        let (left, right) = (side(1536., 824., &middle, false), side(1536., 824., &middle, true));
        // The narrowest width that a neighbour has, 200, is more than 0.448 of the story.
        assert_eq!((left.w, left.photo, left.font), (200., 60., 13.));
        assert_eq!((left.left, right.left), (120., 1536. - 200. - 120.));
        // In a high window the header is above, and the story as large as it gets.
        let high = place(2560., 1400.);
        assert!(high.outside && (high.w, high.h) == (540., 960.) && high.top >= FIELD_BOTTOM + HEADER);
        // In a narrow one the neighbours go out over the edge, but not under the arrows.
        let narrow = place(700., 700.);
        let side = side(700., 700., &narrow, false);
        assert!(side.left < 0. && side.left >= -(side.w * OUTSIDE).round());
        assert!(side.left + side.w <= narrow.left - ARROW + 0.5 || side.left == -(side.w * OUTSIDE).round());
        // A short name is in the middle, a long one keeps away from the edge.
        assert_eq!(name_left(&left, false, 100.), 50.);
        assert_eq!(name_left(&side, false, side.w), side.font - side.left);
        assert_eq!(name_left(&Side { out: 40., ..left }, true, 130.), 200. - 53. - 130.);
    }
}
