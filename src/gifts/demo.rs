//! Made-up gifts for `--demo=9610`, where every kind of card is, and for the
//! shop, the shelf of a profile and the market. Nothing here is ever sent.

use super::{
    Told,
    deal::{Act, Ask, Sum},
    words,
};
use crate::{
    people::profile::Person,
    stars::Amount,
    telegram::{
        events::Scene,
        model::{self, Chat, ChatKind, Message},
        td,
    },
    ui::Rustgram,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{MessageContent as Content, SentGift, StickerFormat, StickerFullType, UpgradedGiftAttributeRarity, UpgradedGiftOrigin},
    types,
};

/// Somebody who gives much
pub const FRIEND: i64 = 9610;
/// A channel of the user that has been given something: that of the stars
const CHANNEL: i64 = -9600;

/// What made-up people and the user have been given
#[derive(Default)]
pub struct Made {
    pub gifts: HashMap<i64, Vec<types::ReceivedGift>>,
    pub collections: Vec<types::GiftCollection>,
}

impl Made {
    /// Everybody has something.
    pub fn of(&self, peer: i64) -> Vec<types::ReceivedGift> {
        let some = || if peer > 0 { shelf(peer).into_iter().skip(1).take(2).collect() } else { Vec::new() };
        self.gifts.get(&peer).cloned().unwrap_or_else(some)
    }
}

/// The made-up pictures of `model::DEMO_FILES`: one that stands and one that moves
pub fn sticker(file: i32) -> types::Sticker {
    let file = types::File { id: file, ..Default::default() };
    types::Sticker {
        id: file.id.into(),
        set_id: 1,
        width: 512,
        height: 512,
        emoji: "🎁".into(),
        format: if file.id == 2 { StickerFormat::Webp } else { StickerFormat::Tgs },
        full_type: StickerFullType::Regular(Default::default()),
        thumbnail: None,
        sticker: file,
    }
}

pub fn formatted(text: &str) -> types::FormattedText {
    types::FormattedText { text: text.into(), entities: Vec::new() }
}

/// A gift of the shop
pub fn gift(id: i64, file: i32, stars: i64, left: Option<(i32, i32)>) -> types::Gift {
    types::Gift {
        id,
        publisher_chat_id: 0,
        sticker: sticker(file),
        star_count: stars,
        default_sell_star_count: stars * 85 / 100,
        upgrade_star_count: if left.is_some() { 100 } else { 0 },
        upgrade_variant_count: 0,
        has_colors: false,
        is_for_birthday: false,
        is_premium: false,
        auction_info: None,
        next_send_date: 0,
        user_limits: None,
        overall_limits: left.map(|(left, all)| types::GiftPurchaseLimits { total_count: all, remaining_count: left }),
        background: Default::default(),
        first_send_date: 0,
        last_send_date: 0,
    }
}

/// What the made-up shop sells
pub fn shop() -> Vec<types::AvailableGift> {
    let sold = |gift: types::Gift, resale_count, min_resale_star_count| types::AvailableGift {
        title: String::new(),
        gift,
        resale_count,
        min_resale_star_count,
    };
    let premium = types::Gift { is_premium: true, ..gift(8, 2, 700, Some((800, 5_000))) };
    vec![
        sold(gift(1, 3, 50, None), 0, 0),
        sold(gift(2, 2, 200, Some((12_400, 100_000))), 0, 0),
        sold(gift(3, 3, 500, Some((0, 5_000))), 12, 700),
        sold(gift(4, 2, 300, Some((0, 2_000))), 0, 0),
        sold(premium, 0, 0),
        sold(gift(5, 3, 15, None), 0, 0),
        sold(gift(6, 2, 25, None), 0, 0),
        sold(gift(7, 2, 9_000, None), 0, 0),
    ]
}

