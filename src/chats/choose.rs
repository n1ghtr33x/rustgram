//! Several chats chosen in the list and what is done with all of them at
//! once: dialogs_selection.cpp.

use crate::{
    app::keys::Keys,
    chats::{
        chat_menu::SERVICE,
        list::Menu,
        moving::{roll, within},
        secret::Ask,
    },
    kit::{
        anim,
        boxes::{self, Dialog},
        emoji,
        icons::icon,
        lang::{t, tf, tn},
        theme::c,
    },
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind},
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Modifiers, MouseDownEvent, Pixels, Point, SharedString, Stateful, Window,
    div, point, prelude::*, px,
};
use std::{cell::RefCell, collections::BTreeSet, time::Instant};
use tdlib_rs::{enums::OptionValue, functions};

/// How many names a question tells before it only counts the rest
const NAMES: usize = 20;

/// What the buttons of the bar do. The value is what the chats become.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Read(bool),
    Mute(bool),
    Archive(bool),
    Pin(bool),
}

impl Act {
    /// The name of the button, its picture and its words
    fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Act::Read(true) => ("choice-read", "menu_read", t("lng_context_mark_read")),
            Act::Read(false) => ("choice-read", "menu_unread", t("lng_context_mark_unread")),
            Act::Mute(true) => ("choice-mute", "menu_mute", t("lng_mute_menu_mute")),
            Act::Mute(false) => ("choice-mute", "menu_unmute", t("lng_mute_menu_unmute")),
            Act::Archive(true) => ("choice-archive", "menu_archive", t("lng_archived_add")),
            Act::Archive(false) => ("choice-archive", "menu_unarchive", t("lng_archived_remove")),
            Act::Pin(true) => ("choice-pin", "menu_pin", t("lng_context_pin_to_top")),
            Act::Pin(false) => ("choice-pin", "menu_unpin", t("lng_context_unpin_from_top")),
        }
    }
}

/// What the user is asked about first
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Several {
    Clear,
    Block,
    Delete,
}

/// A drag over the rows that chooses them or, without `on`, gives them back
struct Sweep {
    on: bool,
    ids: BTreeSet<i64>,
    /// Where the pointer is in the window
    y: f32,
    rolled: Instant,
}

#[derive(Default)]
pub struct Choice {
    ids: BTreeSet<i64>,
    /// Where a click with Shift begins
    anchor: Option<i64>,
    /// The chosen chats are being dragged from this row, or may be.
    press: Option<i64>,
    sweep: Option<Sweep>,
    /// What the bar says, also while it leaves
    shown: RefCell<(usize, Vec<Act>)>,
    /// The chats that the open question is about: they stay the same
    /// whatever happens to the list meanwhile.
    asked: Vec<i64>,
}

impl Choice {
    pub fn sweeps(&self) -> bool {
        self.sweep.is_some()
    }

    pub fn holds(&self, id: i64) -> bool {
        match self.sweep.as_ref().filter(|sweep| sweep.ids.contains(&id)) {
            Some(sweep) => sweep.on,
            None => self.ids.contains(&id),
        }
    }

    /// Selection::toggle. `rows` are those that can be chosen, from the top.
    fn toggle(&mut self, id: i64, shift: bool, rows: &[i64]) {
        let place = |id| rows.iter().position(|other| *other == id);
        let from = self.anchor.filter(|from| shift && *from != id).and_then(place);
        if let (Some(from), Some(to)) = (from, place(id)) {
            self.ids.extend(&rows[from.min(to)..=from.max(to)]);
        } else {
            let on = self.ids.insert(id);
            if !on {
                self.ids.remove(&id);
            }
            self.anchor = on.then_some(id);
        }
    }
}

/// Whether a chat can be chosen: Selection::CanSelect
fn may_choose(chat: &Chat) -> bool {
    chat.promo.is_none()
}

