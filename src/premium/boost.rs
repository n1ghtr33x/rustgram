//! Boosts: how far a chat is from its next level, what each level brings,
//! and giving it a boost. A boost that is given to another chat is only
//! taken from there after a question with the name of that chat.
//! ui/boxes/boost_box.cpp, boxes/peers/replace_boost_box.cpp

use super::{Sheet, draw, link_field};
use crate::{
    kit::{
        emoji,
        icons::icon,
        lang::{say, t, tf, tn},
        theme::c,
    },
    messages::reactions::pixels,
    settings::account::explain,
    stars::sheet::{Bill, Page, Paying, Verdict, WIDE, cross, title, verdict},
    telegram::model,
    ui::{Rustgram, avatar, key_stop},
};
use gpui::{Context, Div, FontWeight, SharedString, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// The box about the boosts of one chat
#[derive(Clone, Default)]
pub struct Boosts {
    chat: i64,
    status: Option<types::ChatBoostStatus>,
    features: Option<types::ChatBoostFeatures>,
    link: String,
    /// The user wanted something that needs a level: AskBoostReason
    need: Option<Need>,
    /// What stands in the box in place of the levels
    ask: Option<Ask>,
}

/// Something that a chat may have only from some level on: AskBoostReason
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    /// No advertisements in a channel
    Ads,
    /// A colour or an icon, and the level for it
    Color(i32),
    Status,
    Wallpaper,
    /// Posts are translated for everybody
    Translate,
}

impl Need {
    fn level(self, features: &types::ChatBoostFeatures) -> i32 {
        match self {
            Self::Ads => features.min_sponsored_message_disable_boost_level,
            Self::Color(level) => level,
            Self::Status => features.min_emoji_status_boost_level,
            Self::Wallpaper => features.min_custom_background_boost_level,
            Self::Translate => features.min_automatic_translation_boost_level,
        }
    }

    /// The title and the text of AskBoostBox, with the level
    fn words(self, group: bool, features: &types::ChatBoostFeatures) -> (String, String) {
        let (title, text) = match (self, group) {
            (Self::Ads, _) => ("lng_boost_channel_title_cpm", "lng_boost_channel_needs_level_cpm"),
            (Self::Color(_), _) => ("lng_boost_channel_title_color", "lng_boost_channel_needs_level_color"),
            (Self::Status, true) => ("lng_boost_channel_title_status", "lng_boost_group_needs_level_status"),
            (Self::Status, false) => ("lng_boost_channel_title_status", "lng_boost_channel_needs_level_status"),
            (Self::Wallpaper, true) => ("lng_boost_channel_title_wallpaper", "lng_boost_group_needs_level_wallpaper"),
            (Self::Wallpaper, false) => ("lng_boost_channel_title_wallpaper", "lng_boost_channel_needs_level_wallpaper"),
            (Self::Translate, _) => ("lng_boost_channel_title_autotranslate", "lng_boost_channel_needs_level_autotranslate"),
        };
        (t(title).into(), tn(text, self.level(features).into(), &[]))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// All boosts are given to others: which ones to take from there
    Take(Vec<Taken>),
    Tell(Why),
}

/// Why no boost can be given
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    Already,
    /// The user has no Premium
    Premium,
    /// It was a gift, so there are no boosts with it
    Gifted,
}

/// A boost that another chat has
#[derive(Clone, Debug, Default, PartialEq)]
struct Taken {
    slot: i32,
    chat: i64,
    name: String,
    group: bool,
    /// It cannot be taken away before this moment.
    wait: i64,
    chosen: bool,
}

/// What a press on the button leads to: ParseForChannelBoostSlots, applyBoost
fn next(slots: &[types::ChatBoostSlot], chat: i64, now: i64, premium: bool) -> Result<i32, Ask> {
    let ready = |slot: &&types::ChatBoostSlot| i64::from(slot.cooldown_until_date) <= now;
    if let Some(slot) = slots.iter().filter(ready).find(|slot| slot.currently_boosted_chat_id == 0) {
        return Ok(slot.slot_id);
    }
    let others = slots.iter().filter(|slot| ![0, chat].contains(&slot.currently_boosted_chat_id));
    let mut others: Vec<Taken> = others
        .map(|slot| Taken {
            slot: slot.slot_id,
            chat: slot.currently_boosted_chat_id,
            wait: if ready(&slot) { 0 } else { slot.cooldown_until_date.into() },
            ..Taken::default()
        })
        .collect();
    others.sort_by_key(|one| one.wait);
    if let [one] = &mut others[..] {
        one.chosen = one.wait == 0;
    }
    Err(match () {
        _ if !others.is_empty() => Ask::Take(others),
        _ if slots.iter().any(|slot| slot.currently_boosted_chat_id == chat) => Ask::Tell(Why::Already),
        _ if !premium => Ask::Tell(Why::Premium),
        _ => Ask::Tell(Why::Gifted),
    })
}