pub fn premium() -> Vec<types::PremiumGiftPaymentOption> {
    [(3, 1_199, 0), (6, 1_599, 33), (12, 2_899, 39)]
        .map(|(month_count, amount, discount_percentage)| types::PremiumGiftPaymentOption {
            currency: "USD".into(),
            amount,
            star_count: 0,
            discount_percentage,
            month_count,
            store_product_id: String::new(),
            sticker: Some(sticker(3)),
        })
        .into()
}

/// Its model, symbol and backdrop go by its number.
pub fn unique(number: i32) -> types::UpgradedGift {
    let rare = |per_mille| UpgradedGiftAttributeRarity::PerMille(types::UpgradedGiftAttributeRarityPerMille { per_mille });
    let looks = [
        ("Полночь", 0x5a5cae, 0x2b2c5e, 0x191a3f, 0xb9bbf5),
        ("Малахит", 0x6fb08a, 0x2f6b4c, 0x1b4630, 0xc4f0d5),
        ("Закат", 0xe39a62, 0xa8532f, 0x6d2f17, 0xffdcbd),
        ("Графит", 0x8d9299, 0x4b4f55, 0x2c2f33, 0xe0e4ea),
    ];
    let (name, center_color, edge_color, symbol_color, text_color) = looks[number as usize % looks.len()];
    let models = [("Космокот", 3), ("Лунный кот", 2), ("Кот-гонщик", 3)];
    let (model, file) = models[number as usize % models.len()];
    types::UpgradedGift {
        id: number.into(),
        regular_gift_id: 3,
        publisher_chat_id: 0,
        title: "Космический кот".into(),
        name: format!("SpaceCat-{number}"),
        number,
        total_upgraded_count: 4_120,
        max_upgraded_count: 5_000,
        is_burned: false,
        is_crafted: false,
        is_premium: false,
        is_theme_available: true,
        used_theme_chat_id: 0,
        host_id: None,
        owner_id: Some(crate::stars::sender(FRIEND, true)),
        owner_address: String::new(),
        owner_name: String::new(),
        gift_address: String::new(),
        model: types::UpgradedGiftModel { name: model.into(), sticker: sticker(file), rarity: rare(12), is_crafted: false },
        symbol: types::UpgradedGiftSymbol { name: "Ракета".into(), sticker: sticker(3), rarity: rare(4) },
        backdrop: types::UpgradedGiftBackdrop {
            id: 1,
            name: name.into(),
            colors: types::UpgradedGiftBackdropColors { center_color, edge_color, symbol_color, text_color },
            rarity: rare(20),
        },
        original_details: None,
        colors: None,
        resale_parameters: None,
        can_send_purchase_offer: true,
        craft_probability_per_mille: 0,
        value_currency: "USD".into(),
        value_amount: 1_250,
        value_usd_amount: 1_250,
    }
}

/// What one of the made-up people has: one of every kind
fn shelf(owner: i64) -> Vec<types::ReceivedGift> {
    let usual = |id, file, stars, left| SentGift::Regular(types::SentGiftRegular { gift: gift(id, file, stars, left) });
    let rare = |number, price| {
        let mut gift = unique(number);
        gift.owner_id = Some(crate::stars::sender(owner, owner > 0));
        gift.resale_parameters = price;
        SentGift::Upgraded(types::SentGiftUpgraded { gift })
    };
    let price = |star_count, toncoin_cent_count, toncoin_only| {
        Some(types::GiftResaleParameters { star_count, toncoin_cent_count, toncoin_only })
    };
    let all = [
        rare(1207, None),
        rare(42, price(4_500, 0, false)),
        usual(1, 3, 50, None),
        usual(2, 2, 200, Some((12_400, 100_000))),
        rare(7, price(0, 1_250, true)),
        usual(1, 3, 50, None),
        rare(77, None),
        usual(3, 2, 15, None),
    ];
    let soon = (model::now() + 3 * 86_400) as i32;
    all.into_iter()
        .enumerate()
        .map(|(at, gift)| {
            let is_rare = matches!(gift, SentGift::Upgraded(_));
            let limited = matches!(&gift, SentGift::Regular(one) if one.gift.overall_limits.is_some());
            types::ReceivedGift {
                received_gift_id: format!("demo-{owner}-{at}"),
                sender_id: (at % 3 != 2).then(|| crate::stars::sender(FRIEND, true)),
                text: formatted(if at == 3 { "С днём рождения! 🎂" } else { "" }),
                is_private: at % 3 == 2,
                is_saved: at != 5,
                is_pinned: at == 0,
                can_be_upgraded: limited,
                can_be_transferred: is_rare,
                date: (model::now() - at as i64 * 40_000) as i32,
                collection_ids: if at < 2 { vec![1] } else { Vec::new() },
                sell_star_count: if is_rare { 0 } else { 42 },
                transfer_star_count: if is_rare { 25 } else { 0 },
                drop_original_details_star_count: if at == 0 { 500 } else { 0 },
                next_transfer_date: if at == 6 { soon } else { 0 },
                next_resale_date: if at == 6 { soon } else { 0 },
                ..super::view::bare(gift)
            }
        })
        .collect()
}