/// Selection::actions: what the bar offers for these chats of a folder, and
/// which of them each action changes. They come from the top of the list.
fn acts(chats: &[&Chat], me: i64, folder: i32) -> Vec<(Act, Vec<i64>)> {
    let all = |may: &dyn Fn(&Chat) -> bool| !chats.is_empty() && chats.iter().all(|chat| may(chat));
    let those = |change: &dyn Fn(&Chat) -> bool| -> Vec<i64> {
        chats.iter().filter(|chat| change(chat)).map(|chat| chat.id).collect()
    };
    let mut acts = Vec::new();
    // A group with topics has no mark of its own.
    let read = chats.iter().any(|chat| chat.is_unread());
    if all(&|chat| read || !chat.forum) {
        acts.push((Act::Read(read), those(&|chat| chat.is_unread() == read)));
    }
    if all(&|chat| chat.id != me && !chat.forum) {
        let mute = chats.iter().any(|chat| !chat.muted);
        acts.push((Act::Mute(mute), those(&|chat| chat.muted != mute)));
    }
    let archived = |chat: &Chat| chat.lists.contains_key(&ARCHIVE);
    if all(&|chat| archived(chat) || chat.lists.contains_key(&ALL) && chat.id != me && chat.id != SERVICE) {
        let archive = chats.iter().any(|chat| !archived(chat));
        acts.push((Act::Archive(archive), those(&|chat| archived(chat) != archive)));
    }
    if all(&|chat| chat.lists.contains_key(&folder)) {
        let pinned = |chat: &Chat| chat.lists.get(&folder).is_some_and(|(_, pinned)| *pinned);
        let pin = chats.iter().any(|chat| !pinned(chat));
        let mut change = those(&|chat| pinned(chat) != pin);
        // Each one goes above those before it, so the last of them is first.
        change.reverse();
        acts.push((Act::Pin(pin), change));
    }
    acts
}

/// Selection::allowed: whether this can be done with each of the chats
fn allowed(several: Several, chats: &[&Chat], me: i64) -> bool {
    let single = chats.len() == 1;
    let may = |chat: &&Chat| {
        let (own, private) = (chat.id == me, chat.kind == ChatKind::Private);
        match several {
            Several::Block => private && !own && chat.peer != me && chat.id != SERVICE,
            // Telegram tells of public groups that they cannot be cleared.
            Several::Clear => chat.kind != ChatKind::Channel && !chat.forum && chat.erase.0 && (single || !own),
            Several::Delete => {
                let goes = if private { chat.erase.0 || chat.erase.1 } else { chat.joined || chat.erase.0 };
                goes && (single || !own && !chat.power.owner)
            }
        }
    };
    !chats.is_empty() && chats.iter().all(may)
}

impl Rustgram {
    pub fn choosing(&self) -> bool {
        !self.chat_list.choice.ids.is_empty() || self.chat_list.choice.sweep.is_some()
    }

    /// The chosen chats, from the top of the list
    pub fn choice_chats(&self) -> Vec<&Chat> {
        let ids = &self.chat_list.choice.ids;
        self.chats_in(self.folder, "").into_iter().filter(|chat| ids.contains(&chat.id)).collect()
    }

    /// Whether the menu of a chat offers to choose it: it is in the list.
    pub fn may_choose_here(&self, id: i64, cx: &Context<Self>) -> bool {
        let plain = self.forums.open.is_none() && !self.searching(cx) && self.recent_chats().is_empty();
        plain && self.chat(id).is_some_and(|chat| may_choose(chat) && chat.lists.contains_key(&self.folder))
    }

    /// Chooses a chat of the open folder or gives it back.
    pub fn choose_chat(&mut self, id: i64, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.chats_in(self.folder, "").into_iter().filter(|chat| may_choose(chat));
        let rows: Vec<i64> = rows.map(|chat| chat.id).collect();
        if !rows.contains(&id) {
            return;
        }
        if !self.choosing() {
            // The space bar and Esc are for the list now.
            window.focus(&self.root_focus, cx);
        }
        self.chat_list.archive_menu = None;
        self.chat_list.choice.toggle(id, shift, &rows);
        cx.notify();
    }

    /// Whether there was a choice to give up.
    pub fn choice_clear(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.choosing();
        let choice = &mut self.chat_list.choice;
        choice.ids.clear();
        (choice.anchor, choice.press, choice.sweep) = (None, None, None);
        if some {
            cx.notify();
        }
        some
    }

