//! Pinned messages: the bar above the chat, pinning and unpinning.

use crate::{
    groups::manage::Sure,
    kit::anim,
    kit::boxes::Dialog,
    chats::rows::veiled_text,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    messages::thumb,
    telegram::model::{Button, ChatKind, Mark, Media, Message},
    kit::theme::c,
    ui::{Rustgram, Thread, menu_item, popup},
};
use gpui::{
    AnyElement, Bounds, Canvas, ContentMask, Context, Div, FontWeight, MouseButton, Pixels, Point, Stateful, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{collections::HashMap, time::Instant};
use tdlib_rs::{
    enums::{FoundChatMessages, SearchMessagesFilter},
    functions,
};

pub const HEIGHT: f32 = 49.; // historyReplyHeight
/// How many pinned messages are asked for at once
const PAGE: i32 = 50;
/// duration of defaultMessageBar
const DURATION: u64 = 160;
/// msgReplyBarSkip: how far the words go while they change
const SHIFT: f32 = 10.;
/// historyReplyPreview
const PICTURE: f32 = 32.;
/// msgReplyBarSize, and how far above and below the bar is still seen
const BAR: (f32, f32) = (2., 36.);
const AROUND: f32 = 6.;
/// What `Thread::root` is while the pinned messages of a chat are shown on
/// their own. No message is from a thread with this number: they are listed.
const SECTION: i64 = i64::MIN;

#[derive(Default)]
pub struct Pins {
    chat: i64,
    /// Identifiers and texts, newest first
    items: Vec<(i64, String)>,
    /// Custom emoji in these texts
    custom: HashMap<i64, Vec<Mark>>,
    /// The pictures of those that show something, and whether they are hidden
    media: HashMap<i64, (Media, bool)>,
    /// The only button of those that have just one
    buttons: HashMap<i64, Button>,
    /// Where the menu of the bar is open
    pub menu: Option<Point<Pixels>>,
    /// The one that a click opens
    at: usize,
    /// The newest pinned message of the chats whose bar was closed
    closed: HashMap<i64, i64>,
    /// What the bar has shown before, and since when it shows something else
    before: Option<(Instant, Place)>,
}

/// What the bar shows
#[derive(Clone, Debug, PartialEq)]
struct Place {
    id: i64,
    text: String,
    /// Which one it is, from the oldest, and of how many
    index: usize,
    count: usize,
}

impl Place {
    fn title(&self) -> String {
        match self.count - self.index {
            1 => t("lng_pinned_message").to_string(),
            _ if self.count == 2 => t("lng_pinned_previous").to_string(),
            _ => format!("{} #{}", t("lng_pinned_message"), self.index + 1),
        }
    }
}

/// SameFirstPartLength: where two titles part. The words before that stay in
/// place, but not when the titles are MuchDifferent.
fn same_start(a: &str, b: &str) -> usize {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    if same * 2 < a.len().max(b.len()) { 0 } else { same }
}

/// countBarState: how far the parts of the bar on the left are scrolled, and
/// where the one for `index` begins, and how high each is
fn bar_state(index: usize, count: usize) -> (f32, f32, f32) {
    let shown = count.min(4) as f32;
    let high = (BAR.1 - (shown - 1.) * BAR.0) / shown;
    let top = |index: usize| index as f32 * (high + BAR.0);
    let scroll = match index {
        _ if count < 5 || index < 2 => 0.,
        _ if index >= count - 2 => top(count) - BAR.0 - BAR.1,
        _ => top(index) - (BAR.1 - high) / 2.,
    };
    (scroll, top(index), high)
}

/// paintLeftBar: a part for each of the pinned messages, four of them at
/// once. `scroll` and `active` are on their way from one place to another.
fn left_bar(count: usize, scroll: f32, active: f32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            let high = bar_state(0, count).2;
            let color = c("msgInReplyBarColor");
            let part = |top: f32, bottom: f32, color| {
                let place = Bounds::new(
                    area.origin + point(px(0.), px(AROUND + top - scroll)),
                    size(px(BAR.0), px(bottom - top)),
                );
                fill(place, color).corner_radii(px(BAR.0 / 2.))
            };
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                for top in (0..count).map(|index| index as f32 * (high + BAR.0)) {
                    if top + high < scroll - AROUND || top > scroll + BAR.1 + AROUND {
                        continue;
                    }
                    window.paint_quad(part(top, top + high, color.opacity(1. / 3.)));
                    let (from, till) = (top.max(active), (top + high).min(active + high));
                    if till - from > BAR.0 {
                        window.paint_quad(part(from, till, color));
                    }
                }
                if count < 5 {
                    return;
                }
                // What is scrolled away fades out at the ends.
                let soft = (high * 2.5).ceil();
                let (first, last) = (bar_state(2, count).0, bar_state(count - 3, count).0);
                let most = bar_state(count - 1, count).0;
                let above = (1. - scroll / first).clamp(0., 1.);
                let below = ((scroll - last) / (most - last)).clamp(0., 1.);
                let bg = c("topBarBg");
                for (top, hidden, angle) in [(0., -above, 0.), (area.size.height.as_f32() - soft, below, 180.)] {
                    let fade = linear_gradient(
                        angle,
                        linear_color_stop(bg.opacity(0.), 0.),
                        linear_color_stop(bg, 1.),
                    );
                    let place = area.origin + point(px(0.), px(top + hidden * soft));
                    window.paint_quad(fill(Bounds::new(place, size(px(BAR.0), px(soft))), fade));
                }
            });
        },
    )
}

