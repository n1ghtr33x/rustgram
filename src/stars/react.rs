//! The reaction that costs stars: how many, under whose name, who has given
//! the most, and the few seconds in which it can be taken back.
//! payments_reaction_process.cpp, paid_reaction_box.cpp,
//! history_view_paid_reaction_toast.cpp

use super::{
    STAR, sender_id,
    sheet::{Bill, Page, WIDE, centered, terms, title},
    topup::Why,
};
use crate::{
    kit::{
        anim,
        boxes::checkbox,
        emoji,
        lang::{say, t, tf, tn},
        radial,
        theme::c,
    },
    messages::reactions::{Burst, pixels},
    settings::window::slider,
    telegram::model::{Reaction, ReactionKind},
    ui::{Rustgram, avatar, key_stop},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{self, MessageSender, OptionValue, PaidReactionType},
    functions, types,
};

/// kDefaultPerReaction and kMaxPerReactionFallback
const USUAL: i64 = 50;
const MOST: i64 = 10_000;
/// kPaidAccumulatePeriod: for so long it can be taken back
const UNDO: Duration = Duration::from_millis(5500);
/// The parts that the line of the slider is counted in
const PARTS: i64 = 1200;

/// Somebody who has given stars to a message
#[derive(Clone, Debug, PartialEq)]
pub struct Giver {
    /// Zero for somebody who does not show the name
    pub id: i64,
    pub count: i64,
    pub mine: bool,
}

#[derive(Clone)]
pub struct React {
    pub chat: i64,
    pub message: i64,
    count: i64,
    most: i64,
    givers: Vec<Giver>,
    kind: PaidReactionType,
    /// The user has chosen the name in this box.
    chosen: bool,
    /// The channels under whose names it can be given besides the own one
    others: Vec<i64>,
}

impl React {
    pub fn count(&self) -> i64 {
        self.count
    }
}

/// Stars that a message has got but that can still be taken back
#[derive(Clone, Copy)]
struct Sent {
    count: i64,
    until: Instant,
    hidden: bool,
}

thread_local! {
    /// TDLib keeps them for a message, not for the window they were given in.
    /// The key is the client of the account, the chat and the message.
    static SENT: RefCell<HashMap<(i32, i64, i64), Sent>> = RefCell::default();
}

/// Adds stars to what waits. All of it has the time of the last ones.
fn put_off(key: (i32, i64, i64), count: i64, hidden: bool, until: Instant) {
    SENT.with_borrow_mut(|all| {
        let had = all.get(&key).map_or(0, |sent| sent.count);
        all.insert(key, Sent { count: had.saturating_add(count), until, hidden });
    });
}

/// Takes what waits, unless more was given after `until` was set
fn take_due(key: (i32, i64, i64), until: Instant) -> Option<Sent> {
    SENT.with_borrow_mut(|all| if all.get(&key)?.until == until { all.remove(&key) } else { None })
}

/// StarSelectDiscreterForMax: small counts have more room on the line. Pairs
/// of a place and a count, both of them whole numbers.
fn knots(most: i64) -> Vec<(i64, i64)> {
    let middle: &[(i64, i64)] = match most {
        ..=40 => &[],
        41..=300 => &[(300, 10)],
        301..=600 => &[(150, 10), (600, 100)],
        601..=1900 => &[(150, 10), (400, 100)],
        1901..=10_000 => &[(150, 10), (400, 100), (800, 1000)],
        _ => &[(120, 10), (200, 100), (400, 1000)],
    };
    [&[(0, 1)], middle, &[(PARTS, most.max(1))]].concat()
}

/// The count at a place of the line
fn count_at(place: i64, most: i64) -> i64 {
    let (place, knots) = (place.clamp(0, PARTS), knots(most));
    let at = knots.windows(2).find(|pair| place <= pair[1].0).map_or(most, |pair| {
        let [(from, low), (to, high)] = [pair[0], pair[1]];
        let (room, way) = (to - from, (place - from) * (high - low));
        low + (way + room / 2) / room
    });
    at.clamp(1, most.max(1))
}

