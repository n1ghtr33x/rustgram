//! Giveaways: the card of one in a chat, the card with its winners, and the
//! box that tells whether the user takes part. Nothing here joins or pays.
//! history/view/media/history_view_giveaway.cpp, GiveawayInfoBox

use super::{Sheet, lasting};
use crate::{
    kit::{
        boxes::heading,
        emoji,
        lang::{say, t, tf, tn},
        theme::{c, peer_name},
    },
    messages::reactions::Face,
    stars::{
        STAR,
        sheet::{Bill, cross},
    },
    telegram::model::{self, ChatKind, Message},
    ui::{Row, RowContext, Rustgram, avatar, picture, show_sender},
};
use gpui::{AnyElement, Context, Div, FontWeight, Hsla, SharedString, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{GiveawayInfo, GiveawayParticipantStatus as Taking, GiveawayPrize, MessageContent},
    functions,
};

/// chatGiveawayWidth without the edges of the bubble
pub const ROOM: f32 = 270.;
/// historyPageButtonHeight
pub const BUTTON: f32 = 36.;

/// What is raffled off, or was
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raffle {
    count: i32,
    /// How long Premium lasts, or how many stars are divided
    months: i32,
    stars: i64,
    /// What the channel gives besides
    extra: String,
    /// The channels to join, the one that gives first
    chats: Vec<i64>,
    /// How many more there are that are not told
    others: i32,
    fresh: bool,
    countries: Vec<String>,
    until: i64,
    over: Option<Over>,
}

/// How it ended
#[derive(Clone, Debug, Default, PartialEq)]
struct Over {
    /// The message it began with
    post: i64,
    winners: Vec<i64>,
    unclaimed: i32,
}

impl Raffle {
    pub fn read(content: &MessageContent) -> Option<Self> {
        let prize = |prize: &GiveawayPrize| match prize {
            GiveawayPrize::Premium(prize) => (prize.month_count, 0),
            GiveawayPrize::Stars(prize) => (0, prize.star_count),
        };
        match content {
            MessageContent::MessageGiveaway(m) => {
                let (told, (months, stars)) = (&m.parameters, prize(&m.prize));
                Some(Self {
                    count: m.winner_count,
                    months,
                    stars,
                    extra: told.prize_description.clone(),
                    chats: std::iter::once(told.boosted_chat_id).chain(told.additional_chat_ids.iter().copied()).collect(),
                    others: 0,
                    fresh: told.only_new_members,
                    countries: told.country_codes.clone(),
                    until: told.winners_selection_date.into(),
                    over: None,
                })
            }
            MessageContent::MessageGiveawayWinners(m) => {
                let (months, stars) = prize(&m.prize);
                Some(Self {
                    count: m.winner_count,
                    months,
                    stars,
                    extra: m.prize_description.clone(),
                    chats: vec![m.boosted_chat_id],
                    others: m.additional_chat_count,
                    fresh: m.only_new_members,
                    countries: Vec::new(),
                    until: m.actual_winners_selection_date.into(),
                    over: Some(Over {
                        post: m.giveaway_message_id,
                        winners: m.winner_user_ids.clone(),
                        unclaimed: m.unclaimed_prize_count,
                    }),
                })
            }
            _ => None,
        }
    }

    /// What the list of chats says: MediaGiveawayStart::notificationText
    pub fn title(&self) -> String {
        match &self.over {
            None => tn("lng_prizes_title", self.count.into(), &[]),
            Some(_) => t(if self.count == 1 { "lng_prizes_results_title_one" } else { "lng_prizes_results_title" }).into(),
        }
    }

    /// Those whose names stand in the card
    pub fn peers(&self) -> &[i64] {
        self.over.as_ref().map_or(&self.chats, |over| &over.winners)
    }

    fn lasts(&self) -> String {
        lasting(self.months.into(), 0)
    }

    /// The lines with the prizes
    fn prizes(&self) -> String {
        let count = i64::from(self.count);
        if self.stars == 0 {
            return tn("lng_prizes_about", count, &[("duration", &format!("**{}**", self.lasts()))]);
        }
        let amount = tn("lng_prizes_credits_about_amount", self.stars, &[]);
        match count {
            1 => tf("lng_prizes_credits_about_single", &[("amount", &amount)]),
            _ => tn("lng_prizes_credits_about", count, &[("amount", &amount)]),
        }
    }

