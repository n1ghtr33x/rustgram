//! Made-up gifts for `--demo=9610`, where every kind of card is, and for the
//! shop, the shelf of a profile and the market. Nothing here is ever sent.

use super::{
    Told,
    deal::{Act, Ask, Own, Sum},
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
    enums::{AuctionState, GiftForResaleOrder, MessageContent as Content, UpgradedGiftAttributeId as Id, GiftPurchaseOfferState, SentGift, StickerFormat, StickerFullType, UpgradedGiftAttributeRarity, UpgradedGiftOrigin},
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
    /// What the user has put on the gift of the auction, and for whom
    pub bid: Option<(i64, i64)>,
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
        title: "Космический кот".into(),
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
        sold(auction(None).gift, 0, 0),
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

/// A link with Premium
pub fn code(from: tdlib_rs::enums::MessageSender) -> types::MessagePremiumGiftCode {
    types::MessagePremiumGiftCode {
        creator_id: Some(from),
        text: formatted(""),
        is_from_giveaway: false,
        is_unclaimed: false,
        currency: "USD".into(),
        amount: 1_199,
        cryptocurrency: String::new(),
        cryptocurrency_amount: 0,
        month_count: 3,
        day_count: 90,
        sticker: Some(sticker(3)),
        code: "primer".into(),
    }
}

/// A round of an auction that goes on, with somebody's bid in it
pub fn auction(own: Option<(i64, i64)>) -> types::GiftAuctionState {
    let now = model::now() as i32;
    let bid = |star_count, position| types::AuctionBid { star_count, bid_date: now - 500, position };
    let bid_levels = vec![bid(2_400, 1), bid(1_800, 2), bid(1_500, 3), bid(900, 10), bid(300, 50)];
    types::GiftAuctionState {
        gift: types::Gift {
            auction_info: Some(types::GiftAuction { id: "demo".into(), gifts_per_round: 10, start_date: now - 7_200 }),
            ..gift(9, 2, 250, Some((180, 300)))
        },
        state: AuctionState::Active(types::AuctionStateActive {
            start_date: now - 7_200,
            end_date: now + 5 * 3_600,
            min_bid: 250,
            bid_levels,
            top_bidder_user_ids: vec![3, 13, FRIEND],
            rounds: vec![types::AuctionRound { number: 1, duration: 3_600, extend_time: 60, top_winner_count: 3 }],
            current_round_end_date: now + 1_500,
            current_round_number: 3,
            total_round_count: 30,
            distributed_item_count: 120,
            left_item_count: 180,
            acquired_item_count: 2,
            user_bid: own.map(|(star_count, to)| types::UserAuctionBid {
                star_count,
                bid_date: now - 60,
                next_bid_star_count: star_count.saturating_add(50),
                owner_id: crate::stars::sender(to, true),
                was_returned: false,
            }),
        }),
    }
}

pub fn won() -> Vec<types::GiftAuctionAcquiredGift> {
    let one = |auction_round_number, star_count, text: &str| types::GiftAuctionAcquiredGift {
        receiver_id: crate::stars::sender(FRIEND, true),
        date: (model::now() - 5_000) as i32,
        star_count,
        auction_round_number,
        auction_round_position: 4,
        unique_gift_number: 0,
        text: types::FormattedText { text: text.into(), entities: Vec::new() },
        is_private: false,
    };
    vec![one(1, 1_200, "С праздником!"), one(2, 950, "")]
}

/// A gift in the list of statuses, with a picture that is there
pub fn status(custom: i64) -> types::EmojiStatusTypeUpgradedGift {
    types::EmojiStatusTypeUpgradedGift { model_custom_emoji_id: custom, ..super::view::worn_status(&unique(1_207)) }
}

/// How likely a background or a symbol stays when gifts are burned for another
pub fn odds() -> Vec<types::AttributeCraftPersistenceProbability> {
    [[300, 0, 0, 0], [250, 600, 0, 0], [220, 500, 800, 0], [200, 450, 700, 950]]
        .map(|row| types::AttributeCraftPersistenceProbability { persistence_chance_per_mille: row.into() })
        .into()
}

/// What a gift may become
pub fn looks() -> types::GiftUpgradePreview {
    let all: Vec<_> = (0..12).map(unique).collect();
    let now = model::now() as i32;
    let price = |date, star_count| types::GiftUpgradePrice { date, star_count };
    types::GiftUpgradePreview {
        models: all.iter().map(|one| one.model.clone()).collect(),
        symbols: all.iter().map(|one| one.symbol.clone()).collect(),
        backdrops: all.iter().map(|one| one.backdrop.clone()).collect(),
        prices: vec![price(now - 600, 120), price(now + 86_400, 25)],
        next_prices: vec![price(now + 150, 95), price(now + 400, 90)],
    }
}

pub fn variants() -> types::GiftUpgradeVariants {
    let all: Vec<_> = (0..12).map(unique).collect();
    types::GiftUpgradeVariants {
        models: all.iter().take(3).map(|one| one.model.clone()).collect(),
        symbols: all.iter().take(1).map(|one| one.symbol.clone()).collect(),
        backdrops: all.iter().take(4).map(|one| one.backdrop.clone()).collect(),
    }
}

/// What others sell, sorted and filtered as Telegram would do it
pub fn market(order: &GiftForResaleOrder, chosen: &[Id]) -> types::GiftsForResale {
    let sold = |number: i32| {
        let mut gift = unique(number);
        let only_ton = number % 5 == 0;
        gift.resale_parameters = Some(types::GiftResaleParameters {
            star_count: i64::from(number % 7) * 150 + 700,
            toncoin_cent_count: i64::from(number % 7) * 75 + 350,
            toncoin_only: only_ton,
        });
        gift
    };
    let all: Vec<_> = (2..14).map(|number| sold(number * 13)).collect();
    let fits = |gift: &types::UpgradedGift| {
        let mut wanted = [(false, false); 3];
        for id in chosen {
            let (at, same) = match id {
                Id::Model(id) => (0, id.sticker_id == gift.model.sticker.id),
                Id::Backdrop(id) => (1, id.backdrop_id == gift.backdrop.id),
                Id::Symbol(id) => (2, id.sticker_id == gift.symbol.sticker.id),
            };
            wanted[at] = (true, wanted[at].1 || same);
        }
        wanted.iter().all(|(asked, same)| !asked || *same)
    };
    let mut found: Vec<_> = all.iter().filter(|gift| fits(gift)).cloned().collect();
    match order {
        GiftForResaleOrder::Price => found.sort_by_key(|gift| gift.resale_parameters.as_ref().map(|price| price.star_count)),
        GiftForResaleOrder::PriceChangeDate => found.reverse(),
        GiftForResaleOrder::Number => found.sort_by_key(|gift| gift.number),
    }
    let count = |same: &dyn Fn(&types::UpgradedGift) -> bool| all.iter().filter(|gift| same(gift)).count() as i32;
    let mut models: Vec<types::UpgradedGiftModelCount> = Vec::new();
    let mut backdrops: Vec<types::UpgradedGiftBackdropCount> = Vec::new();
    for gift in &all {
        if !models.iter().any(|one| one.model.sticker.id == gift.model.sticker.id) {
            let total_count = count(&|other| other.model.sticker.id == gift.model.sticker.id);
            models.push(types::UpgradedGiftModelCount { model: gift.model.clone(), total_count });
        }
        if !backdrops.iter().any(|one| one.backdrop.id == gift.backdrop.id) {
            let total_count = count(&|other| other.backdrop.id == gift.backdrop.id);
            backdrops.push(types::UpgradedGiftBackdropCount { backdrop: gift.backdrop.clone(), total_count });
        }
    }
    let symbols = vec![types::UpgradedGiftSymbolCount { symbol: all[0].symbol.clone(), total_count: all.len() as i32 }];
    types::GiftsForResale {
        total_count: found.len() as i32,
        gifts: found.into_iter().map(|gift| types::GiftForResale { gift, received_gift_id: String::new() }).collect(),
        models,
        symbols,
        backdrops,
        next_offset: String::new(),
    }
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
            id: 1 + number % looks.len() as i32,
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
        value_amount: 6_000,
        value_usd_amount: 6_000,
    }
}