/// The place of a count: the other way round
fn place_of(count: i64, most: i64) -> i64 {
    let (count, knots) = (count.clamp(1, most.max(1)), knots(most));
    knots.windows(2).find(|pair| count <= pair[1].1).map_or(PARTS, |pair| {
        let [(from, low), (to, high)] = [pair[0], pair[1]];
        from + (count - low) * (to - from) / (high - low).max(1)
    })
}

/// FillTopReactors: the three who have given the most, with what is about to
/// be given
fn top(givers: &[Giver], me: i64, more: i64) -> Vec<Giver> {
    let had = givers.iter().find(|giver| giver.mine).map_or(0, |giver| giver.count);
    let mut all: Vec<_> = givers.iter().filter(|giver| !giver.mine).cloned().collect();
    all.push(Giver { id: me, count: had.saturating_add(more), mine: true });
    all.sort_by_key(|giver| std::cmp::Reverse(giver.count));
    all.truncate(3);
    all
}

/// A star of Telegram as a picture
pub fn big_star(sign: &str, side: f32) -> AnyElement {
    let index = emoji::isolated(sign).and_then(|found| found.first().copied());
    match index {
        Some(index) => emoji::picture(index, side, pixels()).into_any_element(),
        None => div().size(px(side)).into_any_element(),
    }
}

/// FormatCount of the bubble and the top: `1 250`
fn written(count: i64) -> String {
    super::amount::grouped(count.unsigned_abs().into())
}

