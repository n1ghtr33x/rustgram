//! Chats for looking at stars and payments without an account: `--demo=-9600`
//! and `--demo=9601` to 9603 open them. Nothing here is ever sent.

use super::{
    Amount, STAR,
    ledger::{Book, Deal, Ledger, Subscription, Way},
    react::Giver,
    sheet::{Page, Spend, Then, What},
    topup::Pack,
};
use crate::{
    bots::pay::demo_checkout,
    kit::lang::{t, tf, tn},
    messages::rich,
    people::profile::Person,
    telegram::model::{self, Button, ButtonLook, Chat, ChatKind, MediaKind, Message, Press, Reaction, ReactionKind},
    ui::Rustgram,
};
use gpui::{Context, Window};
use tdlib_rs::{
    enums::{
        ChatRevenueTransactionType, InputInvoice, RevenueWithdrawalState, StarTransactionType as Star,
        TelegramPaymentPurpose, TonTransactionType as Ton,
    },
    types,
};

/// A channel of the user with a post for stars and paid reactions
const CHANNEL: i64 = -9600;
/// A bot that sells for money and for stars
const SHOP: i64 = 9601;
/// Somebody who wants stars for every message, and somebody who gives them
const DEAR: i64 = 9602;
const PAYER: i64 = 9603;

const DAY: i64 = 86_400;

pub fn countries() -> Vec<(String, String)> {
    [("DE", "Германия"), ("GE", "Грузия"), ("KZ", "Казахстан"), ("UA", "Украина"), ("GB", "Великобритания")]
        .map(|(code, name)| (code.into(), name.into()))
        .to_vec()
}

pub fn packs() -> Vec<Pack> {
    [(50, 99, false), (75, 149, true), (100, 199, false), (250, 499, false), (500, 999, true), (1000, 1999, false)]
        .map(|(stars, amount, extra)| Pack { stars, currency: "USD".into(), amount, extra })
        .to_vec()
}

/// Who has given the most to a post, and the channels to give as
pub fn givers() -> (Vec<Giver>, Vec<i64>) {
    let of = |id, count, mine| Giver { id, count, mine };
    (vec![of(DEAR, 300, false), of(0, 120, false), of(1, 40, true), of(PAYER, 30, false)], vec![CHANNEL])
}

pub fn subscriptions() -> Vec<Subscription> {
    let sub = |id: &str, chat, days: i64, price| Subscription {
        id: id.into(),
        chat,
        until: model::now() + days * DAY,
        price,
        canceled: false,
        by_bot: false,
        title: String::new(),
        photo: None,
        reuse: false,
        link: String::new(),
    };
    vec![
        sub("1", CHANNEL, 12, 250),
        Subscription { title: "Скидки каждый день".into(), canceled: true, ..sub("2", SHOP, 5, 99) },
        Subscription { link: "https://t.me/$demo".into(), ..sub("3", SHOP, -3, 40) },
    ]
}