    /// The space bar chooses the chat that the arrows are at, and with Shift
    /// it begins to: toggleChatByKey. Without such a row it is the first one.
    pub fn choice_key(&mut self, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let cursor = cx.global::<Keys>().cursor;
        let begins = shift && (cursor.is_some() || self.selected.is_none());
        let plain = self.forums.open.is_none() && self.search.read(cx).text().is_empty();
        if !plain || !(self.choosing() || begins) {
            return false;
        }
        let first = || self.chats_in(self.folder, "").into_iter().find(|chat| may_choose(chat)).map(|chat| chat.id);
        let Some(id) = cursor.or_else(first) else { return false };
        cx.global_mut::<Keys>().cursor = Some(id);
        let shift = shift && !self.chat_list.choice.holds(id);
        self.choose_chat(id, shift, window, cx);
        true
    }

    /// Keeps the choice in step with the list, with every frame: another
    /// list has none, and what has left the list is not chosen any more.
    /// Returns whether a drag rolls the list on.
    pub fn choice_follow(&mut self, moved: bool, cx: &mut Context<Self>) -> bool {
        if !self.choosing() {
            return false;
        }
        let elsewhere = self.chat_list.focused || self.forums.open.is_some() || !self.recent_chats().is_empty();
        if moved || elsewhere || !self.search.read(cx).text().is_empty() {
            self.choice_clear(cx);
            return false;
        }
        let folder = self.folder;
        let there: BTreeSet<i64> =
            self.chats.iter().filter(|chat| chat.lists.contains_key(&folder)).map(|chat| chat.id).collect();
        let choice = &mut self.chat_list.choice;
        choice.ids.retain(|id| there.contains(id));
        choice.anchor = choice.anchor.filter(|id| there.contains(id));
        if !choice.press.is_none_or(|id| there.contains(&id)) {
            (choice.press, choice.sweep) = (None, None);
        }
        self.choice_roll()
    }

    // Choosing by a drag

    /// The left button goes down on a row while chats are chosen.
    pub fn choice_press(&mut self, id: i64) {
        self.chat_list.choice.press = Some(id);
    }

    /// Any button goes down.
    pub fn choice_forget(&mut self) {
        let choice = &mut self.chat_list.choice;
        (choice.press, choice.sweep) = (None, None);
    }

    /// Selection::updateDrag: the pointer goes over the rows with the button
    /// down, and all from the first one to it become what the first becomes.
    pub fn choice_drag(&mut self, y: Pixels, held: bool, cx: &mut Context<Self>) {
        let Some(from) = self.chat_list.choice.press else { return };
        if !held {
            return self.choice_release(cx);
        }
        let to = self.rows_at(y.as_f32());
        let (on, ids) = {
            let drawn = self.chat_list.rows.borrow();
            let Some(start) = drawn.rows.iter().position(|row| row.id == from) else { return };
            let end = within(&drawn.rows, to, to + 0.01).start.min(drawn.rows.len() - 1);
            if end == start && self.chat_list.choice.sweep.is_none() {
                return;
            }
            let on = match &self.chat_list.choice.sweep {
                Some(sweep) => sweep.on,
                None => !self.chat_list.choice.ids.contains(&from),
            };
            let rows = drawn.rows[start.min(end)..=start.max(end)].iter().map(|row| row.id);
            let ids: BTreeSet<i64> = rows.filter(|id| self.chat(*id).is_some_and(may_choose)).collect();
            (on, ids)
        };
        let rolled = self.chat_list.choice.sweep.as_ref().map_or_else(Instant::now, |sweep| sweep.rolled);
        self.chat_list.choice.sweep = Some(Sweep { on, ids, y: y.as_f32(), rolled });
        cx.notify();
    }

    /// The list goes on under a drag that is held at its edge.
    fn choice_roll(&mut self) -> bool {
        let scroll = &self.chat_list.scroll;
        let (top, bottom) = (scroll.bounds().top().as_f32(), scroll.bounds().bottom().as_f32());
        let Some(sweep) = &mut self.chat_list.choice.sweep else { return false };
        let over = (sweep.y - bottom).max(0.) + (sweep.y - top).min(0.);
        let ms = sweep.rolled.elapsed().as_secs_f32().min(0.1) * 1000.;
        sweep.rolled = Instant::now();
        let was = scroll.offset().y;
        let to = (was - px(roll(over, ms))).clamp(-scroll.max_offset().y, px(0.));
        scroll.set_offset(point(px(0.), to));
        over != 0. && to != was
    }