fn message_gift(gift: types::Gift, text: &str) -> types::MessageGift {
    types::MessageGift {
        sell_star_count: gift.default_sell_star_count,
        can_be_upgraded: gift.upgrade_star_count > 0,
        gift,
        sender_id: Some(crate::stars::sender(FRIEND, true)),
        receiver_id: crate::stars::sender(1, true),
        received_gift_id: "demo".into(),
        text: formatted(text),
        unique_gift_number: 0,
        prepaid_upgrade_star_count: 0,
        is_upgrade_separate: false,
        is_from_auction: false,
        is_private: false,
        is_saved: false,
        is_prepaid_upgrade: false,
        was_converted: false,
        was_upgraded: false,
        was_refunded: false,
        upgraded_received_gift_id: String::new(),
        prepaid_upgrade_hash: String::new(),
    }
}

impl Rustgram {
    /// The chat of this file, with a card of every kind
    pub fn add_demo_gifts(&mut self) {
        let name = "Даша Щедрая";
        let person = Person { name: name.into(), first: "Даша".into(), contact: true, ..Person::default() };
        self.people.insert(FRIEND, person);
        let usual = message_gift(gift(1, 3, 50, None), "");
        let unique_gift = types::MessageUpgradedGift {
            gift: unique(1207),
            sender_id: Some(crate::stars::sender(FRIEND, true)),
            receiver_id: crate::stars::sender(1, true),
            origin: UpgradedGiftOrigin::Transfer,
            received_gift_id: "demo-1207".into(),
            is_saved: true,
            can_be_transferred: true,
            was_transferred: false,
            transfer_star_count: 25,
            drop_original_details_star_count: 0,
            next_transfer_date: 0,
            next_resale_date: 0,
            export_date: 0,
            craft_date: 0,
        };
        let to_friend = |mut gift: types::MessageGift| {
            std::mem::swap(gift.sender_id.as_mut().unwrap(), &mut gift.receiver_id);
            gift
        };
        let premium = types::MessageGiftedPremium {
            gifter_user_id: FRIEND,
            receiver_user_id: 1,
            currency: "USD".into(),
            amount: 1_199,
            month_count: 3,
            sticker: Some(sticker(3)),
            text: formatted(""),
            cryptocurrency: String::new(),
            cryptocurrency_amount: 0,
            day_count: 90,
        };
        let stars = types::MessageGiftedStars {
            gifter_user_id: 1,
            receiver_user_id: FRIEND,
            currency: "USD".into(),
            amount: 199,
            star_count: 100,
            sticker: Some(sticker(2)),
            cryptocurrency: String::new(),
            cryptocurrency_amount: 0,
            transaction_id: String::new(),
        };
        let told = [
            (false, Content::MessageGiftedPremium(premium)),
            (true, Content::MessageGiftedStars(stars)),
            (false, Content::MessageGift(usual.clone())),
            (true, Content::MessageGift(to_friend(message_gift(gift(2, 2, 200, Some((12_400, 100_000))), "С днём рождения! 🎂")))),
            (false, Content::MessageUpgradedGift(unique_gift)),
        ];
        let me = self.me;
        let own = shelf(me);
        let friends = shelf(FRIEND).into_iter().filter(|gift| gift.is_saved).collect();
        self.gifts.demo = Made {
            gifts: HashMap::from([(me, own), (FRIEND, friends), (CHANNEL, shelf(CHANNEL))]),
            collections: vec![
                types::GiftCollection { id: 1, name: "Коты".into(), icon: None, gift_count: 2 },
                types::GiftCollection { id: 2, name: "На память".into(), icon: None, gift_count: 1 },
            ],
        };
        let mut chat = Chat::new(FRIEND, ChatKind::Private, name);
        (chat.loaded, chat.complete, chat.start, chat.joined) = (true, true, 0, true);
        chat.place(model::ALL, 1, false);
        chat.status = "была недавно".into();
        chat.messages = told
            .into_iter()
            .enumerate()
            .map(|(at, (out, content))| self.demo_gift_message(at as i64 + 1, out, &content))
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }

