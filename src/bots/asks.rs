//! The boxes about bots in the main window: whom or what to choose for a bot,
//! and what to allow it. ChoosePeerBox and the boxes around it. The questions
//! over the page of a mini app are in `panel`.

use crate::{
    app::lock,
    bots::{
        joining::{self, Adding, Giving},
        own::Own,
        webapp::{Gate, Join, Launch, Pending},
    },
    kit::{
        boxes::{Dialog, checkbox_of, label, label_rich},
        emoji::rich,
        input::TextInput,
        lang::{t, tf},
        theme::c,
    },
    messages::forward::finding,
    people::profile::Person,
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind},
    ui::{Rustgram, avatar},
};
use gpui::{AnyWindowHandle, Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use serde_json::json;
use std::time::Instant;
use tdlib_rs::{
    enums,
    functions,
    types::{self, ChatAdministratorRights as Rights, TargetChatTypes},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    People { bots: Option<bool>, premium: Option<bool>, most: usize },
    Chat {
        channel: bool,
        forum: Option<bool>,
        public: Option<bool>,
        own: bool,
        /// What the user has to be allowed there
        rights: Option<Box<Rights>>,
        /// What the bot gets there
        bot: Option<Box<Rights>>,
        /// The bot has to be in the group.
        inside: bool,
    },
}

/// Where the answer to a button below the composer goes
#[derive(Clone, Copy, Debug)]
pub struct Place {
    chat: i64,
    message: i64,
    button: i32,
}

/// A message that a bot has made ready for a chat
#[derive(Clone)]
pub struct Prepared {
    pub bot: i64,
    /// The window of the app
    pub serial: u64,
    pub query: i64,
    pub result: String,
    pub words: String,
    pub types: TargetChatTypes,
}

/// What a box is about
#[derive(Clone)]
pub enum Goal {
    /// People or a chat for a button below the composer
    Share(Place, Want),
    /// The same chat after the user has seen what the bot gets with it
    Sure(Place, Want, i64),
    /// A new chat for the button; its name is in the field.
    Make(Place, Want),
    Launch(Launch, Gate),
    /// A chat where the bot is asked something
    Switch { bot: i64, question: String, types: TargetChatTypes },
    Prepared(Prepared),
    /// A chat where a bot of the paper clip's menu is opened
    Menu { bot: i64, url: String, types: TargetChatTypes, hidden: bool },
    /// Passes on a game with the points of the user
    Score { chat: i64, message: i64 },
    /// Takes a bot out of the menus
    Drop { bot: i64, side: bool },
    /// A chat for a bot
    Add(Adding),
    /// The rights of a bot in the chat
    Rights(Giving),
    /// Whether it really becomes an administrator, over the box with its rights
    Certain(Giving),
    /// The bot becomes a member.
    Invite { bot: i64, chat: i64, start: String },
    Own(Own),
}

#[derive(Clone)]
pub struct Hand {
    pub goal: Goal,
    pub find: Entity<TextInput>,
    pub to: Vec<i64>,
    frame: AnyWindowHandle,
    scale: f32,
    /// Since when it can be read
    since: Instant,
}

impl Hand {
    /// What is around the list has to fit into the smallest window too.
    pub fn list_height(&self) -> f32 {
        match &self.goal {
            Goal::Prepared(_) => 170.,
            Goal::Share(..) => 220.,
            _ => 320.,
        }
    }

    /// boxWideWidth for EditAdminBox, and boxWidth
    pub fn width(&self) -> f32 {
        if matches!(self.goal, Goal::Rights(_)) { 364. } else { 320. }
    }

    /// Whether the main button has nothing to do yet: nobody is chosen, or the
    /// terms are not agreed to, which is told then.
    pub fn misses(&mut self) -> bool {
        match &mut self.goal {
            Goal::Launch(_, gate @ Gate { menu: Some(Join::Warned { .. }), agreed: false, .. }) => {
                gate.missed = true;
                true
            }
            _ => self.to.is_empty(),
        }
    }

    /// The colour of the main button
    pub fn color(&self) -> &'static str {
        if matches!(self.goal, Goal::Drop { .. }) { "attentionButtonFg" } else { "lightButtonFg" }
    }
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
            rights: ask.user_administrator_rights.clone().map(Box::new),
            bot: ask.bot_administrator_rights.clone().map(Box::new),
            inside: ask.bot_is_member,
        }
    }

    fn fits_person(&self, person: &Person, has_premium: bool) -> bool {
        let Self::People { bots, premium, .. } = self else { return false };
        bots.is_none_or(|bots| bots == person.bot) && premium.is_none_or(|premium| premium == has_premium)
    }

    /// Telegram checks the exact rights itself.
    fn fits_chat(&self, chat: &Chat, named: bool) -> bool {
        let Self::Chat { channel, forum, public, own, rights, bot, inside } = self else { return false };
        let kind = if *channel { ChatKind::Channel } else { ChatKind::Group };
        let power = &chat.power;
        chat.kind == kind
            && chat.joined
            && forum.is_none_or(|forum| forum == chat.forum)
            && public.is_none_or(|public| public == named)
            && (!own || power.owner)
            && (rights.is_none() || chat.manages || power.owner)
            && rights.as_ref().is_none_or(|rights| joining::has(power, rights))
            && (bot.is_none() || power.promote || power.owner)
            && (!inside || bot.is_some() || power.invite || power.owner)
    }

    fn title(&self) -> &'static str {
        t(match self {
            Self::People { bots: Some(true), .. } => "lng_request_bot_title",
            Self::People { most: 1, .. } => "lng_request_user_title",
            Self::People { .. } => "lng_request_users_title",
            Self::Chat { channel: true, .. } => "lng_request_channel_title",
            Self::Chat { .. } => "lng_request_group_title",
        })
    }

    /// RestrictionsText: what the user can only find out here
    fn rules(&self) -> Vec<String> {
        let one = |yes: bool, right, wrong| t(if yes { right } else { wrong }).to_string();
        match self {
            Self::People { premium, .. } => premium
                .map(|yes| one(yes, "lng_request_user_premium_yes", "lng_request_user_premium_no"))
                .into_iter()
                .collect(),
            Self::Chat { channel, forum, public, own, rights, .. } => {
                let mut rules = Vec::new();
                if let Some(yes) = public {
                    rules.push(match channel {
                        true => one(*yes, "lng_request_channel_public_yes", "lng_request_channel_public_no"),
                        false => one(*yes, "lng_request_group_public_yes", "lng_request_group_public_no"),
                    });
                }
                if let Some(yes) = forum {
                    rules.push(one(*yes, "lng_request_group_topics_yes", "lng_request_group_topics_no"));
                }
                if *own {
                    rules.push(one(*channel, "lng_request_channel_am_owner", "lng_request_group_am_owner"));
                } else if let Some(rights) = rights {
                    let words = joining::rights_words(rights, *channel);
                    if !words.is_empty() {
                        rules.push(tf("lng_request_peer_rights", &[("rights", &words)]).replace("**", ""));
                    }
                }
                rules
            }
        }
    }
}