    /// Who may take part. `kinds` tells of each channel whether it is a group.
    fn invites(&self, groups: &[bool]) -> String {
        let (group, channel) = (groups.contains(&true), groups.contains(&false));
        let key = match (self.fresh, group && channel, group) {
            (false, true, _) => "lng_prizes_participants_all_mixed",
            (false, _, true) => "lng_prizes_participants_all_group",
            (false, ..) => "lng_prizes_participants_all",
            (true, true, _) => "lng_prizes_participants_new_mixed",
            (true, _, true) => "lng_prizes_participants_new_group",
            (true, ..) => "lng_prizes_participants_new",
        };
        tn(key, self.chats.len() as i64, &[])
    }

    /// The countries one after another, by the names that are known
    fn lands(&self, names: &[(String, String)]) -> String {
        let name = |code: &String| {
            let found = names.iter().find(|(known, _)| known.eq_ignore_ascii_case(code));
            format!("{}\u{a0}{}", flag(code), found.map_or(code, |(_, name)| name))
        };
        let last = self.countries.len().saturating_sub(1);
        let all = self.countries.iter().enumerate().fold(String::new(), |all, (at, code)| match at {
            0 => name(code),
            _ => {
                let key = if at == last { "lng_prizes_countries_and_last" } else { "lng_prizes_countries_and_one" };
                tf(key, &[("countries", &all), ("country", &name(code))])
            }
        });
        if all.is_empty() { all } else { tf("lng_prizes_countries", &[("countries", &all)]) }
    }

    /// The last line of the card with the winners
    fn ending(&self, unclaimed: i32) -> String {
        match (self.stars, self.count) {
            (1.., 1) => tn("lng_prizes_credits_results_one", self.stars, &[]),
            (1.., _) => tn("lng_prizes_credits_results_all", self.stars, &[]),
            _ if unclaimed > 0 => t("lng_prizes_results_some").into(),
            (_, 1) => t("lng_prizes_results_one").into(),
            _ => t("lng_prizes_results_all").into(),
        }
    }

    /// Two cards for the example
    pub fn examples(chat: i64, others: Vec<i64>, people: Vec<i64>) -> [Self; 2] {
        let now = model::now();
        let start = Self {
            count: 5,
            months: 6,
            extra: "наклейки с логотипом".into(),
            chats: std::iter::once(chat).chain(others).collect(),
            fresh: true,
            countries: vec!["UA".into(), "DE".into(), "GB".into()],
            until: now + 3 * 86_400,
            ..Default::default()
        };
        let over = Over { post: 1, winners: people, unclaimed: 0 };
        let end = Self { count: 5, months: 6, chats: vec![chat], until: now - 3_600, over: Some(over), ..Default::default() };
        [start, end]
    }
}

/// The flag of a country as an emoji, by its two letters
pub fn flag(code: &str) -> String {
    let letter = |letter: char| char::from_u32(0x1F1E6 + (letter.to_ascii_uppercase() as u32 - 'A' as u32));
    code.chars().filter(char::is_ascii_alphabetic).filter_map(letter).collect()
}

/// What the box about a giveaway says: GiveawayInfoBox
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    title: &'static str,
    /// What the user has won, or that it was nothing
    won: Option<(String, bool)>,
    text: String,
    refunded: Option<&'static str>,
    /// The gift code that was won, or nothing
    code: String,
}

