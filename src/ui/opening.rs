//! Going from chat to chat, into comments and back, and the slide in which one
//! section takes the place of another.

use super::*;
use crate::{
    app::{hidden, layout::{folders_width, is_single}},
    kit::{anim::{STILL, Slide}, theme::c},
    people::profile::Section,
    settings::window::Page,
};
use gpui::{
    Context, Div, Focusable, RenderImage, Window, div,
};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GdiFlush, SelectObject,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::WindowsAndMessaging::GetClientRect,
};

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

/// The sections of the window (MainWidget, Info::WrapWidget): what is shown in
/// each place, and what is leaving it.
#[derive(Default)]
pub struct Sections {
    /// The chats that the open one was reached from: MainWidget::_stack
    stack: Vec<(i64, Option<Thread>)>,
    /// The open chat, as it was drawn last
    open: Option<(i64, Option<Thread>)>,
    /// The next chat is one step back: Way::Backward
    back: bool,
    pub main: Turn<Main>,
    /// The chat, whose profile is beside it or over it, and what is open there
    pub profile: Turn<(Option<i64>, i64, Option<Section>)>,
    pub settings: Turn<Page>,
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

impl<K: PartialEq> Turn<K> {
    /// Notes what is shown now. `way` tells of what was shown and of what is,
    /// whether that is a step back, or that nothing slides. This is called
    /// before the new section is drawn: the screen still has the old one.
    fn step(&mut self, now: Option<K>, covered: bool, window: &mut Window, way: impl FnOnce(&K, &K) -> Option<bool>) {
        if self.shown != now {
            let way = self.shown.as_ref().zip(now.as_ref()).and_then(|(old, new)| way(old, new));
            self.shown = now;
            // _showAnimation: a change in the middle of a slide only ends it.
            let running = self.slide.take().map(|slide| window.drop_image(slide.picture)).is_some();
            if !running && !covered && !STILL.load(Relaxed) {
                self.slide = way.and_then(|back| Some(Slide::new(picture_of(window)?, back)));
            }
        } else if let Some(slide) = self.slide.take_if(|slide| slide.is_over()) {
            let _ = window.drop_image(slide.picture);
        }
    }
}

impl Sections {
    /// showHistory and showNewSection of mainwidget.cpp: whether the change is
    /// a step back, or that it does not slide. `listed` when the chat comes
    /// from the list or from a key: Way::ClearStack.
    fn way(&mut self, old: &Main, new: &Main, listed: bool, back: bool) -> Option<bool> {
        let single = new.room.0;
        let way = match (old.chat, new.chat) {
            (from, to) if from == to => match (old.profile, new.profile) {
                (Some(_), None) => Some(true),
                _ => Some(false),
            },
            // isOneColumn: the list of chats is the section under the chat.
            (_, None) | (None, _) => {
                self.stack.clear();
                single.then_some(new.chat.is_none())
            }
            _ if back => Some(true),
            _ if listed => {
                self.stack.clear();
                None
            }
            (_, Some((id, thread))) => {
                let same = |(chat, open): &(i64, Option<Thread>)| (*chat, open.as_ref().map(|t| t.root)) == (id, thread);
                let at = self.stack.iter().position(same);
                match at {
                    Some(at) => self.stack.truncate(at),
                    None => self.stack.extend(self.open.clone()),
                }
                Some(at.is_some())
            }
        };
        way.filter(|_| old.room == new.room)
    }
}

/// What the window shows at the moment: Ui::GrabWidget.
fn picture_of(window: &Window) -> Option<Arc<RenderImage>> {
    let hwnd = HWND(hidden::handle(window)? as *mut _);
    // SAFETY: plain calls for the window's own handle. The bitmap has four
    // bytes for each pixel, and is read before it is given back.
    let (size, mut pixels) = unsafe {
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area).ok()?;
        let size = (area.right, area.bottom);
        if size.0 <= 0 || size.1 <= 0 {
            return None;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.0,
            biHeight: -size.1, // from the top
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, bitmap.into());
        // PW_CLIENTONLY and PW_RENDERFULLCONTENT
        let done = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
        let _ = GdiFlush();
        let count = size.0 as usize * size.1 as usize * 4;
        let pixels = done.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), count).to_vec());
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        (size, pixels?)
    };
    pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
    // GPUI wants the colours in the same order as Windows.
    let picture = image::RgbaImage::from_raw(size.0 as u32, size.1 as u32, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

impl Rustgram {
    /// Notes what the columns show now, and lets a new section slide in.
    /// `covers` tells that a profile takes the place of the chat.
    pub fn sections_step(&mut self, covers: bool, window: &mut Window) {
        let single = is_single(window);
        let (left, room) = self.columns(window);
        // ponytail: whoever opens a chat does not tell whether it comes from
        // the list, so the place of the pointer does; a way of its own for
        // `open` would, if that is ever wrong.
        let listed = window.last_input_was_keyboard()
            || !single && window.mouse_position().x < px(folders_width() + left);
        let open = self.selected.map(|id| (id, self.thread.clone()));
        let chat = open.as_ref().map(|(id, thread)| (*id, thread.as_ref().map(|thread| thread.root)));
        let peer = self.profile.as_ref().map(|profile| profile.peer);
        let profile = self.profile.as_ref().map(|profile| (self.selected, profile.peer, profile.section));
        let page = self.settings.as_ref().map(|settings| settings.page());
        let mut sections = std::mem::take(&mut self.sections);
        let mut main = std::mem::take(&mut sections.main);
        let back = std::mem::take(&mut sections.back);
        let (under, over) = sections.covered;
        let now = Main { chat, profile: peer.filter(|_| covers), room: (single, room >= BESIDE) };
        main.step(Some(now), under, window, |old, new| sections.way(old, new, listed, back));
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

    /// What stands in the place of the chat, with the section that it has
    /// taken the place of while that one leaves.
    pub fn sections_draw(&self, section: impl IntoElement) -> Div {
        let whole = div().size_full().flex().bg(c("chatBg")).child(section);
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
        }
        self.cancel_recording(cx);
        self.cancel_edit(cx);
        self.save_draft(cx);
        self.attend(self.selected, to, cx);
        if let Some(id) = to {
            self.mark_chat(id, false, cx);
        }
        self.selected = to;
        self.thread = thread;
        self.restore_draft(cx);
        self.menu = None;
        self.chat_menu = None;
        self.panel.open = false;
        self.photos.clear();
        (self.as_files, self.veil) = (false, false);
        self.commands_open = None;
        self.quoted = None;
        self.close_hints();
        self.close_inline();
        if to.is_some()
            && let Some(text) = self.inline.carry.take()
        {
            self.composer.update(cx, |field, cx| field.set(&text, cx));
        }
        self.bar = Default::default();
        self.send_menu = None;
        self.filter_menu = None;
        self.reset_finder(cx);
        self.start_param = None;
        self.keyboard_open = true;
        self.selecting.borrow_mut().clear();
        self.chosen = Default::default();
        // What unfolds in the old chat does not fold up in the new one.
        self.glide.start(0., 0.);
        self.flash = None;
        self.leaving.clear();
        self.burst = None;
        // Voice messages go on in the bar above the chat.
        self.stop_film(cx);
        self.rebuild();
        self.load_pins(cx);
    }

    pub fn enter_thread(&mut self, thread: Thread, window: &mut Window, cx: &mut Context<Self>) {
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
                Some((_, Some(thread))) => self.enter_thread(thread, window, cx),
                Some((id, None)) => self.open_whole(id, window, cx),
                None => self.leave_chat(cx),
            },
        }
        self.sections.back = true;
    }

    /// Opens a chat, or the list of topics if it has them.
    pub fn open(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat(id).is_some_and(|chat| chat.forum) {
            self.open_forum(id, window, cx);
            return;
        }
        // The topics stay where they are if the answer is no.
        let leaves = self.selected != Some(id) || self.thread.is_some();
        if leaves && self.record_first(window, cx, move |this, window, cx| this.open(id, window, cx)) {
            return;
        }
        self.forums.open = None;
        self.open_whole(id, window, cx);
    }

    /// Opens a chat with the messages of all topics.
    pub fn open_whole(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != Some(id) || self.thread.is_some() {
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
            self.want_greeting(id, cx);
            self.want_wall(id, cx);
            if self.panel.open {
                self.show_group_set(cx);
            }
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
        let mut go = |from: i64, to: i64, single, listed, back| {
            sections.open = (from != 0).then_some((from, None));
            let way = sections.way(&at(from, single), &at(to, single), listed, back);
            (way, sections.stack.iter().map(|(chat, _)| *chat).collect::<Vec<_>>())
        };
        // From the list: at once beside it, as a section over it without it.
        assert_eq!(go(0, 1, false, true, false), (None, vec![]));
        assert_eq!(go(0, 1, true, true, false), (Some(false), vec![]));
        assert_eq!(go(1, 2, false, true, false), (None, vec![]));
        // A link leads on, and a link to a chat under this one leads back.
        assert_eq!(go(2, 3, false, false, false), (Some(false), vec![2]));
        assert_eq!(go(3, 4, false, false, false), (Some(false), vec![2, 3]));
        assert_eq!(go(4, 2, false, false, false), (Some(true), vec![]));
        assert_eq!(go(2, 5, false, false, false), (Some(false), vec![2]));
        assert_eq!(go(5, 0, true, false, false), (Some(true), vec![]));
        // The window has become narrow meanwhile: nothing slides.
        assert_eq!(sections.way(&at(1, false), &at(0, true), false, false), None);
        // A profile lies over its chat.
        let over = Main { profile: Some(1), ..at(1, true) };
        assert_eq!(sections.way(&at(1, true), &over, true, false), Some(false));
        assert_eq!(sections.way(&over, &at(1, true), true, false), Some(true));
    }
}
