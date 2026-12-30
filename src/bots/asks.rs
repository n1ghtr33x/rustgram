//! What a bot may ask for with the buttons below the composer: people or a chat.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind},
    people::profile::Person,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, Window, div, prelude::*, px};
use tdlib_rs::{functions, types};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    People { bots: Option<bool>, premium: Option<bool>, most: usize },
    Chat { channel: bool, forum: Option<bool>, public: Option<bool>, own: bool, manages: bool },
}

#[derive(Clone)]
pub struct Hand {
    chat: i64,
    message: i64,
    button: i32,
    want: Want,
    pub find: Entity<TextInput>,
    pub to: Vec<i64>,
}

impl Want {
    pub fn people(ask: &types::KeyboardButtonTypeRequestUsers) -> Self {
        Self::People {
            bots: ask.restrict_user_is_bot.then_some(ask.user_is_bot),
            premium: ask.restrict_user_is_premium.then_some(ask.user_is_premium),
            most: ask.max_quantity.max(1) as usize,
        }
    }

    pub fn chat(ask: &types::KeyboardButtonTypeRequestChat) -> Self {
        Self::Chat {
            channel: ask.chat_is_channel,
            forum: ask.restrict_chat_is_forum.then_some(ask.chat_is_forum),
            public: ask.restrict_chat_has_username.then_some(ask.chat_has_username),
            own: ask.chat_is_created,
            manages: ask.user_administrator_rights.is_some(),
        }
    }

    fn fits_person(self, person: &Person, has_premium: bool) -> bool {
        let Self::People { bots, premium, .. } = self else { return false };
        bots.is_none_or(|bots| bots == person.bot)
            && premium.is_none_or(|premium| premium == has_premium)
    }

    /// Telegram checks the exact rights itself.
    fn fits_chat(self, chat: &Chat, named: bool) -> bool {
        let Self::Chat { channel, forum, public, own, manages } = self else { return false };
        let kind = if channel { ChatKind::Channel } else { ChatKind::Group };
        chat.kind == kind
            && chat.joined
            && forum.is_none_or(|forum| forum == chat.forum)
            && public.is_none_or(|public| public == named)
            && (!own || chat.power.owner)
            && (!manages || chat.manages || chat.power.owner)
    }

    fn most(self) -> usize {
        match self {
            Self::People { most, .. } => most,
            Self::Chat { .. } => 1,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::People { bots: Some(true), .. } => t("own_choose_a_bot"),
            Self::People { most: 1, .. } => t("own_choose_a_person"),
            Self::People { .. } => t("own_choose_people"),
            Self::Chat { channel: true, .. } => t("own_choose_a_channel"),
            Self::Chat { .. } => t("own_choose_a_group"),
        }
    }
}

/// Chooses one more, or takes a chosen one back. A single place is simply taken over.
fn toggle(to: &mut Vec<i64>, id: i64, most: usize) -> bool {
    if let Some(at) = to.iter().position(|other| *other == id) {
        to.remove(at);
    } else if most == 1 {
        *to = vec![id];
    } else if to.len() < most {
        to.push(id);
    } else {
        return false;
    }
    true
}

impl Rustgram {
    pub fn ask_hand(
        &mut self,
        (chat, message): (i64, i64),
        button: i32,
        want: Want,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        let hand = Hand { chat, message, button, want, find, to: Vec::new() };
        self.ask(Dialog::Hand(hand), window, cx);
    }