/// `name` and `group` are about the first channel, `admin` is the name of the
/// one whose admin the user is and whether that is a group.
fn about(raffle: &Raffle, info: &GiveawayInfo, name: &str, group: bool, admin: Option<(String, bool)>) -> About {
    let (over, refunded, began) = match info {
        GiveawayInfo::Ongoing(info) => (false, false, info.creation_date),
        GiveawayInfo::Completed(info) => (true, info.was_refunded, info.creation_date),
    };
    let bold = |text: &str| format!("**{text}**");
    let first = bold(if name.is_empty() { "…" } else { name });
    let unclaimed = raffle.over.as_ref().map_or(0, |over| over.unclaimed);
    let count = i64::from(raffle.count + unclaimed);
    let admins = if raffle.stars > 0 {
        let amount = tn("lng_prizes_credits_admins_amount", raffle.stars, &[]);
        let key = if group { "lng_prizes_credits_admins_group" } else { "lng_prizes_credits_admins" };
        tf(key, &[("channel", &first), ("amount", &amount)])
    } else {
        let key = if group { "lng_prizes_admins_group" } else { "lng_prizes_admins" };
        tn(key, count, &[("channel", &first), ("duration", &raffle.lasts())])
    };
    let mut text = tf(if over { "lng_prizes_end_text" } else { "lng_prizes_how_text" }, &[("admins", &admins)]);

    let drawn = match info {
        GiveawayInfo::Completed(info) if info.winner_count > 0 => i64::from(info.winner_count),
        _ => count,
    };
    let many = raffle.chats.len() > 1 || raffle.others > 0;
    if !raffle.extra.is_empty() {
        let key = if group { "lng_prizes_additional_added_group" } else { "lng_prizes_additional_added" };
        text += "\n\n";
        text += &tn(key, drawn, &[("channel", &first), ("prize", &raffle.extra)]);
    }
    let winners = match raffle.fresh {
        false => {
            let key = match (many, group) {
                (true, true) => "lng_prizes_winners_all_of_many_group",
                (true, false) => "lng_prizes_winners_all_of_many",
                (false, true) => "lng_prizes_winners_all_of_one_group",
                (false, false) => "lng_prizes_winners_all_of_one",
            };
            tn(key, drawn, &[("channel", &first)])
        }
        true => {
            let key = if many { "lng_prizes_winners_new_of_many" } else { "lng_prizes_winners_new_of_one" };
            tn(key, drawn, &[("channel", &first), ("start_date", &bold(&model::exact(began.into())))])
        }
    };
    // The winners may have been drawn later than it was promised.
    let ended = match info {
        GiveawayInfo::Completed(info) if info.actual_winners_selection_date > 0 => info.actual_winners_selection_date.into(),
        _ => raffle.until,
    };
    let until = bold(&model::day_label(ended));
    text += "\n\n";
    let key = if over { "lng_prizes_end_when_finish" } else { "lng_prizes_how_when_finish" };
    text += &tf(key, &[("date", &until), ("winners", &winners)]);

    let mut told = About { title: if over { "lng_prizes_end_title" } else { "lng_prizes_how_title" }, ..Default::default() };
    match info {
        GiveawayInfo::Completed(info) => {
            if info.activation_count > 0 {
                text += " ";
                text += &tn("lng_prizes_end_activated", info.activation_count.into(), &[]);
            }
            let cup = ("cup", "\u{1F3C6}");
            told.won = if !info.gift_code.is_empty() {
                Some((tf("lng_prizes_you_won", &[cup]), true))
            } else if info.won_star_count > 0 {
                let amount = bold(&tn("lng_prizes_you_won_credits_amount", info.won_star_count, &[]));
                Some((tf("lng_prizes_you_won_credits", &[("amount", &amount), cup]), true))
            } else {
                (!refunded).then(|| (t("lng_prizes_you_didnt").into(), false))
            };
            told.refunded = refunded.then_some(if group { "lng_prizes_cancelled_group" } else { "lng_prizes_cancelled" });
            told.code = info.gift_code.clone();
        }
        // The winners are being chosen: nothing can be done any more.
        GiveawayInfo::Ongoing(info) if info.is_ended => {}
        GiveawayInfo::Ongoing(info) => {
            text += "\n\n";
            text += &match &info.status {
                Taking::Administrator(_) => {
                    let (name, group) = admin.unwrap_or((name.into(), group));
                    let key = if group { "lng_prizes_how_no_admin_group" } else { "lng_prizes_how_no_admin" };
                    tf(key, &[("channel", &bold(&name))])
                }
                Taking::AlreadyWasMember(was) => {
                    let key = if group { "lng_prizes_how_no_joined_group" } else { "lng_prizes_how_no_joined" };
                    tf(key, &[("date", &bold(&model::exact(was.joined_chat_date.into())))])
                }
                Taking::DisallowedCountry(_) => t("lng_prizes_how_no_country").into(),
                Taking::Participating => {
                    let key = if many { "lng_prizes_how_yes_joined_many" } else { "lng_prizes_how_yes_joined_one" };
                    tf(key, &[("channel", &first)])
                }
                Taking::Eligible => {
                    let key = if many { "lng_prizes_how_participate_many" } else { "lng_prizes_how_participate_one" };
                    tf(key, &[("channel", &first), ("date", &until)])
                }
            };
        }
    }
    About { text, ..told }
}

