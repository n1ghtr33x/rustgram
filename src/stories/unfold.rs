//! The stories above the chats on their way from three small photos in the
//! search field to the large strip, and back: dialogs_stories_list.cpp.

use crate::{
    kit::{anim, emoji, icons::icon, theme::c},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use std::time::Instant;

/// dialogsStoriesFull: height
pub const FULL: f32 = 77.;
/// The time that a click or the scrolled list takes for it
const UNFOLD: u64 = 200;
/// kExpandAfterRatio and kCollapseAfterRatio: where the fingers have to let go
const OPENS: f32 = 0.72;
const CLOSES: f32 = 0.68;

/// How much of the way to the large strip has been gone
#[derive(Default)]
pub struct Unfold {
    pub shown: f32,
    from: f32,
    to: f32,
    start: Option<Instant>,
    /// Where the fingers hold it
    held: Option<f32>,
}

impl Unfold {
    /// Goes on to `open`. Returns whether it still moves.
    fn step(&mut self, open: bool) -> bool {
        if let Some(held) = self.held {
            (self.shown, self.start) = (held, None);
            self.to = -1.;
            return false;
        }
        let to = f32::from(open);
        if to != self.to {
            (self.from, self.to, self.start) = (self.shown, to, Some(Instant::now()));
        }
        let passed = self.start.map_or(1., |start| anim::progress(start, UNFOLD));
        self.shown = self.from + (to - self.from) * anim::sine_in_out(passed);
        if passed >= 1. {
            (self.shown, self.from, self.start) = (to, to, None);
        }
        passed < 1.
    }

    /// The fingers pull by `dy`. Returns whether that moved it, and what it
    /// is now if it has come to an end.
    fn pull(&mut self, open: bool, dy: f32) -> (bool, Option<bool>) {
        let begins = if open { dy < 0. } else { dy > 0. };
        if self.held.is_none() && !begins {
            return (false, None);
        }
        let to = self.held.unwrap_or(self.shown) + dy / FULL;
        self.held = Some(to.clamp(0., 1.));
        self.shown = to.clamp(0., 1.);
        let end = match to {
            to if to >= 1. => Some(true),
            to if to <= 0. => Some(false),
            _ => None,
        };
        if end.is_some() {
            self.held = None;
            (self.from, self.to, self.start) = (self.shown, self.shown, None);
        }
        (true, end)
    }

    /// The fingers go. Returns whether the stories are open now.
    fn let_go(&mut self, open: bool) -> Option<bool> {
        let held = self.held.take()?;
        Some(held >= if open { CLOSES } else { OPENS })
    }
}

impl Rustgram {
    /// Whether the list has a place for the stories: that of all chats while
    /// nothing is looked for.
    pub fn stories_shown(&self, narrow: bool, cx: &Context<Self>) -> bool {
        self.folder == crate::telegram::model::ALL
            && !self.stories.is_empty()
            && !narrow
            && !self.chat_list.focused
            && self.search.read(cx).text().trim().is_empty()
            && self.recent_chats().is_empty()
    }

    /// Moves the stories on. Called with every frame.
    pub fn stories_step(&mut self, window: &Window, cx: &Context<Self>) -> bool {
        let narrow = !crate::app::layout::is_single(window) && self.layout.collapsed;
        let shown = self.stories_shown(narrow, cx);
        let list = &mut self.chat_list;
        if !shown {
            list.unfold.held = None;
        }
        list.unfold.step(shown && list.stories_open)
    }

    /// The fingers pull the list down at its top, or push the stories back.
    /// Returns whether the list must not be scrolled.
    pub fn stories_pull(&mut self, dy: f32, cx: &mut Context<Self>) -> bool {
        let narrow = self.chat_list.narrow;
        if self.forums.open.is_some() || !self.stories_shown(narrow, cx) || self.chat_list.scroll.offset().y < px(-0.5) {
            return false;
        }
        let list = &mut self.chat_list;
        let (moved, end) = list.unfold.pull(list.stories_open, dy);
        if let Some(open) = end {
            list.stories_open = open;
        }
        if moved {
            cx.notify();
        }
        moved
    }

    pub fn stories_let_go(&mut self, cx: &mut Context<Self>) {
        let list = &mut self.chat_list;
        if let Some(open) = list.unfold.let_go(list.stories_open) {
            list.stories_open = open;
            cx.notify();
        }
    }

    /// The stories between their two sizes. `small` is where the first small
    /// photo stands in the list of chats, `large` the top of the large strip,
    /// and `width` that of the list.
    pub fn stories_between(
        &self,
        ratio: f32,
        (small, large): ((f32, f32), f32),
        width: f32,
        back: gpui::Hsla,
        scale: f32,
    ) -> Div {
        let mix = |from: f32, to: f32| from + (to - from) * ratio;
        // Those that are not among the three small ones come out from under
        // the last of them.
        let count = self.stories.len().min(3);
        let place = |at: usize| {
            let few = at.min(count - 1) as f32;
            // photoLeft and photoTop; the strip begins with the button for a new one.
            let to = (4. + 62. * (at as f32 + 1.) + 10., large + 9.);
            (mix(small.0 + 16. * few, to.0), mix(small.1, to.1))
        };
        let photo = mix(21., 42.);
        let fits = (((width - 4.) / 62.) as usize).max(3);
        let photos = self.stories.iter().take(fits).enumerate().map(|(at, stories)| {
            let id = stories.chat;
            let chat = self.chat(id);
            let title = chat.map(|chat| chat.title.clone()).unwrap_or_default();
            let picture = chat.and_then(|chat| chat.photo.clone());
            let name = if id == self.me { "Моя история".into() } else { title.clone() };
            let name = name.split_whitespace().next().unwrap_or_default().to_string();
            let unread = stories.unread();
            // lineTwice and lineReadTwice, and what is free between the ring and the photo
            let line = if unread { mix(1.5, 2.) } else { 1. };
            let color = if unread { c("windowBgActive") } else { c("windowSubTextFg").opacity(ratio) };
            let around = mix(4.5, 4.);
            let (left, top) = place(at);
            let ring = div()
                .absolute()
                .left(px(left - around))
                .top(px(top - around))
                .size(px(photo + around * 2.))
                .rounded_full()
                .bg(anim::mix(back, c("dialogsBg"), ratio))
                .p(px(mix(1.5, 0.)))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .border(px(line))
                        .border_color(color)
                        .flex()
                        .items_center()
                        .justify_center()
                        // The small ones are pale once they were seen.
                        .child(
                            avatar(id, &title, picture.as_ref(), photo)
                                .opacity(if unread { 1. } else { mix(0.6, 1.) }),
                        ),
                );
            let label = div()
                .absolute()
                .left(px(left + photo / 2. - 29.))
                .top(px(top + photo + 5.))
                .w(px(58.))
                .text_center()
                .truncate()
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(c(if unread { "dialogsNameFg" } else { "dialogsTextFg" }))
                .opacity(ratio)
                .child(emoji::text(&name));
            let some = if at < count { 1. } else { ratio };
            div().absolute().inset_0().opacity(some).child(ring).child(label)
        });
        // The first one lies on top.
        let mut photos: Vec<Div> = photos.collect();
        photos.reverse();
        // The button for a new story is only in the large strip.
        let (left, top) = (mix(small.0, 14.), mix(small.1, large + 9.));
        let new = div()
            .absolute()
            .left(px(left - 4.))
            .top(px(top - 4.))
            .size(px(photo + 8.))
            .rounded_full()
            .bg(c("windowBgOver"))
            .flex()
            .items_center()
            .justify_center()
            .opacity(ratio)
            .child(icon("menu_add", c("windowActiveTextFg"), scale));
        let label = div()
            .absolute()
            .left(px(left + photo / 2. - 31.))
            .top(px(top + photo + 5.))
            .w(px(62.))
            .text_center()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c("dialogsTextFg"))
            .opacity(ratio)
            .child("Добавить");
        let below = large + FULL;
        div()
            .absolute()
            .left_0()
            .top_0()
            .w_full()
            .h(px(below))
            .overflow_hidden()
            .child(new)
            .child(label)
            .children(photos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_click_unfolds_and_the_end_is_quiet() {
        let mut unfold = Unfold::default();
        assert!(!unfold.step(false) && unfold.shown == 0.);
        assert!(unfold.step(true) && unfold.shown < 0.1);
        unfold.start = Some(Instant::now() - Duration::from_secs(60));
        assert!(!unfold.step(true) && unfold.shown == 1. && !unfold.step(true));
        assert!(unfold.step(false) && unfold.shown > 0.9);
    }

    #[test]
    fn fingers_pull_the_stories_out() {
        let mut unfold = Unfold::default();
        // Up does nothing while they are folded: the list scrolls.
        assert_eq!(unfold.pull(false, -10.), (false, None));
        assert_eq!(unfold.pull(false, FULL / 2.), (true, None));
        assert!(!unfold.step(false) && (unfold.shown - 0.5).abs() < 1e-3);
        // Let go in the middle, they go back.
        assert_eq!(unfold.let_go(false), Some(false));
        assert!(unfold.step(false) && unfold.let_go(false).is_none());
        // Pulled out as a whole, they are open at once and hold nothing.
        let mut unfold = Unfold::default();
        assert_eq!(unfold.pull(false, 200.), (true, Some(true)));
        assert!(unfold.let_go(true).is_none() && !unfold.step(true) && unfold.shown == 1.);
        // A little back, and they stay; more, and they close.
        assert_eq!(unfold.pull(true, FULL * -0.3), (true, None));
        assert_eq!(unfold.let_go(true), Some(true));
        let _ = unfold.pull(true, FULL * -0.4);
        assert_eq!(unfold.let_go(true), Some(false));
    }
}