    /// Selection::finishDrag
    pub fn choice_release(&mut self, cx: &mut Context<Self>) {
        let choice = &mut self.chat_list.choice;
        choice.press = None;
        let Some(sweep) = choice.sweep.take() else { return };
        match sweep.on {
            true => choice.ids.extend(sweep.ids),
            false => choice.ids.retain(|id| !sweep.ids.contains(id)),
        }
        self.chat_list.spent = true;
        cx.notify();
    }

    // What is done with the chosen chats

    fn choice_do(&mut self, act: Act, cx: &mut Context<Self>) {
        let found = acts(&self.choice_chats(), self.me, self.folder);
        let Some((_, ids)) = found.into_iter().find(|(other, _)| *other == act) else { return };
        self.choice_clear(cx);
        if act == Act::Pin(true) {
            return self.pin_several(ids, cx);
        }
        for id in ids {
            match act {
                Act::Read(true) => self.read_chat(id, cx),
                Act::Read(false) => self.mark_chat(id, true, cx),
                Act::Mute(mute) => self.set_muted(id, mute, cx),
                Act::Archive(archive) => self.archive_chat(id, archive, cx),
                Act::Pin(pin) => self.pin_chat(id, pin, cx),
            }
        }
        cx.notify();
    }

    /// Selection::pin: over the limit none of them is pinned.
    fn pin_several(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        let folder = self.folder;
        let name = match folder {
            ALL => "pinned_chat_count_max",
            ARCHIVE => "pinned_archived_chat_count_max",
            _ => "chat_folder_chosen_chat_count_max",
        };
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let most = match client {
                Some(client) => functions::get_option(name.into(), client).await.ok(),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                if this.folder != folder {
                    return;
                }
                match most {
                    Some(OptionValue::Integer(most)) if this.pinned_here().len() + ids.len() > most.value as usize => {
                        this.notify_user(tn("lng_filter_pin_limit1", most.value, &[]).replace("**", ""), cx);
                    }
                    _ => ids.iter().for_each(|id| this.pin_chat(*id, true, cx)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Selection::confirm: one chat is asked about as from its own menu,
    /// several with their number and names.
    fn choice_ask(&mut self, several: Several, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.archive_menu = None;
        let chats = self.choice_chats();
        if !allowed(several, &chats, self.me) {
            return cx.notify();
        }
        let ids: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
        let usual = match (several, ids.as_slice()) {
            (Several::Clear, [id]) => self.erasing(*id, false),
            (Several::Delete, [id]) => self.deletion(*id),
            _ => None,
        };
        if usual.is_some() {
            self.choice_clear(cx);
        }
        self.chat_list.choice.asked = ids;
        self.ask(usual.unwrap_or(Dialog::Secret(Ask::Several(several))), window, cx);
    }

    /// Filler::addBlockUser in the menu of one chat, for those who are not
    /// contacts. The question is the same as about several.
    pub fn block_stranger(&self, chat: &Chat, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let person = self.people.get(&chat.peer).filter(|person| !person.contact)?;
        if chat.lists.is_empty() || !allowed(Several::Block, &[chat], self.me) {
            return None;
        }
        let words = t(if person.bot { "lng_profile_block_bot" } else { "lng_profile_block_user" });
        let id = chat.id;
        Some(menu_item("chat-block", "menu_block", words, scale).on_click(cx.listener(move |this, _, window, cx| {
            this.chat_list.choice.asked = vec![id];
            this.ask(Dialog::Secret(Ask::Several(Several::Block)), window, cx);
        })))
    }

    /// The title, the text and the main button of the question
    pub fn choice_box(&self, several: Several) -> (&'static str, Div, &'static str, &'static str) {
        let asked = &self.chat_list.choice.asked;
        let count = asked.len() as i64;
        if let (Several::Block, [id]) = (several, asked.as_slice()) {
            // PeerMenuBlockUserBox
            let words = tf("lng_blocked_list_confirm_text", &[("name", &self.chat_name(*id))]);
            return (t("lng_profile_block_user"), boxes::label(&words), t("lng_blocked_list_confirm_ok"), "attentionButtonFg");
        }
        let leaves = asked.iter().any(|id| self.chat(*id).is_some_and(|chat| chat.kind != ChatKind::Private));
        let (title, words, button) = match several {
            Several::Clear => ("lng_profile_clear_history", "lng_dialogs_clear_sure", "lng_profile_clear_history"),
            Several::Block => ("lng_dialogs_block", "lng_dialogs_block_sure", "lng_blocked_list_confirm_ok"),
            Several::Delete if leaves => ("own_delete_chats", "lng_dialogs_delete_leave_sure", "lng_box_delete"),
            Several::Delete => ("own_delete_chats", "lng_dialogs_delete_sure", "lng_box_delete"),
        };
        let mut names: Vec<String> = asked.iter().take(NAMES).map(|id| self.chat_name(*id)).collect();
        if asked.len() > NAMES {
            names.push(tn("own_more_chats", (asked.len() - NAMES) as i64, &[]));
        }
        let names = crate::kit::scroll::scrolled(
            "asked-chats-scroll",
            div()
                .id("asked-chats")
                .mt(px(12.))
                .max_h(px(160.))
                .overflow_y_scroll()
                .font_weight(FontWeight::SEMIBOLD)
                .child(emoji::text(&names.join(", "))),
            |bar| bar.solid().edges().outside(24.),
        );
        (t(title), boxes::label(&tn(words, count, &[])).child(names), t(button), "attentionButtonFg")
    }

    /// The question is answered. It is about the chats that it named and no
    /// others, without those that are gone meanwhile.
    pub fn choice_agreed(&mut self, several: Several, cx: &mut Context<Self>) {
        let asked = std::mem::take(&mut self.chat_list.choice.asked);
        self.choice_clear(cx);
        for id in asked {
            let Some(chat) = self.chat(id).filter(|chat| !chat.lists.is_empty()) else { continue };
            let (joined, peer) = (chat.kind != ChatKind::Private && chat.joined, chat.peer);
            match several {
                Several::Clear => self.erase_chat(id, false, false, cx),
                Several::Block => self.set_blocked(peer, true, cx),
                Several::Delete if joined => self.quit_chat(id, cx),
                Several::Delete => self.erase_chat(id, true, false, cx),
            }
        }
    }

    // What is drawn

    /// The round check at the photo of a row: defaultPeerListCheck in
    /// Selection::CheckRect
    pub fn choice_check(&self, id: i64, scale: f32) -> AnyElement {
        let on = self.chat_list.choice.holds(id);
        // A circle of 20 in the corner of the photo with its line of 2 outside
        let place = div().absolute().left(px(36.)).top(px(34.)).size(px(24.)).rounded_full();
        anim::follow(("chosen", id as u64), [f32::from(on)], 160, place, move |el, [t]| {
            if t <= 0. {
                return el.invisible();
            }
            let mark = icon("default_checkbox_check", c("overviewCheckFgActive"), scale);
            el.border_2()
                .border_color(c("windowBg"))
                .bg(c("overviewCheckBgActive"))
                .opacity(t)
                .child(mark.absolute().left(px(3.)).top(px(6.)))
        })
        .into_any_element()
    }

    /// Selection::setupBar: slides over the head of the list from above while
    /// chats are chosen. The narrow list has room for its last button only.
    pub fn choice_bar(&self, narrow: bool, height: f32, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let choosing = self.choosing();
        if choosing {
            // A drag has not chosen its chats yet, but the number goes with it.
            let choice = &self.chat_list.choice;
            let swept = choice.sweep.iter().flat_map(|sweep| &sweep.ids);
            let count = choice.ids.iter().chain(swept).collect::<BTreeSet<_>>();
            let count = count.into_iter().filter(|id| choice.holds(**id)).count();
            let mut shown = choice.shown.borrow_mut();
            shown.0 = count;
            if choice.sweep.is_none() {
                let chosen: Vec<&Chat> = self.chats.iter().filter(|chat| choice.ids.contains(&chat.id)).collect();
                shown.1 = acts(&chosen, self.me, self.folder).into_iter().map(|(act, _)| act).collect();
            }
        }
        let (count, acts) = self.chat_list.choice.shown.borrow().clone();
        // dialogsSelectionButton
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .size(px(34.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple_of("ripple", anim::Shape::Circle(17.), "windowBgOver"))
                .child(icon(name, c("menuIconFg"), scale))
        };
        let cancel = button("choice-cancel", "menu_cancel").on_click(cx.listener(|this, _, _, cx| {
            this.choice_clear(cx);
        }));
        let number = div()
            .flex_1()
            .min_w_0()
            .px(px(4.)) // dialogsFilterSkip
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowFg"))
            .child(count.to_string());
        let more = button("choice-more", "title_menu_dots").on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
            this.chat_list.archive_menu = Some((Menu::Chosen, event.position()));
            cx.notify();
        }));
        let acts: Vec<Stateful<Div>> = acts
            .into_iter()
            .rev()
            .map(|act| {
                let (id, name, _) = act.look();
                button(id, name).on_click(cx.listener(move |this, _, _, cx| this.choice_do(act, cx)))
            })
            .collect();
        let bar = div()
            .absolute()
            .left_0()
            .w_full()
            .h(px(height))
            .px(px(7.)) // dialogsFilterPadding
            .bg(c("dialogsBg"))
            .occlude()
            .flex()
            .items_center()
            .map(|el| match narrow {
                true => el.justify_center().child(more),
                false => el.child(cancel).child(number).children(acts).child(more),
            });
        anim::follow("choice-in", [f32::from(choosing)], anim::SLIDE_WRAP_DURATION, bar, move |el, [t]| {
            match t <= 0. {
                // It is still in the way of the mouse unless it has no size.
                true => el.size(px(0.)).invisible(),
                false => el.top(px(-height * (1. - anim::ease_out_circ(t)))),
            }
        })
        .into_any_element()
    }

    /// Selection::showMenu, and the folders for the chosen chats in its place:
    /// FillSelectedChatsFilterMenu
    pub fn choice_menu(
        &self,
        folders: bool,
        at: Point<Pixels>,
        narrow: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let chats = self.choice_chats();
        if chats.is_empty() {
            return None;
        }
        let mut items = Vec::new();
        if folders {
            for folder in self.folders.iter().filter(|folder| folder.id != ALL) {
                let id = folder.id;
                let inside = chats.iter().all(|chat| chat.lists.contains_key(&id));
                // FilterAction: the check is on the left, and the icon of the
                // folder on the right at three quarters of its size.
                let check = inside.then(|| {
                    icon("player_player_check", c("mediaPlayerActiveFg"), scale).absolute().left(px(15.)).top(px(5.))
                });
                let look = icon(folder.icon, c("dialogsUnreadBgMuted"), scale).size(px(27.)).my(px(-5.));
                let item = div()
                    .id(SharedString::from(format!("choice-folder-{id}")))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(54.))
                    .pr(px(17.))
                    .py(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(anim::ripple("ripple", None))
                    .children(check)
                    .child(div().flex_1().child(emoji::text(&folder.name)))
                    .child(look);
                items.push(item.on_click(cx.listener(move |this, _, _, cx| {
                    let ids = this.choice_chats().iter().map(|chat| chat.id).collect();
                    this.choice_clear(cx);
                    this.chat_list.archive_menu = None;
                    this.put_in_folder(ids, id, !inside, cx);
                })));
            }
            let words = t("lng_filters_create");
            items.push(menu_item("choice-new-folder", "menu_add", words, scale).on_click(cx.listener(
                |this, _, window, cx| {
                    let ids: Vec<i64> = this.choice_chats().iter().map(|chat| chat.id).collect();
                    this.choice_clear(cx);
                    this.chat_list.archive_menu = None;
                    this.new_folder(ids, window, cx);
                },
            )));
        } else {
            for (act, _) in acts(&chats, self.me, self.folder).into_iter().filter(|_| narrow) {
                let (id, name, words) = act.look();
                items.push(menu_item(id, name, words, scale).on_click(cx.listener(move |this, _, _, cx| {
                    this.chat_list.archive_menu = None;
                    this.choice_do(act, cx);
                })));
            }
            // ponytail: the folders take the place of the menu; they are a
            // second menu beside it once a menu here can have one.
            let words = t("lng_filters_title");
            items.push(menu_item("choice-folders", "menu_add_to_folder", words, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chat_list.archive_menu = Some((Menu::ChosenFolders, at));
                    cx.notify();
                },
            )));
            let block = if chats.len() == 1 { "lng_profile_block_user" } else { "lng_dialogs_block" };
            for (id, name, words, several) in [
                ("choice-clear", "menu_clear", t("lng_profile_clear_history"), Several::Clear),
                ("choice-block", "menu_block", t(block), Several::Block),
                ("choice-delete", "menu_delete", t("lng_context_delete_selected"), Several::Delete),
            ] {
                if allowed(several, &chats, self.me) {
                    let item = menu_item(id, name, words, scale)
                        .on_click(cx.listener(move |this, _, window, cx| this.choice_ask(several, window, cx)));
                    let calm = several == Several::Clear;
                    items.push(if calm { item } else { item.text_color(c("attentionButtonFg")) });
                }
            }
            if narrow {
                let words = t("lng_selected_clear");
                items.push(menu_item("choice-none", "menu_cancel", words, scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.chat_list.archive_menu = None;
                        this.choice_clear(cx);
                    }),
                ));
            }
        }
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.chat_list.archive_menu = None;
            cx.notify();
        });
        Some(popup(at, items, close))
    }
}

