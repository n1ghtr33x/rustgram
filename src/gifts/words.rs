//! What is said about a gift: the line in the middle of a chat and the words
//! of the card under it. HistoryItem::setServiceMessageByAction and
//! history_view_premium_gift.cpp.

use super::{Told, name};
use crate::{
    bots::pay::price,
    kit::lang::{t, tf, tn},
    messages::interact::short_count,
    stars::{Amount, GEM, STAR, amount::grouped, sender_id},
    telegram::events::Scene,
};
use tdlib_rs::{
    enums::{GiftResalePrice, MessageContent as Content, MessageSender, UpgradedGiftOrigin},
    types,
};

/// What somebody wants for a collectible gift
pub fn worth(price: &GiftResalePrice) -> String {
    match price {
        GiftResalePrice::Star(price) => format!("{} {STAR}", grouped(price.star_count.max(0) as u128)),
        GiftResalePrice::Ton(price) => format!("{} {GEM}", cents(price.toncoin_cent_count).text()),
    }
}

/// A hundredth of a Toncoin is ten millions of its billionths.
pub fn cents(count: i64) -> Amount {
    Amount::nanos(count.saturating_mul(10_000_000))
}

fn stars(count: i64) -> String {
    tn("lng_action_gift_for_stars", count, &[])
}

fn plain(text: String) -> String {
    text.replace("**", "")
}

/// What the giver has paid, with the upgrade that goes with the gift
fn cost(gift: &types::MessageGift) -> i64 {
    match (gift.is_prepaid_upgrade, gift.is_upgrade_separate) {
        (true, _) => gift.prepaid_upgrade_star_count,
        (_, true) => gift.gift.star_count,
        _ => gift.gift.star_count.saturating_add(gift.prepaid_upgrade_star_count),
    }
}

/// What stands in the middle of the chat
pub fn line(content: &Content, scene: &Scene) -> Option<String> {
    let (me, from) = (scene.out, scene.name);
    let called = |id: i64| (scene.names)(id).unwrap_or_else(|| t("own_a_member").into());
    let received = |cost: &str| match me {
        true => tf("lng_action_gift_sent", &[("cost", cost)]),
        false => tf("lng_action_gift_received", &[("user", from), ("cost", cost)]),
    };
    Some(match content {
        Content::MessageGift(m) => {
            let (cost, to) = (stars(cost(m)), sender_id(&m.receiver_id));
            let giver = m.sender_id.as_ref().map(sender_id);
            let own = giver == Some(to);
            // ponytail: one's own gift to a channel is told in the third
            // person, since nobody says here who the user is.
            match (to < 0, giver) {
                (true, None) if m.is_prepaid_upgrade => {
                    tf("lng_action_gift_sent_upgrade_self_channel", &[("cost", &cost), ("name", &called(to))])
                }
                (true, None) => tf("lng_action_gift_sent_self_channel", &[("cost", &cost), ("name", &called(to))]),
                (true, Some(giver)) if m.is_prepaid_upgrade => tf(
                    "lng_action_gift_sent_upgrade_self_other",
                    &[("cost", &cost), ("name", &called(to)), ("user", &called(giver))],
                ),
                (true, Some(giver)) => tf(
                    "lng_action_gift_sent_channel",
                    &[("cost", &cost), ("name", &called(to)), ("user", &called(giver))],
                ),
                _ if m.is_from_auction => tf("lng_action_gift_auction_won", &[("cost", &cost)]),
                (_, None) => tf("lng_action_gift_received_anonymous", &[("cost", &cost)]),
                _ if own => tf("lng_action_gift_self_bought", &[("cost", &cost)]),
                _ if m.is_prepaid_upgrade && me => tf("lng_action_gift_sent_upgrade_self", &[("cost", &cost)]),
                _ if m.is_prepaid_upgrade => tf("lng_action_gift_sent_upgrade", &[("from", from), ("cost", &cost)]),
                _ => received(&cost),
            }
        }
        Content::MessageUpgradedGift(m) => unique(m, me, from, &called),
        Content::MessageRefundedUpgradedGift(_) => plain(t("lng_action_gift_refunded").into()),
        Content::MessageGiftedPremium(m) => received(&price(m.amount, &m.currency)),
        Content::MessagePremiumGiftCode(m) => {
            let channel = match &m.creator_id {
                Some(MessageSender::Chat(from)) => (scene.names)(from.chat_id),
                _ => None,
            };
            match channel {
                Some(channel) => plain(tf(prize(m)[0], &[("channel", &channel)])),
                None if m.is_from_giveaway || m.amount == 0 => t("lng_prize_title").into(),
                None => received(&price(m.amount, &m.currency)),
            }
        }
        Content::MessageGiftedStars(m) => received(&price(m.amount, &m.currency)),
        _ => return None,
    })
}