/// CreatePinnedBarCustomButton: a message with one button shows it in the bar.
fn only_button(message: &Message) -> Option<Button> {
    match message.buttons.as_slice() {
        [row] => match row.as_slice() {
            [one] if !one.text.is_empty() => Some(one.clone()),
            _ => None,
        },
        _ => None,
    }
}

impl Pins {
    fn place(&self) -> Option<Place> {
        let (id, text) = self.items.get(self.at)?.clone();
        Some(Place { id, text, index: self.items.len() - 1 - self.at, count: self.items.len() })
    }

    /// Notes what was shown when that has changed: tweenTo.
    fn note(&mut self, was: Option<Place>) {
        if let Some(was) = was.filter(|was| self.place().is_some_and(|now| now != *was)) {
            self.before = Some((Instant::now(), was));
        }
    }

    fn set(&mut self, chat: i64, items: Vec<(i64, String)>) {
        let was = self.place().filter(|_| self.chat == chat);
        self.before = self.before.take().filter(|_| self.chat == chat);
        if self.chat != chat || self.items.first().map(|i| i.0) != items.first().map(|i| i.0) {
            self.at = 0;
        }
        self.at = self.at.min(items.len().saturating_sub(1));
        (self.chat, self.items) = (chat, items);
        self.note(was);
    }

    fn describe(&mut self, messages: &[Message]) {
        self.custom = messages.iter().map(|m| (m.id, m.marks())).collect();
        let media = |m: &Message| thumb::of(m).map(|(media, hidden)| (m.id, (media.clone(), hidden)));
        self.media = messages.iter().filter_map(media).collect();
        self.buttons = messages.iter().filter_map(|m| Some((m.id, only_button(m)?))).collect();
    }

    fn shown(&self, chat: i64) -> Option<&(i64, String)> {
        let newest = self.items.first().filter(|_| self.chat == chat)?;
        (self.closed.get(&chat) != Some(&newest.0)).then(|| &self.items[self.at])
    }

    /// The message to go to; the next click goes to an older one.
    fn step(&mut self) -> Option<i64> {
        let was = self.place()?;
        self.at = (self.at + 1) % self.items.len();
        let id = was.id;
        self.note(Some(was));
        Some(id)
    }
}