impl Goal {
    /// How many can be chosen. Zero is for a list where the choice is the
    /// answer.
    fn most(&self) -> usize {
        match self {
            Self::Share(_, Want::People { most, .. }) => *most,
            Self::Switch { .. } | Self::Menu { .. } | Self::Add(_) => 0,
            // ShareBox takes more, but nobody passes a game on to so many.
            Self::Score { .. } => 20,
            _ => 1,
        }
    }

    fn has_list(&self) -> bool {
        matches!(
            self,
            Self::Share(..)
                | Self::Switch { .. }
                | Self::Menu { .. }
                | Self::Add(_)
                | Self::Score { .. }
                | Self::Prepared(_)
        )
    }

    fn has_field(&self) -> bool {
        self.has_list() || matches!(self, Self::Make(..) | Self::Own(_))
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

/// PeerMatchesTypes for the chats that a bot may name
fn fits(types: &TargetChatTypes, chat: &Chat, robot: bool) -> bool {
    match chat.kind {
        ChatKind::Private if robot => types.allow_bot_chats,
        ChatKind::Private => types.allow_user_chats,
        ChatKind::Group => types.allow_group_chats,
        ChatKind::Channel => types.allow_channel_chats,
    }
}

/// Words that say something and are not to be pressed
fn small(words: String) -> Div {
    div().text_color(c("windowSubTextFg")).child(crate::kit::emoji::text(&words))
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
        self.ask_goal(Goal::Share(Place { chat, message, button }, want), window, cx);
    }

    pub(super) fn ask_goal(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing opens over the page that asks for the passcode.
        if lock::on() {
            return;
        }
        let find = match &goal {
            Goal::Make(..) => self.box_field(t("lng_dlg_new_group_name"), "", window, cx),
            Goal::Own(own) => own.name.clone(),
            Goal::Rights(giving) => self.box_field(t("lng_admin_badge"), &giving.title, window, cx),
            _ => finding(cx),
        };
        // A box without a list has nothing to wait for.
        let to = if goal.has_list() { Vec::new() } else { vec![0] };
        let has_field = goal.has_field();
        let hand = Hand { goal, find, to, frame: window.window_handle(), scale: window.scale_factor(), since: Instant::now() };
        self.ask(Dialog::Hand(hand), window, cx);
        if !has_field {
            window.focus(&self.dialog_focus, cx);
        }
    }

    /// The goal of the box that is open, to change something in it
    pub(super) fn goal(&mut self) -> Option<&mut Goal> {
        match &mut self.dialog {
            Some(Dialog::Hand(hand)) => Some(&mut hand.goal),
            _ => None,
        }
    }

    fn hand_choices(&self, goal: &Goal, query: &str) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let place = |chat: &Chat| chat.lists.get(&ALL).or(chat.lists.get(&ARCHIVE)).map_or(i64::MIN, |place| place.0);
        let robot = |chat: &Chat| self.people.get(&chat.peer).is_some_and(|person| person.bot);
        // Where the user can write
        let open = |chat: &&Chat| {
            chat.secret.is_none()
                && !chat.lists.is_empty()
                && (chat.kind != ChatKind::Channel || chat.power.post)
                && (chat.joined || chat.kind == ChatKind::Private)
        };
        let mut found: Vec<(i64, i64)> = match goal {
            Goal::Share(_, want @ Want::People { .. }) => self
                .people
                .iter()
                .filter(|(id, _)| **id != self.me)
                .filter_map(|(id, person)| {
                    let talk = self
                        .chats
                        .iter()
                        .find(|chat| chat.peer == *id && chat.kind == ChatKind::Private && !chat.lists.is_empty());
                    let premium = self.badges.get(id).is_some_and(|badge| badge.premium);
                    let known = person.contact || talk.is_some();
                    let fits = known && want.fits_person(person, premium);
                    fits.then(|| (talk.map_or(i64::MIN, place), *id))
                })
                .collect(),
            Goal::Share(_, want) => {
                let names = self.td.as_ref().map(|td| &td.usernames);
                let named = |id: i64| names.is_some_and(|names| names.contains_key(&id));
                self.chats
                    .iter()
                    .filter(|chat| want.fits_chat(chat, named(chat.id)))
                    .map(|chat| (place(chat), chat.id))
                    .collect()
            }
            Goal::Switch { types, .. } | Goal::Menu { types, .. } | Goal::Prepared(Prepared { types, .. }) => self
                .chats
                .iter()
                .filter(open)
                .filter(|chat| fits(types, chat, robot(chat)))
                .map(|chat| (place(chat), chat.id))
                .collect(),
            Goal::Score { .. } => self.chats.iter().filter(open).map(|chat| (place(chat), chat.id)).collect(),
            Goal::Add(adding) => {
                self.chats.iter().filter(|chat| adding.fits(chat)).map(|chat| (place(chat), chat.id)).collect()
            }
            _ => return Vec::new(),
        };
        found.sort_by_key(|found| std::cmp::Reverse(*found));
        found
            .into_iter()
            .map(|(_, id)| id)
            .filter(|id| self.chat_name(*id).to_lowercase().contains(&query))
            .collect()
    }