fn unique(m: &types::MessageUpgradedGift, me: bool, from: &str, called: &dyn Fn(i64) -> String) -> String {
    let (to, giver) = (sender_id(&m.receiver_id), m.sender_id.as_ref().map(sender_id));
    let own = giver == Some(to);
    let cost = match &m.origin {
        UpgradedGiftOrigin::Resale(sold) => Some((worth(&sold.price), false)),
        UpgradedGiftOrigin::Offer(sold) => Some((worth(&sold.price), true)),
        _ => None,
    };
    if to < 0 {
        let channel = called(to);
        return match (&m.origin, &cost, giver) {
            (_, Some((cost, _)), Some(giver)) => tf(
                "lng_action_gift_sent_channel",
                &[("user", &called(giver)), ("name", &channel), ("cost", cost)],
            ),
            (_, Some((cost, _)), None) => tf("lng_action_gift_sent_self_channel", &[("name", &channel), ("cost", cost)]),
            (_, _, None) => tf("lng_action_gift_transferred_unknown_channel", &[("channel", &channel)]),
            (UpgradedGiftOrigin::Upgrade(_), _, Some(giver)) => {
                tf("lng_action_gift_upgraded_channel", &[("user", &called(giver)), ("channel", &channel)])
            }
            (_, _, Some(giver)) => {
                tf("lng_action_gift_transferred_channel", &[("user", &called(giver)), ("channel", &channel)])
            }
        };
    }
    let with = match (me, &m.origin, giver) {
        (false, ..) => from.to_string(),
        // Somebody has given it, and the user has upgraded it.
        (true, UpgradedGiftOrigin::Upgrade(_) | UpgradedGiftOrigin::PrepaidUpgrade, Some(giver)) => called(giver),
        _ => called(to),
    };
    match (&m.origin, cost) {
        (UpgradedGiftOrigin::PrepaidUpgrade, _) if me => tf("lng_action_gift_upgraded_helped_self", &[("user", &with)]),
        (UpgradedGiftOrigin::PrepaidUpgrade, _) => tf("lng_action_gift_upgraded_helped", &[("user", &with)]),
        (UpgradedGiftOrigin::Craft, _) => t("lng_action_gift_crafted").into(),
        (_, Some((cost, _))) if own => tf("lng_action_gift_self_bought", &[("cost", &cost)]),
        (_, Some((cost, true))) if me => tf("lng_action_gift_sent_sold", &[("cost", &cost)]),
        (_, Some((cost, true))) => tf("lng_action_gift_received_sold", &[("user", &with), ("cost", &cost)]),
        (_, Some((cost, false))) if me => tf("lng_action_gift_sent", &[("cost", &cost)]),
        (_, Some((cost, false))) => tf("lng_action_gift_received", &[("user", &with), ("cost", &cost)]),
        (UpgradedGiftOrigin::Upgrade(_), _) if own => t("lng_action_gift_upgraded_self").into(),
        (UpgradedGiftOrigin::Upgrade(_), _) if me => tf("lng_action_gift_upgraded_mine", &[("user", &with)]),
        (UpgradedGiftOrigin::Upgrade(_), _) => tf("lng_action_gift_upgraded", &[("user", &with)]),
        (..) if giver.is_none() => t("lng_action_gift_transferred_unknown").into(),
        (..) if own => t("lng_action_gift_transferred_self").into(),
        (..) if me => tf("lng_action_gift_transferred_mine", &[("user", &with)]),
        (..) => tf("lng_action_gift_transferred", &[("user", &with)]),
    }
}