/// What one of the made-up people has: one of every kind
fn shelf(owner: i64) -> Vec<types::ReceivedGift> {
    let usual = |id, file, stars, left| SentGift::Regular(types::SentGiftRegular { gift: gift(id, file, stars, left) });
    let rare = |number, price| {
        let mut gift = unique(number);
        gift.owner_id = Some(crate::stars::sender(owner, owner > 0));
        gift.resale_parameters = price;
        gift.craft_probability_per_mille = if owner > 0 { 50 + number % 100 } else { 0 };
        // Who gave it is written on it, until that is paid away.
        gift.original_details = (number == 1207 && owner > 0).then(|| types::UpgradedGiftOriginalDetails {
            sender_id: Some(crate::stars::sender(FRIEND, true)),
            receiver_id: crate::stars::sender(owner, true),
            text: formatted("На удачу!"),
            date: (model::now() - 9 * 86_400) as i32,
        });
        // One of them is the theme of a chat already.
        gift.used_theme_chat_id = if number == 77 { FRIEND } else { 0 };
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

/// A message about a collectible gift that `to` has got
pub fn of_unique(gift: types::UpgradedGift, to: i64) -> Content {
    Content::MessageUpgradedGift(types::MessageUpgradedGift {
        received_gift_id: format!("demo-{}", gift.number),
        gift,
        sender_id: Some(crate::stars::sender(FRIEND, true)),
        receiver_id: crate::stars::sender(to, true),
        origin: UpgradedGiftOrigin::Transfer,
        is_saved: true,
        can_be_transferred: true,
        was_transferred: false,
        transfer_star_count: 25,
        drop_original_details_star_count: 0,
        next_transfer_date: 0,
        next_resale_date: 0,
        export_date: 0,
        craft_date: 0,
    })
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
        // Its upgrade was paid for with it.
        let usual = types::MessageGift {
            can_be_upgraded: true,
            prepaid_upgrade_star_count: 25,
            ..message_gift(gift(1, 3, 50, None), "")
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
        let offer = |number, state| {
            Content::MessageUpgradedGiftPurchaseOffer(types::MessageUpgradedGiftPurchaseOffer {
                gift: unique(number),
                state,
                price: Sum::Stars(4_000).price().unwrap(),
                expiration_date: (model::now() + 9 * 3600 + 900) as i32,
            })
        };
        let told = [
            (false, Content::MessagePremiumGiftCode(code(crate::stars::sender(FRIEND, true)))),
            (true, Content::MessagePremiumGiftCode(code(crate::stars::sender(self.me, true)))),
            (false, Content::MessageGiftedPremium(premium)),
            (true, Content::MessageGiftedStars(stars)),
            (false, Content::MessageGift(usual)),
            (true, Content::MessageGift(to_friend(message_gift(gift(2, 2, 200, Some((12_400, 100_000))), "С днём рождения! 🎂")))),
            (false, of_unique(unique(1207), 1)),
            (false, offer(42, GiftPurchaseOfferState::Pending)),
            (true, offer(1207, GiftPurchaseOfferState::Rejected)),
        ];
        let me = self.me;
        let own = shelf(me);
        let friends = shelf(FRIEND).into_iter().filter(|gift| gift.is_saved).collect();
        // She wants the button beside the field.
        self.gifts.wanted.insert(FRIEND, (true, true));
        self.gifts.demo = Made {
            gifts: HashMap::from([(me, own), (FRIEND, friends), (CHANNEL, shelf(CHANNEL))]),
            collections: vec![
                types::GiftCollection { id: 1, name: "Коты".into(), icon: None, gift_count: 2 },
                types::GiftCollection { id: 2, name: "На память".into(), icon: None, gift_count: 1 },
            ],
            bid: None,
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
        match &ask.act {
            Act::Sell { id } => _ = self.demo_gift_gone(id),
            Act::Transfer { gift, to } => {
                if let Some(mut gift) = self.demo_gift_gone(&gift.id) {
                    if let SentGift::Upgraded(gift) = &mut gift.gift {
                        gift.gift.owner_id = Some(crate::stars::sender(*to, *to > 0));
                    }
                    (gift.sender_id, gift.is_pinned) = (Some(crate::stars::sender(self.me, true)), false);
                    let mut all = self.gifts.demo.of(*to);
                    all.insert(0, gift);
                    self.gifts.demo.gifts.insert(*to, all);
                }
            }
            Act::Buy { gift, to } => {
                let (mut gift, number) = ((**gift).clone(), gift.number);
                gift.resale_parameters = None;
                gift.owner_id = Some(crate::stars::sender(*to, *to > 0));
                let mut all = self.gifts.demo.of(*to);
                all.insert(0, types::ReceivedGift {
                    received_gift_id: format!("demo-bought-{to}-{number}"),
                    is_saved: true,
                    can_be_transferred: true,
                    transfer_star_count: 25,
                    date: model::now() as i32,
                    ..super::view::bare(SentGift::Upgraded(types::SentGiftUpgraded { gift }))
                });
                self.gifts.demo.gifts.insert(*to, all);
            }
            Act::Answer { message, accept, .. } => {
                let state = if *accept { GiftPurchaseOfferState::Accepted } else { GiftPurchaseOfferState::Rejected };
                let told = self.chat_mut(FRIEND).and_then(|chat| chat.messages.iter_mut().find(|one| one.id == *message));
                if let Some(told) = told.and_then(|message| message.gift.as_mut())
                    && let Content::MessageUpgradedGiftPurchaseOffer(offer) = &*told.content
                {
                    let offer = types::MessageUpgradedGiftPurchaseOffer { state, ..offer.clone() };
                    told.content = std::sync::Arc::new(Content::MessageUpgradedGiftPurchaseOffer(offer));
                }
            }
            Act::Bid { total, to, .. } => self.gifts.demo.bid = Some((*total, *to)),
            Act::Theme { gift, chat } => self.demo_gift_look(*chat, gift),
            _ => {}
        }
        if let Act::Send { gift, to, text, .. } = &ask.act
            && let Some(sold) = shop().into_iter().find(|one| one.gift.id == *gift)
        {
            self.demo_gift_came(sold.gift, *to, text.clone());
        }
        self.rebuild();
        if ask.stars() > 0 {
            self.stars.own = Some(self.stars.balance() - Amount::whole(ask.stars()));
        }
        if let Sum::Ton(price) = ask.price {
            self.stars.ton = self.stars.ton.map(|own| own - words::cents(price));
        }
    }

    pub(super) fn gift_demo_auction(&self) -> types::GiftAuctionState {
        auction(self.gifts.demo.bid)
    }

    /// Two and more make a made-up one; one alone is lost.
    pub(super) fn gift_demo_craft(&mut self, gifts: &[Own]) -> Option<types::ReceivedGift> {
        let first = gifts.iter().filter_map(|gift| self.demo_gift_gone(&gift.id)).collect::<Vec<_>>().into_iter().next()?;
        let mut gift = unique(5_001);
        gift.owner_id = Some(crate::stars::sender(self.me, true));
        gift.is_crafted = true;
        let made = types::ReceivedGift {
            received_gift_id: "demo-crafted".into(),
            date: model::now() as i32,
            sender_id: None,
            collection_ids: Vec::new(),
            drop_original_details_star_count: 0,
            gift: SentGift::Upgraded(types::SentGiftUpgraded { gift }),
            ..first
        };
        let all = self.gifts.demo.gifts.get_mut(&self.me).filter(|_| gifts.len() > 1)?;
        all.insert(0, made.clone());
        Some(made)
    }

    fn demo_gift_gone(&mut self, id: &str) -> Option<types::ReceivedGift> {
        self.gifts.demo.gifts.values_mut().find_map(|all| {
            let at = all.iter().position(|gift| gift.received_gift_id == id)?;
            Some(all.remove(at))
        })
    }

    /// What an upgrade makes of a made-up gift
    pub(super) fn gift_demo_rise(&mut self, id: &str, keep: bool) -> Option<types::ReceivedGift> {
        let all = self.gifts.demo.gifts.iter_mut();
        let (owner, old) = all.flat_map(|(owner, all)| all.iter_mut().map(|gift| (*owner, gift))).find(|(_, gift)| gift.received_gift_id == id)?;
        let owner = || crate::stars::sender(owner, owner > 0);
        let mut gift = unique(4_121);
        gift.owner_id = Some(owner());
        gift.original_details = keep.then(|| types::UpgradedGiftOriginalDetails {
            sender_id: old.sender_id.clone(),
            receiver_id: owner(),
            text: old.text.clone(),
            date: old.date,
        });
        *old = types::ReceivedGift {
            gift: SentGift::Upgraded(types::SentGiftUpgraded { gift }),
            can_be_upgraded: false,
            can_be_transferred: true,
            transfer_star_count: 25,
            sell_star_count: 0,
            drop_original_details_star_count: if keep { 500 } else { 0 },
            ..old.clone()
        };
        Some(old.clone())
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
        message.text = words::line(content, &scene).or_else(|| crate::stars::messages::line(content, &scene)).unwrap_or_default();
        message
    }
}

#[cfg(test)]
pub fn of_message(gift: types::Gift, text: &str) -> types::MessageGift {
    message_gift(gift, text)
}