    fn hand_choices(&self, want: Want, query: &str) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let place = |chat: &Chat| {
            chat.lists.get(&ALL).or(chat.lists.get(&ARCHIVE)).map_or(i64::MIN, |place| place.0)
        };
        let mut found: Vec<(i64, i64)> = match want {
            Want::People { .. } => self
                .people
                .iter()
                .filter(|(id, _)| **id != self.me)
                .filter_map(|(id, person)| {
                    let talk = self.chats.iter().find(|chat| {
                        chat.peer == *id && chat.kind == ChatKind::Private && !chat.lists.is_empty()
                    });
                    let premium = self.badges.get(id).is_some_and(|badge| badge.premium);
                    let known = person.contact || talk.is_some();
                    let fits = known && want.fits_person(person, premium);
                    fits.then(|| (talk.map_or(i64::MIN, place), *id))
                })
                .collect(),
            Want::Chat { .. } => self
                .chats
                .iter()
                .filter(|chat| {
                    let names = self.td.as_ref().map(|td| &td.usernames);
                    want.fits_chat(chat, names.is_some_and(|names| names.contains_key(&chat.id)))
                })
                .map(|chat| (place(chat), chat.id))
                .collect(),
        };
        found.sort_by_key(|found| std::cmp::Reverse(*found));
        found
            .into_iter()
            .map(|(_, id)| id)
            .filter(|id| self.chat_name(*id).to_lowercase().contains(&query))
            .collect()
    }

    pub fn hand_box(&self, hand: &Hand, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let query = hand.find.read(cx).text().to_string();
        let choices = self.hand_choices(hand.want, &query);
        let most = hand.want.most();
        let list = self.picker(choices, &hand.to, cx, move |this, id, _, cx| {
            let added = match &mut this.dialog {
                Some(Dialog::Hand(hand)) => toggle(&mut hand.to, id, most),
                _ => true,
            };
            if !added {
                this.notify_user(say("own_you_can_choose_no", &[("most", &most)]), cx);
            }
            cx.notify();
        });
        let note = say("own_will_know_whom_you", &[("value", &self.chat_name(hand.chat))]);
        let body = div()
            .child(
                div()
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(hand.find.clone()),
            )
            .child(list.mt(px(8.)))
            .child(div().mt(px(10.)).text_color(c("windowSubTextFg")).child(note));
        (hand.want.title(), body, if hand.to.is_empty() { "" } else { t("lng_about_random_send") })
    }

    pub fn hand_over(&mut self, hand: Hand, cx: &mut Context<Self>) {
        let Hand { chat, message, button, want, to, .. } = hand;
        let Some(client) = self.client() else {
            self.notify_user(t("own_in_the_example_the_choice").into(), cx);
            return;
        };
        let failure = t("own_telegram_did_not_accept");
        match (want, to.first().copied()) {
            (Want::People { .. }, Some(_)) => {
                let request =
                    functions::share_users_with_bot(chat, message, button, to, false, client);
                self.attempt(failure, cx, request);
            }
            (Want::Chat { .. }, Some(shared)) => {
                let request =
                    functions::share_chat_with_bot(chat, message, button, shared, false, client);
                self.attempt(failure, cx, request);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_more_are_chosen_than_the_bot_wants() {
        let mut to = Vec::new();
        assert!(toggle(&mut to, 1, 2) && toggle(&mut to, 2, 2) && !toggle(&mut to, 3, 2));
        assert!(toggle(&mut to, 1, 2) && to == [2]);
        assert!(toggle(&mut to, 5, 1) && to == [5]);
    }

    #[test]
    fn only_fitting_chats_are_offered() {
        let want = |channel, own| Want::Chat {
            channel,
            forum: None,
            public: Some(false),
            own,
            manages: false,
        };
        let mut chat = Chat::new(5, ChatKind::Channel, "Блог");
        chat.joined = true;
        assert!(want(true, false).fits_chat(&chat, false));
        assert!(!want(true, false).fits_chat(&chat, true));
        assert!(!want(false, false).fits_chat(&chat, false));
        assert!(!want(true, true).fits_chat(&chat, false));
        chat.power.owner = true;
        assert!(want(true, true).fits_chat(&chat, false));
        let bots = Want::People { bots: Some(true), premium: None, most: 1 };
        assert!(!bots.fits_person(&Person::default(), false));
        assert!(bots.fits_person(&Person { bot: true, ..Person::default() }, false));
    }
}
