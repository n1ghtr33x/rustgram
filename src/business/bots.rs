//! A bot that answers for the company, what it may do, and the bar over the
//! chats that it sees: settings_chatbots.cpp, data_chatbots.cpp and
//! BusinessBotStatus of history_view_contact_status.cpp

use super::{Area, Ask, Draft, Form, explained, pick, recipients::Who};
use crate::{
    kit::{
        emoji,
        field::field,
        icons::icon,
        lang::{t, tf},
        theme::c,
    },
    messages::{pinned::HEIGHT, reactions::pixels, rich::Link},
    settings::window::{gap, head_named, note, person_row, plain_row, toggle},
    ui::{Rustgram, avatar, menu_item, popup},
};
use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, Pixels, Point, Window, div, prelude::*, px};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use tdlib_rs::{
    enums::{BusinessConnectedBot, Chat, ChatType, User, UserType},
    functions,
    types::{self, BusinessBotRights as Rights},
};

/// How long the name has to stay as it is before it is looked for
const PAUSE: Duration = Duration::from_millis(400);

type Flag = fn(&mut Rights) -> &mut bool;
type Right = (&'static str, &'static str, Flag);

/// CreateEditChatbotPermissions: what a bot may do, in groups. Reading comes
/// with the connection and cannot be taken away.
const RIGHTS: [(&str, &[Right]); 4] = [
    (
        "lng_chatbots_manage_messages",
        &[
            ("business-bot-reply", "lng_chatbots_reply", |rights| &mut rights.can_reply),
            ("business-bot-mark", "lng_chatbots_mark_as_read", |rights| &mut rights.can_read_messages),
            ("business-bot-delete-sent", "lng_chatbots_delete_sent", |rights| &mut rights.can_delete_sent_messages),
            ("business-bot-delete-all", "lng_chatbots_delete_received", |rights| &mut rights.can_delete_all_messages),
        ],
    ),
    (
        "lng_chatbots_manage_profile",
        &[
            ("business-bot-name", "lng_chatbots_edit_name", |rights| &mut rights.can_edit_name),
            ("business-bot-bio", "lng_chatbots_edit_bio", |rights| &mut rights.can_edit_bio),
            ("business-bot-photo", "lng_chatbots_edit_userpic", |rights| &mut rights.can_edit_profile_photo),
            ("business-bot-username", "lng_chatbots_edit_username", |rights| &mut rights.can_edit_username),
        ],
    ),
    (
        "lng_chatbots_manage_gifts",
        &[
            ("business-bot-gifts", "lng_chatbots_view_gifts", |rights| &mut rights.can_view_gifts_and_stars),
            ("business-bot-sell", "lng_chatbots_sell_gifts", |rights| &mut rights.can_sell_gifts),
            ("business-bot-settings", "lng_chatbots_gift_settings", |rights| &mut rights.can_change_gift_settings),
            ("business-bot-transfer", "lng_chatbots_transfer_gifts", |rights| &mut rights.can_transfer_and_upgrade_gifts),
            ("business-bot-stars", "lng_chatbots_transfer_stars", |rights| &mut rights.can_transfer_stars),
        ],
    ),
    (
        "lng_chatbots_manage_stories",
        &[("business-bot-stories", "lng_chatbots_manage_stories", |rights| &mut rights.can_manage_stories)],
    ),
];

/// What is said when a right is given that can take something away for good
fn warning(rights: &Rights, right: &Right) -> Option<&'static str> {
    // Which one it is, is seen by what it changes.
    let mut only = Rights::default();
    *right.2(&mut only) = true;
    let gives = only.can_sell_gifts || only.can_transfer_and_upgrade_gifts;
    // Both are spoken of when the other one is there already.
    let others = rights.can_sell_gifts || rights.can_transfer_and_upgrade_gifts;
    match () {
        () if gives && rights.can_transfer_stars => Some("lng_chatbots_warning_both_text"),
        () if only.can_transfer_stars && others => Some("lng_chatbots_warning_both_text"),
        () if gives => Some("lng_chatbots_warning_gifts_text"),
        () if only.can_transfer_stars => Some("lng_chatbots_warning_stars_text"),
        () if only.can_edit_username => Some("lng_chatbots_warning_username_text"),
        () => None,
    }
}