/// Whether a click with these keys held begins to choose chats. Ctrl opens a
/// window for the chat.
pub fn chooses(held: Modifiers) -> bool {
    held.shift
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: i64, folder: i32, pinned: bool) -> Chat {
        let mut chat = Chat::new(id, ChatKind::Private, "Аня");
        chat.lists.insert(folder, (100 - id, pinned));
        chat.erase = (true, true);
        chat
    }

    #[test]
    fn a_choice_grows_from_its_anchor() {
        let rows = [1, 2, 3, 4, 5];
        let mut choice = Choice::default();
        choice.toggle(4, true, &rows);
        choice.toggle(2, true, &rows);
        assert_eq!(choice.ids, BTreeSet::from([2, 3, 4]));
        // A chat that is given back is no beginning for the next one.
        choice.toggle(3, false, &rows);
        choice.toggle(5, true, &rows);
        assert_eq!(choice.ids, BTreeSet::from([2, 4, 5]));
    }

    #[test]
    fn every_action_takes_the_chats_that_it_changes() {
        let (mut first, second, mut third) = (chat(1, ALL, true), chat(2, ALL, false), chat(3, ALL, false));
        first.unread = 3;
        third.muted = true;
        let all = acts(&[&first, &second, &third], 9, ALL);
        let wanted = [
            (Act::Read(true), vec![1]),
            (Act::Mute(true), vec![1, 2]),
            (Act::Archive(true), vec![1, 2, 3]),
            // The upper one is pinned last and stands first.
            (Act::Pin(true), vec![3, 2]),
        ];
        assert_eq!(all, wanted);
        // When all are so already, it is taken back.
        assert_eq!(acts(&[&first], 9, ALL)[3], (Act::Pin(false), vec![1]));
        assert_eq!(acts(&[&third], 9, ALL)[1], (Act::Mute(false), vec![3]));
        assert_eq!(acts(&[&chat(4, ARCHIVE, false)], 9, ARCHIVE)[2], (Act::Archive(false), vec![4]));
        // Nobody mutes or archives himself, and a forum has no mark.
        assert_eq!(acts(&[&second, &third], 3, ALL).iter().map(|(act, _)| *act).collect::<Vec<_>>(), [
            Act::Read(false),
            Act::Pin(true)
        ]);
        third.forum = true;
        assert_eq!(acts(&[&third], 9, ALL).len(), 2);
        assert!(acts(&[], 9, ALL).is_empty());
    }

    #[test]
    fn what_cannot_be_undone_is_for_all_or_none() {
        let (one, own, mut group) = (chat(1, ALL, false), chat(2, ALL, false), chat(3, ALL, false));
        (group.kind, group.joined) = (ChatKind::Group, true);
        assert!(allowed(Several::Block, &[&one], 2) && !allowed(Several::Block, &[&one, &group], 2));
        assert!(allowed(Several::Clear, &[&own], 2) && !allowed(Several::Clear, &[&one, &own], 2));
        assert!(allowed(Several::Delete, &[&one, &group], 2));
        // The owner of a group leaves it alone, and not among others.
        group.power.owner = true;
        assert!(allowed(Several::Delete, &[&group], 2) && !allowed(Several::Delete, &[&one, &group], 2));
        // A public group and a channel are not cleared.
        group.erase = (false, false);
        assert!(!allowed(Several::Clear, &[&group], 2) && !allowed(Several::Clear, &[], 2));
    }
}