impl Rustgram {
    /// Finds out what is pinned in the open chat.
    /// A message has other contents now. If it is pinned, its old picture goes at once.
    pub fn pins_changed(&mut self, message: i64, cx: &mut Context<Self>) {
        if self.pinned(message) {
            self.pins.media.remove(&message);
            self.load_pins(cx);
        }
    }

    pub fn load_pins(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        if self.pins.chat != id {
            self.pins.set(id, Vec::new());
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let pinned: Vec<Message> = self.chat(id).map_or(Vec::new(), |chat| {
                chat.messages.iter().rev().filter(|m| m.pinned).cloned().collect()
            });
            self.pins.describe(&pinned);
            self.pins.set(id, pinned.iter().map(|m| (m.id, m.covered())).collect());
            return self.pins_follow();
        };
        // The section shows all of them, the bar is content with the newest.
        let whole = self.pins_open();
        cx.spawn(async move |this, cx| {
            let mut raw = Vec::new();
            let mut from = 0;
            loop {
                let filter = Some(SearchMessagesFilter::Pinned);
                let found =
                    functions::search_chat_messages(id, None, String::new(), None, from, 0, PAGE, filter, client).await;
                let Ok(FoundChatMessages::FoundChatMessages(found)) = found else { return };
                from = found.next_from_message_id;
                let last = found.messages.is_empty() || from == 0;
                raw.extend(found.messages);
                if !whole || last {
                    break;
                }
                // Whoever has left does not wait for the other pages.
                let here = this.read_with(cx, |this, _| this.selected == Some(id) && this.pins_open());
                if !here.unwrap_or(false) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.selected != Some(id) || this.pins_open() != whole {
                    return;
                }
                if whole {
                    for message in raw.iter().rev() {
                        this.insert(message, cx);
                    }
                }
                let messages: Vec<Message> = raw
                    .iter()
                    .map(|m| crate::telegram::td::convert(m, &this.chats, &this.people))
                    .collect();
                this.pins.describe(&messages);
                let pictures: Vec<i32> = this.pins.media.values().map(|(media, _)| media.thumb).collect();
                this.want_files(&pictures, cx);
                let all: Vec<Mark> = messages.iter().flat_map(Message::marks).collect();
                this.want_marks(&all, cx);
                this.pins.set(id, messages.iter().map(|m| (m.id, m.covered())).collect());
                this.pins_follow();
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the pinned messages of the open chat are shown on their own.
    pub fn pins_open(&self) -> bool {
        self.thread.as_ref().is_some_and(|thread| thread.root == SECTION)
    }

    /// The section shows what is pinned now.
    fn pins_follow(&mut self) {
        let ids: Vec<i64> = self.pins.items.iter().map(|(id, _)| *id).collect();
        if self.pins_open()
            && let Some(thread) = &mut self.thread
        {
            (thread.count, thread.roots) = (ids.len() as i32, ids);
            self.refresh();
        }
    }

    /// Shows the pinned messages of the open chat on their own, beginning
    /// with the one in the bar: PinnedWidget.
    fn open_pins(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, at)) = self.selected.zip(self.pins.place().map(|place| place.id)) else { return };
        if self.record_first(window, cx, |this, window, cx| this.open_pins(window, cx)) {
            return;
        }
        let thread = Thread {
            chat,
            root: SECTION,
            roots: self.pins.items.iter().map(|(id, _)| *id).collect(),
            // The way back leads to the same chat and message.
            channel: chat,
            post: at,
            count: self.pins.items.len() as i32,
            complete: true,
            loading: false,
            topic: None,
            saved: false,
            direct: false,
            start: 0,
            end: i64::MAX,
        };
        self.section_forward();
        self.enter_thread(thread, window, cx);
        self.jump_to(at, cx);
    }

    fn may_unpin(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        chat.is_some_and(|chat| chat.kind == ChatKind::Private || chat.manages || chat.power.owner)
    }

    /// The words on the button below the section: refreshClearButtonText.
    pub fn pins_foot(&self) -> String {
        match self.may_unpin() {
            true => tn("lng_pinned_unpin_all", self.pins.items.len().max(1) as i64, &[]).to_uppercase(),
            false => t("lng_pinned_hide_all").to_uppercase(),
        }
    }

    /// Unpins all of them, or takes the bar away from who may not do that.
    pub fn pins_clear(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_unpin() {
            return self.ask(Dialog::Sure(Sure::UnpinAll { chat }), window, cx);
        }
        self.pins_hide(cx);
        self.go_back(window, cx);
    }

    /// The bar comes back with the next message that is pinned.
    fn pins_hide(&mut self, cx: &mut Context<Self>) {
        if let Some((newest, _)) = self.pins.items.first() {
            self.pins.closed.insert(self.pins.chat, *newest);
        }
        cx.notify();
    }

    /// The menu of a bar whose place for the list is taken by a button.
    pub fn pins_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.pins.menu?;
        let all = t("lng_settings_events_pinned");
        let all = menu_item("pins-all", "menu_pin", all, scale);
        let all = all.on_click(cx.listener(|this, _, window, cx| {
            this.pins.menu = None;
            this.open_pins(window, cx);
        }));
        Some(popup(at, vec![all], cx.listener(|this, _, _, cx| {
            this.pins.menu = None;
            cx.notify();
        })))
    }

    /// `more` tells the members of a group, or pins for the other person too.
    pub fn pin(&mut self, chat: i64, message: i64, more: bool, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let private = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Private);
            let own = private && !more && chat != self.me;
            let silent = private || !more;
            let request = functions::pin_chat_message(chat, message, silent, own, client);
            self.attempt(t("own_could_not_pin"), cx, request);
            return;
        }
        self.mark_pinned(chat, message, true, cx);
    }

    pub fn unpin(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::unpin_chat_message(chat, message, client);
            self.attempt(t("own_could_not_unpin"), cx, request);
            return;
        }
        self.mark_pinned(chat, message, false, cx);
    }

    /// A message was pinned or unpinned by anybody.
    pub fn mark_pinned(&mut self, chat: i64, id: i64, pinned: bool, cx: &mut Context<Self>) {
        if let Some(message) = self.message_mut(chat, id) {
            message.pinned = pinned;
        }
        if self.selected == Some(chat) {
            self.refresh();
            self.load_pins(cx);
            cx.notify();
        }
    }

    /// How many pinned messages the open chat is known to have.
    pub fn pinned(&self, message: i64) -> bool {
        self.pins.items.iter().any(|(id, _)| *id == message)
    }

    pub fn pin_count(&self, chat: i64) -> usize {
        if self.pins.chat == chat { self.pins.items.len() } else { 0 }
    }

    pub fn has_pins(&self) -> bool {
        let chat = self.selected.filter(|_| self.thread.is_none());
        chat.is_some_and(|chat| self.pins.shown(chat).is_some())
    }

    pub fn pinned_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.selected.filter(|_| self.thread.is_none())?;
        self.pins.shown(chat)?;
        let now = self.pins.place()?;
        // MessageBar::paint: the words come from below for a newer message and
        // from above for an older one, while the others leave the same way.
        let before = self.pins.before.as_ref();
        let before = before.map(|(start, was)| (anim::progress(*start, DURATION), was)).filter(|(t, _)| *t < 1.);
        let (scroll, active, _) = bar_state(now.index, now.count);
        let (mut scroll, mut active, mut progress, mut way) = (scroll, active, 1., 0.);
        if let Some((t, was)) = before {
            (progress, way) = (t, (now.index as f32 - was.index as f32).clamp(-1., 1.));
            if was.count == now.count {
                let from = bar_state(was.index, was.count);
                (scroll, active) = (from.0 + (scroll - from.0) * t, from.1 + (active - from.1) * t);
            }
        }
        let came = |el: Div| el.top(px(SHIFT * way * (1. - progress))).opacity(progress);
        let left = |el: Div| el.top(px(-SHIFT * way * progress)).opacity(1. - progress);
        let line = || div().h(px(18.)).truncate();
        let words = |place: &Place| {
            let own = self.own_marks(self.pins.custom.get(&place.id).map_or(&[], Vec::as_slice));
            line().text_color(c("historyComposeAreaFg")).child(veiled_text(&place.text, own))
        };
        let was = before.map(|(_, was)| was);
        let (title, old) = (now.title(), was.map(Place::title));
        let start = old.as_ref().map_or(0, |old| same_start(&title, old));
        let two = |new: Div, old: Option<Div>| {
            div()
                .flex_1()
                .min_w_0()
                .relative()
                .child(came(new.relative()))
                .children(old.map(|old| left(old.absolute().left_0().w_full())))
        };
        let title_line = div()
            .flex()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowActiveTextFg"))
            .child(line().flex_none().child(title[..start].to_string()))
            .child(two(
                line().child(title[start..].to_string()),
                old.map(|old| line().child(old[start..].to_string())),
            ));
        let text_line = two(words(&now), was.map(words));
        // The picture goes the same way as the words. It takes its place, or
        // leaves it, as long as only one of the two messages has one.
        let picture = |place: &Place| {
            let (media, hidden) = self.pins.media.get(&place.id)?;
            thumb::square(media, *hidden, &self.files, PICTURE)
        };
        let (new, old_picture) = (picture(&now), was.map(picture));
        let part = match (new.is_some(), old_picture.as_ref().map(Option::is_some)) {
            (true, Some(false)) => progress,
            (false, Some(true)) => 1. - progress,
            (some, _) => f32::from(some),
        };
        let pictures = (part > 0.).then(|| {
            let grown = |el: Div| div().absolute().left_0().w_full().h_full().child(el.size_full());
            div()
                .flex_none()
                .relative()
                .size(px(PICTURE * part))
                .mr(px(SHIFT * part))
                .children(new.map(|el| came(grown(el))))
                .children(old_picture.flatten().map(|el| left(grown(el))))
        });
        let moves = before.is_some();
        Some(
            div()
                .flex_none()
                .h(px(HEIGHT))
                .flex()
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("pinned")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pl(px(17.))
                        .flex()
                        .items_center()
                        .gap(px(10.)) // msgReplyBarSkip
                        .cursor_pointer()
                        .child(left_bar(now.count, scroll, active).flex_none().w(px(BAR.0)).h_full())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .children(pictures)
                                .child(div().flex_1().min_w_0().child(title_line).child(text_line)),
                        )
                        .child(canvas(
                            |_, _, _| (),
                            move |_, _, window, _| {
                                if moves {
                                    window.request_animation_frame();
                                }
                            },
                        ).absolute())
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(id) = this.pins.step() {
                                this.jump_to(id, cx);
                                cx.notify();
                            }
                        })),
                )
                .child(self.pins_button(chat, &now, scale, cx))
                .when(self.pins.buttons.contains_key(&now.id), |el| {
                    el.on_mouse_down(MouseButton::Right, cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                        this.pins.menu = Some(event.position);
                        cx.notify();
                    }))
                }),
        )
    }

    /// At the right end of the bar: the button of a bot, the way to all of
    /// them, or for the only one the cross. refreshPinnedBarButton
    fn pins_button(&self, chat: i64, now: &Place, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = now.id;
        if let Some(button) = self.pins.buttons.get(&id) {
            let press = button.press.clone();
            return div()
                .id("pinned-bot")
                .relative()
                .flex_none()
                .self_center()
                .h(px(30.)) // historyPinnedBotButton
                .max_w(px(120.)) // historyPinnedBotButtonMaxWidth
                .ml(px(2.))
                .mr(px(10.))
                .px(px(17.))
                .rounded(px(15.))
                .overflow_hidden()
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(c("activeButtonBg"))
                .hover(|s| s.bg(c("activeButtonBgOver")))
                .text_color(c("activeButtonFg"))
                .font_weight(FontWeight::SEMIBOLD)
                .child(anim::ripple_of("ripple", anim::Shape::Rounded(15.), "activeButtonBgRipple"))
                .child(div().min_w_0().truncate().child(emoji::text(&button.text)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.press_button(chat, id, press.clone(), window, cx)
                }));
        }
        let many = now.count > 1;
        div()
            .id("close-pinned")
            .flex_none()
            .w(px(49.)) // historyReplyCancel
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(if many { "pinned_show_all" } else { "box_button_close" }, c("historyReplyCancelFg"), scale))
            .on_click(cx.listener(move |this, _, window, cx| match (many, this.may_unpin()) {
                (true, _) => this.open_pins(window, cx),
                (false, true) => this.ask(Dialog::Unpin { chat, message: id }, window, cx),
                (false, false) => this.pins_hide(cx),
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_parts_of_the_bar_are_seen() {
        assert_eq!(bar_state(0, 1), (0., 0., 36.));
        assert_eq!(bar_state(3, 4), (0., 28.5, 7.5));
        // Of more the one that is shown stands in the middle, but not at the ends.
        assert_eq!(bar_state(1, 10), (0., 9.5, 7.5));
        assert_eq!(bar_state(5, 10), (47.5 - 14.25, 47.5, 7.5));
        assert_eq!([bar_state(8, 10).0, bar_state(9, 10).0], [57., 57.]);
        // Only the number of the title moves.
        assert_eq!([same_start("Pin #1", "Pin #2"), same_start("Pin", "Pin #2")], [5, 3]);
        assert_eq!(same_start("Pinned message", "Previous message"), 0);
    }

    #[test]
    fn only_a_single_button_comes_into_the_bar() {
        use crate::telegram::model::{ButtonLook, Press};
        let button = |text: &str| Button { text: text.into(), look: ButtonLook::Usual, press: Press::Copy(text.into()) };
        let with = |buttons| only_button(&Message { buttons, ..Message::default() }).map(|button| button.text);
        assert_eq!(with(vec![vec![button("Играть")]]).as_deref(), Some("Играть"));
        assert_eq!(with(vec![vec![button("Да"), button("Нет")]]), None);
        assert_eq!(with(vec![vec![button("Да")], vec![button("Нет")]]), None);
        assert_eq!(with(vec![vec![button("")]]), None);
        assert_eq!(with(Vec::new()), None);
    }

    #[test]
    fn clicks_go_through_the_pinned() {
        let mut pins = Pins::default();
        assert_eq!(pins.step(), None);
        let items: Vec<_> = [30, 20, 10].map(|id| (id, id.to_string())).to_vec();
        pins.set(1, items.clone());
        assert_eq!([pins.step(), pins.step()], [Some(30), Some(20)]);
        // The bar goes from the one in the middle to the oldest.
        assert_eq!(pins.before.as_ref().map(|(_, was)| (was.id, was.index)), Some((20, 1)));
        assert_eq!(pins.shown(1).unwrap().0, 10);
        assert!(pins.shown(2).is_none());
        // The oldest one was unpinned.
        pins.set(1, items[..2].to_vec());
        assert_eq!(pins.step(), Some(20));
        assert_eq!(pins.step(), Some(30));
        // A closed bar comes back with a newly pinned message.
        pins.closed.insert(1, 30);
        assert!(pins.shown(1).is_none());
        pins.set(1, vec![(40, String::new())]);
        assert_eq!(pins.shown(1).unwrap().0, 40);
    }
}