/// Where a link with Premium is from, and for how long it gives that
fn prize(m: &types::MessagePremiumGiftCode) -> [&'static str; 2] {
    match (m.is_unclaimed, m.is_from_giveaway) {
        (true, _) => ["lng_prize_unclaimed_about", "lng_prize_unclaimed_duration"],
        (_, true) => ["lng_prize_about", "lng_prize_duration"],
        _ => ["lng_prize_gift_about", "lng_prize_gift_duration"],
    }
}

/// The words of a card
#[derive(Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    /// With `**bold**` words
    pub about: String,
    pub button: &'static str,
    /// What the ribbon says
    pub ribbon: Option<String>,
    /// The user is asked for a yes or a no, and that stands for the button.
    pub asks: bool,
}

/// Premium from somebody, whether it came by itself or with a link
fn premium(months: i32, days: i32, text: &types::FormattedText) -> Card {
    Card {
        title: match months {
            0 => format!("Telegram Premium, {}", term(0, days)),
            months => tn("lng_action_gift_premium_months", months.into(), &[]),
        },
        about: if text.text.is_empty() { t("lng_action_gift_premium_about").into() } else { text.text.clone() },
        button: t("lng_sticker_premium_view"),
        ribbon: None,
        asks: false,
    }
}

pub fn term(months: i32, days: i32) -> String {
    match months {
        0 => tn("lng_days", days.into(), &[]),
        months => tn("lng_months", months.into(), &[]),
    }
}

/// How many there are of a limited gift
pub fn limited(count: i32) -> String {
    match count {
        1 => t("lng_gift_limited_of_one").into(),
        // Only round numbers are made short.
        count if count % 1000 != 0 && count < 10_000 => {
            tf("lng_gift_limited_of_count", &[("amount", &grouped(count.max(0) as u128))])
        }
        count => tf("lng_gift_limited_of_count", &[("amount", &short_count(count))]),
    }
}

/// PremiumGift::title, subtitle, button and cornerTag
pub fn card(told: &Told, out: bool) -> Option<Card> {
    let with = told.with.as_str();
    let view = t("lng_sticker_premium_view");
    Some(match &*told.content {
        Content::MessageGift(m) => {
            let out = out && !told.own;
            let title = match (told.own, with.is_empty()) {
                (true, _) => t("lng_action_gift_self_subtitle").into(),
                (_, true) => t("lng_gift_link_label_gift").into(),
                _ if out => tf("lng_action_gift_sent_subtitle", &[("user", with)]),
                _ => tf("lng_action_gift_got_subtitle", &[("user", with)]),
            };
            let ready = m.prepaid_upgrade_star_count > 0 && !m.was_upgraded;
            Card {
                title,
                about: about(m, out, told.own, with),
                button: if !out && ready { t("lng_gift_view_unpack") } else { view },
                ribbon: m.gift.overall_limits.as_ref().map(|limits| limited(limits.total_count)),
                asks: false,
            }
        }
        Content::MessageUpgradedGift(m) => Card {
            title: match (told.own, with.is_empty()) {
                (true, _) if m.gift.is_crafted => t("lng_action_gift_crafted_subtitle").into(),
                (true, _) => t("lng_action_gift_self_subtitle").into(),
                (_, true) => t("lng_gift_link_label_gift").into(),
                _ if out != matches!(m.origin, UpgradedGiftOrigin::Upgrade(_)) => {
                    tf("lng_action_gift_sent_subtitle", &[("user", with)])
                }
                _ => tf("lng_action_gift_got_subtitle", &[("user", with)]),
            },
            about: name(&m.gift),
            button: view,
            ribbon: Some(t(if m.gift.is_burned { "lng_gift_burned_tag" } else { "lng_gift_collectible_tag" }).into()),
            asks: false,
        },
        Content::MessageGiftedPremium(m) => premium(m.month_count, m.day_count, &m.text),
        // Only what a channel gives is a prize.
        Content::MessagePremiumGiftCode(m) if !matches!(m.creator_id, Some(MessageSender::Chat(_))) => {
            let card = premium(m.month_count, m.day_count, &m.text);
            Card { button: if m.is_unclaimed && !out { t("lng_prize_open") } else { card.button }, ..card }
        }
        Content::MessagePremiumGiftCode(m) => {
            let [about, lasts] = prize(m);
            let lasts = tf(lasts, &[("duration", &format!("**{}**", term(m.month_count, m.day_count)))]);
            let about = tf(about, &[("channel", &format!("**{with}**"))]);
            Card {
                title: t(if m.is_unclaimed { "lng_prize_unclaimed_title" } else { "lng_prize_title" }).into(),
                about: match m.text.text.is_empty() {
                    true => format!("{about}\n\n{lasts}"),
                    false => m.text.text.clone(),
                },
                button: t("lng_prize_open"),
                ribbon: None,
                asks: false,
            }
        }
        Content::MessageGiftedStars(m) => Card {
            title: tn("lng_gift_stars_title", m.star_count, &[]),
            about: match out {
                true => tf("lng_gift_stars_outgoing", &[("user", &format!("**{with}**"))]),
                false => t("lng_gift_stars_incoming").into(),
            },
            button: view,
            ribbon: None,
            asks: false,
        },
        Content::MessageGiftedTon(m) => {
            let amount = Amount::nanos(m.ton_amount);
            let title = tn("lng_gift_ton_amount", amount.floor(), &[]);
            Card {
                title: title.replacen(&amount.floor().to_string(), &amount.text(), 1),
                about: t("lng_action_gift_got_ton").into(),
                button: view,
                ribbon: None,
                asks: false,
            }
        }
        Content::MessageUpgradedGiftPurchaseOffer(m) => {
            let (about, asks) = super::trade::offer(m, out, crate::telegram::model::now());
            let title = format!("{}\n{}", name(&m.gift), worth(&m.price));
            Card { title, about, button: view, ribbon: None, asks }
        }
        _ => return None,
    })
}