/// Whether the boosts are still where the question has shown them to be, and
/// may be taken from there.
fn still(slots: &[types::ChatBoostSlot], chosen: &[(i32, i64)], now: i64) -> bool {
    !chosen.is_empty()
        && chosen.iter().all(|(id, chat)| {
            let found = slots.iter().find(|slot| slot.slot_id == *id);
            found.is_some_and(|slot| slot.currently_boosted_chat_id == *chat && i64::from(slot.cooldown_until_date) <= now)
        })
}

/// What the line over the levels shows: AdjustByReached. The level on its
/// left, the boosts, and those of both levels.
#[derive(Debug, PartialEq)]
struct Shown {
    level: i32,
    count: i32,
    from: i32,
    to: i32,
}

impl Shown {
    fn of(status: &types::ChatBoostStatus) -> Self {
        let (count, from, to) = (status.boost_count, status.current_level_boost_count, status.next_level_boost_count);
        if to <= from || count == from && !status.applied_slot_ids.is_empty() {
            let all = count.max(from).max(1);
            return Self { level: (status.level - 1).max(0), count: all, from: 0, to: all };
        }
        let count = count.max(from);
        Self { level: status.level, count, from, to: to.max(count + 1) }
    }

    /// FillBoostLimit: the words at the ends always have room.
    fn part(&self, room: f32) -> f32 {
        const WORDS: f32 = 76.; // "Level 99" with premiumLineTextSkip around it
        let (count, index) = ((self.to - self.from) as f32, (self.count - self.from) as f32);
        match () {
            _ if index <= 0. => 0.,
            _ if index >= count => 1.,
            _ if count == 2. => 0.5,
            _ => {
                let first = (room / count).max(WORDS);
                let other = (room - 2. * first) / (count - 2.);
                (first + (index - 1.) * other) / room
            }
        }
    }
}

/// FillBoostLimit: the line to the next level with the boosts over it
pub fn graph(status: &types::ChatBoostStatus, room: f32) -> Div {
    let shown = Shown::of(status);
    let part = shown.part(room);
    let (left, right) = (level(shown.level), level(shown.level + 1));
    let bubble = draw::bubble("limits_boost", &shown.count.to_string(), part, room, &draw::BOOST);
    div().child(bubble).child(draw::line((&left, ""), ("", &right), part, true))
}

fn level(level: i32) -> String {
    tn("lng_boost_level", level.into(), &[])
}

/// AddFeaturesList: what the chat may do on one level, with the signs
fn gains(one: &types::ChatBoostLevelFeatures, group: bool) -> Vec<(&'static str, String)> {
    let by = |channel: &'static str, other: &'static str| if group { other } else { channel };
    let some = |key: &'static str, count: i32| (count > 0).then(|| tn(key, count.into(), &[]));
    let word = |key: &'static str, on: bool| on.then(|| t(key).to_string());
    let (channel, group) = (!group, group);
    let all = [
        ("settings_feature_off_sponsored", word("lng_channel_earn_off", one.can_disable_sponsored_messages)),
        (
            "settings_feature_custombg",
            word(by("lng_feature_custom_background_channel", "lng_feature_custom_background_group"), one.can_set_custom_background),
        ),
        (
            "settings_feature_wallpaper",
            some(by("lng_feature_backgrounds_channel", "lng_feature_backgrounds_group"), one.chat_theme_background_count),
        ),
        ("settings_feature_status", word("lng_feature_emoji_status", one.can_set_emoji_status)),
        (
            "settings_feature_profile_cover",
            word(by("lng_feature_profile_icon_channel", "lng_feature_profile_icon_group"), one.can_set_profile_background_custom_emoji),
        ),
        (
            "settings_feature_color_profile",
            some(by("lng_feature_profile_color_channel", "lng_feature_profile_color_group"), one.profile_accent_color_count),
        ),
        ("settings_feature_links2", word("lng_feature_link_emoji", channel && one.can_set_background_custom_emoji)),
        ("settings_feature_links", some("lng_feature_link_style_channel", if channel { one.accent_color_count } else { 0 })),
        ("settings_feature_color_names", some("lng_feature_name_color_channel", if channel { one.title_color_count } else { 0 })),
        ("settings_feature_reactions", some("lng_feature_reactions", if channel { one.custom_emoji_reaction_count } else { 0 })),
        ("settings_feature_stories", some("lng_feature_stories", one.story_per_day_count)),
        ("menu_translate", word("lng_feature_autotranslate", channel && one.can_enable_automatic_translation)),
        ("settings_feature_voice", word("lng_feature_transcribe", group && one.can_recognize_speech)),
        ("settings_feature_emoji_pack", word("lng_feature_custom_emoji_pack", group && one.can_set_custom_emoji_sticker_set)),
    ];
    all.into_iter().filter_map(|(sign, text)| Some((sign, text?))).collect()
}