impl Rustgram {
    /// Tells whether the user takes part. Nothing changes by asking.
    pub fn ask_giveaway(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(raffle) = self.message(chat, message).and_then(|m| m.raffle.as_deref()).cloned() else { return };
        let Some(client) = self.client() else {
            return self.tell_giveaway(&raffle, &example_info(&raffle), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_giveaway_info(chat, message, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(_) if this.dialog.is_some() => {}
                Ok(info) => this.tell_giveaway(&raffle, &info, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_find_out_about").into(), cx);
                }
            });
        })
        .detach();
    }

    fn tell_giveaway(&mut self, raffle: &Raffle, info: &GiveawayInfo, window: &mut Window, cx: &mut Context<Self>) {
        let first = raffle.chats.first().copied().unwrap_or(0);
        let admin = match info {
            GiveawayInfo::Ongoing(info) => match &info.status {
                Taking::Administrator(of) => Some((self.chat_name(of.chat_id), self.is_group(of.chat_id))),
                _ => None,
            },
            GiveawayInfo::Completed(_) => None,
        };
        let about = about(raffle, info, &self.chat_name(first), self.is_group(first), admin);
        self.premium_open(Sheet::Raffle(about), window, cx);
    }

    fn is_group(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group)
    }

    /// "View my prize": its box comes in place of this one.
    pub fn premium_view_prize(&mut self, serial: u64, about: About, window: &mut Window, cx: &mut Context<Self>) {
        self.star_close(serial, window, cx);
        if !about.code.is_empty() {
            self.premium_code(about.code, window, cx);
        }
    }

    /// The lines of the cards in the open chat that need the names of chats
    /// and countries: who may take part, and from where
    pub fn raffle_words(&self, cx: &mut Context<Self>) -> HashMap<i64, [String; 2]> {
        let shown = self.rows.iter().filter_map(|row| match row {
            Row::Message { message, .. } => Some((message.id, message.raffle.as_deref()?)),
            _ => None,
        });
        let mut unknown = false;
        let words = shown
            .map(|(id, raffle)| {
                let groups: Vec<bool> = raffle.chats.iter().map(|chat| self.is_group(*chat)).collect();
                unknown |= !raffle.countries.is_empty();
                (id, [raffle.invites(&groups), raffle.lands(&self.stars.countries)])
            })
            .collect();
        if unknown && self.stars.countries.is_empty() {
            let view = cx.entity();
            cx.defer(move |cx| view.update(cx, |this, cx| this.star_learn_countries(cx)));
        }
        words
    }

    pub fn raffle_box(&self, bill: &Bill, about: &About, cx: &mut Context<Self>) -> Div {
        // giveawayResultLabel on boxDividerBg
        let won = about.won.as_ref().map(|(text, won)| {
            div()
                .mx(px(24.))
                .mb(px(12.))
                .p(px(8.))
                .rounded(px(8.))
                .bg(c("boxDividerBg"))
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if *won { "windowActiveTextFg" } else { "windowFg" }))
                .child(emoji::rich(text))
        });
        let refunded = about.refunded.map(|key| {
            div()
                .mx(px(24.))
                .mt(px(14.))
                .px(px(8.))
                .py(px(10.)) // giveawayRefundedPadding
                .rounded(px(8.))
                .bg(c("attentionButtonBgOver"))
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("attentionButtonFg"))
                .child(t(key))
        });
        let label = t(if about.code.is_empty() { "lng_close" } else { "lng_prizes_view_prize" });
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .child(heading(t(about.title)))
            .children(won)
            .child(div().px(px(24.)).line_height(px(20.)).child(emoji::rich(&about.text)))
            .children(refunded)
            .child(self.star_button(bill, label, cx))
            .child(cross(bill.serial, cx))
    }
}