/// What came of looking for the name in the field
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Found {
    #[default]
    Nothing,
    Looking,
    Bot(i64),
    Missing,
    /// It is a bot, but not for this.
    Refuses,
    /// Nobody knows whether there is one, and why
    Failed(String),
}

/// ChatbotsSettings
#[derive(Clone, Debug, Default)]
pub struct Bot {
    pub user: Option<i64>,
    pub who: Who,
    pub rights: Rights,
    /// The field, which says nothing to Telegram
    pub typed: String,
    found: Found,
}

impl Bot {
    /// Nobody, and what the first bot gets: it only reads.
    pub fn nobody() -> Self {
        Self { who: Who::everybody(), ..Self::default() }
    }

    fn read(from: types::BusinessConnectedBot) -> Self {
        Self { user: Some(from.bot_user_id), who: Who::read(&from.recipients), rights: from.rights, ..Self::default() }
    }

    pub fn wire(&self) -> Option<types::BusinessConnectedBot> {
        let recipients = self.who.wire(true);
        self.user.map(|bot_user_id| types::BusinessConnectedBot { bot_user_id, recipients, rights: self.rights.clone() })
    }

    /// What is chosen here on top of what was changed on another device since `first`
    pub fn joined(&self, first: &Self, other: &Self) -> Self {
        // Rights are for one bot, and not for the one that came instead of it.
        if first.user != other.user {
            let whole = if self.user == first.user { other } else { self };
            return Self { typed: self.typed.clone(), found: self.found.clone(), ..whole.clone() };
        }
        let mut rights = self.rights.clone();
        for (_, _, flag) in RIGHTS.iter().flat_map(|group| group.1) {
            let now = pick(flag(&mut rights), flag(&mut first.rights.clone()), flag(&mut other.rights.clone()));
            *flag(&mut rights) = now;
        }
        Self { who: self.who.joined(&first.who, &other.who), rights, ..self.clone() }
    }

    pub fn wrong(&self) -> Option<&'static str> {
        (self.user.is_some() && self.who.is_nobody()).then(|| t("lng_greeting_recipients_empty"))
    }

    /// Whether a bot was found and the button beside it was not pressed
    pub fn is_left_out(&self) -> bool {
        self.user.is_none() && matches!(self.found, Found::Bot(_))
    }
}

/// The name in what was typed: itself, with `@`, or a link to it
fn username(typed: &str) -> Option<&str> {
    let text = typed.trim();
    let text = text.strip_prefix("https://").or(text.strip_prefix("http://")).unwrap_or(text);
    let hosts = ["t.me/", "telegram.me/", "telegram.dog/"];
    let text = hosts.iter().find_map(|host| text.strip_prefix(host)).unwrap_or(text);
    let text = text.strip_prefix('@').unwrap_or(text);
    let end = text.find(|sign: char| !sign.is_ascii_alphanumeric() && sign != '_').unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let ends = rest.is_empty() || rest.starts_with(['/', '?']);
    (ends && name.len() >= 4 && name.starts_with(|sign: char| sign.is_ascii_alphabetic())).then_some(name)
}

/// The bars over the chats that the bot sees
#[derive(Default)]
pub struct Bars {
    pub known: HashMap<i64, types::BusinessBotManageBar>,
    /// Chats with a request on its way: one at a time
    busy: HashSet<i64>,
    pub menu: Option<(i64, Point<Pixels>)>,
}

/// The bot that is connected now; Telegram has an error for none.
pub async fn connected(client: i32) -> Result<Bot, types::Error> {
    match functions::get_business_connected_bot(client).await {
        Ok(BusinessConnectedBot::BusinessConnectedBot(bot)) => Ok(Bot::read(bot)),
        Err(error) if error.code == 404 => Ok(Bot::nobody()),
        Err(error) => Err(error),
    }
}