    /// What would have happened after a question was answered with yes
    pub(super) fn gift_demo_did(&mut self, ask: &Ask) {
        if let Act::Sell { id } = &ask.act {
            self.gifts.demo.gifts.values_mut().for_each(|all| all.retain(|gift| gift.received_gift_id != *id));
        }
        if let Act::Send { gift, to, text, .. } = &ask.act
            && let Some(sold) = shop().into_iter().find(|one| one.gift.id == *gift)
        {
            self.demo_gift_came(sold.gift, *to, text.clone());
        }
        match ask.price {
            Sum::Stars(price) => self.stars.own = Some(self.stars.balance() - Amount::whole(price)),
            Sum::Ton(price) => self.stars.ton = self.stars.ton.map(|own| own - words::cents(price)),
            Sum::Free => {}
        }
    }

    /// What was sent is among the gifts of whoever got it.
    fn demo_gift_came(&mut self, gift: types::Gift, to: i64, text: types::FormattedText) {
        let mut all = self.gifts.demo.of(to);
        let sell_star_count = gift.default_sell_star_count;
        all.insert(0, types::ReceivedGift {
            received_gift_id: format!("demo-sent-{to}-{}", all.len()),
            sender_id: Some(crate::stars::sender(self.me, true)),
            text,
            is_saved: true,
            date: model::now() as i32,
            sell_star_count,
            ..super::view::bare(SentGift::Regular(types::SentGiftRegular { gift }))
        });
        self.gifts.demo.gifts.insert(to, all);
    }

    pub fn gift_demo_count(&self, peer: i64) -> i32 {
        self.gifts.demo.of(peer).len() as i32
    }

    /// A gift goes into a made-up collection, or out of it.
    pub(super) fn gift_demo_put(&mut self, id: &str, collection: i32, on: bool) {
        self.gift_each(id, |gift| {
            gift.collection_ids.retain(|one| *one != collection);
            if on {
                gift.collection_ids.push(collection);
            }
        });
    }

    /// A message as it would have come from Telegram
    fn demo_gift_message(&self, id: i64, out: bool, content: &Content) -> Message {
        let from = if out { self.me } else { FRIEND };
        let called = |id: i64| self.people.get(&id).map(|person| person.first.clone());
        let name = called(from).unwrap_or_default();
        let mut message = Message {
            id,
            out,
            sender_id: from,
            sender: name.clone(),
            date: model::now() - 7200 + id * 60,
            service: Some(0),
            ..Message::default()
        };
        td::fill(&mut message, content);
        if let Some(Told { with, .. }) = &mut message.gift {
            *with = called(FRIEND).unwrap_or_default();
        }
        let scene = Scene { name: &name, id: from, out, channel: false, names: &called, said: &|_| None };
        message.text = words::line(content, &scene).unwrap_or_default();
        message
    }
}

#[cfg(test)]
pub fn of_message(gift: types::Gift, text: &str) -> types::MessageGift {
    message_gift(gift, text)
}