/// The card in a bubble. `words` are those of `raffle_words`, `accent` is the
/// colour of links in it.
pub fn view(
    message: &Message,
    raffle: &Raffle,
    words: Option<&[String; 2]>,
    faces: &HashMap<i64, Face>,
    (accent, bg, plate): (Hsla, Hsla, Hsla),
    context: &RowContext,
) -> Div {
    let strong = |text: SharedString| div().mt(px(16.)).mb(px(4.)).font_weight(FontWeight::SEMIBOLD).child(text);
    let line = |text: &str| div().child(emoji::rich(text));
    // Without a sticker of Telegram: an emoji, as in a message of its own
    let (sign, side) = if raffle.over.is_some() { ("\u{1F389}", 112.) } else { ("\u{1F381}", 140.) };
    let sticker: AnyElement = match &message.lively {
        Some(media) => picture(message.id, media, context, (side, side), [0.; 4]).into_any_element(),
        None => {
            let sign = emoji::isolated(sign).and_then(|found| found.first().copied());
            div().children(sign.map(|sign| emoji::picture(sign, 96., context.scale))).into_any_element()
        }
    };
    let (badge, colour) = match raffle.stars {
        0 => (say("lng_prizes_badge", &[("amount", &raffle.count)]), plate),
        stars => (format!("{STAR} {stars}"), c("creditsBg3")),
    };
    let top = div().relative().h(px(140.)).flex().justify_center().items_center().child(sticker).child(
        // chatGiveawayBadgeTop
        div().absolute().top(px(118.)).left_0().right_0().flex().justify_center().child(
            div()
                .px(px(7.))
                .pt(px(1.))
                .pb(px(2.))
                .rounded_full()
                .border_2()
                .border_color(bg)
                .bg(colour)
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(c("premiumButtonFg"))
                .child(emoji::text(&badge)),
        ),
    );
    // PeerBubbleListPart
    let chips = raffle.peers().iter().map(|id| {
        let face = faces.get(id);
        let name = face.map_or("", |face| face.name.as_str());
        let color = if message.out { accent } else { peer_name(*id) };
        div()
            .id(("prize-peer", id.unsigned_abs()))
            .max_w_full()
            .h(px(32.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .bg(color.opacity(0.12))
            .text_color(color)
            .cursor_pointer()
            .child(avatar(*id, name, face.and_then(|face| face.photo.as_ref()), 32.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(name)))
            .on_click(show_sender(*id, &context.view))
    });
    let chips = div().mt(px(6.)).flex().flex_wrap().justify_center().gap(px(8.)).children(chips);
    let card = div()
        .pb(px(18.)) // The time stands below.
        .text_center()
        .child(top)
        .child(strong(raffle.title().into()));
    let Some(over) = &raffle.over else {
        let extra = (!raffle.extra.is_empty()).then(|| {
            let with = div().my(px(2.)).text_color(accent).child(t("lng_prizes_additional_with"));
            line(&tn("lng_prizes_additional", raffle.count.into(), &[("prize", &raffle.extra)])).child(with)
        });
        let [invites, lands] = words.cloned().unwrap_or_default();
        return card
            .children(extra)
            .child(line(&raffle.prizes()))
            .child(strong(t("lng_prizes_participants").into()))
            .child(line(&invites))
            .child(chips)
            .children((!lands.is_empty()).then(|| line(&lands).mt(px(6.))))
            .child(strong(t("lng_prizes_date").into()))
            .child(line(&model::exact(raffle.until)));
    };
    let (view, id, post) = (context.view.clone(), message.id, over.post);
    let link = t("lng_prizes_results_link");
    // The word that leads to the giveaway is pressed with the whole line.
    let told = div()
        .id(("prize-post", id as u64))
        .child(emoji::rich(&tn("lng_prizes_results_about", raffle.count.into(), &[("link", link)])))
        .when(post != 0, |el| {
            el.cursor_pointer().on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| this.jump_to_answered(id, post, None, window, cx));
            })
        });
    let more = i64::from(raffle.count) - over.winners.len() as i64;
    let label = if raffle.count == 1 { "lng_prizes_results_winner" } else { "lng_prizes_results_winners" };
    card.child(told)
        .child(strong(t(label).into()))
        .child(chips)
        .children((more > 0).then(|| strong(tn("lng_prizes_results_more", more, &[]).into()).mt(px(6.))))
        .child(line(&raffle.ending(over.unclaimed)).mt(px(6.)))
}

/// ViewButton: a line over the whole bubble under its card
pub fn view_button(message: &Message, accent: Hsla, context: &RowContext) -> impl IntoElement + use<> {
    let (view, chat, id) = (context.view.clone(), context.chat, message.id);
    div()
        .id(("prize-about", id as u64))
        .h(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .border_t_1()
        .border_color(accent.opacity(0.2))
        .text_color(accent)
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(t("lng_prizes_how_works"))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.ask_giveaway(chat, id, window, cx));
        })
}