/// What may be done with an ordinary gift, in the words of its card
fn about(m: &types::MessageGift, out: bool, own: bool, with: &str) -> String {
    let (channel, sells) = (sender_id(&m.receiver_id) < 0, m.sell_star_count);
    let user = format!("**{with}**");
    let prepaid = m.prepaid_upgrade_star_count > 0;
    let rises = m.can_be_upgraded && !m.was_converted;
    if !m.text.text.is_empty() {
        return m.text.text.clone();
    }
    if m.was_refunded {
        return t("lng_action_gift_refunded").into();
    }
    match (out, prepaid) {
        (true, true) => return tf("lng_action_gift_sent_upgradable", &[("user", &user)]),
        (true, _) if sells == 0 => return String::new(),
        (true, _) => return tn("lng_action_gift_sent_text", sells, &[("user", &user)]),
        (false, true) => return t("lng_action_gift_got_upgradable_text").into(),
        _ => {}
    }
    if rises && own {
        return t("lng_action_gift_self_about_unique").into();
    }
    if rises && channel {
        return t("lng_action_gift_channel_about_unique").into();
    }
    if m.was_converted {
        return tn(if channel { "lng_gift_channel_got" } else { "lng_gift_got_stars" }, sells, &[]);
    }
    if sells == 0 {
        return t(match (m.is_saved, channel) {
            (true, true) => "lng_action_gift_can_remove_channel",
            (true, _) => "lng_action_gift_can_remove_text",
            (_, true) => "lng_action_gift_got_gift_channel",
            _ => "lng_action_gift_got_gift_text",
        })
        .into();
    }
    let key = match (own, channel) {
        (true, _) => "lng_action_gift_self_about",
        (_, true) => "lng_action_gift_channel_about",
        _ => "lng_action_gift_got_stars_text",
    };
    tn(key, sells, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gifts::demo::{FRIEND, gift, of_message, unique};

    fn told(content: Content, with: &str) -> Told {
        Told { with: with.into(), ..Told::read(&content).unwrap() }
    }

    #[test]
    fn a_gift_is_told_by_its_sides_and_its_cost() {
        let names = |id| (id == FRIEND).then(|| "Даша".to_string());
        let said = |content: &Content, out| {
            line(content, &Scene { name: "Даша", id: FRIEND, out, channel: false, names: &names, said: &|_| None }).unwrap()
        };
        let mut usual = of_message(gift(1, 2, 50, None), "");
        assert_eq!(said(&Content::MessageGift(usual.clone()), false), "Даша отправил(а) Вам подарок стоимостью 50 звёзд");
        // What was paid for the upgrade belongs to the cost.
        usual.prepaid_upgrade_star_count = 25;
        assert_eq!(said(&Content::MessageGift(usual.clone()), true), "Вы отправили подарок стоимостью 75 звёзд");
        usual.is_upgrade_separate = true;
        assert!(said(&Content::MessageGift(usual.clone()), true).contains(" 50 "));
        usual.sender_id = None;
        assert!(said(&Content::MessageGift(usual), false).starts_with("Неизвестный"));
    }

    #[test]
    fn a_card_says_what_may_be_done() {
        let usual = of_message(gift(1, 2, 100, Some((4, 9_500))), "");
        let now = card(&told(Content::MessageGift(usual.clone()), "Даша"), false).unwrap();
        assert_eq!((now.title.as_str(), now.ribbon.as_deref()), ("Подарок от Даша", Some("1 из 9\u{a0}500")));
        assert!(now.about.contains("**85**"), "{}", now.about);
        let sent = card(&told(Content::MessageGift(usual.clone()), "Даша"), true).unwrap();
        assert!(sent.title == "Подарок для Даша" && sent.about.starts_with("**Даша**"));
        let sold = types::MessageGift { was_converted: true, ..usual.clone() };
        assert!(card(&told(Content::MessageGift(sold), "Даша"), false).unwrap().about.starts_with("Вы обменяли"));
        let text = of_message(gift(1, 2, 100, None), "С праздником!");
        assert_eq!(card(&told(Content::MessageGift(text), ""), false).unwrap().about, "С праздником!");
        let paid = types::MessageGift { prepaid_upgrade_star_count: 25, ..usual };
        assert_eq!(card(&told(Content::MessageGift(paid), "Даша"), false).unwrap().button, t("lng_gift_view_unpack"));
        assert_eq!(name(&unique(1207)), "Космический кот #1\u{a0}207");
        assert_eq!((limited(1), limited(500_000)), ("один".into(), "1 из 500K".into()));
    }

    #[test]
    fn a_link_with_premium_tells_where_it_is_from() {
        let code = |from, kind: (bool, bool), amount| types::MessagePremiumGiftCode {
            is_from_giveaway: kind.0,
            is_unclaimed: kind.1,
            amount,
            ..crate::gifts::demo::code(from)
        };
        let (channel, friend) = (crate::stars::sender(-5, false), crate::stars::sender(FRIEND, true));
        let names = |id| (id == -5).then(|| "News".to_string());
        let said = |code: &types::MessagePremiumGiftCode| {
            let scene = Scene { name: "Даша", id: FRIEND, out: false, channel: false, names: &names, said: &|_| None };
            line(&Content::MessagePremiumGiftCode(code.clone()), &scene).unwrap()
        };
        let all = [(true, false), (true, true), (false, false)].map(|kind| code(channel.clone(), kind, 0));
        for one in &all {
            let words = [said(one), card(&told(Content::MessagePremiumGiftCode(one.clone()), "News"), false).unwrap().about];
            assert!(words.iter().all(|words| words.contains("News") && !words.contains('{')), "{words:?}");
        }
        assert!(said(&all[0]) != said(&all[1]) && said(&all[0]) != said(&all[2]));
        assert_eq!(said(&code(crate::stars::sender(-6, false), (true, false), 0)), t("lng_prize_title"));
        // Somebody has paid for it, and that is no prize for either of the two.
        for out in [false, true] {
            let card = card(&told(Content::MessagePremiumGiftCode(code(friend.clone(), (false, false), 1_199)), "Даша"), out).unwrap();
            assert_eq!((card.title, card.button), (tn("lng_action_gift_premium_months", 3, &[]), t("lng_sticker_premium_view")));
        }
        assert_eq!(said(&code(friend, (false, false), 1_199)), "Даша отправил(а) Вам подарок стоимостью 11,99\u{a0}$");
    }

    #[test]
    fn prices_are_exact() {
        let ton = |toncoin_cent_count| GiftResalePrice::Ton(types::GiftResalePriceTon { toncoin_cent_count });
        assert_eq!(worth(&ton(1)), format!("0,01 {GEM}"));
        assert_eq!(worth(&ton(123_456)), format!("1\u{a0}234,56 {GEM}"));
        let star = GiftResalePrice::Star(types::GiftResalePriceStar { star_count: 1_000_000 });
        assert_eq!(worth(&star), format!("1\u{a0}000\u{a0}000 {STAR}"));
        assert_eq!(cents(i64::MAX), Amount::nanos(i64::MAX));
    }
}
