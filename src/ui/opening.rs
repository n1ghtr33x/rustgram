//! Going from chat to chat, into comments and back, and the slide in which one
//! section takes the place of another.

use super::*;
use crate::{
    app::{hidden, layout::is_single},
    kit::{anim::{STILL, Slide}, grab, theme::c},
    people::profile::Section,
    settings::window::Page,
};
use gpui::{
    Context, Div, Focusable, RenderImage, Window, div,
};
use std::sync::{Arc, atomic::Ordering::Relaxed};

/// What stands in the place of the chat
#[derive(Clone, Debug, PartialEq)]
pub struct Main {
    /// The open chat, and the comments or the topic in it by its first message
    chat: Option<(i64, Option<i64>)>,
    /// The profile that covers it
    profile: Option<i64>,
    /// Whether there is one column, and whether a profile has a column of its
    /// own. When these change, nothing slides.
    room: (bool, bool),
}

/// How a chat takes the place of another: SectionShow::Way
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    /// From the list or by a key: no way leads back to the chat before it.
    #[default]
    ClearStack,
    /// From what is in a chat or in a profile: back is the chat before it.
    Forward,
    Backward,
}

/// The sections of the window (MainWidget, Info::WrapWidget): what is shown in
/// each place, and what is leaving it.
#[derive(Default)]
pub struct Sections {
    /// The chats that the open one was reached from: MainWidget::_stack
    stack: Vec<(i64, Option<Thread>)>,
    /// The open chat, as it was drawn last
    open: Option<(i64, Option<Thread>)>,
    /// The way to the chat that is opened now. Whoever opens it says so right
    /// before, and the next frame takes it.
    pub next: Way,
    pub main: Turn<Main>,
    /// The chat, whose profile is beside it or over it, and what is open there
    pub profile: Turn<(Option<i64>, i64, Option<Section>)>,
    pub settings: Turn<Page>,
    /// A profile was over the chat then.
    pub hides: bool,
    /// Something lay over the columns, or over the settings, when they were
    /// drawn last: the picture of the window has it too.
    pub covered: (bool, bool),
}

/// One place for sections
pub struct Turn<K> {
    shown: Option<K>,
    pub slide: Option<Slide>,
}

impl<K> Default for Turn<K> {
    fn default() -> Self {
        Self { shown: None, slide: None }
    }
}

impl<K> Turn<K> {
    /// Whether something slides here: _showAnimation
    pub fn moves(&self) -> bool {
        self.slide.as_ref().is_some_and(|slide| !slide.is_over())
    }

    fn end(&mut self, window: &mut Window) {
        if let Some(slide) = self.slide.take() {
            let _ = window.drop_image(slide.picture);
        }
    }
}

impl<K: PartialEq> Turn<K> {
    /// Notes what is shown now. `way` tells of what was shown and of what is,
    /// whether that is a step back, or that nothing slides. This is called
    /// before the new section is drawn: the screen still has the old one.
    fn step(&mut self, now: Option<K>, covered: bool, window: &mut Window, way: impl FnOnce(&K, &K) -> Option<bool>) {
        if self.shown != now {
            let way = self.shown.as_ref().zip(now.as_ref()).and_then(|(old, new)| way(old, new));
            self.shown = now;
            // A change in the middle of a slide only ends it.
            let running = self.moves();
            self.end(window);
            if !running && !covered && !STILL.load(Relaxed) {
                self.slide = way.and_then(|back| Some(Slide::new(picture_of(window)?, back)));
            }
        } else if !self.moves() {
            self.end(window);
        }
    }
}

impl Sections {
    /// showHistory and showNewSection of mainwidget.cpp: whether the change is
    /// a step back, or that it does not slide.
    fn way(&mut self, old: &Main, new: &Main, next: Way) -> Option<bool> {
        let single = new.room.0;
        let way = match (old.chat, new.chat) {
            (from, to) if from == to => match (old.profile, new.profile) {
                (Some(_), None) => Some(true),
                _ => Some(false),
            },
            // isOneColumn: the list of chats is the section under the chat.
            (_, None) => {
                self.stack.clear();
                single.then_some(true)
            }
            (None, _) => {
                self.stack.clear();
                (single || next == Way::Forward).then_some(false)
            }
            _ if next == Way::Backward => Some(true),
            (Some((_, from)), Some((_, to))) if next == Way::ClearStack => {
                self.stack.clear();
                // animatesNewSection: comments and topics are sections of their own.
                (single && (from.is_some() || to.is_some())).then_some(false)
            }
            (_, Some((id, thread))) => {
                let same = |(chat, open): &(i64, Option<Thread>)| (*chat, open.as_ref().map(|t| t.root)) == (id, thread);
                let at = self.stack.iter().position(same);
                match at {
                    Some(at) => self.stack.truncate(at),
                    // A topic without a message is gone when it is left.
                    None => {
                        let lasts = |thread: &Thread| thread.topic != Some(crate::chats::forum::DRAFT);
                        self.stack.extend(self.open.clone().filter(|(_, open)| open.as_ref().is_none_or(lasts)))
                    }
                }
                Some(at.is_some())
            }
        };
        way.filter(|_| old.room == new.room)
    }