/// What the example is told: a giveaway that goes on, and one that was won
fn example_info(raffle: &Raffle) -> GiveawayInfo {
    use tdlib_rs::types::{GiveawayInfoCompleted, GiveawayInfoOngoing};
    match &raffle.over {
        None => GiveawayInfo::Ongoing(GiveawayInfoOngoing {
            creation_date: (model::now() - 86_400) as i32,
            status: Taking::Participating,
            is_ended: false,
        }),
        Some(_) => GiveawayInfo::Completed(GiveawayInfoCompleted {
            creation_date: (raffle.until - 7 * 86_400) as i32,
            actual_winners_selection_date: raffle.until as i32,
            was_refunded: false,
            is_winner: true,
            winner_count: raffle.count,
            activation_count: 2,
            gift_code: "primer".into(),
            won_star_count: 0,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::types;

    fn start(prize: GiveawayPrize, count: i32) -> Raffle {
        let parameters = types::GiveawayParameters {
            boosted_chat_id: -1,
            additional_chat_ids: vec![-2],
            winners_selection_date: 1_800_000_000,
            country_codes: vec!["DE".into(), "xx".into(), "UA".into()],
            ..Default::default()
        };
        let m = types::MessageGiveaway { parameters, winner_count: count, prize, sticker: None };
        Raffle::read(&MessageContent::MessageGiveaway(m)).expect("a giveaway")
    }

    #[test]
    fn a_giveaway_tells_its_prizes_and_rules() {
        let raffle = start(GiveawayPrize::Premium(types::GiveawayPrizePremium { month_count: 12 }), 3);
        assert_eq!(raffle.peers(), [-1, -2]);
        let prizes = raffle.prizes();
        assert!(prizes.contains("**3**") && prizes.contains(&lasting(12, 0)), "{prizes}");
        let names = [("DE".into(), "Germany".into()), ("UA".into(), "Ukraine".into())];
        let lands = raffle.lands(&names);
        assert!(lands.contains("Germany") && lands.contains("xx") && lands.contains("Ukraine"), "{lands}");
        assert_eq!(flag("ua"), "\u{1F1FA}\u{1F1E6}");
        assert_ne!(raffle.invites(&[false, false]), raffle.invites(&[false, true]));
        let stars = start(GiveawayPrize::Stars(types::GiveawayPrizeStars { star_count: 500 }), 1);
        assert!(stars.prizes().contains("500") && !stars.prizes().contains('{'), "{}", stars.prizes());
        assert!(Raffle { countries: Vec::new(), ..stars }.lands(&names).is_empty());
    }

    #[test]
    fn the_box_tells_how_the_user_stands() {
        let raffle = start(GiveawayPrize::Premium(types::GiveawayPrizePremium { month_count: 3 }), 4);
        let ongoing = |status, is_ended| {
            GiveawayInfo::Ongoing(types::GiveawayInfoOngoing { creation_date: 1_700_000_000, status, is_ended })
        };
        let told = |info: &GiveawayInfo| about(&raffle, info, "News", false, None);
        let eligible = told(&ongoing(Taking::Eligible, false));
        assert!(eligible.text.contains("**News**") && !eligible.text.contains('{') && eligible.won.is_none(), "{}", eligible.text);
        let texts = [
            eligible.text,
            told(&ongoing(Taking::Participating, false)).text,
            told(&ongoing(Taking::DisallowedCountry(Default::default()), false)).text,
            told(&ongoing(Taking::AlreadyWasMember(Default::default()), false)).text,
            told(&ongoing(Taking::Administrator(Default::default()), false)).text,
            told(&ongoing(Taking::Eligible, true)).text,
        ];
        let different: std::collections::HashSet<_> = texts.iter().collect();
        assert_eq!(different.len(), texts.len());

        let done = types::GiveawayInfoCompleted { winner_count: 4, ..Default::default() };
        let lost = told(&GiveawayInfo::Completed(done.clone()));
        assert!(lost.won.is_some_and(|(_, won)| !won) && lost.code.is_empty() && lost.refunded.is_none());
        let won = told(&GiveawayInfo::Completed(types::GiveawayInfoCompleted { gift_code: "abc".into(), ..done.clone() }));
        assert!(won.won.is_some_and(|(_, won)| won) && won.code == "abc");
        // The day on which they were drawn, and not the one that was promised
        let late = types::GiveawayInfoCompleted { actual_winners_selection_date: 1_700_000_000, ..done.clone() };
        assert!(told(&GiveawayInfo::Completed(late)).text.contains(&model::day_label(1_700_000_000)));
        // The money went back: nobody has won or lost.
        let back = told(&GiveawayInfo::Completed(types::GiveawayInfoCompleted { was_refunded: true, ..done }));
        assert!(back.won.is_none() && back.refunded.is_some());
    }

    #[test]
    fn the_end_is_worded_by_the_winners_and_the_prize() {
        let end = |count, stars, unclaimed| Raffle { count, stars, ..Default::default() }.ending(unclaimed);
        let all = [end(1, 0, 0), end(5, 0, 0), end(5, 0, 2), end(1, 100, 0), end(5, 100, 2)];
        let different: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(different.len(), all.len(), "{all:?}");
    }
}