/// The transactions of the user, or of the channel of the user
pub fn ledger(book: Book) -> Ledger {
    let when = |days: i64| (model::now() - days * DAY) as i32;
    let star = |id: &str, count: i64, nanos: i32, days: i64, kind: Star| {
        let amount = types::StarAmount { star_count: count, nanostar_count: nanos };
        let deal = types::StarTransaction {
            id: id.into(),
            star_amount: amount,
            is_refund: false,
            date: when(days),
            r#type: kind,
        };
        Deal::of_stars(deal).0
    };
    let deals = match (book.owner < 0, book.ton) {
        (false, false) => vec![
            star("a1", 500, 0, 1, Star::FragmentDeposit),
            star(
                "a2",
                -25,
                0,
                2,
                Star::ChannelPaidReactionSend(types::StarTransactionTypeChannelPaidReactionSend {
                    chat_id: CHANNEL,
                    message_id: 1,
                }),
            ),
            star(
                "a3",
                -150,
                0,
                4,
                Star::BotInvoicePurchase(types::StarTransactionTypeBotInvoicePurchase {
                    user_id: SHOP,
                    product_info: types::ProductInfo { title: "Набор стикеров".into(), ..Default::default() },
                }),
            ),
            star(
                "a4",
                100,
                0,
                9,
                Star::UserDeposit(types::StarTransactionTypeUserDeposit { user_id: PAYER, sticker: None }),
            ),
        ],
        (false, true) => {
            let ton = |id: &str, amount: i64, days: i64, kind: Ton| {
                let (date, id) = (when(days), id.to_string());
                Deal::of_ton(types::TonTransaction { id, ton_amount: amount, is_refund: false, date, r#type: kind })
            };
            let paid = types::TonTransactionTypeSuggestedPostPayment { chat_id: CHANNEL };
            let got = types::TonTransactionTypeFragmentDeposit { is_gift: false, sticker: None };
            vec![
                ton("t1", 7_500_000_000, 3, Ton::FragmentDeposit(got)),
                ton("t2", -1_250_000_000, 6, Ton::SuggestedPostPayment(paid)),
            ]
        }
        (true, false) => vec![
            star(
                "c1",
                40,
                0,
                1,
                Star::ChannelPaidReactionReceive(types::StarTransactionTypeChannelPaidReactionReceive {
                    user_id: DEAR,
                    message_id: 1,
                }),
            ),
            star(
                "c2",
                -1000,
                0,
                5,
                Star::FragmentWithdrawal(types::StarTransactionTypeFragmentWithdrawal {
                    withdrawal_state: Some(RevenueWithdrawalState::Pending),
                }),
            ),
        ],
        (true, true) => {
            let ads = types::ChatRevenueTransactionTypeSponsoredMessageEarnings { start_date: when(9), end_date: when(2) };
            let deal = types::ChatRevenueTransaction {
                cryptocurrency: "TON".into(),
                cryptocurrency_amount: 3_450_000_000,
                r#type: ChatRevenueTransactionType::SponsoredMessageEarnings(ads),
            };
            vec![Deal::of_channel(book.owner, 0, deal)]
        }
    };
    let fits = |deal: &Deal| match book.way {
        Way::All => true,
        Way::In => !deal.amount.is_out(),
        Way::Out => deal.amount.is_out(),
    };
    Ledger::made(deals.into_iter().filter(fits).collect())
}

/// What the made-up chats sell
pub fn bill(this: &Rustgram, invoice: InputInvoice, _: &mut Context<Rustgram>) -> Page {
    let shop = (SHOP, this.chat_name(SHOP));
    let spend = |to: (i64, String), title: &str, words, price, then| {
        Page::Spend(Spend {
            to,
            title: title.into(),
            words,
            price,
            action: None,
            what: What::Form { invoice: invoice.clone(), form: 0, then },
        })
    };
    let title = t("lng_credits_box_out_title");
    match &invoice {
        InputInvoice::Message(place) if place.chat_id == CHANNEL => {
            let name = this.chat_name(CHANNEL);
            let media = tf(
                "lng_credits_box_out_both",
                &[("photo", &tn("lng_credits_box_out_photos", 2, &[])), ("video", t("lng_credits_box_out_video"))],
            );
            let words = tn("lng_credits_box_out_media", 50, &[("media", &media), ("chat", &name)]);
            spend((CHANNEL, name), title, words, 50, Then::Media)
        }
        InputInvoice::Message(place) if (place.chat_id, place.message_id) == (SHOP, 2) => {
            let words = tn("lng_credits_box_out_sure", 5000, &[("text", "Полный каталог"), ("bot", &shop.1)]);
            spend(shop, title, words, 5000, Then::Paid)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::JoinChat(_) }) => {
            crate::bots::pay::join_page(invoice.clone(), 0, "Закрытый канал", 250, 30 * DAY as i32)
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(pack) }) if pack.user_id != this.me => {
            let months = tn("lng_premium_gift_duration_months", pack.month_count.into(), &[]);
            let name = (pack.user_id, this.chat_name(pack.user_id));
            let check = demo_checkout(invoice, t("lng_gift_premium_label"), &months, name);
            Page::Invoice(Box::new(check))
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::PremiumGift(_) }) => {
            let (title, about) = (t("lng_premium_summary_title"), t("lng_premium_summary_user_about"));
            Page::Invoice(Box::new(demo_checkout(invoice, title, about, (0, "Telegram".into()))))
        }
        InputInvoice::Telegram(types::InputInvoiceTelegram {
            purpose: TelegramPaymentPurpose::PremiumGiveaway(_) | TelegramPaymentPurpose::StarGiveaway(_),
        }) => {
            let (title, about) = (t("lng_boosts_get_boosts"), t("lng_boosts_get_boosts_subtext"));
            Page::Invoice(Box::new(demo_checkout(invoice, title, about, (0, "Telegram".into()))))
        }
        InputInvoice::Telegram(_) => {
            let check = demo_checkout(invoice, "Звёзды Telegram", "Пополнение баланса", (0, "Telegram".into()));
            Page::Invoice(Box::new(check))
        }
        _ => {
            let check = demo_checkout(invoice, "Фонарь", "Светит восемь часов и не боится дождя.", shop);
            Page::Invoice(Box::new(check))
        }
    }
}