async fn look(name: String, client: i32) -> Found {
    let user = match functions::search_public_chat(name, client).await {
        Ok(Chat::Chat(types::Chat { r#type: ChatType::Private(person), .. })) => person.user_id,
        Ok(_) => return Found::Missing,
        Err(error) => return not_found(&error),
    };
    match functions::get_user(user, client).await {
        Ok(User::User(types::User { r#type: UserType::Bot(bot), .. })) => match bot.can_connect_to_business {
            true => Found::Bot(user),
            false => Found::Refuses,
        },
        Ok(_) => Found::Missing,
        Err(error) => not_found(&error),
    }
}

/// An error says that there is nobody only if it is about the name: the line
/// may be broken, and Telegram may ask to wait.
fn not_found(error: &types::Error) -> Found {
    match error.message.as_str() {
        "USERNAME_NOT_OCCUPIED" | "USERNAME_INVALID" | "Username is invalid" | "Chat not found" | "Not Found" => Found::Missing,
        _ => Found::Failed(explained(error)),
    }
}

impl Rustgram {
    pub fn business_want_bot(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = connected(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(bot) => this.business_knows(Area::Bots, Form::Bot(bot), cx),
                Err(error) => this.business_failed(explained(&error), cx),
            });
        })
        .detach();
    }

    fn business_bot(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Bot)) {
        self.business_edit(cx, |form| {
            if let Form::Bot(bot) = form {
                change(bot)
            }
        });
    }

    /// The field has changed: the name is looked for when it stays so.
    pub fn business_bot_typed(&mut self, typed: String, cx: &mut Context<Self>) {
        let name = username(&typed).map(str::to_string);
        let found = if name.is_some() { Found::Looking } else { Found::Nothing };
        let same = typed.clone();
        self.business_bot(cx, |bot| (bot.typed, bot.found) = (typed, found));
        let Some(name) = name else { return };
        let client = self.client();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let waits = |this: &Self| {
                matches!(&this.business.draft, Some(Draft { now: Form::Bot(bot), .. }) if bot.typed == same && bot.user.is_none())
            };
            if !this.update(cx, |this, _| waits(this)).unwrap_or(false) {
                return;
            }
            let found = match client {
                Some(client) => look(name, client).await,
                None => this.update(cx, |this, _| this.business_bot_made_up(&name)).unwrap_or_default(),
            };
            let _ = this.update(cx, |this, cx| {
                // Something else may be typed by now.
                if waits(this) {
                    this.business_bot(cx, |bot| bot.found = found);
                }
            });
        })
        .detach();
    }

    /// Who is found in the example
    fn business_bot_made_up(&self, name: &str) -> Found {
        let found = self.people.iter().find(|(_, person)| person.bot && person.username.eq_ignore_ascii_case(name));
        match found {
            Some((id, _)) if name.contains("shop") => Found::Bot(*id),
            Some(_) => Found::Refuses,
            None => Found::Missing,
        }
    }

    pub fn business_bot_page(&self, draft: &Draft, bot: &Bot, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![note(t("lng_chat_automation_about")).pt(px(14.)).into_any_element()];
        let Some(user) = bot.user else {
            rows.extend(self.business_bot_search(draft, bot, cx));
            return rows;
        };
        rows.push(self.business_bot_row(user).into_any_element());
        rows.push(
            plain_row("business-bot-remove")
                .text_color(c("attentionButtonFg"))
                .child(t("lng_chatbots_remove_bot"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.business_bot(cx, |bot| *bot = Bot::nobody());
                    this.business_field(0, "", cx);
                }))
                .into_any_element(),
        );
        rows.push(gap().into_any_element());
        rows.extend(self.business_who_rows(&bot.who, true, t("lng_chatbots_access_title"), cx));
        rows.push(note(t("lng_chatbots_exclude_about")).into_any_element());
        rows.push(gap().into_any_element());
        rows.push(head_named(t("lng_chatbots_permissions_title")).into_any_element());
        for (at, (title, rights)) in RIGHTS.iter().enumerate() {
            if rights.len() > 1 {
                rows.push(
                    div()
                        .px(px(22.))
                        .pt(px(8.))
                        .pb(px(4.))
                        .text_color(c("windowSubTextFg"))
                        .child(t(title))
                        .into_any_element(),
                );
            }
            if at == 0 {
                // It stands there so that it is known.
                let read = toggle("business-bot-read", t("lng_chatbots_read"), true).opacity(0.5).cursor_default();
                rows.push(read.into_any_element());
            }
            for (place, (id, title, flag)) in rights.iter().enumerate() {
                let on = *flag(&mut bot.rights.clone());
                rows.push(
                    toggle(id, t(title), on)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.business_bot_right(user, &RIGHTS[at].1[place], !on, window, cx)
                        }))
                        .into_any_element(),
                );
            }
        }
        rows
    }

    fn business_bot_right(&mut self, user: i64, right: &Right, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut words = None;
        self.business_bot(cx, |bot| {
            words = warning(&bot.rights, right).filter(|_| on);
            *right.2(&mut bot.rights) = on;
        });
        if let Some(words) = words {
            let words = tf(words, &[("bot", &format!("**{}**", self.business_name(user)))]);
            self.ask(crate::kit::boxes::Dialog::Business(Box::new(Ask::Warned(words))), window, cx);
        }
    }

    fn business_bot_row(&self, user: i64) -> gpui::Stateful<Div> {
        let name = self.business_name(user);
        let about = self.people.get(&user).map(|person| format!("@{}", person.username)).unwrap_or_default();
        person_row("business-bot", avatar(user, &name, self.face_of(user), 36.), &name, &about)
    }

    fn business_bot_search(&self, draft: &Draft, bot: &Bot, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(input) = draft.fields.first() else { return Vec::new() };
        let wrong = matches!(bot.found, Found::Missing | Found::Refuses);
        let mut rows = vec![div().px(px(20.)).pb(px(8.)).child(field(input).wrong(wrong)).into_any_element()];
        let words = |words: &str| {
            let words = words.to_string();
            div().px(px(22.)).pb(px(10.)).text_color(c("windowSubTextFg")).child(words).into_any_element()
        };
        match bot.found.clone() {
            Found::Nothing => {}
            Found::Looking => rows.push(words(t("own_searching"))),
            Found::Missing => rows.push(words(t("lng_chatbots_not_found"))),
            Found::Refuses => rows.push(words(t("lng_chatbots_not_supported"))),
            Found::Failed(why) => {
                let typed = bot.typed.clone();
                rows.push(words(&why));
                rows.push(
                    plain_row("business-bot-again")
                        .text_color(c("windowActiveTextFg"))
                        .child(t("lng_bot_download_retry"))
                        .on_click(cx.listener(move |this, _, _, cx| this.business_bot_typed(typed.clone(), cx)))
                        .into_any_element(),
                );
            }
            Found::Bot(user) => {
                let add = div()
                    .id("business-bot-add")
                    .flex_none()
                    .px(px(12.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(c("activeButtonBg"))
                    .hover(|s| s.bg(c("activeButtonBgOver")))
                    .text_color(c("activeButtonFg"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(t("lng_chatbots_add"))
                    .on_click(cx.listener(move |this, _, _, cx| this.business_bot(cx, |bot| bot.user = Some(user))));
                rows.push(self.business_bot_row(user).child(add).into_any_element());
            }
        }
        rows.push(note(t("lng_chat_automation_add_about")).into_any_element());
        rows
    }

    // The bar over a chat

    pub fn business_bar_told(&mut self, chat: i64, bar: Option<types::BusinessBotManageBar>, cx: &mut Context<Self>) {
        match bar {
            Some(bar) => drop(self.business.bars.known.insert(chat, bar)),
            None => {
                self.business.bars.known.remove(&chat);
                self.business.bars.menu.take_if(|menu| menu.0 == chat);
            }
        }
        cx.notify();
    }

    /// Everything that the bar does is about this one chat.
    pub fn business_bar(&self, chat: i64, cx: &mut Context<Self>) -> Option<Div> {
        let bar = self.business.bars.known.get(&chat).filter(|_| self.thread.is_none())?;
        let (user, paused) = (bar.bot_user_id, bar.is_bot_paused);
        let name = self.business_name(user);
        let status = match (paused, bar.can_bot_reply) {
            (true, _) => "lng_chatbot_status_paused",
            (false, true) => "lng_chatbot_status_can_reply",
            (false, false) => "lng_chatbot_status_views",
        };
        let stops = (paused || bar.can_bot_reply).then(|| {
            div()
                .id("business-bar-pause")
                .flex_none()
                .h(px(26.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(c("activeButtonBg"))
                .hover(|s| s.bg(c("activeButtonBgOver")))
                .text_color(c("activeButtonFg"))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(t(if paused { "lng_chatbot_button_resume" } else { "lng_chatbot_button_pause" }))
                .on_click(cx.listener(move |this, _, _, cx| this.business_bar_do(chat, Some(!paused), cx)))
        });
        let more = div()
            .id("business-bar-menu")
            .flex_none()
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(icon("menu_settings", c("menuIconFg"), pixels()))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.business.bars.menu = Some((chat, event.position()));
                cx.notify();
            }));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
            .child(div().truncate().text_color(c("windowSubTextFg")).child(t(status)));
        Some(
            div()
                .flex_none()
                .h(px(HEIGHT))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(avatar(user, &name, self.face_of(user), 32.))
                .child(words)
                .children(stops)
                .child(more),
        )
    }

    pub fn business_bar_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chat, at) = self.business.bars.menu.filter(|(chat, _)| self.selected == Some(*chat))?;
        let bar = self.business.bars.known.get(&chat)?;
        let url = bar.manage_url.clone();
        let revokes = !bar.is_bot_paused && !bar.can_bot_reply;
        // A test takes every name in such a call for the name of an icon.
        let manage = t("lng_chatbot_menu_manage");
        let remove = t(if revokes { "lng_chatbot_menu_revoke" } else { "lng_chatbot_menu_remove" });
        let mut items = Vec::new();
        if !url.is_empty() {
            items.push(menu_item("business-bar-manage", "menu_settings", manage, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.business.bars.menu = None;
                    this.follow(Link::Url(url.clone()), window, cx);
                    cx.notify();
                },
            )));
        }
        items.push(
            menu_item("business-bar-remove", "menu_block", remove, scale).text_color(c("attentionButtonFg")).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.business.bars.menu = None;
                    this.business_bar_do(chat, None, cx)
                }),
            ),
        );
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.business.bars.menu = None;
            cx.notify();
        });
        Some(popup(at, items, close))
    }

    /// Stops the bot in this chat or lets it go on, or takes the chat away from it.
    fn business_bar_do(&mut self, chat: i64, pause: Option<bool>, cx: &mut Context<Self>) {
        // Another chat may have been opened under the press.
        if self.selected != Some(chat) {
            return;
        }
        let Some(client) = self.client() else {
            match (pause, self.business.bars.known.get_mut(&chat)) {
                (Some(pause), Some(bar)) => bar.is_bot_paused = pause,
                _ => drop(self.business.bars.known.remove(&chat)),
            }
            return cx.notify();
        };
        if !self.business.bars.busy.insert(chat) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match pause {
                Some(pause) => functions::toggle_business_connected_bot_chat_is_paused(chat, pause, client).await,
                None => functions::remove_business_connected_bot_from_chat(chat, client).await,
            };
            // The bar itself changes when TDLib tells of it: nothing is shown
            // as done before it is.
            let _ = this.update(cx, |this, cx| {
                this.business.bars.busy.remove(&chat);
                if let Err(error) = result {
                    this.notify_user(explained(&error), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::business::recipients::Chats;

    #[test]
    fn names_of_bots_are_read_out_of_links() {
        for typed in ["shop_bot", " @shop_bot ", "t.me/shop_bot", "https://t.me/shop_bot?start=1", "http://telegram.me/shop_bot/"] {
            assert_eq!(username(typed), Some("shop_bot"), "{typed}");
        }
        for typed in ["", "@", "bot", "1shop", "shop bot", "https://example.com/shop_bot", "shop-bot", "магазин"] {
            assert_eq!(username(typed), None, "{typed}");
        }
    }

    #[test]
    fn every_right_has_a_switch_of_its_own() {
        let mut all = Rights::default();
        let mut count = 0;
        for (id, _, flag) in RIGHTS.iter().flat_map(|(_, rights)| rights.iter()) {
            assert!(!std::mem::replace(flag(&mut all), true), "{id} is there already");
            count += 1;
        }
        assert_eq!(count, 14);
        // All the fields by name: a new one does not compile here.
        let whole = Rights {
            can_reply: true,
            can_read_messages: true,
            can_delete_sent_messages: true,
            can_delete_all_messages: true,
            can_edit_name: true,
            can_edit_bio: true,
            can_edit_profile_photo: true,
            can_edit_username: true,
            can_view_gifts_and_stars: true,
            can_sell_gifts: true,
            can_change_gift_settings: true,
            can_transfer_and_upgrade_gifts: true,
            can_transfer_stars: true,
            can_manage_stories: true,
        };
        assert!(all == whole);
        // A new bot has none of them.
        assert!(Bot::nobody().rights == Rights::default());
    }

    #[test]
    fn a_broken_line_does_not_say_that_there_is_nobody() {
        let error = |code, message: &str| types::Error { code, message: message.into() };
        assert_eq!(not_found(&error(400, "USERNAME_NOT_OCCUPIED")), Found::Missing);
        for (code, message) in [(429, "Too Many Requests: retry after 5"), (500, "Request aborted"), (400, "FLOOD_WAIT_5")] {
            assert!(matches!(not_found(&error(code, message)), Found::Failed(_)), "{message}");
        }
    }

    #[test]
    fn giving_away_is_warned_of() {
        let right = |id: &str| RIGHTS.iter().flat_map(|(_, rights)| rights.iter()).find(|right| right.0 == id).unwrap();
        let none = Rights::default();
        assert_eq!(warning(&none, right("business-bot-reply")), None);
        assert_eq!(warning(&none, right("business-bot-sell")), Some("lng_chatbots_warning_gifts_text"));
        assert_eq!(warning(&none, right("business-bot-transfer")), Some("lng_chatbots_warning_gifts_text"));
        assert_eq!(warning(&none, right("business-bot-stars")), Some("lng_chatbots_warning_stars_text"));
        assert_eq!(warning(&none, right("business-bot-username")), Some("lng_chatbots_warning_username_text"));
        let stars = Rights { can_transfer_stars: true, ..Rights::default() };
        assert_eq!(warning(&stars, right("business-bot-sell")), Some("lng_chatbots_warning_both_text"));
        let gifts = Rights { can_sell_gifts: true, ..Rights::default() };
        assert_eq!(warning(&gifts, right("business-bot-stars")), Some("lng_chatbots_warning_both_text"));
    }

    #[test]
    fn a_bot_is_sent_with_the_chats_and_the_rights_it_was_given() {
        assert!(Bot::nobody().wire().is_none());
        let some = Who {
            all_but: false,
            included: Chats { users: vec![1], ..Chats::default() },
            excluded: Chats { users: vec![2], ..Chats::default() },
        };
        let bot = Bot { user: Some(9), who: some, rights: Rights { can_reply: true, ..Rights::default() }, ..Bot::default() };
        let sent = bot.wire().unwrap();
        assert!(sent.rights.can_reply && !sent.rights.can_transfer_stars && !sent.recipients.exclude_selected);
        assert_eq!((&sent.recipients.chat_ids, &sent.recipients.excluded_chat_ids), (&vec![1], &vec![2]));
        assert_eq!(Bot::read(sent.clone()).wire(), Some(sent));
        // Nothing is sent for nobody: it would be refused, or taken for everybody.
        assert!(Bot { who: Who::default(), ..bot.clone() }.wrong().is_some() && bot.wrong().is_none());
        // What is found and not added is not connected.
        let found = Bot { found: Found::Bot(9), ..Bot::nobody() };
        assert!(found.is_left_out() && found.wire().is_none());
    }
}
