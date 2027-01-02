//! Whom a company answers by itself, and which chats its bot sees: one choice
//! for the greeting, for the message when nobody is there, and for the bot.
//! settings_recipients_helper.cpp and BusinessRecipients of
//! data_business_common.h

use super::{Ask, Draft, Form};
use crate::{
    kit::{
        boxes::Dialog,
        emoji,
        field::search,
        icons::icon,
        lang::{t, tn},
        scroll::scrolled,
        theme::c,
    },
    messages::reactions::pixels,
    settings::window::{choice, gap, head_named, person_row, plain_row},
    telegram::model::{self, ChatKind},
    ui::{Rustgram, avatar, list_room},
};
use gpui::{AnyElement, Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::types;

/// EditFilterChatsListController is given this.
const MOST: usize = 100;

/// New chats, existing ones, contacts and the others: the words for each, and
/// its picture
const KINDS: [(&str, &str); 4] = [
    ("lng_filters_type_new", "folders_folder_new_chats"),
    ("lng_filters_type_existing", "folders_folder_existing_chats"),
    ("lng_filters_type_contacts", "folders_folders_type_contacts"),
    ("lng_filters_type_non_contacts", "folders_folders_type_noncontacts"),
];

/// BusinessChats
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chats {
    /// In the order of `KINDS`
    pub kinds: [bool; 4],
    pub users: Vec<i64>,
}

impl Chats {
    pub fn is_empty(&self) -> bool {
        self.users.is_empty() && !self.kinds.contains(&true)
    }
}

/// BusinessRecipients
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Who {
    /// Everybody except `excluded`, and not only `included`
    pub all_but: bool,
    pub included: Chats,
    pub excluded: Chats,
}

impl Who {
    /// What is chosen before anything is
    pub fn everybody() -> Self {
        Self { all_but: true, ..Self::default() }
    }

    pub fn read(from: &types::BusinessRecipients) -> Self {
        let chats = Chats {
            kinds: [from.select_new_chats, from.select_existing_chats, from.select_contacts, from.select_non_contacts],
            users: from.chat_ids.clone(),
        };
        let apart = Chats { users: from.excluded_chat_ids.clone(), ..Chats::default() };
        match from.exclude_selected {
            true => Self { all_but: true, included: Chats::default(), excluded: chats },
            // MakeValid: nobody at all is not a choice.
            false if chats.is_empty() => Self { all_but: true, included: chats, excluded: apart },
            false => Self { all_but: false, included: chats, excluded: apart },
        }
    }

    /// ForMessagesToMTP and ForBotsToMTP. Only a bot can be kept away from
    /// people while the chats it sees are named.
    pub fn wire(&self, bot: bool) -> types::BusinessRecipients {
        let chats = if self.all_but { &self.excluded } else { &self.included };
        let [select_new_chats, select_existing_chats, select_contacts, select_non_contacts] = chats.kinds;
        types::BusinessRecipients {
            chat_ids: chats.users.clone(),
            excluded_chat_ids: if bot && !self.all_but { self.excluded.users.clone() } else { Vec::new() },
            select_existing_chats,
            select_new_chats,
            select_contacts,
            select_non_contacts,
            exclude_selected: self.all_but,
        }
    }

    /// Whether nobody would be answered
    pub fn is_nobody(&self) -> bool {
        !self.all_but && self.included.is_empty()
    }

    /// Takes what was chosen in the box. Somebody is on one side only.
    ///
    /// Telegram Desktop forgets those who were included as soon as somebody is
    /// excluded, and then opens all the chats to a bot that was to see a few.
    /// Here the other side stays as it is.
    fn take(&mut self, include: bool, chats: Chats) {
        let other = if include { &mut self.excluded } else { &mut self.included };
        other.users.retain(|user| !chats.users.contains(user));
        if include {
            self.all_but &= chats.is_empty();
            self.included = chats;
        } else {
            self.excluded = chats;
        }
    }
}

/// EditBusinessChats: the box with the people and the kinds of chats
#[derive(Clone)]
pub struct Choosing {
    include: bool,
    /// Only people: what a bot is kept away from while its chats are named
    people: bool,
    /// The ones that were there before stand first.
    first: Vec<i64>,
    chosen: Chats,
    pub find: Entity<crate::kit::input::TextInput>,
}

impl Choosing {
    /// The words of Telegram Desktop speak of a folder in some languages.
    pub fn title(&self) -> &'static str {
        t(if self.include { "lng_chatbots_included_title" } else { "lng_chatbots_excluded_title" })
    }
}