impl Rustgram {
    /// The chats of this file, and what the made-up user has
    pub fn add_demo_stars(&mut self) {
        (self.stars.own, self.stars.ton) = (Some(Amount::whole(565)), Some(Amount::nanos(6_250_000_000)));
        let made = |id, kind, title: &str| {
            let mut chat = Chat::new(id, kind, title);
            (chat.loaded, chat.complete, chat.start, chat.joined) = (true, true, 0, true);
            chat.place(model::ALL, 1, false);
            chat
        };
        let said = |id: i64, from: i64, sender: &str, text: &str| Message {
            id,
            sender_id: from,
            sender: sender.into(),
            text: text.into(),
            date: model::now() - 7200 + id * 60,
            ..Message::default()
        };
        let pay = |text: &str| {
            vec![vec![Button { text: text.into(), look: ButtonLook::Usual, press: Press::Buy }]]
        };
        let name = "Фонарь и путь";
        let mut channel = made(CHANNEL, ChatKind::Channel, name);
        channel.power = crate::groups::manage::Power::ALL;
        channel.status = "1 204 подписчика".into();
        let paid = |count, chosen| Reaction { kind: ReactionKind::Paid, count, chosen };
        let first = Message { reactions: vec![paid(490, true)], ..said(1, CHANNEL, name, "Где мы были в этом году") };
        let hidden = |media: model::Media| model::Media { file: 0, full: 0, clip: None, veiled: true, ..media };
        let parts = [MediaKind::Photo, MediaKind::Video, MediaKind::Photo].map(model::demo_media).map(hidden).to_vec();
        let paid = super::post::Paid { price: 50, parts, open: false };
        let second = Message {
            media: paid.parts.first().cloned(),
            paid: Some(paid),
            ..said(2, CHANNEL, name, "Два снимка и видео с последнего похода")
        };
        channel.messages = vec![first, second];
        channel.last = channel.messages.last().cloned();
        self.chats.push(channel);
        self.stars.sells.insert(CHANNEL);
        self.stars.earns.extend([CHANNEL, SHOP]);
        self.stars.ads.insert(CHANNEL, true);

        let name = "Магазин фонарей";
        let mut shop = made(SHOP, ChatKind::Private, name);
        (shop.bot, shop.status) = (true, "бот".into());
        let photo = Some(model::demo_media(MediaKind::Photo));
        let bill = |receipt| types::MessageInvoice {
            total_amount: 249_000,
            currency: "RUB".into(),
            is_test: true,
            receipt_message_id: receipt,
            ..Default::default()
        };
        let lamp = |receipt| format!("Фонарь\nСветит восемь часов.\n{}", super::post::invoice_state(&bill(receipt)));
        let link = |id, words: &str, url: &str| {
            let kind = rich::Kind::Link(rich::Link::Hidden(url.into()));
            Message { entities: vec![rich::Entity { range: 0..words.len(), kind }], ..said(id, SHOP, name, words) }
        };
        let mut paid = Message { buttons: pay(""), ..said(3, SHOP, name, &lamp(3)) };
        super::post::name_receipt(&bill(3), &mut paid.buttons);
        shop.messages = vec![
            Message { media: photo, buttons: pay("Заплатить 2 490 ₽"), ..said(1, SHOP, name, &lamp(0)) },
            Message { buttons: pay(&format!("Заплатить {STAR} 5000")), ..said(2, SHOP, name, "Полный каталог") },
            paid,
            link(4, "Закрытый канал", "tg://join?invite=paid"),
            link(5, "Пополнить до тысячи", "tg://stars_topup?balance=1000&purpose=subs"),
        ];
        shop.last = shop.messages.last().cloned();
        self.chats.push(shop);

        for (id, name, text) in [
            (DEAR, "Ирина Платная", "Пишите, если это важно."),
            (PAYER, "Павел Щедрый", "Здравствуйте! Можно вопрос?"),
        ] {
            let mut chat = made(id, ChatKind::Private, name);
            chat.messages = vec![said(1, id, name, text)];
            chat.last = chat.messages.last().cloned();
            chat.status = "был(а) недавно".into();
            self.chats.push(chat);
        }
        for (id, name, bot, contact) in [
            (SHOP, "Магазин фонарей", true, false),
            (DEAR, "Ирина Платная", false, true),
            (PAYER, "Павел Щедрый", false, true),
        ] {
            let person = Person { name: name.into(), first: name.into(), bot, contact, ..Person::default() };
            self.people.insert(id, person);
        }
        self.stars.note_price(DEAR, 25);
        self.stars.fees.insert(DEAR, 25);
        self.stars.payers.insert(PAYER, 10);
    }

    /// Something was given for stars.
    pub fn star_demo_paid(&mut self, invoice: &InputInvoice, cx: &mut Context<Self>) {
        if let InputInvoice::Message(place) = invoice {
            self.star_demo_opened(place.chat_id, place.message_id);
        }
        cx.notify();
    }

    /// Something was given for money.
    pub fn star_demo_bought(&mut self, invoice: &InputInvoice, _: &mut Window, cx: &mut Context<Self>) {
        if let InputInvoice::Telegram(types::InputInvoiceTelegram { purpose: TelegramPaymentPurpose::Stars(pack) }) = invoice
        {
            self.stars.own = Some(self.stars.balance() + Amount::whole(pack.star_count));
        }
        cx.notify();
    }
}