impl Rustgram {
    /// Asks how many stars a message gets. Nothing is given before the button
    /// with the sum is pressed.
    pub fn star_ask_react(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let kind = self.stars.shown_as.clone().unwrap_or(PaidReactionType::Regular);
        let react = React { chat, message, count: USUAL, most: MOST, givers: Vec::new(), kind, chosen: false, others: Vec::new() };
        let serial = self.star_open(Page::React(react), window, cx);
        self.star_reread(cx);
        let Some(client) = self.client() else {
            if let Some(react) = self.star_reacting(serial) {
                (react.givers, react.others) = super::demo::givers();
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let most = functions::get_option("paid_reaction_star_count_max".into(), client).await;
            let found = functions::get_message(chat, message, client).await;
            let others = functions::get_chat_available_paid_message_reaction_senders(chat, client).await;
            let _ = this.update(cx, |this, cx| {
                let me = this.me;
                let Some(react) = this.star_reacting(serial) else { return };
                if let Ok(OptionValue::Integer(most)) = most {
                    react.most = most.value.max(2);
                    react.count = react.count.min(react.most);
                }
                if let Ok(enums::Message::Message(found)) = found {
                    let info = found.interaction_info.and_then(|info| info.reactions);
                    react.givers = info.into_iter().flat_map(|info| info.paid_reactors).map(giver).collect();
                    // What was chosen meanwhile stays.
                    if let Some(own) = react.givers.iter().find(|giver| giver.mine && !react.chosen) {
                        react.kind = match own.id {
                            0 => PaidReactionType::Anonymous,
                            id if id == me => PaidReactionType::Regular,
                            id => PaidReactionType::Chat(types::PaidReactionTypeChat { chat_id: id }),
                        };
                    }
                }
                if let Ok(enums::MessageSenders::MessageSenders(found)) = others {
                    let ids = found.senders.iter().filter(|sender| matches!(sender, MessageSender::Chat(_)));
                    react.others = ids.map(sender_id).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The same for places that do not know their window
    pub fn star_ask_react_later(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        self.star_with_window(cx, move |this, window, cx| this.star_ask_react(chat, message, window, cx));
    }

    fn star_reacting(&mut self, serial: u64) -> Option<&mut React> {
        match &mut self.star_bill(serial)?.page {
            Page::React(react) => Some(react),
            _ => None,
        }
    }

    /// Under which name it is given. What was given before changes at once.
    fn star_show_as(&mut self, serial: u64, kind: PaidReactionType, cx: &mut Context<Self>) {
        let Some(react) = self.star_reacting(serial) else { return };
        let before = std::mem::replace(&mut react.kind, kind.clone());
        react.chosen = true;
        let (chat, message) = (react.chat, react.message);
        let given = react.givers.iter().any(|giver| giver.mine);
        self.stars.shown_as = Some(kind.clone());
        cx.notify();
        let Some(client) = self.client().filter(|_| given && before != kind) else { return };
        cx.spawn(async move |this, cx| {
            let Err(error) = functions::set_paid_message_reaction_type(chat, message, kind, client).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(react) = this.star_reacting(serial) {
                    react.kind = before;
                }
                this.star_tell(serial, say("own_it_did_not_work", &[("message", &error.message)]), cx);
            });
        })
        .detach();
    }

    /// The button with the sum: the stars go to the message, and for a few
    /// seconds they can be taken back.
    pub fn star_react(&mut self, serial: u64, react: React, window: &mut Window, cx: &mut Context<Self>) {
        let React { chat, message, count, kind, .. } = react;
        if self.stars.lacks(count) > 0 {
            return self.star_top_up(count, Why::Reaction(self.chat_name(chat)), window, cx);
        }
        let hidden = kind == PaidReactionType::Anonymous;
        let Some(client) = self.client() else {
            self.star_close(serial, window, cx);
            self.star_demo_reacted(chat, message, count);
            return self.star_pend((chat, message), count, hidden, cx);
        };
        // PLACE OF PAYMENT: TDLib only keeps it until `star_commit`
        let request = functions::add_pending_paid_message_reaction(chat, message, count, Some(kind), client);
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(()) => {
                this.star_close(serial, window, cx);
                this.star_pend((chat, message), count, hidden, cx);
            }
            Err(error) => this.star_wrong(serial, &error, window, cx),
        });
    }

    fn star_pend(&mut self, key: (i64, i64), count: i64, hidden: bool, cx: &mut Context<Self>) {
        let (chat, message) = key;
        let (until, client) = (Instant::now() + UNDO, self.client());
        let key = (client.unwrap_or(0), chat, message);
        put_off(key, count, hidden, until);
        self.burst = Some(Burst::new(chat, message, ReactionKind::Paid, None));
        cx.notify();
        // The window may be closed before the time is over. The stars go all the
        // same: TDLib would keep them and add them to the next reaction.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO).await;
            if take_due(key, until).is_none() {
                return;
            }
            let _ = this.update(cx, |_, cx| cx.notify());
            let Some(client) = client else { return };
            // PLACE OF PAYMENT: a paid reaction, after the time to take it back
            let sent = functions::commit_pending_paid_message_reactions(chat, message, client).await;
            let Err(error) = sent else { return };
            let _ = this.update(cx, |this, cx| {
                this.star_reread(cx);
                let text = match super::sheet::verdict(&error, true) {
                    super::sheet::Verdict::Refused(text) => text,
                    super::sheet::Verdict::Unknown => t("own_star_unknown").into(),
                    _ => say("own_it_did_not_work", &[("message", &error.message)]),
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    /// Takes back what the toast is about.
    fn star_undo(&mut self, key: (i64, i64), cx: &mut Context<Self>) {
        cx.notify();
        let (chat, message) = key;
        let taken = SENT.with_borrow_mut(|all| all.remove(&(self.client().unwrap_or(0), chat, message)));
        let Some(sent) = taken else { return };
        let Some(client) = self.client() else { return self.star_demo_reacted(chat, message, -sent.count) };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::remove_pending_paid_message_reactions(chat, message, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.star_reread(cx);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                });
            }
        })
        .detach();
    }

    /// The made-up chats change at once.
    fn star_demo_reacted(&mut self, chat: i64, message: i64, count: i64) {
        self.stars.own = Some(self.stars.balance() - super::Amount::whole(count));
        if let Some(message) = self.message_mut(chat, message) {
            let count = count as i32;
            match message.reactions.iter_mut().find(|reaction| reaction.kind == ReactionKind::Paid) {
                Some(reaction) => {
                    reaction.count += count;
                    reaction.chosen = count > 0;
                }
                None => message.reactions.insert(0, Reaction { kind: ReactionKind::Paid, count, chosen: true }),
            }
            message.reactions.retain(|reaction| reaction.count > 0);
        }
        self.refresh();
    }

    /// PaidReactionToast: what was given last, and the way back
    pub fn star_undo_toast(&self, cx: &mut Context<Self>) -> Option<Div> {
        let own = self.client().unwrap_or(0);
        let (key, sent) = SENT.with_borrow(|all| {
            let own = all.iter().filter(|((client, ..), _)| *client == own);
            own.max_by_key(|(_, sent)| sent.until).map(|((_, chat, message), sent)| ((*chat, *message), *sent))
        })?;
        let left = sent.until.saturating_duration_since(Instant::now());
        let name = if sent.hidden { "lng_paid_react_toast_anonymous" } else { "lng_paid_react_toast" };
        let ring = radial::radial("star-undo-ring", left.as_secs_f32() / UNDO.as_secs_f32(), c("toastFg"));
        let ring = div()
            .relative()
            .flex_none()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .child(ring.absolute().inset_0())
            .child(div().text_size(px(12.)).child(left.as_secs().to_string()));
        let undo = div()
            .id("star-undo")
            .flex_none()
            .px(px(10.))
            .h(px(30.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("mediaviewTextLinkFg"))
            .hover(|s| s.bg(c("toastFg").opacity(0.1)))
            .child(t("lng_paid_react_undo"))
            .child(ring)
            .on_click(cx.listener(move |this, _, _, cx| this.star_undo(key, cx)));
        let words = div()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tn(name, sent.count, &[])))
            .child(emoji::rich(&tn("lng_paid_react_toast_text", sent.count, &[])));
        let toast = div()
            .occlude()
            .max_w(px(400.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(8.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(c("toastBg"))
            .text_color(c("toastFg"))
            .child(big_star(STAR, 26.))
            .child(words)
            .child(undo)
            .child(anim::awake().absolute().size(px(1.)));
        Some(div().absolute().left_0().right_0().bottom(px(74.)).flex().justify_center().child(toast))
    }

    /// The user is called by the own name here, and not «Saved Messages».
    fn star_giver_name(&self, id: i64) -> String {
        let me = self.people.get(&id).filter(|_| id == self.me);
        me.map_or_else(|| self.chat_name(id), |person| person.name.clone())
    }

    /// PaidReactionsBox
    pub fn react_box(&self, bill: &Bill, react: &React, cx: &mut Context<Self>) -> Div {
        let (serial, count, most) = (bill.serial, react.count, react.most);
        let had = react.givers.iter().find(|giver| giver.mine).map_or(0, |giver| giver.count);
        let name = self.chat_name(react.chat);
        let words = match had {
            0 => tf("lng_paid_react_about", &[("channel", &format!("**{name}**"))]),
            had => tn("lng_paid_react_already", had, &[]),
        };
        let hidden = react.kind == PaidReactionType::Anonymous;
        let as_who = match &react.kind {
            PaidReactionType::Regular => self.me,
            PaidReactionType::Anonymous => 0,
            PaidReactionType::Chat(chat) => chat.chat_id,
        };
        let givers = top(&react.givers, as_who, count);
        let people = givers.iter().map(|giver| {
            let name = match giver.id {
                0 => t("lng_paid_react_anonymous").to_string(),
                id => self.star_giver_name(id),
            };
            let face = match giver.id {
                0 => avatar(0, t("lng_hidden_author_messages"), None, 42.),
                id => avatar(id, &name, self.star_photo(id).as_ref(), 42.),
            };
            let sum = div()
                .mt(px(-8.))
                .px(px(6.))
                .rounded_full()
                .border_2()
                .border_color(c("boxBg"))
                .bg(c("creditsBg3"))
                .text_color(c("premiumButtonFg"))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(emoji::text(&format!("{STAR} {}", written(giver.count))));
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .child(face)
                .child(sum)
                .child(div().mt(px(2.)).max_w_full().truncate().text_size(px(12.)).child(emoji::text(&name)))
        });
        let line = |side: &str| div().flex_1().h(px(1.)).bg(c(side));
        let heading = div()
            .mt(px(18.))
            .px(px(22.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(line("creditsBg3"))
            .child(
                div()
                    .px(px(12.))
                    .rounded_full()
                    .bg(c("creditsBg3"))
                    .text_color(c("premiumButtonFg"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("lng_paid_react_top_title")),
            )
            .child(line("creditsBg3"));
        // Which of the own names it is given under
        let choices = [self.me].into_iter().chain(react.others.iter().copied());
        let choices = choices.enumerate().map(|(at, id)| {
            let on = as_who == id;
            let name = self.star_giver_name(id);
            let ring = if on { "creditsBg3" } else { "boxBg" };
            let face = avatar(id, &name, self.star_photo(id).as_ref(), 32.);
            let kind = match id == self.me {
                true => PaidReactionType::Regular,
                false => PaidReactionType::Chat(types::PaidReactionTypeChat { chat_id: id }),
            };
            let face = div().id(("star-as", at)).p(px(2.)).rounded_full().border_2().border_color(c(ring)).child(face);
            key_stop(face.cursor_pointer(), "windowBgOver")
                .on_click(cx.listener(move |this, _, _, cx| this.star_show_as(serial, kind.clone(), cx)))
        });
        let choices: Vec<_> = choices.collect();
        let price = format!("{STAR} {}", written(count));
        let shown = checkbox("star-shown", t("lng_paid_react_show_in_top").into(), !hidden, pixels());
        self.star_sheet(bill, cx)
            .child(self.star_line(serial, count, most, cx))
            .child(title(t("lng_paid_react_title")))
            .child(centered(emoji::rich(&words)))
            .child(heading)
            .child(div().mt(px(14.)).px(px(16.)).flex().children(people))
            .when(choices.len() > 1 && !hidden, |el| {
                el.child(div().mt(px(12.)).flex().justify_center().gap(px(4.)).children(choices))
            })
            .child(div().flex().justify_center().child(shown.on_click(cx.listener(move |this, _, _, cx| {
                let kind = if hidden { PaidReactionType::Regular } else { PaidReactionType::Anonymous };
                this.star_show_as(serial, kind, cx)
            }))))
            .child(self.star_button(bill, tf("lng_paid_react_send", &[("price", &price)]), cx))
            .child(terms("star-terms", "lng_paid_react_agree", "lng_paid_react_agree_link", cx))
    }

    /// The bubble with the count over the line that is pulled
    fn star_line(&self, serial: u64, count: i64, most: i64, cx: &mut Context<Self>) -> Div {
        // starSelectSlider: 16 high, with a round handle at its end
        const SIDES: f32 = 32.;
        const HANDLE: f32 = 15.;
        let room = WIDE - 2. * SIDES;
        let part = place_of(count, most) as f32 / PARTS as f32;
        let middle = HANDLE / 2. + part * (room - HANDLE);
        // The bubble does not leave the box.
        let bubble = 112.;
        let left = (SIDES + middle - bubble / 2.).clamp(12., WIDE - bubble - 12.);
        let color = |name: &str, at: f32| linear_color_stop(c(name), at);
        let gradient = || linear_gradient(90., color("creditsBg3", 0.), color("creditsBg2", 1.));
        let change = cx.listener(move |this, (part, _): &(f32, bool), _, cx| {
            let place = (part * PARTS as f32) as i64;
            if let Some(bill) = this.star_bill(serial).filter(|bill| bill.busy.is_none())
                && let Page::React(react) = &mut bill.page
            {
                react.count = count_at(place, react.most);
                cx.notify();
            }
        });
        div()
            .relative()
            .h(px(150.))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(58.))
                    .w(px(bubble))
                    .h(px(42.))
                    .rounded_full()
                    .bg(gradient())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c("premiumButtonFg"))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&format!("{STAR} {}", written(count)))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(SIDES))
                    .top(px(118.))
                    .w(px(room))
                    .h(px(16.))
                    .rounded_full()
                    .bg(c("creditsBg3").opacity(0.25))
                    .child(div().h_full().w(px((middle + HANDLE / 2.).max(16.))).rounded_full().bg(gradient())),
            )
            .child(
                div()
                    .absolute()
                    .left(px(SIDES + middle - 11.))
                    .top(px(115.))
                    .size(px(22.))
                    .rounded_full()
                    .bg(c("premiumButtonFg"))
                    .border_2()
                    .border_color(c("creditsBg3")),
            )
            // It hears the mouse; what is seen is drawn above.
            .child(
                div()
                    .absolute()
                    .left(px(SIDES))
                    .top(px(114.))
                    .w(px(room))
                    .flex()
                    .opacity(0.)
                    .child(slider("star-count", part, change)),
            )
    }
}

fn giver(found: types::PaidReactor) -> Giver {
    let id = found.sender_id.as_ref().filter(|_| !found.is_anonymous).map_or(0, sender_id);
    Giver { id, count: found.star_count, mine: found.is_me }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_goes_once_and_as_a_whole() {
        let (key, first) = ((1, 2, 3), Instant::now());
        let second = first + Duration::from_secs(3);
        put_off(key, 50, false, first);
        put_off(key, 100, true, second);
        // The time of the first stars is over, but more were given since.
        assert!(take_due(key, first).is_none());
        assert!(take_due((2, 2, 3), second).is_none());
        assert!(take_due(key, second).is_some_and(|sent| sent.count == 150 && sent.hidden));
        assert!(take_due(key, second).is_none());
    }

    #[test]
    fn the_line_gives_whole_counts_from_one_to_the_most() {
        for most in [2, 40, 250, 500, 1500, 10_000, 100_000] {
            assert_eq!((count_at(0, most), count_at(PARTS, most)), (1, most));
            let mut last = 0;
            for place in 0..=PARTS {
                let count = count_at(place, most);
                assert!(count >= last && (1..=most).contains(&count), "{most} {place}");
                last = count;
            }
            // A count that was set is where its place says, as near as the line can.
            for count in [1, 10.min(most), most] {
                assert_eq!(count_at(place_of(count, most), most), count, "{most} {count}");
            }
        }
        assert_eq!((count_at(150, 10_000), count_at(400, 10_000), count_at(800, 10_000)), (10, 100, 1000));
    }

    #[test]
    fn the_top_has_three_with_the_stars_that_are_about_to_go() {
        let of = |id, count, mine| Giver { id, count, mine };
        let givers = [of(5, 300, false), of(1, 40, true), of(0, 90, false), of(7, 60, false)];
        let ids = |more| top(&givers, 1, more).into_iter().map(|giver| (giver.id, giver.count)).collect::<Vec<_>>();
        assert_eq!(ids(10), [(5, 300), (0, 90), (7, 60)]);
        assert_eq!(ids(50), [(5, 300), (0, 90), (1, 90)]);
        assert_eq!(ids(1000), [(1, 1040), (5, 300), (0, 90)]);
    }
}