async fn slots(client: i32) -> Result<Vec<types::ChatBoostSlot>, types::Error> {
    match functions::get_available_chat_boost_slots(client).await {
        Ok(enums::ChatBoostSlots::ChatBoostSlots(found)) => Ok(found.slots),
        // Lost on the way
        Err(error) if verdict(&error, true) == Verdict::Unknown => Err(error),
        // People without Premium have none, that is not an error.
        Err(_) => Ok(Vec::new()),
    }
}

/// How a press has ended
enum End {
    Given,
    Asks(Ask),
    /// Whether the boost itself was on its way, so that nobody knows
    Failed(types::Error, bool),
}

impl End {
    /// What has become of the boosts has to be read before the next press.
    fn sent(&self) -> bool {
        matches!(self, Self::Given | Self::Failed(_, true))
    }
}

async fn status_of(chat: i64, client: i32) -> Result<types::ChatBoostStatus, types::Error> {
    functions::get_chat_boost_status(chat, client).await.map(|enums::ChatBoostStatus::ChatBoostStatus(status)| status)
}

/// The box has the new state, or pays nothing more before it has it.
fn learn(bill: &mut Bill, now: Result<types::ChatBoostStatus, types::Error>) {
    bill.found(now.is_ok());
    match (&mut bill.page, now) {
        (Page::Premium(sheet), Ok(status)) => {
            if let Sheet::Boost(boosts) = &mut **sheet {
                boosts.status = Some(status);
            }
        }
        (_, Ok(_)) => {}
        (_, Err(error)) => {
            bill.lost = true;
            bill.tell_unread(explain(&error.message));
        }
    }
}

impl Rustgram {
    fn boosts(&mut self, serial: u64) -> Option<&mut Boosts> {
        match &mut self.star_bill(serial)?.page {
            Page::Premium(sheet) => match &mut **sheet {
                Sheet::Boost(boosts) => Some(boosts),
                _ => None,
            },
            _ => None,
        }
    }

    /// The box with the level of a chat and the button that boosts it
    pub fn ask_boosts(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.boost_open(Boosts { chat, ..Boosts::default() }, window, cx);
    }

    /// AskBoostBox: something needs a higher level of this chat.
    pub fn boost_need(&mut self, chat: i64, need: Need, window: &mut Window, cx: &mut Context<Self>) {
        self.boost_open(Boosts { chat, need: Some(need), ..Boosts::default() }, window, cx);
    }

