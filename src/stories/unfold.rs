//! The stories above the chats on their way from three small photos in the
//! search field to the large strip, and back: dialogs_stories_list.cpp.

use crate::{
    kit::{anim, emoji, icons::icon, lang::t, theme::c},
    telegram::model::{ALL, ARCHIVE},
    ui::Rustgram,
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

/// kPullBandStiffness: how much further than the strip the fingers go, and
/// kRubberBandStiffness: the same once the strip is out
const PULL: f32 = 2.5;
const STRETCH: f32 = 20.;

/// PullOverscrollFromAccumulated: where the strip is after the fingers went so
/// far, as a part of its height
fn pulled(by: f32) -> f32 {
    let whole = FULL * PULL;
    if by <= whole { by / whole } else { 1. + (by - whole) / STRETCH / FULL }
}

/// PullAccumulatedFromOverscroll: how far the fingers went for that
fn pulled_by(shown: f32) -> f32 {
    if shown <= 1. { shown * FULL * PULL } else { FULL * PULL + (shown - 1.) * FULL * STRETCH }
}

/// The way of a stretched strip back
const BACK: u64 = 300;

/// How much of the way to the large strip has been gone
#[derive(Default)]
pub struct Unfold {
    pub shown: f32,
    /// How many px the strip is higher while the fingers stretch it
    pub over: f32,
    /// How high it was when they let it go
    back: Option<(f32, Instant)>,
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
            (self.shown, self.start, self.back) = (held.min(1.), None, None);
            self.over = (held - 1.).max(0.) * FULL;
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
        if let Some((from, start)) = self.back {
            let passed = anim::progress(start, BACK);
            self.over = from * (1. - anim::ease_out_circ(passed));
            if passed >= 1. {
                (self.over, self.back) = (0., None);
            }
        }
        passed < 1. || self.back.is_some()
    }

    /// The fingers pull by `dy`. Returns whether that moved it, and what it
    /// is now if it has come to an end.
    fn pull(&mut self, open: bool, dy: f32) -> (bool, Option<bool>) {
        // One that is out can be stretched, too.
        let begins = open || dy > 0.;
        if self.held.is_none() && !begins {
            return (false, None);
        }
        let from = self.held.unwrap_or(self.shown);
        // Back it goes with the fingers, as the list does.
        let back = open && from <= 1.;
        let to = if back { from + dy / FULL } else { pulled(pulled_by(from) + dy) }.max(0.);
        self.held = Some(to);
        (self.shown, self.over) = (to.min(1.), (to - 1.).max(0.) * FULL);
        let end = match to {
            to if to <= 0. => Some(false),
            to if back && to >= 1. => Some(true),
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
        self.back = (self.over > 0.).then(|| (self.over, Instant::now()));
        Some(held >= if open { CLOSES } else { OPENS })
    }
}

impl Rustgram {
    /// Whether the list has a place for the stories: that of all chats while
    /// nothing is looked for.
    pub fn stories_shown(&self, narrow: bool, cx: &Context<Self>) -> bool {
        [ALL, ARCHIVE].contains(&self.folder)
            && !self.story_row().is_empty()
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
        let count = self.story_row().len().min(3);
        // The strip begins with the button for a new one, but not in the archive.
        let posts = self.folder == ALL;
        let first = f32::from(posts);
        let place = |at: usize| {
            let few = at.min(count - 1) as f32;
            // photoLeft and photoTop
            let to = (4. + 62. * (at as f32 + first) + 10., large + 9.);
            (mix(small.0 + 16. * few, to.0), mix(small.1, to.1))
        };
        let photo = mix(21., 42.);
        let fits = (((width - 4.) / 62.) as usize).max(3);
        let photos = self.story_row().iter().take(fits).enumerate().map(|(at, stories)| {
            let id = stories.chat;
            let title = self.chat(id).map(|chat| chat.title.clone()).unwrap_or_default();
            let name = if id == self.me { t("lng_stories_my_name").to_string() } else { title };
            let name = name.split_whitespace().next().unwrap_or_default().to_string();
            let unread = stories.unread();
            let around = mix(4.5, 4.);
            let (left, top) = place(at);
            let ring = self
                .story_photo(stories, photo, ratio, anim::mix(back, c("dialogsBg"), ratio))
                .absolute()
                .left(px(left - around))
                .top(px(top - around));
            let label = div()
                .absolute()
                .left(px(left + photo / 2. - 29.))
                .top(px(top + photo + 5.))
                .w(px(58.))
                .text_center()
                .truncate()
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(c(if unread { "dialogsNameFg" } else { "windowSubTextFg" }))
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
            .child(t("lng_chatbots_add"));
        let below = large + FULL;
        div()
            .absolute()
            .left_0()
            .top_0()
            .w_full()
            .h(px(below))
            .overflow_hidden()
            .when(posts, |el| el.child(new).child(label))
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
        assert_eq!(unfold.pull(false, FULL / 2. * PULL), (true, None));
        assert!(!unfold.step(false) && (unfold.shown - 0.5).abs() < 1e-3);
        // Let go in the middle, they go back.
        assert_eq!(unfold.let_go(false), Some(false));
        assert!(unfold.step(false) && unfold.let_go(false).is_none());
        // Pulled further than that, they are stretched a little and spring back.
        let mut unfold = Unfold::default();
        assert_eq!(unfold.pull(false, FULL * PULL + 100.), (true, None));
        assert!(!unfold.step(false) && unfold.shown == 1. && (unfold.over - 5.).abs() < 1e-3);
        assert_eq!(unfold.let_go(false), Some(true));
        assert!(unfold.step(true) && unfold.over > 4.);
        let past = Instant::now() - Duration::from_secs(60);
        (unfold.back, unfold.start) = (Some((5., past)), Some(past));
        assert!(!unfold.step(true) && (unfold.shown, unfold.over) == (1., 0.));
        // A little back, and they stay; more, and they close.
        assert_eq!(unfold.pull(true, FULL * -0.3), (true, None));
        assert_eq!(unfold.let_go(true), Some(true));
        let _ = unfold.pull(true, FULL * -0.4);
        assert_eq!(unfold.let_go(true), Some(false));
        // The way there and back is the same.
        for by in [0., 50., 250., 400.] {
            assert!((pulled_by(pulled(by)) - by).abs() < 0.01);
        }
    }
}