    /// The field, and the list that it filters
    fn hand_list(&self, hand: &Hand, cx: &mut Context<Self>) -> Div {
        let query = hand.find.read(cx).text().to_string();
        let choices = self.hand_choices(&hand.goal, &query);
        let nothing = match &hand.goal {
            _ if !query.trim().is_empty() => "lng_blocked_list_not_found",
            Goal::Share(_, Want::People { bots: Some(true), .. }) => "lng_request_bot_no_about",
            Goal::Share(_, Want::People { .. }) => "lng_request_user_no_about",
            Goal::Share(_, Want::Chat { channel: true, .. }) => "lng_request_channel_no_about",
            Goal::Share(_, Want::Chat { .. }) => "lng_request_group_no_about",
            Goal::Add(adding) if adding.channel.is_none() => "lng_bot_no_groups",
            _ => "lng_bot_no_chats",
        };
        let field = div().pb(px(6.)).border_b_1().border_color(c("shadowFg")).child(hand.find.clone());
        let marked = hand.to.clone();
        // subtitles over the parts of the list: prepareAdminnedChats
        let list = self.picker_of(choices, t(nothing), cx, |this, id, window, cx| this.hand_pick(id, window, cx), |id, row| {
            let title = self.chat_name(id);
            let photo = self.chat(id).and_then(|chat| chat.photo.as_ref());
            let photo = photo.or_else(|| self.files.get(&self.people.get(&id)?.photo));
            let part = match (&hand.goal, self.chat(id)) {
                (Goal::Add(adding), Some(chat)) => t(adding.part(chat)),
                _ => "",
            };
            row.gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .child(avatar(id, &title, photo, 36.))
                .child(
                    div()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(crate::kit::emoji::text(&title)))
                        .when(!part.is_empty(), |el| {
                            el.child(div().truncate().text_color(c("windowSubTextFg")).child(part))
                        }),
                )
                .when(marked.contains(&id), |el| {
                    el.child(div().flex_1()).child(crate::groups::manage::mark())
                })
        });
        div().child(field).child(list.mt(px(8.)))
    }

    /// A row was pressed.
    fn hand_pick(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Hand(hand)) = &mut self.dialog else { return };
        let most = hand.goal.most();
        if most == 0 {
            let hand = Hand { to: vec![id], ..hand.clone() };
            self.close_dialog(window, cx);
            return self.hand_done(hand, window, cx);
        }
        if !toggle(&mut hand.to, id, most) {
            self.notify_user(tf("own_choose_most", &[("count", &most.to_string())]), cx);
        }
        cx.notify();
    }

    pub fn hand_box(&self, hand: &Hand, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let send = |words: &'static str| if hand.to.is_empty() { "" } else { t(words) };
        match &hand.goal {
            Goal::Share(place, want) => {
                let body = div()
                    .children(want.rules().into_iter().map(|rule| small(rule).pb(px(8.))))
                    .child(self.hand_list(hand, cx));
                let body = match want {
                    Want::Chat { channel, .. } => {
                        let words = if *channel { "lng_request_channel_create" } else { "lng_request_group_create" };
                        let make = Goal::Make(*place, want.clone());
                        body.child(
                            div()
                                .id("hand-make")
                                .mt(px(10.))
                                .cursor_pointer()
                                .text_color(c("windowActiveTextFg"))
                                .hover(|el| el.underline())
                                .child(t(words))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ask_goal(make.clone(), window, cx)
                                })),
                        )
                    }
                    Want::People { .. } => {
                        let bot = self.chat_name(place.chat);
                        body.child(small(tf("own_bot_learns", &[("bot", &bot)])).mt(px(10.)))
                    }
                };
                (want.title(), body, send("lng_request_peer_confirm_send"))
            }
            Goal::Sure(place, want, shared) => {
                let (bot, chat) = (self.chat_name(place.chat), self.chat_name(*shared));
                let names = [("bot", bot.as_str()), ("chat", chat.as_str())];
                let mut words = tf("lng_request_peer_confirm", &names);
                if let Want::Chat { channel, bot: rights, inside, .. } = want {
                    let rights = rights.as_ref().map(|rights| joining::rights_words(rights, *channel));
                    match rights.filter(|rights| !rights.is_empty()) {
                        Some(rights) => {
                            let names = [names[0], names[1], ("rights", rights.as_str())];
                            words += &format!("\n\n{}", tf("lng_request_peer_confirm_rights", &names));
                        }
                        None if *inside => {
                            words += &format!("\n\n{}", tf("lng_request_peer_confirm_add_maybe", &names));
                        }
                        None => {}
                    }
                }
                ("", label_rich(&words), t("lng_request_peer_confirm_send"))
            }
            Goal::Make(_, want) => {
                let channel = matches!(want, Want::Chat { channel: true, .. });
                let title = if channel { "lng_create_channel_title" } else { "lng_create_group_title" };
                let line = div().pb(px(6.)).border_b_2().border_color(c("activeLineFg")).child(hand.find.clone());
                let rules = want.rules().into_iter().map(|rule| small(rule).pt(px(8.)));
                (t(title), div().child(line).children(rules), t("lng_create_group_create"))
            }
            Goal::Launch(launch, gate) => self.launch_box(launch, *gate, hand.scale, cx),
            Goal::Switch { .. } => (t("lng_inline_switch_choose"), self.hand_list(hand, cx), ""),
            Goal::Menu { .. } => (t("lng_forward_choose"), self.hand_list(hand, cx), ""),
            Goal::Prepared(message) => {
                let about = tf("lng_bot_share_prepared_about", &[("bot", &self.chat_name(message.bot))]);
                let shown = div()
                    .my(px(10.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(c("msgOutBg"))
                    .text_color(c("historyTextOutFg"))
                    .id("prepared")
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .child(crate::kit::emoji::text(&message.words));
                let shown = crate::kit::scroll::scrolled("prepared-scroll", shown, |bar| bar.solid());
                // TDLib does not give the message itself.
                let warned = small(t("own_prepared_told_by_bot").into());
                let body = div().child(small(about)).child(shown).child(warned).child(self.hand_list(hand, cx));
                (t("lng_bot_share_prepared_title"), body, send("lng_send_button"))
            }
            Goal::Score { .. } => (t("lng_forward_choose"), self.hand_list(hand, cx), send("lng_send_button")),
            Goal::Drop { bot, side } => {
                let words = if *side { "lng_bot_remove_from_side_menu_sure" } else { "lng_bot_remove_from_menu_sure" };
                ("", label_rich(&tf(words, &[("bot", &self.chat_name(*bot))])), t("lng_box_remove"))
            }
            Goal::Add(adding) => {
                let title = if adding.channel.is_some() { "lng_bot_choose_chat" } else { "lng_bot_choose_group" };
                (t(title), self.hand_list(hand, cx), "")
            }
            Goal::Rights(giving) => self.giving_box(hand, giving, cx),
            Goal::Certain(giving) => {
                let words = if giving.channel { "lng_bot_sure_add_text_channel" } else { "lng_bot_sure_add_text_group" };
                ("", label_rich(&tf(words, &[("group", &format!("**{}**", self.chat_name(giving.chat)))])), t("lng_box_ok"))
            }
            Goal::Invite { chat, .. } => {
                let words = tf("lng_bot_sure_invite", &[("group", &self.chat_name(*chat))]);
                ("", label(&words), t("lng_box_ok"))
            }
            Goal::Own(own) => self.own_box(own, cx),
        }
    }

    /// FillBotUsepic and what is under it
    fn launch_box(
        &self,
        launch: &Launch,
        gate: Gate,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let name = self.chat_name(launch.bot);
        if let Some(Join::Warned { added }) = gate.menu {
            return self.terms_box(&name, gate, added, scale, cx);
        }
        let photo = self.chat(launch.bot).and_then(|chat| chat.photo.as_ref());
        let photo = photo.or_else(|| self.files.get(&self.people.get(&launch.bot)?.photo));
        let about = match gate.menu {
            None => tf("lng_profile_open_app_about", &[("terms", t("lng_profile_open_app_terms"))]),
            Some(Join::Attach) => tf("lng_bot_add_to_menu", &[("bot", &format!("**{name}**"))]),
            Some(_) => tf("lng_bot_add_to_side_menu", &[("bot", &format!("**{name}**"))]),
        };
        let face = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .pt(px(16.))
            .pb(px(12.))
            .child(avatar(launch.bot, &name, photo, 80.))
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::kit::emoji::text(&name)),
            )
            .child(small(t("own_app_learns").into()).text_center());
        let write = gate.write.map(|on| {
            let words = tf("lng_url_auth_allow_messages", &[("bot", &format!("**{name}**"))]);
            checkbox_of("app-write", rich(&words), on, scale).on_click(cx.listener(|this, _, _, cx| {
                if let Some(Goal::Launch(_, gate)) = this.goal() {
                    gate.write = gate.write.map(|on| !on);
                }
                cx.notify();
            }))
        });
        let body = div()
            .child(face)
            .child(label_rich(&about))
            .when(gate.menu.is_none(), |el| {
                el.child(
                    div()
                        .id("app-terms")
                        .mt(px(6.))
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .hover(|el| el.underline())
                        .child(t("lng_bot_terms"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_address(t("lng_mini_apps_tos_url"), cx))),
                )
            })
            .children(write);
        let action = if gate.menu.is_none() { "lng_view_button_bot_app" } else { "lng_contact_add" };
        ("", body, t(action))
    }

    /// FillDisclaimerBox: what is said about apps that are not from Telegram,
    /// and nothing goes on without a tick under it.
    fn terms_box(
        &self,
        bot: &str,
        gate: Gate,
        added: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let (before, after) = t("lng_mini_apps_disclaimer_button").split_once("{link}").unwrap_or_default();
        let link = div()
            .id("app-terms")
            .text_color(c("windowActiveTextFg"))
            .hover(|el| el.underline())
            .child(t("lng_mini_apps_disclaimer_link"))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_address(t("lng_mini_apps_tos_url"), cx)
            }));
        let words = div().flex().flex_wrap().child(before.to_string()).child(link).child(after.to_string());
        let words = words.when(gate.missed, |el| el.text_color(c("boxTextFgError")));
        let agree = checkbox_of("app-agree", words, gate.agreed, scale).on_click(cx.listener(|this, _, _, cx| {
            if let Some(Goal::Launch(_, gate)) = this.goal() {
                (gate.agreed, gate.missed) = (!gate.agreed, false);
            }
            cx.notify();
        }));
        let place = tf("lng_bot_will_be_added", &[("bot", &format!("**{bot}**"))]);
        let body = div()
            .child(label_rich(t("lng_mini_apps_disclaimer_text")))
            .child(agree)
            .when(!added, |el| el.child(label_rich(&place).mt(px(24.))));
        (t("lng_mini_apps_disclaimer_title"), body, t("lng_box_ok"))
    }

    pub fn hand_over(&mut self, hand: Hand, cx: &mut Context<Self>) {
        // What follows opens windows and other boxes.
        let this = cx.entity();
        cx.defer(move |cx| {
            let _ = hand.frame.update(cx, |_, window, cx| this.update(cx, |this, cx| this.hand_done(hand, window, cx)));
        });
    }

    /// The box was answered with a yes.
    fn hand_done(&mut self, mut hand: Hand, window: &mut Window, cx: &mut Context<Self>) {
        if lock::on() {
            return;
        }
        // A page can make a box come where the user is about to click, so the
        // first moment does not count. A list needs a choice first.
        if !hand.goal.has_list() && hand.since.elapsed() < super::panel::GRACE {
            hand.since = Instant::now();
            return self.ask(Dialog::Hand(hand), window, cx);
        }
        if let Goal::Rights(giving) = &hand.goal
            && giving.asks()
        {
            let title = hand.find.read(cx).text().trim().to_string();
            let mut giving = giving.clone();
            giving.title = title;
            self.ask(Dialog::Hand(hand), window, cx);
            return self.ask_goal(Goal::Certain(giving), window, cx);
        }
        let Hand { goal, to, find, .. } = hand;
        let first = to.first().copied().unwrap_or_default();
        match goal {
            Goal::Share(place, want @ Want::Chat { .. }) => self.ask_goal(Goal::Sure(place, want, first), window, cx),
            Goal::Share(Place { chat, message, button }, _) => {
                let Some(client) = self.client() else {
                    return self.notify_user(t("own_demo_choice").into(), cx);
                };
                let request = functions::share_users_with_bot(chat, message, button, to, false, client);
                self.attempt(t("own_telegram_did_not_accept"), cx, request);
            }
            Goal::Sure(place, _, shared) => self.share_chat(place, shared, cx),
            Goal::Make(place, want) => {
                let title = find.read(cx).text().trim().to_string();
                self.make_for_bot(place, want, title, window, cx);
            }
            Goal::Launch(launch, gate) => self.launch_agreed(launch, gate, window, cx),
            Goal::Switch { bot, question, .. } => self.ask_bot_in(first, bot, question, window, cx),
            Goal::Menu { bot, url, hidden, .. } => self.open_menu_bot(first, bot, url, hidden, window, cx),
            Goal::Prepared(message) => self.send_prepared(message, first, cx),
            Goal::Score { chat, message } => {
                let Some(client) = self.client() else { return self.notify_user(t("own_demo_choice").into(), cx) };
                for to in to {
                    let content = types::InputMessageForwarded {
                        from_chat_id: chat,
                        message_id: message,
                        in_game_share: true,
                        replace_video_start_timestamp: false,
                        new_video_start_timestamp: 0,
                        copy_options: None,
                    };
                    let content = enums::InputMessageContent::InputMessageForwarded(content);
                    self.attempt(t("own_could_not_share_the_game"), cx, async move {
                        functions::send_message(to, None, None, None, content, client).await?;
                        Ok(())
                    });
                }
                self.notify_user(t("lng_share_done").into(), cx);
            }
            Goal::Drop { bot, .. } => self.drop_menu_bot(bot, cx),
            Goal::Add(adding) => self.add_bot_to(adding, first, window, cx),
            Goal::Rights(giving) => self.give_rights(giving, find.read(cx).text().trim().into(), window, cx),
            Goal::Certain(giving) => {
                let title = giving.title.clone();
                self.give_rights(giving, title, window, cx)
            }
            Goal::Invite { bot, chat, start } => self.bring_bot(bot, chat, start, window, cx),
            Goal::Own(own) => self.save_own(own, cx),
        }
    }

    fn share_chat(&mut self, Place { chat, message, button }: Place, shared: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return self.notify_user(t("own_demo_choice").into(), cx) };
        let request = functions::share_chat_with_bot(chat, message, button, shared, false, client);
        self.attempt(t("own_telegram_did_not_accept"), cx, request);
    }

    /// Makes a chat that fits the button, and gives it to the bot.
    fn make_for_bot(&mut self, place: Place, want: Want, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Want::Chat { channel, forum, .. } = &want else { return };
        if title.is_empty() {
            return self.ask_goal(Goal::Make(place, want), window, cx);
        }
        let (channel, forum) = (*channel, *forum == Some(true));
        let Some(client) = self.client() else { return self.notify_user(t("own_demo_choice").into(), cx) };
        cx.spawn_in(window, async move |this, cx| {
            // The bot gets rights only in a supergroup.
            let made = functions::create_new_supergroup_chat(title, forum, channel, String::new(), None, 0, false, client);
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| match made {
                Ok(enums::Chat::Chat(chat)) => this.ask_goal(Goal::Sure(place, want, chat.id), window, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// An app has a message for a chat that the user chooses.
    pub(super) fn ask_prepared(&mut self, bot: i64, id: String, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        let failed = move |this: &Self, error: &str| {
            this.answer_late(serial, "prepared_message_failed", json!({ "error": error }));
        };
        // A box that is open is about something else.
        if self.web_pending.is_some() || self.dialog.is_some() {
            return failed(self, "UNKNOWN_ERROR");
        }
        let types = |all| TargetChatTypes {
            allow_user_chats: all,
            allow_bot_chats: all,
            allow_group_chats: all,
            allow_channel_chats: all,
        };
        self.web_pending = Some(Pending::Message);
        let Some(client) = self.client() else {
            let words = "Завтра в городе снег, −3°".to_string();
            let message = Prepared { bot, serial, query: 0, result: String::new(), words, types: types(true) };
            self.come_forward(window, cx);
            return self.ask_goal(Goal::Prepared(message), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_prepared_inline_message(bot, id, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let open = this.web_app.as_ref().is_some_and(|web| web.serial == serial);
                if !open || lock::on() || this.dialog.is_some() {
                    this.web_pending = None;
                    return failed(this, "UNKNOWN_ERROR");
                }
                match found {
                    Ok(enums::PreparedInlineMessage::PreparedInlineMessage(found)) => {
                        let (result, words) = super::inline::brief(&found.result);
                        let (query, types) = (found.inline_query_id, found.chat_types);
                        this.come_forward(window, cx);
                        let message = Prepared { bot, serial, query, result, words, types };
                        this.ask_goal(Goal::Prepared(message), window, cx);
                    }
                    Err(_) => {
                        this.web_pending = None;
                        failed(this, "MESSAGE_EXPIRED");
                    }
                }
            });
        })
        .detach();
    }

    fn send_prepared(&mut self, message: Prepared, chat: i64, cx: &mut Context<Self>) {
        let Prepared { serial, query, result, words, .. } = message;
        let sent = move |this: &mut Self, cx: &mut Context<Self>| {
            this.answer_late(serial, "prepared_message_sent", serde_json::Value::Null);
            this.notify_user(t("lng_share_done").into(), cx);
        };
        let Some(client) = self.client() else {
            self.add_demo_message(chat, words, None, None, None);
            return sent(self, cx);
        };
        cx.spawn(async move |this, cx| {
            let done =
                functions::send_inline_query_result_message(chat, None, None, None, query, result, false, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(_) => sent(this, cx),
                Err(error) => {
                    let answer = json!({ "error": "MESSAGE_SEND_FAILED" });
                    this.answer_late(serial, "prepared_message_failed", answer);
                    this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// The menu of the paper clip was asked to let a bot go.
    pub fn ask_drop_bot(&mut self, bot: i64, side: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_goal(Goal::Drop { bot, side }, window, cx);
    }

    /// A button of a bot that asks it something in another chat
    pub fn ask_switch(
        &mut self,
        bot: i64,
        question: String,
        types: TargetChatTypes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_goal(Goal::Switch { bot, question, types }, window, cx);
    }

    /// Where a bot can be added, and with what rights: see `joining`.
    pub(super) fn ask_adding_to(&mut self, adding: Adding, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_goal(Goal::Add(adding), window, cx);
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
        let want = |channel, own, rights: Option<Rights>, bot: Option<Rights>| Want::Chat {
            channel,
            forum: None,
            public: Some(false),
            own,
            rights: rights.map(Box::new),
            bot: bot.map(Box::new),
            inside: false,
        };
        let usual = |channel, own| want(channel, own, None, None);
        let mut chat = Chat::new(5, ChatKind::Channel, "Блог");
        chat.joined = true;
        assert!(usual(true, false).fits_chat(&chat, false));
        assert!(!usual(true, false).fits_chat(&chat, true));
        assert!(!usual(false, false).fits_chat(&chat, false));
        assert!(!usual(true, true).fits_chat(&chat, false));
        // The bot gets rights only from someone who may give them.
        let ban = Rights { can_restrict_members: true, ..Default::default() };
        chat.manages = true;
        assert!(!want(true, false, Some(ban.clone()), None).fits_chat(&chat, false));
        chat.power.ban = true;
        assert!(want(true, false, Some(ban.clone()), None).fits_chat(&chat, false));
        assert!(!want(true, false, None, Some(ban.clone())).fits_chat(&chat, false));
        chat.power.owner = true;
        assert!(want(true, true, None, Some(ban)).fits_chat(&chat, false));
        let bots = Want::People { bots: Some(true), premium: None, most: 1 };
        assert!(!bots.fits_person(&Person::default(), false));
        assert!(bots.fits_person(&Person { bot: true, ..Person::default() }, false));
    }

    #[test]
    fn a_bot_names_the_kinds_of_chats() {
        let types = TargetChatTypes { allow_group_chats: true, ..Default::default() };
        assert!(fits(&types, &Chat::new(1, ChatKind::Group, "a"), false));
        assert!(!fits(&types, &Chat::new(1, ChatKind::Private, "a"), false));
        let bots = TargetChatTypes { allow_bot_chats: true, ..Default::default() };
        assert!(fits(&bots, &Chat::new(1, ChatKind::Private, "a"), true));
        assert!(!fits(&bots, &Chat::new(1, ChatKind::Private, "a"), false));
    }

    #[test]
    fn the_user_reads_what_a_chat_has_to_be() {
        let rights = Rights { can_change_info: true, can_pin_messages: true, ..Default::default() };
        let want = Want::Chat {
            channel: false,
            forum: Some(false),
            public: Some(true),
            own: false,
            rights: Some(Box::new(rights)),
            bot: None,
            inside: false,
        };
        let rules = want.rules();
        assert_eq!(rules.len(), 3);
        assert!(rules[2].contains(t("lng_request_group_pin_messages")), "{}", rules[2]);
    }
}