    /// CheckBoostLevel: goes on if the chat has the level, or asks for boosts.
    pub fn boost_gate(
        &mut self,
        chat: i64,
        need: Need,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(client) = self.client() else {
            return match need.level(&made_up()) <= self.boost_example(chat).level {
                true => then(self, window, cx),
                false => self.boost_need(chat, need, window, cx),
            };
        };
        let (channel, was) = (self.is_channel(chat), self.manage().map(|manage| manage.chat));
        cx.spawn_in(window, async move |this, cx| {
            let status = functions::get_chat_boost_status(chat, client).await;
            let features = functions::get_chat_boost_features(channel, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The answer belongs to the page that has asked.
                if this.manage().map(|manage| manage.chat) != was {
                    return;
                }
                match (status, features) {
                    (Ok(status), Ok(features)) => {
                        let enums::ChatBoostStatus::ChatBoostStatus(status) = status;
                        let enums::ChatBoostFeatures::ChatBoostFeatures(features) = features;
                        match need.level(&features) <= status.level {
                            true => then(this, window, cx),
                            false => this.boost_need(chat, need, window, cx),
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => this.notify_user(explain(&error.message), cx),
                }
            });
        })
        .detach();
    }

    fn boost_open(&mut self, mut boosts: Boosts, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let chat = boosts.chat;
        let Some(client) = self.client() else {
            boosts.status = Some(self.boost_example(chat));
            boosts.features = Some(made_up());
            boosts.link = "https://t.me/example?boost".into();
            return self.premium_open(Sheet::Boost(boosts), window, cx);
        };
        let serial = self.star_open(Page::Premium(Box::new(Sheet::Boost(boosts))), window, cx);
        self.boost_load(serial, chat, client, cx);
    }

    /// Asks how things stand. Nothing of it changes anything.
    fn boost_load(&mut self, serial: u64, chat: i64, client: i32, cx: &mut Context<Self>) {
        let channel = self.is_channel(chat);
        cx.spawn(async move |this, cx| {
            let status = status_of(chat, client).await;
            let features = functions::get_chat_boost_features(channel, client).await;
            let link = functions::get_chat_boost_link(chat, client).await;
            let _ = this.update(cx, |this, cx| {
                match status {
                    Ok(status) => {
                        if let Some(boosts) = this.boosts(serial) {
                            boosts.status = Some(status);
                        }
                    }
                    Err(error) => this.star_unread(serial, &error, cx),
                }
                if let Some(boosts) = this.boosts(serial) {
                    if let Ok(enums::ChatBoostFeatures::ChatBoostFeatures(found)) = features {
                        boosts.features = Some(found);
                    }
                    if let Ok(enums::ChatBoostLink::ChatBoostLink(found)) = link {
                        boosts.link = found.link;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The main button. It gives a boost that is free. All others are first
    /// asked about, and the next press takes them.
    pub fn premium_boost(&mut self, serial: u64, boosts: Boosts, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, premium) = (boosts.chat, self.has_premium());
        let chosen: Option<Vec<(i32, i64)>> = match &boosts.ask {
            None if boosts.need.is_some() && !boosts.link.is_empty() => return self.premium_copy(boosts.link, cx),
            None if !boosts.may_boost() => return self.star_close(serial, window, cx),
            None => None,
            Some(Ask::Take(from)) => Some(from.iter().filter(|one| one.chosen).map(|one| (one.slot, one.chat)).collect()),
            Some(Ask::Tell(Why::Premium)) if self.premium_offered() => return self.premium_page(window, cx),
            Some(Ask::Tell(_)) => return self.boost_back(serial, cx),
        };
        if chosen.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        let now = model::now();
        let decide = move |slots: &[types::ChatBoostSlot]| match &chosen {
            None => next(slots, chat, now, premium).map(|slot| vec![slot]),
            Some(chosen) if still(slots, chosen, now) => Ok(chosen.iter().map(|(slot, _)| *slot).collect()),
            // Something has changed since the question, so it is asked anew.
            Some(_) => next(slots, chat, now, premium).map_or_else(Err, |_| Err(Ask::Tell(Why::Already))),
        };
        let Some(client) = self.client() else {
            let end = match decide(&self.premium.slots) {
                Ok(given) => {
                    for slot in self.premium.slots.iter_mut().filter(|slot| given.contains(&slot.slot_id)) {
                        slot.currently_boosted_chat_id = chat;
                    }
                    End::Given
                }
                Err(mut ask) => {
                    if let Ask::Take(from) = &mut ask {
                        for one in from {
                            (one.name, one.group) = (self.chat_name(one.chat), !self.is_channel(one.chat));
                        }
                    }
                    End::Asks(ask)
                }
            };
            return self.boost_ended(serial, &boosts, end, cx);
        };
        // In another window too, and for another chat: which boosts are free is
        // known only when the last press is answered.
        let Some(paying) = Paying::of(client, "boost".into()) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let give = async move {
            let found = match slots(client).await {
                Ok(found) => found,
                Err(error) => return End::Failed(error, false),
            };
            let given = match decide(&found) {
                Ok(given) => given,
                Err(mut ask) => {
                    if let Ask::Take(from) = &mut ask {
                        for one in from {
                            if let Ok(enums::Chat::Chat(chat)) = functions::get_chat(one.chat, client).await {
                                one.name = chat.title;
                                one.group = !matches!(chat.r#type, enums::ChatType::Supergroup(kind) if kind.is_channel);
                            }
                        }
                    }
                    return End::Asks(ask);
                }
            };
            // PLACE OF PAYMENT: a boost of the user goes to this chat.
            match functions::boost_chat(chat, given, client).await {
                Ok(_) => End::Given,
                Err(error) => End::Failed(error, true),
            }
        };
        // The button waits for the new state too: one more press before that
        // would give one more boost.
        let request = async move {
            let _paying = paying;
            let end = give.await;
            let now = if end.sent() { Some(status_of(chat, client).await) } else { None };
            (end, now)
        };
        self.star_wait(serial, request, window, cx, move |this, (end, now), _, cx| {
            this.boost_ended(serial, &boosts, end, cx);
            if let (Some(bill), Some(now)) = (this.star_bill(serial), now) {
                learn(bill, now);
            }
        });
    }

    /// The state could not be read after a boost. The press asks for it, and
    /// gives nothing.
    pub fn boost_reread(&mut self, serial: u64, boosts: &Boosts, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, Some(client)) = (boosts.chat, self.client()) else { return };
        self.star_wait(serial, status_of(chat, client), window, cx, move |this, now, _, _| {
            if let Some(bill) = this.star_bill(serial) {
                learn(bill, now);
            }
        });
    }

    fn boost_ended(&mut self, serial: u64, was: &Boosts, end: End, cx: &mut Context<Self>) {
        let ask = match end {
            End::Given => {
                let (chat, name) = (was.chat, self.chat_name(was.chat));
                if self.client().is_none() {
                    let status = self.boost_example(chat);
                    if let Some(boosts) = self.boosts(serial) {
                        boosts.status = Some(status);
                    }
                }
                self.notify_user(match &was.ask {
                    Some(Ask::Take(from)) => moved(from),
                    _ => tf("lng_boost_channel_you_title", &[("channel", &name)]),
                }, cx);
                None
            }
            End::Asks(ask) => Some(ask),
            End::Failed(error, true) => {
                self.premium_failed(serial, &error, cx);
                None
            }
            // Nothing was sent yet.
            End::Failed(error, false) => return self.star_tell(serial, explain(&error.message), cx),
        };
        if let Some(bill) = self.star_bill(serial) {
            // The question came under the mouse: it is read before it is answered.
            bill.since = std::time::Instant::now();
        }
        if let Some(boosts) = self.boosts(serial) {
            boosts.ask = ask;
        }
        cx.notify();
    }

    fn boost_back(&mut self, serial: u64, cx: &mut Context<Self>) {
        if let Some(boosts) = self.boosts(serial) {
            boosts.ask = None;
        }
        cx.notify();
    }

    pub fn boost_box(&self, bill: &Bill, boosts: &Boosts, cx: &mut Context<Self>) -> Div {
        let group = !self.is_channel(boosts.chat);
        let body = match &boosts.ask {
            Some(Ask::Take(from)) => self.boost_take(bill, boosts, from, cx),
            Some(Ask::Tell(why)) => boost_told(*why, group),
            None => self.boost_levels(boosts, group, cx),
        };
        let label = match &boosts.ask {
            Some(Ask::Take(from)) if from.len() == 1 && from[0].wait == 0 => t("lng_boost_now_replace"),
            Some(Ask::Take(_)) => t("lng_boost_reassign_button"),
            Some(Ask::Tell(Why::Premium)) if self.premium_offered() => t("lng_boost_error_premium_yes"),
            Some(Ask::Tell(_)) => t("lng_box_ok"),
            None if boosts.need.is_some() && !boosts.link.is_empty() => t("lng_boost_channel_ask_button"),
            None if !boosts.may_boost() => t("lng_box_ok"),
            None if boosts.mine() > 0 => t("lng_boost_again_button"),
            None if group => t("lng_boost_group_button"),
            None => t("lng_boost_channel_button"),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .child(body)
            .child(self.star_button(bill, label, cx))
            .child(cross(bill.serial, cx))
    }

    fn boost_levels(&self, boosts: &Boosts, group: bool, cx: &mut Context<Self>) -> Div {
        let Some(status) = &boosts.status else {
            let wait = crate::kit::anim::infinite_radial("boost-wait", 32., 3., c("windowActiveTextFg"));
            return div().h(px(180.)).flex().items_center().justify_center().child(wait);
        };
        let room = WIDE - 2. * 24.; // boxRowPadding
        let graph = div().pt(px(37.)).px(px(24.)).child(graph(status, room)); // boostSkipTop
        let name = self.chat_name(boosts.chat);
        let (head, text) = match (boosts.need, &boosts.features) {
            (Some(need), Some(features)) => {
                let (title, text) = need.words(group, features);
                (title, format!("{text}\n\n{}", t(if group { "lng_boost_group_ask" } else { "lng_boost_channel_ask" })))
            }
            _ => boosts.words(status, &name, group),
        };
        let mine = boosts.mine();
        let again = (mine > 1 && boosts.need.is_none()).then(|| {
            div()
                .px(px(7.))
                .rounded_full()
                .bg(c("premiumButtonBg2"))
                .text_color(c("premiumButtonFg"))
                .text_size(px(13.))
                .child(format!("x{mine}"))
        });
        let admin = self.may_manage(boosts.chat) || boosts.need.is_some();
        let first = status.level + i32::from(status.next_level_boost_count > 0);
        let gives = boosts.features.iter().flat_map(|found| &found.features);
        let gives = gives.filter(|one| one.level >= first.max(1)).map(|one| {
            let label = if one.level == first { tn("lng_boost_level_unlocks", first.into(), &[]) } else { level(one.level) };
            let rows = gains(one, group).into_iter().map(|(sign, text)| {
                // boostFeaturePadding and boostFeatureLabel
                div().relative().pl(px(64.)).pr(px(24.)).py(px(10.)).child(emoji::rich(&text)).child(
                    icon(sign, c("windowBgActive"), pixels()).absolute().left(px(28.)).top(px(8.)),
                )
            });
            div().child(level_head(label)).children(rows)
        });
        let link = (admin && !boosts.link.is_empty())
            .then(|| link_field("boost-link", boosts.link.clone(), cx).mt(px(12.)).mb(px(4.)));
        // boostBoxMaxHeight with the button below it
        div().child(div().id("boost-levels").max_h(px(crate::ui::list_room(110., 430.))).overflow_y_scroll().child(
            div()
                .flex()
                .flex_col()
                .child(graph)
                .child(div().flex().justify_center().items_center().gap(px(6.)).child(title(&head).mt(px(32.)).px(px(6.))).children(
                    again.map(|el| el.mt(px(32.))),
                ))
                .child(div().mt(px(5.)).mb(px(6.)).px(px(24.)).text_center().line_height(px(20.)).child(emoji::rich(&text)))
                .children(link)
                .children(gives),
        ))
    }

    /// ReassignBoostSingleBox and ReassignBoostsBox
    fn boost_take(&self, bill: &Bill, boosts: &Boosts, from: &[Taken], cx: &mut Context<Self>) -> Div {
        let (serial, name) = (bill.serial, self.chat_name(boosts.chat));
        let face = |id: i64, name: &str| avatar(id, name, self.star_photo(id).as_ref(), 60.);
        let chosen = from.iter().filter(|one| one.chosen);
        // CreateUserpicsTransfer: those that lose it, and the one that gets it
        let over = div()
            .pt(px(36.))
            .pb(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .children(chosen.enumerate().map(|(at, one)| div().when(at > 0, |el| el.ml(px(-36.))).child(face(one.chat, &one.name))))
            .when(from.iter().any(|one| one.chosen), |el| {
                el.child(div().mx(px(9.)).child(icon("stories_next", c("windowSubTextFg"), pixels())))
            })
            .child(div().relative().child(face(boosts.chat, &name)).child(
                div()
                    .absolute()
                    .right(px(-4.))
                    .bottom(px(-2.))
                    .p(px(3.))
                    .rounded_full()
                    .border_2()
                    .border_color(c("boxBg"))
                    .bg(c("premiumButtonBg2"))
                    .child(icon("stories_boost_mini", c("premiumButtonFg"), pixels())),
            ));
        let box_ = div().flex().flex_col().child(over);
        let text = |words: String| div().px(px(24.)).text_center().line_height(px(20.)).child(emoji::rich(&words));
        if let [one] = from
            && one.wait == 0
        {
            let (from, to) = (format!("**{}**", one.name), format!("**{name}**"));
            return box_.child(text(tf("lng_boost_now_instead", &[("channel", &from), ("other", &to)])));
        }
        let count = self.premium.most.get("premium_gift_boost_count").copied().unwrap_or(0).max(1);
        let gift = tn("lng_boost_reassign_gift", count, &[]);
        let now = model::now();
        let rows = from.iter().enumerate().map(|(at, one)| {
            let (told, color) = match one.wait {
                0 => (own_date(one), "windowSubTextFg"),
                until => (say("lng_boost_available_in", &[("duration", &model::duration((until - now).max(0) as i32))]), "windowSubTextFg"),
            };
            key_stop(div().id(("boost-take", at)), "windowBgOver")
                .mx(px(8.))
                .px(px(16.))
                .h(px(52.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(6.))
                .when(one.wait > 0, |el| el.opacity(0.6))
                .when(one.wait == 0, |el| el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))))
                .child(avatar(one.chat, &one.name, self.star_photo(one.chat).as_ref(), 40.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&one.name)))
                        .child(div().text_color(c(color)).child(told)),
                )
                .child(crate::kit::toggles::check(one.chosen, pixels()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // What is on its way does not change any more.
                    if this.star_bill(serial).is_none_or(|bill| bill.busy.is_some()) {
                        return;
                    }
                    let Some(Ask::Take(from)) = this.boosts(serial).and_then(|boosts| boosts.ask.as_mut()) else { return };
                    match from.get_mut(at) {
                        Some(one) if one.wait == 0 => one.chosen = !one.chosen,
                        _ => {
                            let text = tn("lng_boost_available_in_toast", count, &[]).replace("**", "");
                            return this.notify_user(text, cx);
                        }
                    }
                    cx.notify();
                }))
        });
        box_.child(div().text_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t("lng_boost_reassign_title")))
            .child(text(tf("lng_boost_reassign_text", &[("channel", &format!("**{name}**")), ("gift", &gift)])).mt(px(6.)))
            .child(div().id("boost-others").mt(px(10.)).max_h(px(220.)).overflow_y_scroll().children(rows))
    }

    pub(super) fn boost_example(&mut self, chat: i64) -> types::ChatBoostStatus {
        if self.premium.slots.is_empty() && !self.premium.free {
            let slot = |slot_id, chat, wait| types::ChatBoostSlot {
                slot_id,
                currently_boosted_chat_id: chat,
                start_date: 0,
                expiration_date: (model::now() + 90 * 86_400) as i32,
                cooldown_until_date: wait,
            };
            self.premium.slots = vec![slot(1, 0, 0), slot(2, 101, 0), slot(3, 104, 0), slot(4, 9300, (model::now() + 7_200) as i32)];
        }
        let own = self.premium.slots.iter().filter(|slot| slot.currently_boosted_chat_id == chat);
        let applied_slot_ids: Vec<i32> = own.map(|slot| slot.slot_id).collect();
        types::ChatBoostStatus {
            level: 2,
            boost_count: 7 + applied_slot_ids.len() as i32,
            applied_slot_ids,
            current_level_boost_count: 4,
            next_level_boost_count: 10,
            premium_member_count: 12,
            premium_member_percentage: 24.,
            ..Default::default()
        }
    }
}

impl Boosts {
    fn mine(&self) -> usize {
        self.status.as_ref().map_or(0, |status| status.applied_slot_ids.len())
    }

    /// Whether there is a next level
    fn may_boost(&self) -> bool {
        self.need.is_none() && self.status.as_ref().is_some_and(|status| status.next_level_boost_count > 0)
    }

    /// The title and the text of BoostBox
    fn words(&self, status: &types::ChatBoostStatus, name: &str, group: bool) -> (String, String) {
        let (mine, full) = (self.mine() > 0, status.next_level_boost_count == 0);
        let left = if full { 0 } else { (status.next_level_boost_count - status.boost_count).max(0) };
        let by = |channel: &'static str, other: &'static str| if group { other } else { channel };
        let title = match () {
            _ if mine => tf("lng_boost_channel_you_title", &[("channel", name)]),
            _ if full => t("lng_boost_channel_title_max").into(),
            _ if status.level > 0 => t(by("lng_boost_channel_title_more", "lng_boost_channel_title_more_group")).into(),
            _ => t(by("lng_boost_channel_title_first", "lng_boost_channel_title_first_group")).into(),
        };
        let text = match () {
            _ if left > 0 || !(mine || full) => {
                tn("lng_boost_channel_needs_unlock", left.into(), &[("channel", &format!("**{name}**"))])
            }
            _ if status.level == 0 => t(by("lng_boost_channel_reached_first", "lng_boost_channel_reached_first_group")).into(),
            _ => {
                let post = tn("lng_boost_channel_post_stories", status.level.into(), &[]);
                let key = by("lng_boost_channel_reached_more", "lng_boost_channel_reached_more_group");
                tn(key, status.level.into(), &[("post", &post)])
            }
        };
        (title, text)
    }
}

/// lng_boost_reassign_done: how many boosts, and from how many others
fn moved(from: &[Taken]) -> String {
    let chosen: Vec<_> = from.iter().filter(|one| one.chosen).collect();
    let mut chats: Vec<(i64, bool)> = chosen.iter().map(|one| (one.chat, one.group)).collect();
    chats.sort();
    chats.dedup();
    let groups = chats.iter().filter(|(_, group)| *group).count();
    let key = match groups {
        0 => "lng_boost_reassign_channels",
        all if all == chats.len() => "lng_boost_reassign_groups",
        _ => "lng_boost_reassign_mixed",
    };
    let others = tn(key, chats.len() as i64, &[]);
    tn("lng_boost_reassign_done", chosen.len() as i64, &[("channels", &others)])
}

fn own_date(one: &Taken) -> String {
    t(if one.group { "lng_group_status" } else { "lng_channel_status" }).into()
}

/// BoostBoxAlready, PremiumForBoostsBox and GiftedNoBoostsBox
fn boost_told(why: Why, group: bool) -> Div {
    let (head, channel, other) = match why {
        Why::Already => ("lng_boost_error_already_title", "lng_boost_error_already_text", "lng_boost_error_already_text_group"),
        Why::Premium => ("lng_boost_error_premium_title", "lng_boost_error_premium_text", "lng_boost_error_premium_text_group"),
        Why::Gifted => ("lng_boost_error_gifted_title", "lng_boost_error_gifted_text", "lng_boost_error_gifted_text_group"),
    };
    div()
        .child(crate::kit::boxes::heading(t(head)))
        .child(div().px(px(24.)).line_height(px(20.)).child(emoji::rich(t(if group { other } else { channel }))))
}

/// MakeFeaturesBadge: the level on a pill, with a line to both sides
fn level_head(label: impl Into<SharedString>) -> Div {
    let line = || div().flex_1().h(px(1.)).bg(c("windowBgRipple"));
    div()
        .px(px(24.))
        .py(px(12.)) // boostLevelBadgePadding
        .flex()
        .items_center()
        .gap(px(12.)) // boostLevelBadgeSkip
        .child(line())
        .child(
            div()
                .relative()
                .px(px(12.))
                .pt(px(4.))
                .pb(px(5.))
                .text_color(c("premiumButtonFg"))
                .font_weight(FontWeight::SEMIBOLD)
                .child(draw::gradient(13.))
                .child(div().relative().child(label.into())),
        )
        .child(line())
}

/// What the levels bring in the example
pub fn made_up() -> types::ChatBoostFeatures {
    let features = (1..=10)
        .map(|level| types::ChatBoostLevelFeatures {
            level,
            story_per_day_count: level,
            custom_emoji_reaction_count: level,
            title_color_count: if level < 5 { 7 } else { 14 },
            profile_accent_color_count: if level < 7 { 0 } else { 16 },
            accent_color_count: if level < 5 { 7 } else { 21 },
            can_set_background_custom_emoji: level >= 4,
            can_set_profile_background_custom_emoji: level >= 7,
            can_set_emoji_status: level >= 8,
            chat_theme_background_count: if level < 9 { 0 } else { 8 },
            can_set_custom_background: level >= 10,
            can_set_custom_emoji_sticker_set: level >= 4,
            can_recognize_speech: level >= 6,
            can_enable_automatic_translation: level >= 3,
            can_disable_sponsored_messages: false,
        })
        .collect();
    types::ChatBoostFeatures {
        features,
        min_background_custom_emoji_boost_level: 4,
        min_profile_background_custom_emoji_boost_level: 7,
        min_emoji_status_boost_level: 8,
        min_chat_theme_background_boost_level: 9,
        min_custom_background_boost_level: 10,
        min_custom_emoji_sticker_set_boost_level: 4,
        min_automatic_translation_boost_level: 3,
        min_speech_recognition_boost_level: 6,
        min_sponsored_message_disable_boost_level: 50,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(slot_id: i32, chat: i64, until: i32) -> types::ChatBoostSlot {
        types::ChatBoostSlot {
            slot_id,
            currently_boosted_chat_id: chat,
            cooldown_until_date: until,
            ..Default::default()
        }
    }

    #[test]
    fn a_boost_of_another_chat_is_never_taken_without_a_question() {
        // A free one goes first, wherever it stands.
        assert_eq!(next(&[slot(1, 7, 0), slot(2, 0, 0)], 5, 100, true), Ok(2));
        // All are given: it is asked about each, and nothing is chosen for the user.
        let Err(Ask::Take(from)) = next(&[slot(1, 7, 900), slot(2, 8, 0), slot(3, 5, 0)], 5, 100, true) else { panic!() };
        assert_eq!(from.iter().map(|one| (one.slot, one.chat, one.wait, one.chosen)).collect::<Vec<_>>(), [(2, 8, 0, false), (1, 7, 900, false)]);
        // The only one is what the question is about.
        assert!(matches!(next(&[slot(1, 7, 0)], 5, 100, true), Err(Ask::Take(from)) if from[0].chosen));
        assert!(matches!(next(&[slot(1, 7, 900)], 5, 100, true), Err(Ask::Take(from)) if !from[0].chosen));
        assert_eq!(next(&[slot(1, 5, 0)], 5, 100, true), Err(Ask::Tell(Why::Already)));
        assert_eq!(next(&[], 5, 100, false), Err(Ask::Tell(Why::Premium)));
        assert_eq!(next(&[], 5, 100, true), Err(Ask::Tell(Why::Gifted)));
    }

    #[test]
    fn the_button_waits_for_the_new_state() {
        let sent = [End::Given, End::Failed(types::Error { code: 500, message: String::new() }, true)];
        assert!(sent.iter().all(End::sent));
        let early = End::Failed(types::Error { code: 400, message: String::new() }, false);
        assert!(!early.sent() && !End::Asks(Ask::Tell(Why::Gifted)).sent());

        let mut bill = Bill::new(1, Page::Premium(Box::new(Sheet::Boost(Boosts::default()))));
        bill.busy = Some(std::time::Instant::now());
        learn(&mut bill, Err(types::Error { code: 500, message: "offline".into() }));
        // Nothing more is given before the state is there.
        assert!(bill.lost && bill.busy.is_none() && bill.told.is_some());
        learn(&mut bill, Ok(types::ChatBoostStatus { level: 3, ..Default::default() }));
        let Page::Premium(sheet) = &bill.page else { panic!() };
        assert!(!bill.lost && matches!(&**sheet, Sheet::Boost(boosts) if boosts.status.as_ref().is_some_and(|status| status.level == 3)));
    }

    #[test]
    fn the_answer_to_the_question_is_checked_against_telegram() {
        let slots = [slot(1, 7, 0), slot(2, 8, 900)];
        assert!(still(&slots, &[(1, 7)], 100));
        // It is given to somebody else by now, may not be moved, or is gone.
        assert!(!still(&slots, &[(1, 6)], 100) && !still(&slots, &[(2, 8)], 100) && !still(&slots, &[(3, 7)], 100));
        assert!(!still(&slots, &[(1, 7), (2, 8)], 100) && !still(&slots, &[], 100));
    }

    #[test]
    fn a_reached_level_fills_the_line() {
        let status = |boost_count, from, to, mine: bool| types::ChatBoostStatus {
            level: 2,
            boost_count,
            current_level_boost_count: from,
            next_level_boost_count: to,
            applied_slot_ids: if mine { vec![1] } else { Vec::new() },
            ..Default::default()
        };
        let shown = Shown::of(&status(7, 4, 10, false));
        assert_eq!(shown, Shown { level: 2, count: 7, from: 4, to: 10 });
        let part = shown.part(316.);
        assert!(part > 0.4 && part < 0.6, "{part}");
        // The boost of the user has just brought this level.
        assert_eq!(Shown::of(&status(4, 4, 10, true)), Shown { level: 1, count: 4, from: 0, to: 4 });
        assert_eq!(Shown::of(&status(4, 4, 10, false)).part(316.), 0.);
        assert_eq!(Shown::of(&status(20, 20, 0, false)).part(316.), 1.);
    }

    #[test]
    fn every_level_has_words_for_what_it_brings() {
        for one in &made_up().features {
            for group in [false, true] {
                let gains = gains(one, group);
                assert!(!gains.is_empty() && gains.iter().all(|(_, text)| !text.contains('{')), "{gains:?}");
            }
        }
        let taken = |chat, group| Taken { chat, group, chosen: true, ..Taken::default() };
        let text = moved(&[taken(1, false), taken(1, false), taken(2, true), Taken::default()]);
        assert!(text.contains('3') && text.contains('2'), "{text}");
    }
}