impl Rustgram {
    fn business_who(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Who)) {
        self.business_edit(cx, |form| match form {
            Form::Auto(auto) => change(&mut auto.who),
            Form::Bot(bot) => change(&mut bot.who),
            _ => {}
        });
    }

    fn business_choose(&mut self, include: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (who, bot) = match &self.business.draft {
            Some(Draft { now: Form::Auto(auto), .. }) => (&auto.who, false),
            Some(Draft { now: Form::Bot(bot), .. }) => (&bot.who, true),
            _ => return,
        };
        let chosen = if include { who.included.clone() } else { who.excluded.clone() };
        let people = bot && !include && !who.all_but;
        let find = self.box_field(t("lng_participant_filter"), "", window, cx);
        cx.observe(&find, |_, _, cx| cx.notify()).detach();
        let choosing = Choosing { include, people, first: chosen.users.clone(), chosen, find };
        self.ask(Dialog::Business(Box::new(Ask::People(choosing))), window, cx);
    }

    pub fn business_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ask::People(choosing)) = self.business_ask() else { return };
        let (include, mut chosen) = (choosing.include, choosing.chosen.clone());
        if choosing.people {
            chosen.kinds = [false; 4];
        }
        self.business_who(cx, |who| who.take(include, chosen));
        self.close_dialog(window, cx);
    }

    /// AddBusinessRecipientsSelector
    pub fn business_who_rows(&self, who: &Who, bot: bool, title: &'static str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![head_named(title).into_any_element()];
        rows.push(
            choice("business-all", t("lng_chatbots_all_except"), who.all_but)
                .on_click(cx.listener(|this, _, _, cx| this.business_who(cx, |who| who.all_but = true)))
                .into_any_element(),
        );
        let none = who.included.is_empty();
        rows.push(
            choice("business-some", t("lng_chatbots_selected"), !who.all_but)
                .on_click(cx.listener(move |this, _, window, cx| match none {
                    // It stays as it is until somebody is chosen.
                    true => this.business_choose(true, window, cx),
                    false => this.business_who(cx, |who| who.all_but = false),
                }))
                .into_any_element(),
        );
        if !who.all_but {
            rows.extend(self.business_side(&who.included, true, false, cx));
        }
        if who.all_but || bot {
            rows.extend(self.business_side(&who.excluded, false, !who.all_but, cx));
        }
        rows
    }

    /// One side of it, with the button that adds to it
    fn business_side(&self, chats: &Chats, include: bool, people: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (title, add, sign) = match include {
            true => ("lng_chatbots_included_title", "lng_chatbots_include_button", "settings_add"),
            false => ("lng_chatbots_excluded_title", "lng_chatbots_exclude_button", "settings_remove"),
        };
        let side = if include { "in" } else { "out" };
        let mut rows = vec![gap().into_any_element(), head_named(t(title)).into_any_element()];
        rows.push(
            plain_row(format!("business-{side}"))
                .justify_start()
                .text_color(c("windowActiveTextFg"))
                .child(round(sign, 24.))
                .child(t(add))
                .on_click(cx.listener(move |this, _, window, cx| this.business_choose(include, window, cx)))
                .into_any_element(),
        );
        let cross = |id: String, drop: fn(&mut Chats, i64), value: i64, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex_none()
                .size(px(32.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgRipple")))
                .child(icon("simple_close", c("menuIconFg"), pixels()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.business_who(cx, |who| {
                        drop(if include { &mut who.included } else { &mut who.excluded }, value)
                    })
                }))
        };
        for (kind, (name, sign)) in KINDS.into_iter().enumerate().filter(|(kind, _)| !people && chats.kinds[*kind]) {
            let gone = cross(format!("business-{side}-kind-{kind}-x"), |chats, kind| chats.kinds[kind as usize] = false, kind as i64, cx);
            let row = person_row(format!("business-{side}-kind-{kind}"), round(sign, 36.), t(name), "");
            rows.push(row.child(gone).into_any_element());
        }
        for user in chats.users.iter().copied() {
            let name = self.business_name(user);
            let face = avatar(user, &name, self.face_of(user), 36.);
            let gone = cross(format!("business-{side}-{user}-x"), |chats, user| chats.users.retain(|other| *other != user), user, cx);
            rows.push(person_row(format!("business-{side}-{user}"), face, &name, "").child(gone).into_any_element());
        }
        rows
    }

    pub fn business_name(&self, user: i64) -> String {
        let name = self.chat_name(user);
        if name.is_empty() { t("own_a_user").into() } else { name }
    }

    pub fn business_people_box(&self, choosing: &Choosing, cx: &mut Context<Self>) -> Div {
        let query = choosing.find.read(cx).text().trim().to_lowercase();
        // The chosen ones first, then chats from the newest, then other contacts
        let mut users = choosing.first.clone();
        let place = |chat: &model::Chat| chat.lists.get(&model::ALL).or(chat.lists.get(&model::ARCHIVE)).map(|place| place.0);
        let mut chats: Vec<_> = self.chats.iter().filter(|chat| chat.kind == ChatKind::Private && place(chat).is_some()).collect();
        chats.sort_by_key(|chat| std::cmp::Reverse(place(chat)));
        users.extend(chats.iter().map(|chat| chat.peer));
        let mut contacts: Vec<_> = self.people.iter().filter(|(_, person)| person.contact).collect();
        contacts.sort_by(|a, b| a.1.name.cmp(&b.1.name));
        users.extend(contacts.iter().map(|(id, _)| **id));
        let mut seen = std::collections::HashSet::from([self.me]);
        users.retain(|user| seen.insert(*user) && self.people.get(user).is_none_or(|person| !person.bot));

        let tick = || icon("history_sent", c("windowActiveTextFg"), pixels());
        let kinds = KINDS.iter().enumerate().filter(|(_, (name, _))| {
            !choosing.people && t(name).to_lowercase().contains(&query)
        });
        let kinds: Vec<_> = kinds
            .map(|(kind, (name, sign))| {
                line(format!("business-kind-{kind}"), round(sign, 32.), t(name))
                    .when(choosing.chosen.kinds[kind], |el| el.child(tick()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Ask::People(choosing)) = this.business_ask() {
                            choosing.chosen.kinds[kind] ^= true;
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let rows: Vec<_> = users
            .into_iter()
            .map(|user| (user, self.business_name(user)))
            .filter(|(_, name)| name.to_lowercase().contains(&query))
            .map(|(user, name)| {
                line(format!("business-user-{user}"), avatar(user, &name, self.face_of(user), 32.), &name)
                    .when(choosing.chosen.users.contains(&user), |el| el.child(tick()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(Ask::People(choosing)) = this.business_ask() else { return };
                        let users = &mut choosing.chosen.users;
                        let full = users.len() >= MOST;
                        match users.iter().position(|other| *other == user) {
                            Some(at) => drop(users.remove(at)),
                            None if full => this.notify_user(tn("own_business_people_limit", MOST as i64, &[]), cx),
                            None => users.push(user),
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let title = |key| div().px(px(24.)).pt(px(8.)).pb(px(4.)).text_color(c("windowSubTextFg")).text_size(px(12.)).child(t(key));
        let both = !kinds.is_empty();
        let list = div()
            .id("business-people")
            .h(px(list_room(190., 300.)))
            .overflow_y_scroll()
            .when(both, |el| el.child(title("lng_filters_edit_types")).children(kinds).child(title("lng_filters_edit_chats")))
            .children(rows);
        div()
            .child(div().mx(px(-24.)).child(search(&choosing.find)))
            .child(div().mx(px(-24.)).child(scrolled("business-people-scroll", list, |bar| bar.solid().edges())))
    }
}

/// A sign in a circle, as large as a picture of somebody
pub fn round(sign: &'static str, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(c("windowBgActive"))
        .child(icon(sign, c("windowFgActive"), pixels()))
}

/// A row of the box
fn line(id: String, face: impl IntoElement, name: &str) -> gpui::Stateful<Div> {
    plain_row(id)
        .px(px(24.))
        .py(px(4.))
        .justify_start()
        .child(face)
        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: [bool; 4] = [true, false, false, false];
    const CONTACTS: [bool; 4] = [false, false, true, false];

    #[test]
    fn exclusions_go_to_their_own_side() {
        let who = Who {
            all_but: true,
            included: Chats { kinds: NEW, users: vec![1, 2] },
            excluded: Chats { kinds: CONTACTS, users: vec![3] },
        };
        for bot in [false, true] {
            // Everybody but the third one and the contacts: nothing of the other side is sent.
            let sent = who.wire(bot);
            assert!(sent.exclude_selected && sent.select_contacts && !sent.select_new_chats);
            assert_eq!((sent.chat_ids, sent.excluded_chat_ids), (vec![3], vec![]));
        }
        let some = Who { all_but: false, ..who };
        let sent = some.wire(false);
        assert!(!sent.exclude_selected && sent.select_new_chats && !sent.select_contacts);
        // Messages have no place for somebody who is kept out of the chosen ones.
        assert_eq!((sent.chat_ids, sent.excluded_chat_ids), (vec![1, 2], vec![]));
        let sent = some.wire(true);
        assert!(!sent.exclude_selected && sent.select_new_chats && !sent.select_contacts);
        assert_eq!((sent.chat_ids, sent.excluded_chat_ids), (vec![1, 2], vec![3]));
    }

    #[test]
    fn what_telegram_has_is_read_as_it_was_sent() {
        let all = Who { all_but: true, included: Chats::default(), excluded: Chats { kinds: CONTACTS, users: vec![3] } };
        let some = Who {
            all_but: false,
            included: Chats { kinds: NEW, users: vec![1, 2] },
            excluded: Chats { users: vec![3], ..Chats::default() },
        };
        for who in [all, some, Who::everybody()] {
            assert_eq!(Who::read(&who.wire(true)), who);
        }
    }

    #[test]
    fn excluding_somebody_opens_no_other_chats() {
        let mut who = Who { all_but: false, included: Chats { kinds: NEW, users: vec![1, 2] }, excluded: Chats::default() };
        who.take(false, Chats { users: vec![2, 3], ..Chats::default() });
        assert!(!who.all_but);
        // The second one has changed the side.
        assert_eq!((&who.included.users, &who.excluded.users), (&vec![1], &vec![2, 3]));
        who.take(true, Chats { users: vec![3], ..Chats::default() });
        assert_eq!((&who.included.users, &who.excluded.users), (&vec![3], &vec![2]));
    }

    #[test]
    fn nobody_is_never_everybody() {
        let mut who = Who::everybody();
        assert!(!who.is_nobody());
        // Nothing was chosen in the box.
        who.take(true, Chats::default());
        assert!(who.all_but);
        who.take(true, Chats { users: vec![1], ..Chats::default() });
        assert!(!who.all_but && !who.is_nobody());
        // The last one was taken away again.
        who.included.users.clear();
        assert!(who.is_nobody() && !who.all_but);
    }
}