    /// The chat that all the others were reached from
    pub fn root(&self) -> Option<i64> {
        self.stack.first().map(|(chat, _)| *chat)
    }

    /// No way leads back to a chat that is no more, or to comments on it.
    pub fn forget_chat(&mut self, id: i64) {
        self.stack.retain(|(chat, thread)| *chat != id && thread.as_ref().is_none_or(|t| t.channel != id));
    }

    pub fn forget_topic(&mut self, group: i64, id: i32) {
        self.stack.retain(|(chat, thread)| *chat != group || thread.as_ref().is_none_or(|t| t.topic != Some(id)));
    }

    /// Something else has the whole window from now on, another account or the
    /// page of the code: when this is seen again, nothing slides at first.
    pub fn leave(&mut self, window: &mut Window) {
        self.covered = (true, true);
        self.main.end(window);
        self.profile.end(window);
        self.settings.end(window);
    }
}

/// What the window shows at the moment.
fn picture_of(window: &Window) -> Option<Arc<RenderImage>> {
    let picture = grab::grab(hidden::handle(window)?)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

impl Rustgram {
    /// Notes what the columns show now, and lets a new section slide in.
    /// `covers` tells that a profile takes the place of the chat.
    pub fn sections_step(&mut self, covers: bool, window: &mut Window) {
        let single = is_single(window);
        let (_, room) = self.columns(window);
        let open = self.selected.map(|id| (id, self.thread.clone()));
        let chat = open.as_ref().map(|(id, thread)| (*id, thread.as_ref().map(|thread| thread.root)));
        let peer = self.profile.as_ref().map(|profile| profile.peer);
        let profile = self.profile.as_ref().map(|profile| (self.selected, profile.peer, profile.section));
        let page = self.settings.as_ref().map(|settings| settings.page());
        let mut sections = std::mem::take(&mut self.sections);
        let mut main = std::mem::take(&mut sections.main);
        let next = std::mem::take(&mut sections.next);
        let (under, over) = sections.covered;
        let now = Main { chat, profile: peer.filter(|_| covers), room: (single, room >= BESIDE) };
        main.step(Some(now), under, window, |old, new| sections.way(old, new, next));
        sections.main = main;
        sections.open = open;
        sections.profile.step(profile, under, window, |old, new| match old.1 == new.1 {
            true => (old.2 != new.2).then_some(new.2.is_none()),
            // Another chat brings its profile along at once.
            false => (old.0 == new.0 && !covers).then_some(false),
        });
        sections.settings.step(page, over, window, |old, new| Some(old.up() == Some(*new)));
        self.sections = sections;
        // A swipe back ends by itself, also where the list is not drawn.
        if self.swipe_step() {
            window.request_animation_frame();
        }
    }

    /// The chat that is opened next comes from what is in this one.
    pub fn section_forward(&mut self) {
        self.sections.next = Way::Forward;
    }

    /// What stands in the place of the chat, with the section that it has
    /// taken the place of while that one leaves.
    pub fn sections_draw(&self, section: impl IntoElement) -> Div {
        // Beside a column it does not grow over it.
        let whole = div().size_full().min_w_0().flex().bg(c("chatBg")).child(section);
        match &self.sections.main.slide {
            Some(slide) => slide.draw(None, whole),
            None => whole,
        }
    }

    /// Back to the list of chats in a narrow window.
    pub fn leave_chat(&mut self, cx: &mut Context<Self>) {
        self.switch(None, None, cx);
        self.profile = None;
        cx.notify();
    }

    /// Shows another chat, or some comments in it, or nothing.
    pub fn switch(&mut self, to: Option<i64>, thread: Option<Thread>, cx: &mut Context<Self>) {
        if let Some(id) = to {
            self.want_speakers(id, cx);
            self.want_slow(id, cx);
            // They have to be there before the first `/`.
            self.business_want_replies(cx);
        }
        self.cancel_recording(cx);
        self.cancel_edit(cx);
        if self.suggest.before().is_some() {
            self.suggest_cancel(cx);
        }
        self.save_draft(cx);
        self.suggest.leave();
        // Telegram goes on to tell about a chat that another window shows.
        self.attend(self.selected.filter(|id| !self.room_shares(*id, cx)), to, cx);
        if let Some(id) = to {
            self.mark_chat(id, false, cx);
        }
        self.selected = to;
        self.thread = thread;
        self.restore_draft(cx);
        self.link_bar_anew(cx);
        self.menu = None;
        self.chat_menu = None;
        self.business.bars.menu = None;
        self.close_corner_menu();
        self.panel.open = false;
        self.photos.clear();
        self.editor_forget();
        (self.as_files, self.veil) = (false, false);
        self.stars.price = 0;
        self.commands_open = None;
        self.quoted = None;
        self.close_hints();
        self.close_inline();
        self.put_carried(cx);
        self.dust_forget(cx);
        self.bar = Default::default();
        self.ads.leave();
        self.send_menu = None;
        self.filter_menu = None;
        self.reset_finder(cx);
        self.start_param = None;
        self.selecting.borrow_mut().clear();
        self.chosen = Default::default();
        // What unfolds in the old chat does not fold up in the new one.
        self.glide.number += 1;
        self.flash = None;
        self.leaving.clear();
        self.burst = None;
        // Voice messages go on in the bar above the chat.
        self.stop_film(cx);
        self.rebuild();
        self.load_pins(cx);
        let topic = self.thread.as_ref().map(|thread| thread.topic);
        if let Some(id) = to.filter(|_| topic != Some(None)) {
            self.tabs_follow(id, topic.flatten(), cx);
        }
    }

    pub fn enter_thread(&mut self, thread: Thread, window: &mut Window, cx: &mut Context<Self>) {
        if self.room_elsewhere(thread.chat, Some(&thread), cx) {
            return;
        }
        let again = thread.clone();
        if self.record_first(window, cx, move |this, window, cx| this.enter_thread(again.clone(), window, cx)) {
            return;
        }
        self.switch(Some(thread.chat), Some(thread), cx);
        self.profile = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// From the comments to their post, or from a chat to the list.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.log_shown().is_some() {
            return self.journal_leave(window, cx);
        }
        if self.room_at_home() {
            return;
        }
        if self.record_first(window, cx, |this, window, cx| this.go_back(window, cx)) {
            return;
        }
        // The draft of the comments is saved while they are still open.
        let comments = self.thread.as_ref().filter(|thread| thread.topic.is_none());
        match comments.map(|thread| (thread.channel, thread.post)) {
            Some((channel, post)) => {
                self.sections.stack.pop_if(|(chat, _)| *chat == channel);
                self.open(channel, window, cx);
                self.jump_to(post, cx);
            }
            // showBackFromStack
            None => match self.sections.stack.pop() {
                Some((_, Some(mut thread))) => {
                    // Only what is open takes an answer, so there is none to
                    // wait for: the first part has to be asked for again.
                    let empty = thread.start == i64::MAX;
                    thread.loading = false;
                    self.enter_thread(thread, window, cx);
                    if empty {
                        self.load_thread(0, cx);
                    }
                }
                Some((id, None)) => self.open_whole(id, window, cx),
                None => self.leave_chat(cx),
            },
        }
        self.sections.next = Way::Backward;
    }

    /// Opens a chat, or the list of topics if it has them.
    pub fn open(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(id, false, window, cx)
    }

    /// The same, but past the last tab of a chat that has them if it is for
    /// something among the messages of all topics.
    pub fn open_at(&mut self, id: i64, past: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tabbed = self.forums.tabs.chats.contains(&id);
        if !tabbed && self.chat(id).is_some_and(|chat| chat.forum) {
            if !self.room_forum_elsewhere(id, cx) {
                // viewForumAsMessages: the messages of all topics come with
                // the list of them, and alone where there is one column.
                let whole = self.forums.tabs.whole.contains(&id);
                if !whole || !is_single(window) {
                    self.open_forum(id, window, cx);
                }
                if whole {
                    self.open_whole(id, window, cx);
                }
            }
            return;
        }
        // The topics stay where they are if the answer is no.
        let leaves = self.selected != Some(id) || self.thread.is_some();
        if leaves && self.record_first(window, cx, move |this, window, cx| this.open_at(id, past, window, cx)) {
            return;
        }
        self.forums.open = None;
        match tabbed && !past {
            true => self.open_tabbed(id, window, cx),
            false => self.open_whole(id, window, cx),
        }
    }

    /// Opens a chat with the messages of all topics.
    pub fn open_whole(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != Some(id) || self.thread.is_some() {
            if self.room_elsewhere(id, None, cx) {
                return;
            }
            if self.record_first(window, cx, move |this, window, cx| this.open_whole(id, window, cx)) {
                return;
            }
            self.switch(Some(id), None, cx);
            if !self.open_at_unread(id, cx) {
                self.load_history(id, cx);
            }
            self.want_room(id, cx);
            self.load_later(id, cx);
            self.load_bot(id, cx);
            self.ad_load(id, cx);
            self.want_greeting(id, cx);
            self.gift_want(id, cx);
            self.want_wall(id, cx);
            self.panel_follows(cx);
            if self.profile.is_some() && self.columns(window).1 >= BESIDE {
                self.open_profile(id, cx);
            }
            if self.letters.is_ours(id) {
                self.ask_talks(id, window, cx);
                return cx.notify();
            }
        }
        if self.columns(window).1 < BESIDE {
            self.profile = None;
        }
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_leads_back_through_the_chats() {
        let mut sections = Sections::default();
        let at = |chat: i64, single| Main {
            chat: (chat != 0).then_some((chat, None)),
            profile: None,
            room: (single, false),
        };
        let mut go = |from: i64, to: i64, single, next| {
            sections.open = (from != 0).then_some((from, None));
            let way = sections.way(&at(from, single), &at(to, single), next);
            (way, sections.stack.iter().map(|(chat, _)| *chat).collect::<Vec<_>>())
        };
        use Way::*;
        // From the list: at once beside it, as a section over it without it.
        assert_eq!(go(0, 1, false, ClearStack), (None, vec![]));
        assert_eq!(go(0, 1, true, ClearStack), (Some(false), vec![]));
        assert_eq!(go(0, 1, false, Forward), (Some(false), vec![]));
        assert_eq!(go(1, 2, false, ClearStack), (None, vec![]));
        assert_eq!(go(1, 2, true, ClearStack), (None, vec![]));
        // A link leads on, and a link to a chat under this one leads back.
        assert_eq!(go(2, 3, false, Forward), (Some(false), vec![2]));
        assert_eq!(go(3, 4, false, Forward), (Some(false), vec![2, 3]));
        assert_eq!(go(4, 2, false, Forward), (Some(true), vec![]));
        assert_eq!(go(2, 5, false, Forward), (Some(false), vec![2]));
        assert_eq!(go(5, 0, true, Backward), (Some(true), vec![]));
        // The list has no way back to the chat before.
        assert_eq!(go(1, 2, false, Forward), (Some(false), vec![1]));
        assert_eq!(go(2, 3, false, ClearStack), (None, vec![]));
        // The window has become narrow meanwhile: nothing slides.
        assert_eq!(sections.way(&at(1, false), &at(0, true), ClearStack), None);
        // A profile lies over its chat.
        let over = Main { profile: Some(1), ..at(1, true) };
        assert_eq!(sections.way(&at(1, true), &over, ClearStack), Some(false));
        assert_eq!(sections.way(&over, &at(1, true), ClearStack), Some(true));
    }

    #[test]
    fn no_way_leads_back_to_what_is_deleted() {
        let topic = |id: i32| Thread {
            chat: 2,
            root: id as i64,
            roots: Vec::new(),
            channel: 2,
            post: 0,
            count: 0,
            topic: Some(id),
            saved: false,
            direct: false,
            start: 0,
            end: i64::MAX,
            complete: true,
            loading: false,
        };
        let stack = vec![(1, None), (2, Some(topic(7))), (2, Some(topic(8))), (1, None), (3, None)];
        let mut sections = Sections { stack, ..Sections::default() };
        let left = |sections: &Sections| {
            sections.stack.iter().map(|(id, thread)| (*id, thread.as_ref().map_or(0, |t| t.root))).collect::<Vec<_>>()
        };
        sections.forget_topic(2, 7);
        assert_eq!(left(&sections), [(1, 0), (2, 8), (1, 0), (3, 0)]);
        sections.forget_chat(1);
        assert_eq!(left(&sections), [(2, 8), (3, 0)]);
    }

    #[test]
    fn a_slide_that_is_over_does_not_stop_the_next_one() {
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]));
        let mut turn = Turn { shown: Some(1), slide: Some(Slide::new(picture, false)) };
        assert!(turn.moves());
        turn.slide.as_mut().unwrap().start -= std::time::Duration::from_secs(1);
        // It waits for the next frame to be taken away, but moves no more.
        assert!(turn.slide.is_some() && !turn.moves());
    }
}
