//! What came and went: the page of the settings about stars and that about
//! Toncoins, the list of transactions, the card of each, and what is paid for
//! every month. settings_credits.cpp, settings_credits_graphics.cpp,
//! info_statistics_list_controllers.cpp

use super::{
    Amount, GEM, STAR, sender,
    sheet::{Bill, Page, WIDE, centered, terms, title},
    topup,
};
use crate::{
    kit::{
        emoji,
        lang::{say, t, tf, tn},
        theme::c,
    },
    messages::reactions::pixels,
    settings::window::{gap, head, note, page_row, plain_row},
    telegram::{
        model::{self, Media},
        td::photo_media,
    },
    ui::{Rustgram, avatar, strip_tab},
};
use gpui::{AnyElement, ClickEvent, ClipboardItem, Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{
        self, ChatRevenueTransactionType, PaidMedia, RevenueWithdrawalState,
        StarSubscriptionType, StarTransactionType as Star, TonTransactionType as Ton, TransactionDirection,
    },
    functions, types,
};

/// FirstTransactionsSlice, and how many every next step brings
const FIRST: i32 = 20;
const MORE: i32 = 100;

/// Which transactions a tab shows
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Way {
    #[default]
    All,
    In,
    Out,
}

impl Way {
    const TABS: [(Self, &'static str); 3] = [
        (Self::All, "lng_credits_summary_history_tab_full"),
        (Self::In, "lng_credits_summary_history_tab_in"),
        (Self::Out, "lng_credits_summary_history_tab_out"),
    ];

    fn direction(self) -> Option<TransactionDirection> {
        match self {
            Self::All => None,
            Self::In => Some(TransactionDirection::Incoming),
            Self::Out => Some(TransactionDirection::Outgoing),
        }
    }
}

/// The transactions of somebody, of one currency and in one direction
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Book {
    /// The user, a bot of the user or a channel
    pub owner: i64,
    pub ton: bool,
    pub way: Way,
}

#[derive(Default)]
pub struct Ledger {
    pub deals: Vec<Deal>,
    /// Where the next part begins, or nothing at the end
    next: Option<String>,
    loading: bool,
    pub known: bool,
}

impl Ledger {
    pub fn made(deals: Vec<Deal>) -> Self {
        Self { deals, known: true, ..Self::default() }
    }

    /// Puts a part under the others. Something new may have moved the list
    /// meanwhile, so nothing comes twice.
    fn add(&mut self, deals: Vec<Deal>, next: String) {
        let have: std::collections::HashSet<_> = self.deals.iter().map(|deal| (deal.id.clone(), deal.refund)).collect();
        self.deals.extend(deals.into_iter().filter(|deal| deal.id.is_empty() || !have.contains(&(deal.id.clone(), deal.refund))));
        self.next = Some(next).filter(|next| !next.is_empty());
        (self.loading, self.known) = (false, true);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Done,
    Pending,
    Failed,
}

/// What stands in a line of the card
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    Peer(i64),
    /// A message, by its chat
    Post(i64, i64),
    /// The same under a word of its own
    Said(&'static str, i64, i64),
    Link(String),
    /// How rare something is, after its name
    Tagged(String, String),
    /// What can be done about it, as a small button after the words
    Step(String, String, crate::gifts::Step),
}

/// One transaction
#[derive(Clone, Default)]
pub struct Deal {
    pub id: String,
    pub amount: Amount,
    pub ton: bool,
    pub refund: bool,
    pub stage: Stage,
    pub date: i64,
    /// Who is on the other side, or zero
    pub peer: i64,
    /// What it was, for the list and for the card
    pub what: String,
    /// What was bought, when it has a name
    pub thing: String,
    pub about: String,
    pub photo: Option<Media>,
    pub rows: Vec<(&'static str, Cell)>,
}

/// FormatCommission: `25` of a thousand is `2,5%`
pub fn commission(per_mille: i32) -> String {
    match per_mille % 10 {
        0 => format!("{}%", per_mille / 10),
        rest => format!("{},{}%", per_mille / 10, rest.abs()),
    }
}

fn gift_name(gift: &types::UpgradedGift) -> String {
    format!("{} #{}", gift.title, gift.number)
}

impl Deal {
    pub fn of_stars(deal: types::StarTransaction) -> (Self, Vec<types::File>) {
        let mut made = Self {
            id: deal.id,
            amount: Amount::from(&deal.star_amount),
            refund: deal.is_refund,
            date: deal.date.into(),
            ..Self::default()
        };
        let files = made.read(deal.r#type);
        (made, files)
    }

    fn put(&mut self, peer: i64, what: &'static str) {
        (self.peer, self.what) = (peer, t(what).into());
    }

    fn row(&mut self, name: &'static str, cell: Cell) {
        self.rows.push((name, cell));
    }

    /// Money that comes or goes by a way that has a name but nobody behind it
    fn via(&mut self, what: &'static str, via: &'static str) {
        self.put(0, what);
        self.about = t(via).into();
        self.row("lng_credits_box_history_entry_via", Cell::Text(t(via).into()));
    }

    fn withdrawn(&mut self, state: Option<RevenueWithdrawalState>) {
        self.via("lng_credits_box_history_entry_fragment", "lng_credits_box_history_entry_fragment");
        match state {
            Some(RevenueWithdrawalState::Pending) => self.stage = Stage::Pending,
            Some(RevenueWithdrawalState::Failed) => self.stage = Stage::Failed,
            Some(RevenueWithdrawalState::Succeeded(done)) => {
                self.row("lng_credits_box_history_entry_success_date", Cell::Text(model::exact(done.date.into())));
                self.row("lng_credits_box_history_entry_success_url", Cell::Link(done.url));
            }
            None => {}
        }
    }

    fn media(&mut self, peer: i64, message: Option<i64>, media: &[PaidMedia]) {
        self.put(peer, "lng_credits_box_history_entry_media");
        if !media.is_empty() {
            self.about = super::media::media_words(media);
        }
        if let Some(message) = message.filter(|message| *message != 0) {
            // The post is in the channel that sells, which is not always the peer.
            self.row("lng_credits_box_history_entry_media", Cell::Post(peer, message));
        }
    }

    fn product(&mut self, peer: i64, thing: types::ProductInfo) -> Vec<types::File> {
        self.put(peer, "lng_credits_summary_history_entry_inner_in");
        (self.thing, self.about) = (thing.title, thing.description.text);
        let found = thing.photo.as_ref().and_then(|photo| photo_media(&photo.sizes, &photo.minithumbnail));
        let Some((media, file)) = found else { return Vec::new() };
        self.photo = Some(media);
        vec![file.clone()]
    }

    fn subscribed(&mut self) {
        self.what = t("lng_credits_box_history_entry_subscription").into();
        self.row("lng_gift_link_label_reason", Cell::Text(self.what.clone()));
    }

    fn sold(&mut self, peer: i64, gift: String, per_mille: i32, full: Amount) {
        self.put(peer, "lng_credits_box_history_entry_gift_sold");
        self.thing = gift;
        self.fee(per_mille, full);
    }

    /// The part that Telegram has kept, and the whole price
    fn fee(&mut self, per_mille: i32, kept: Amount) {
        if !kept.is_zero() {
            let full = (self.amount + kept).abs();
            self.row("lng_credits_box_history_entry_gift_full_price", Cell::Text(self.sum(full)));
            self.row("lng_star_ref_commission_title", Cell::Text(commission(per_mille)));
        }
    }

    fn affiliate(&mut self, info: Option<types::AffiliateInfo>) {
        if let Some(info) = info {
            self.row("lng_credits_box_history_entry_affiliate", Cell::Peer(info.affiliate_chat_id));
            self.row("lng_star_ref_commission_title", Cell::Text(commission(info.commission_per_mille)));
        }
    }

    fn sum(&self, amount: Amount) -> String {
        format!("{} {}", amount.text(), if self.ton { GEM } else { STAR })
    }

    /// Everything that a transaction with stars can be: `StarTransactionType`
    fn read(&mut self, kind: Star) -> Vec<types::File> {
        const MESSAGE: &str = "lng_credits_box_history_entry_message";
        const REACTION: &str = "lng_credits_box_history_entry_reaction_name";
        const FULL: &str = "lng_credits_paid_messages_full";
        let post = |chat: i64, message: i64| (message != 0).then_some((MESSAGE, Cell::Post(chat, message)));
        match kind {
            Star::PremiumBotDeposit => self
                .via("lng_credits_box_history_entry_premium_bot", "lng_credits_box_history_entry_via_premium_bot"),
            Star::AppStoreDeposit => {
                self.via("lng_credits_summary_history_entry_inner_in", "lng_credits_box_history_entry_app_store")
            }
            Star::GooglePlayDeposit => {
                self.via("lng_credits_summary_history_entry_inner_in", "lng_credits_box_history_entry_play_market")
            }
            Star::FragmentDeposit => {
                self.via("lng_credits_box_history_entry_fragment", "lng_credits_box_history_entry_fragment")
            }
            Star::UserDeposit(from) => self.put(from.user_id, "lng_credits_box_history_entry_gift_name"),
            Star::GiveawayDeposit(from) => {
                self.put(from.chat_id, "lng_credits_box_history_entry_giveaway_name");
                self.row("lng_gift_link_label_reason", Cell::Text(t("lng_gift_link_reason_giveaway").into()));
                self.rows.extend(post(from.chat_id, from.giveaway_message_id));
            }
            Star::FragmentWithdrawal(to) => self.withdrawn(to.withdrawal_state),
            Star::TelegramAdsWithdrawal => {
                self.via("lng_credits_box_history_entry_ads", "lng_credits_box_history_entry_ads")
            }
            Star::TelegramApiUsage(used) => {
                self.put(0, "lng_credits_box_history_entry_api");
                let count = tn("lng_credits_box_history_entry_floodskip_about", used.request_count.into(), &[]);
                self.about = count.clone();
                self.row("lng_credits_box_history_entry_floodskip_row", Cell::Text(used.request_count.to_string()));
            }
            Star::BotPaidMediaPurchase(sold) => self.media(sold.user_id, None, &sold.media),
            Star::BotPaidMediaSale(sold) => {
                self.media(sold.user_id, None, &sold.media);
                self.affiliate(sold.affiliate);
            }
            Star::ChannelPaidMediaPurchase(sold) => self.media(sold.chat_id, Some(sold.message_id), &sold.media),
            Star::ChannelPaidMediaSale(sold) => self.media(sold.user_id, None, &sold.media),
            Star::BotInvoicePurchase(sold) => return self.product(sold.user_id, sold.product_info),
            Star::BotInvoiceSale(sold) => {
                let files = self.product(sold.user_id, sold.product_info);
                self.affiliate(sold.affiliate);
                return files;
            }
            Star::BotSubscriptionPurchase(sold) => {
                let files = self.product(sold.user_id, sold.product_info);
                self.subscribed();
                return files;
            }
            Star::BotSubscriptionSale(sold) => {
                let files = self.product(sold.user_id, sold.product_info);
                self.subscribed();
                self.affiliate(sold.affiliate);
                return files;
            }
            Star::ChannelSubscriptionPurchase(sold) => {
                self.peer = sold.chat_id;
                self.subscribed();
            }
            Star::ChannelSubscriptionSale(sold) => {
                self.peer = sold.user_id;
                self.subscribed();
            }
            Star::GiftAuctionBid(gift) => {
                self.put(super::sender_id(&gift.owner_id), "lng_credits_box_history_entry_gift_sent")
            }
            Star::GiftPurchase(gift) => {
                self.put(super::sender_id(&gift.owner_id), "lng_credits_box_history_entry_gift_sent")
            }
            Star::GiftPurchaseOffer(offer) => {
                self.put(0, "lng_credits_box_history_entry_gift_offer");
                self.thing = gift_name(&offer.gift);
            }
            Star::GiftTransfer(gift) => {
                self.put(super::sender_id(&gift.owner_id), "lng_credits_box_history_entry_gift_transfer");
                self.thing = gift_name(&gift.gift);
            }
            Star::GiftOriginalDetailsDrop(gift) => {
                self.put(super::sender_id(&gift.owner_id), "own_star_gift_details");
                self.thing = gift_name(&gift.gift);
            }
            Star::GiftSale(gift) => self.put(gift.user_id, "lng_credits_box_history_entry_gift_converted"),
            Star::GiftUpgrade(gift) => {
                self.put(gift.user_id, "lng_credits_box_history_entry_gift_upgrade");
                self.thing = gift_name(&gift.gift);
            }
            Star::GiftUpgradePurchase(gift) => {
                self.put(super::sender_id(&gift.owner_id), "lng_credits_box_history_entry_gift_upgrade")
            }
            Star::UpgradedGiftPurchase(gift) => {
                self.put(gift.user_id, "lng_credits_box_history_entry_gift_bought");
                self.thing = gift_name(&gift.gift);
            }
            Star::UpgradedGiftSale(gift) => {
                let kept = Amount::from(&gift.commission_star_amount);
                self.sold(gift.user_id, gift_name(&gift.gift), gift.commission_per_mille, kept);
            }
            Star::ChannelPaidReactionSend(to) => {
                self.put(to.chat_id, REACTION);
                self.rows.extend(post(to.chat_id, to.message_id));
            }
            Star::ChannelPaidReactionReceive(from) => self.put(from.user_id, REACTION),
            Star::AffiliateProgramCommission(from) => {
                self.peer = from.chat_id;
                self.what = tf("lng_credits_commission", &[("amount", &commission(from.commission_per_mille))]);
                let program = t("lng_credits_box_history_entry_reason_star_ref");
                self.row("lng_gift_link_label_reason", Cell::Text(program.into()));
            }
            Star::PaidMessageSend(to) => {
                self.peer = to.chat_id;
                self.what = tn("lng_credits_paid_messages_fee", to.message_count.into(), &[]);
            }
            Star::PaidMessageReceive(from) => {
                self.peer = super::sender_id(&from.sender_id);
                self.what = tn("lng_credits_paid_messages_fee", from.message_count.into(), &[]);
                let full = self.amount + Amount::from(&from.commission_star_amount);
                self.row(FULL, Cell::Text(self.sum(full.abs())));
                // The part that the user keeps
                let kept = commission(1000 - from.commission_per_mille);
                self.about = tf("lng_credits_paid_messages_fee_about", &[("percent", &kept), ("link", "")]);
                self.about.truncate(self.about.trim_end().len());
            }
            Star::PaidGroupCallMessageSend(to) => {
                self.peer = to.chat_id;
                self.what = tn("lng_credits_paid_messages_fee", 1, &[]);
            }
            Star::PaidGroupCallMessageReceive(from) => {
                self.peer = super::sender_id(&from.sender_id);
                self.what = tn("lng_credits_paid_messages_fee", 1, &[]);
                let full = self.amount + Amount::from(&from.commission_star_amount);
                self.row(FULL, Cell::Text(self.sum(full.abs())));
            }
            Star::PaidGroupCallReactionSend(to) => self.put(to.chat_id, "lng_credits_paid_messages_fee_live_reaction"),
            Star::PaidGroupCallReactionReceive(from) => {
                self.put(super::sender_id(&from.sender_id), "lng_credits_paid_messages_fee_live_reaction");
                let full = self.amount + Amount::from(&from.commission_star_amount);
                self.row(FULL, Cell::Text(self.sum(full.abs())));
            }
            Star::SuggestedPostPaymentSend(to) => self.put(to.chat_id, "own_star_suggested_post"),
            Star::SuggestedPostPaymentReceive(from) => self.put(from.user_id, "own_star_suggested_post"),
            Star::PremiumPurchase(gift) => {
                self.put(gift.user_id, "lng_premium_summary_title");
                let months = tn("lng_months", gift.month_count.into(), &[]);
                self.row("lng_credits_premium_gift_duration", Cell::Text(months));
            }
            Star::BusinessBotTransferSend(to) => self.put(to.user_id, "own_star_transfer"),
            Star::BusinessBotTransferReceive(from) => self.put(from.user_id, "own_star_transfer"),
            Star::PublicPostSearch => self.put(0, "lng_credits_box_history_entry_posts_search"),
            Star::Unsupported => self.put(0, "own_star_other_deal"),
        }
        Vec::new()
    }

    pub fn of_ton(deal: types::TonTransaction) -> Self {
        let mut made = Self {
            id: deal.id,
            amount: Amount::nanos(deal.ton_amount),
            ton: true,
            refund: deal.is_refund,
            date: deal.date.into(),
            ..Self::default()
        };
        match deal.r#type {
            Ton::FragmentDeposit(from) if from.is_gift => {
                made.via("lng_credits_box_history_entry_gift_name", "lng_credits_box_history_entry_fragment")
            }
            Ton::FragmentDeposit(_) => {
                made.via("lng_credits_box_history_entry_fragment", "lng_credits_box_history_entry_fragment")
            }
            Ton::FragmentWithdrawal(to) => made.withdrawn(to.withdrawal_state),
            Ton::SuggestedPostPayment(to) => made.put(to.chat_id, "own_star_suggested_post"),
            Ton::GiftPurchaseOffer(offer) => {
                made.put(0, "lng_credits_box_history_entry_gift_offer");
                made.thing = gift_name(&offer.gift);
            }
            Ton::UpgradedGiftPurchase(gift) => {
                made.put(gift.user_id, "lng_credits_box_history_entry_gift_bought");
                made.thing = gift_name(&gift.gift);
            }
            Ton::UpgradedGiftSale(gift) => {
                let kept = Amount::nanos(gift.commission_toncoin_amount);
                made.sold(gift.user_id, gift_name(&gift.gift), gift.commission_per_mille, kept);
            }
            Ton::StakeDiceStake | Ton::StakeDicePayout => made.put(0, "own_star_dice"),
            Ton::Unsupported => made.put(0, "own_star_other_deal"),
        }
        made
    }

    /// The same for the money of a channel, which Telegram tells in other words
    pub fn of_channel(channel: i64, at: usize, deal: types::ChatRevenueTransaction) -> Self {
        let mut made = Self { amount: Amount::nanos(deal.cryptocurrency_amount), ton: true, ..Self::default() };
        match deal.r#type {
            ChatRevenueTransactionType::SponsoredMessageEarnings(from) => {
                made.put(channel, "lng_channel_earn_history_in");
                made.date = from.end_date.into();
                let days = [from.start_date, from.end_date].map(|date| model::day_label(date.into()));
                made.row("lng_gift_link_label_date", Cell::Text(days.join(" \u{2013} ")));
            }
            ChatRevenueTransactionType::SuggestedPostEarnings(from) => {
                made.put(from.user_id, "own_star_suggested_post");
            }
            ChatRevenueTransactionType::FragmentWithdrawal(to) => {
                made.withdrawn(Some(to.state));
                made.what = t("lng_channel_earn_history_out").into();
                made.date = to.withdrawal_date.into();
            }
            ChatRevenueTransactionType::FragmentRefund(back) => {
                made.withdrawn(None);
                (made.date, made.refund) = (back.refund_date.into(), true);
            }
            ChatRevenueTransactionType::Unsupported => made.put(0, "own_star_other_deal"),
        }
        // They have no numbers, but every row needs one.
        made.id = format!("channel-{at}-{}", made.date);
        made
    }

    /// The receipt of a payment with stars
    pub fn receipt(id: String, count: i64, date: i64, seller: (i64, String), thing: String) -> Self {
        let mut made = Self { id, amount: -Amount::whole(count), date, thing, ..Self::default() };
        made.put(seller.0, "lng_credits_summary_history_entry_inner_in");
        made
    }

    fn is_out(&self) -> bool {
        self.amount.is_out()
    }

    /// roundedText of the card, and what the list says instead of the kind
    fn state(&self) -> Option<&'static str> {
        match self.stage {
            _ if self.refund => Some(t("lng_channel_earn_history_return")),
            Stage::Pending => Some(t("lng_channel_earn_history_pending")),
            Stage::Failed => Some(t("lng_channel_earn_history_failed")),
            Stage::Done => None,
        }
    }

    /// `+250` or `−250`, with its picture
    fn signed(&self) -> String {
        format!("{}{}", if self.is_out() { "\u{2212}" } else { "+" }, self.sum(self.amount.abs()))
    }

    fn color(&self) -> &'static str {
        match () {
            _ if self.stage == Stage::Pending => "creditsStroke",
            _ if self.is_out() => "attentionButtonFg",
            _ => "boxTextFgGood",
        }
    }

    /// The name of the row and what stands under it
    fn names(&self, peer: &str) -> [String; 2] {
        let peer = if peer.is_empty() { self.what.clone() } else { peer.to_string() };
        let name = if self.thing.is_empty() { peer.clone() } else { self.thing.clone() };
        let under = match self.state() {
            Some(state) => state.to_string(),
            None if name != self.what => self.what.clone(),
            None if self.about.is_empty() => String::new(),
            None => self.about.lines().next().unwrap_or_default().to_string(),
        };
        [name, under]
    }
}

/// A subscription that is paid with stars
#[derive(Clone)]
pub struct Subscription {
    pub id: String,
    pub chat: i64,
    pub until: i64,
    pub price: i64,
    pub canceled: bool,
    /// The bot itself has ended it.
    pub by_bot: bool,
    pub title: String,
    pub photo: Option<Media>,
    /// The user has left the channel, and may come back without paying.
    pub reuse: bool,
    /// Where it can be bought again
    pub link: String,
}

impl Subscription {
    fn of(found: types::StarSubscription) -> (Self, Option<types::File>) {
        let mut made = Self {
            id: found.id,
            chat: found.chat_id,
            until: found.expiration_date.into(),
            price: found.pricing.star_count,
            canceled: found.is_canceled,
            by_bot: false,
            title: String::new(),
            photo: None,
            reuse: false,
            link: String::new(),
        };
        let mut file = None;
        match found.r#type {
            StarSubscriptionType::Channel(channel) => (made.reuse, made.link) = (channel.can_reuse, channel.invite_link),
            StarSubscriptionType::Bot(bot) => {
                (made.by_bot, made.title, made.link) = (bot.is_canceled_by_bot, bot.title, bot.invoice_link);
                if let Some((media, found)) = photo_media(&bot.photo.sizes, &bot.photo.minithumbnail) {
                    (made.photo, file) = (Some(media), Some(found.clone()));
                }
            }
        }
        (made, file)
    }

    pub fn is_over(&self, now: i64) -> bool {
        self.until <= now
    }

    /// What the main button does now, if anything
    pub fn turn(&self, now: i64) -> Option<Turn> {
        match () {
            _ if self.by_bot => None,
            _ if self.is_over(now) => (!self.link.is_empty()).then_some(Turn::Buy),
            _ if self.reuse => Some(Turn::Rejoin),
            _ if self.canceled => Some(Turn::Renew),
            _ => Some(Turn::Cancel),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Cancel,
    Renew,
    /// Back into the channel that is paid for already
    Rejoin,
    /// From the start, by its link
    Buy,
}

impl Rustgram {
    /// The balance has changed, so the lists have too.
    pub fn star_books_changed(&mut self, ton: bool, cx: &mut Context<Self>) {
        let me = self.me;
        let books: Vec<_> =
            self.stars.books.keys().filter(|book| book.owner == me && book.ton == ton).copied().collect();
        for book in books {
            self.star_load(book, false, cx);
        }
    }

    /// Everything that the page about stars or Toncoins shows
    pub fn star_open_page(&mut self, ton: bool, cx: &mut Context<Self>) {
        self.stars.way = Way::All;
        let owner = self.me;
        for (way, _) in Way::TABS {
            self.star_load(Book { owner, ton, way }, false, cx);
        }
        if !ton {
            self.star_load_subs(cx);
        }
    }

    /// Loads the first part of a list, or the next one.
    pub fn star_load(&mut self, book: Book, more: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.stars.books.entry(book).or_insert_with(|| super::demo::ledger(book));
            return cx.notify();
        };
        let ledger = self.stars.books.entry(book).or_default();
        if ledger.loading || more && ledger.next.is_none() {
            return;
        }
        ledger.loading = true;
        let offset = if more { ledger.next.clone().unwrap_or_default() } else { String::new() };
        let limit = if more { MORE } else { FIRST };
        let is_person = book.owner == self.me || self.people.contains_key(&book.owner);
        let (own, direction) = (book.owner == self.me, book.way.direction());
        cx.spawn(async move |this, cx| {
            let found = match (book.ton, is_person) {
                (false, _) => {
                    let owner = sender(book.owner, is_person);
                    functions::get_star_transactions(owner, String::new(), direction, offset, limit, client).await.map(
                        |enums::StarTransactions::StarTransactions(found)| {
                            let deals: Vec<_> = found.transactions.into_iter().map(Deal::of_stars).collect();
                            (deals, found.next_offset, Amount::from(&found.star_amount))
                        },
                    )
                }
                (true, _) if own => functions::get_ton_transactions(direction, offset, limit, client).await.map(
                    |enums::TonTransactions::TonTransactions(found)| {
                        let deals = found.transactions.into_iter().map(|deal| (Deal::of_ton(deal), Vec::new()));
                        (deals.collect(), found.next_offset, Amount::nanos(found.ton_amount))
                    },
                ),
                (true, _) => functions::get_chat_revenue_transactions(book.owner, offset, limit, client).await.map(
                    |enums::ChatRevenueTransactions::ChatRevenueTransactions(found)| {
                        let deals = found.transactions.into_iter().enumerate();
                        let deals = deals.map(|(at, deal)| (Deal::of_channel(book.owner, at, deal), Vec::new()));
                        (deals.collect(), found.next_offset, Amount::nanos(found.ton_amount))
                    },
                ),
            };
            let _ = this.update(cx, |this, cx| {
                let own = book.owner == this.me;
                let Some(ledger) = this.stars.books.get_mut(&book) else { return };
                let (deals, next, amount) = match found {
                    Ok(found) => found,
                    Err(_) => {
                        (ledger.loading, ledger.known) = (false, true);
                        return cx.notify();
                    }
                };
                if !more {
                    ledger.deals.clear();
                }
                let (deals, files): (Vec<_>, Vec<_>) = deals.into_iter().unzip();
                ledger.add(deals, next);
                match (own, book.ton) {
                    (true, false) => this.stars.own = Some(amount),
                    (true, true) => this.stars.ton = Some(amount),
                    _ => {}
                }
                for file in files.iter().flatten() {
                    this.fetch(file, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn star_load_subs(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.stars.subs.get_or_insert_with(super::demo::subscriptions);
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let (mut subs, mut offset) = (Vec::new(), String::new());
            // ponytail: at most a thousand of them, all at once
            for _ in 0..10 {
                let found = functions::get_star_subscriptions(false, offset, client).await;
                let Ok(enums::StarSubscriptions::StarSubscriptions(found)) = found else { break };
                subs.extend(found.subscriptions.into_iter().map(Subscription::of));
                offset = found.next_offset;
                if offset.is_empty() {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                let (subs, files): (Vec<_>, Vec<_>) = subs.into_iter().unzip();
                this.stars.subs = Some(subs);
                for file in files.iter().flatten() {
                    this.fetch(file, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The page «My Stars» or the one about Toncoins
    pub fn star_page(&self, ton: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = if ton { self.stars.ton } else { self.stars.own };
        let [name, about] = match ton {
            true => ["lng_credits_currency_summary_title", "lng_credits_currency_summary_about"],
            false => ["lng_credits_summary_title", "lng_credits_summary_about"],
        };
        let sign = if ton { GEM } else { STAR };
        let amount = own.map_or("\u{2026}".into(), Amount::text);
        let balance = tf("lng_credits_balance_me_count", &[("emoji", sign), ("amount", &format!("**{amount}**"))]);
        let cover = div()
            .pt(px(10.))
            .pb(px(18.))
            .flex()
            .flex_col()
            .items_center()
            .child(super::react::big_star(sign, 72.))
            .child(title(t(name)))
            .child(centered(t(about)))
            .child(centered(emoji::rich(&balance)).mt(px(14.)).text_size(px(14.)));
        let mut page = vec![cover.into_any_element()];
        let row = |id, name, label: &str| page_row(id, name, label.to_string(), String::new(), pixels());
        if ton {
            let press = |url: &'static str| cx.listener(move |this, _: &ClickEvent, _, cx| this.open_address(url, cx));
            page.push(gap().into_any_element());
            let fill = row("ton-top-up", "settings_earn", t("lng_credits_currency_summary_in_button"));
            page.push(fill.on_click(press("https://fragment.com/ads/topup")).into_any_element());
            page.push(note(t("lng_credits_currency_summary_in_subtitle")).into_any_element());
        } else {
            // The words have the place of the picture that the row shows.
            let label = |key: &'static str| t(key).replace("{emoji}", "").trim().to_string();
            page.push(gap().into_any_element());
            page.push(
                row("star-top-up", "settings_premium_star", &label("lng_credits_topup_button"))
                    .on_click(cx.listener(|this, _, window, cx| this.star_top_up(0, topup::Why::Own, window, cx)))
                    .into_any_element(),
            );
            page.push(
                row("star-stats", "menu_stats", t("lng_credits_stats_button"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let me = this.me;
                        this.star_open_earn(me, window, cx)
                    }))
                    .into_any_element(),
            );
            page.push(
                row("star-gift", "settings_gift", t("lng_credits_gift_button"))
                    .on_click(cx.listener(|this, _, window, cx| this.star_choose_friend(window, cx)))
                    .into_any_element(),
            );
            if let Some(subs) = self.stars.subs.as_ref().filter(|subs| !subs.is_empty()) {
                page.push(gap().into_any_element());
                page.push(head(t("lng_credits_subscription_section")).into_any_element());
                page.extend(subs.iter().map(|sub| self.star_sub_row(sub, cx).into_any_element()));
            }
        }
        page.extend(self.star_history(self.me, ton, cx));
        page
    }

    /// The tabs and the transactions under them, for the settings and for a channel
    pub fn star_history(&self, owner: i64, ton: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let book = move |way| Book { owner, ton, way };
        let list = |way| self.stars.books.get(&book(way));
        let Some(all) = list(Way::All).filter(|all| !all.deals.is_empty()) else { return Vec::new() };
        // Only those tabs that have something in them
        let tabs: Vec<_> = Way::TABS
            .into_iter()
            .filter(|(way, _)| *way == Way::All || list(*way).is_some_and(|list| !list.deals.is_empty()))
            .collect();
        let way = if tabs.iter().any(|(way, _)| *way == self.stars.way) { self.stars.way } else { Way::All };
        let strip = tabs.into_iter().enumerate().map(|(at, (tab, name))| {
            strip_tab(if ton { "ton-tabs" } else { "star-tabs" }, at as u64, tab == way, 9.).child(t(name)).on_click(cx.listener(move |this, _, _, cx| {
                this.stars.way = tab;
                cx.notify();
            }))
        });
        let strip = div().flex().px(px(13.)).pt(px(6.)).border_b_1().border_color(c("shadowFg")).children(strip);
        let shown = list(way).unwrap_or(all);
        let mut page = vec![gap().into_any_element(), strip.into_any_element(), div().h(px(7.)).into_any_element()];
        page.extend(shown.deals.iter().enumerate().map(|(at, deal)| self.star_deal_row(at, deal, cx).into_any_element()));
        if shown.next.is_some() {
            let more = plain_row(if ton { "ton-more" } else { "star-more" }).text_color(c("lightButtonFg")).child(t("lng_stories_show_more"));
            page.push(more.on_click(cx.listener(move |this, _, _, cx| this.star_load(book(way), true, cx))).into_any_element());
        }
        page.push(div().h(px(7.)).into_any_element());
        page
    }

    /// The picture of whoever is behind a transaction, or of what was bought
    fn star_face(&self, peer: i64, photo: Option<&Media>, sign: &'static str, size: f32) -> Div {
        let bought = photo.and_then(|media| self.files.get(&media.file));
        if let Some(path) = bought {
            let picture = gpui::img(path.clone()).size_full().rounded(px(size / 5.)).object_fit(gpui::ObjectFit::Cover);
            return div().flex_none().size(px(size)).child(picture);
        }
        if peer == 0 {
            return div()
                .flex_none()
                .size(px(size))
                .rounded_full()
                .bg(c("creditsBg1"))
                .flex()
                .items_center()
                .justify_center()
                .child(super::react::big_star(sign, size * 0.6));
        }
        avatar(peer, &self.chat_name(peer), self.star_photo(peer).as_ref(), size)
    }

    /// CreditsRow: 72 high with three lines
    fn star_deal_row(&self, at: usize, deal: &Deal, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let [name, under] = deal.names(&self.chat_name(deal.peer));
        let sign = if deal.ton { GEM } else { STAR };
        let card = deal.clone();
        plain_row(format!("{}-deal-{at}", if deal.ton { "ton" } else { "star" }))
            .h(px(72.))
            .py_0()
            .pl(px(18.))
            .justify_start()
            .child(self.star_face(deal.peer, deal.photo.as_ref(), sign, 42.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                    .child(div().truncate().child(emoji::text(&under)))
                    .child(div().text_color(c("windowSubTextFg")).text_size(px(12.)).child(model::exact(deal.date))),
            )
            .child(div().flex_none().text_color(c(deal.color())).child(emoji::text(&deal.signed())))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.star_open(Page::Deal(Box::new(card.clone())), window, cx);
            }))
    }

    fn star_sub_row(&self, sub: &Subscription, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let over = sub.is_over(model::now());
        let status = match () {
            _ if over => "lng_credits_subscription_status_none",
            _ if sub.canceled || sub.by_bot => "lng_credits_subscription_status_off",
            _ => "lng_credits_subscription_status_on",
        };
        let status = tf(status, &[("date", &model::day_label(sub.until))]);
        let right = match () {
            _ if sub.by_bot => Err("lng_credits_subscription_status_off_by_bot_right"),
            _ if sub.canceled => Err("lng_credits_subscription_status_off_right"),
            _ if over => Err("lng_credits_subscription_status_none_right"),
            _ => Ok(tf("lng_credits_subscription_subtitle", &[("emoji", STAR), ("cost", &sub.price.to_string())])),
        };
        let right = match right {
            Ok(price) => div().child(emoji::text(&price)),
            Err(key) => div().text_color(c("attentionButtonFg")).text_size(px(12.)).text_right().child(t(key)),
        };
        let name = self.chat_name(sub.chat);
        let card = sub.clone();
        plain_row(format!("star-sub-{}", sub.id))
            .min_h(px(62.))
            .py(px(6.))
            .pl(px(18.))
            .justify_start()
            .child(self.star_face(sub.chat, None, STAR, 42.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                    .when(!sub.title.is_empty(), |el| el.child(div().truncate().child(emoji::text(&sub.title))))
                    .child(div().text_color(c("windowSubTextFg")).text_size(px(12.)).child(status)),
            )
            .child(right.flex_none())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.star_open(Page::Subscription(card.clone()), window, cx);
            }))
    }

    /// ReceiptCreditsBox
    pub fn deal_box(&self, bill: &Bill, deal: &Deal, cx: &mut Context<Self>) -> Div {
        let sign = if deal.ton { GEM } else { STAR };
        let peer = self.chat_name(deal.peer);
        let name = match () {
            _ if !deal.thing.is_empty() => deal.thing.clone(),
            _ if !peer.is_empty() && deal.rows.is_empty() => peer.clone(),
            _ => deal.what.clone(),
        };
        let state = deal.state().map(|state| {
            let color = c(deal.color());
            div().px(px(8.)).rounded_full().bg(color.opacity(0.15)).text_color(color).child(state)
        });
        let sum = div()
            .mt(px(4.))
            .flex()
            .justify_center()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(deal.color()))
                    .child(emoji::text(&deal.signed())),
            )
            .children(state);
        let mut rows = Vec::new();
        if deal.peer != 0 {
            let label = if deal.is_out() { "lng_credits_box_history_entry_peer" } else { "lng_credits_box_history_entry_peer_in" };
            rows.push((label, Cell::Peer(deal.peer)));
        } else if deal.what == t("lng_credits_box_history_entry_gift_name") && deal.rows.is_empty() {
            let nobody = t("lng_credits_box_history_entry_anonymous");
            rows.push(("lng_credits_box_history_entry_gift_from", Cell::Text(nobody.into())));
        }
        rows.extend(deal.rows.iter().cloned());
        if !deal.id.is_empty() && !deal.id.starts_with("channel-") {
            rows.push((ID, Cell::Text(deal.id.clone())));
        }
        rows.push(("lng_gift_link_label_date", Cell::Text(model::exact(deal.date))));
        self.star_sheet(bill, cx)
            .child(div().mt(px(22.)).flex().justify_center().child(self.star_face(deal.peer, deal.photo.as_ref(), sign, 80.)))
            .child(title(&name))
            .child(sum)
            .when(!deal.about.is_empty(), |el| {
                let about = div().id("star-about").max_h(px(120.)).overflow_y_scroll().child(emoji::text(&deal.about));
                el.child(centered(about))
            })
            .child(self.star_table(bill.serial, rows, cx))
            .child(terms("star-terms", "lng_credits_box_out_about", "lng_payments_terms_link", cx).pt(px(12.)))
            .child(self.star_button(bill, t("lng_box_ok"), cx))
    }

    /// AddCreditsHistoryEntryTable: names on a darker side, with lines between
    pub fn star_table(&self, serial: u64, rows: Vec<(&'static str, Cell)>, cx: &mut Context<Self>) -> Div {
        let last = rows.len().saturating_sub(1);
        let rows = rows.into_iter().enumerate().map(|(at, (name, cell))| {
            let press = move |el: gpui::Stateful<Div>, act: fn(&mut Self, Cell, &mut Window, &mut Context<Self>), cell: Cell, cx: &mut Context<Self>| {
                el.cursor_pointer().hover(|s| s.underline()).text_color(c("windowActiveTextFg")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.star_close(serial, window, cx);
                        act(this, cell.clone(), window, cx)
                    },
                ))
            };
            let value = div().id(("star-cell", at)).min_w_0();
            let pill = || {
                // starGiftSmallButton: 12 semibold on a light ground
                let pill = div().id(("star-step", at)).flex_none().px(px(6.)).rounded_full().bg(c("lightButtonBgOver"));
                pill.text_color(c("lightButtonFg")).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD)
            };
            let row = |value: gpui::Stateful<Div>| value.flex().flex_wrap().items_center().gap(px(6.));
            let value = match cell {
                Cell::Tagged(text, rare) => row(value).child(emoji::text(&text)).child(pill().child(rare)),
                Cell::Step(text, words, step) => row(value).child(emoji::text(&text)).child(
                    pill().cursor_pointer().hover(|s| s.bg(c("lightButtonBgRipple"))).child(emoji::text(&words)).on_click(
                        cx.listener(move |this, _, window, cx| this.gift_step(serial, step.clone(), window, cx)),
                    ),
                ),
                Cell::Text(text) if name == ID => value
                    .cursor_pointer()
                    .text_size(px(11.))
                    .child(text.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        crate::app::hidden::copy(cx, ClipboardItem::new_string(text.clone()));
                        this.notify_user(t("lng_credits_box_history_entry_id_copied").into(), cx);
                    })),
                Cell::Text(text) => value.child(emoji::text(&text)),
                Cell::Peer(id) => {
                    let name = self.name_seen(id);
                    let face = avatar(id, &name, self.star_photo(id).as_ref(), 18.);
                    let value = value.flex().items_center().gap(px(6.)).child(face);
                    let value = value.child(div().min_w_0().truncate().child(emoji::text(&name)));
                    press(value, |this, cell, window, cx| {
                        if let Cell::Peer(id) = cell {
                            this.close_settings(window, cx);
                            this.open_profile(id, cx);
                        }
                    }, Cell::Peer(id), cx)
                }
                Cell::Post(chat, message) | Cell::Said(_, chat, message) => {
                    let name = if let Cell::Said(word, ..) = cell { word.into() } else { self.chat_name(chat) };
                    press(value.child(name), |this, cell, window, cx| {
                        if let Cell::Post(chat, message) = cell {
                            this.close_settings(window, cx);
                            this.show_message(chat, message, window, cx);
                        }
                    }, Cell::Post(chat, message), cx)
                }
                Cell::Link(url) => press(value.truncate().child(url.clone()), |this, cell, _, cx| {
                    if let Cell::Link(url) = cell {
                        this.open_address(&url, cx);
                    }
                }, Cell::Link(url), cx),
            };
            div()
                .flex()
                .when(at != last, |el| el.border_b_1().border_color(c("inputBorderFg")))
                // Words of somebody take the whole width.
                .children((!name.is_empty()).then(|| {
                    div()
                        .flex_none()
                        .w(px(124.))
                        .px(px(12.))
                        .py(px(8.))
                        .bg(c("windowBgOver"))
                        .border_r_1()
                        .border_color(c("inputBorderFg"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t(name))
                }))
                .child(div().flex_1().min_w_0().px(px(12.)).py(px(8.)).child(value))
        });
        let table = div().rounded(px(6.)).overflow_hidden().border_1().border_color(c("inputBorderFg"));
        div().mt(px(18.)).px(px(22.)).max_w(px(WIDE)).child(table.children(rows))
    }

    /// The card of a subscription: what it costs, until when it lasts, and
    /// the button that ends it or begins it again
    pub fn subscription_box(&self, bill: &Bill, sub: &Subscription, cx: &mut Context<Self>) -> Div {
        let (now, name) = (model::now(), self.chat_name(sub.chat));
        let over = sub.is_over(now);
        let ends = match () {
            _ if over => "lng_credits_subscription_row_next_none",
            _ if sub.canceled || sub.by_bot => "lng_credits_subscription_row_next_off",
            _ => "lng_credits_subscription_row_next_on",
        };
        let is_bot = !sub.title.is_empty();
        let mut rows = Vec::new();
        rows.push((
            if is_bot { "lng_credits_subscription_row_to_bot" } else { "lng_credits_subscription_row_to" },
            Cell::Peer(sub.chat),
        ));
        if is_bot {
            rows.push(("lng_credits_subscription_row_to", Cell::Text(sub.title.clone())));
        }
        rows.push((ends, Cell::Text(model::exact(sub.until))));
        let date = model::day_label(sub.until);
        let turn = sub.turn(now);
        let about = match turn {
            _ if sub.by_bot => tf("lng_credits_subscription_off_by_bot_about", &[("bot", &name)]),
            Some(Turn::Cancel) => tf("lng_credits_subscription_on_about", &[("date", &date)]),
            Some(Turn::Renew) => t("lng_credits_subscription_off_about").into(),
            _ => String::new(),
        };
        let label = match turn {
            Some(Turn::Cancel) => t("lng_credits_subscription_on_button"),
            Some(Turn::Renew) => t("lng_credits_subscription_off_button"),
            Some(Turn::Rejoin | Turn::Buy) => t("lng_credits_subscription_off_rejoin_button"),
            None => t("lng_box_ok"),
        };
        let head = if is_bot { sub.title.as_str() } else { t("lng_credits_box_subscription_title") };
        let price = tf("lng_credits_subscription_subtitle", &[("emoji", STAR), ("cost", &sub.price.to_string())]);
        self.star_sheet(bill, cx)
            .child(div().mt(px(22.)).flex().justify_center().child(self.star_face(sub.chat, sub.photo.as_ref(), STAR, 80.)))
            .child(title(head))
            .child(centered(emoji::text(&price)).text_color(c("windowSubTextFg")))
            .child(self.star_table(bill.serial, rows, cx))
            .child(terms("star-terms", "lng_credits_box_out_about", "lng_payments_terms_link", cx).pt(px(12.)))
            .when(!about.is_empty(), |el| {
                let color = if turn == Some(Turn::Cancel) { "windowSubTextFg" } else { "attentionButtonFg" };
                el.child(centered(emoji::text(&about)).text_color(c(color)))
            })
            .child(self.star_button(bill, label, cx))
    }

    /// The button of a subscription. It pays nothing by itself: buying it
    /// again asks with the price first.
    pub fn star_turn_subscription(&mut self, serial: u64, sub: Subscription, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = sub.turn(model::now()) else { return self.star_close(serial, window, cx) };
        if turn == Turn::Buy {
            self.star_close(serial, window, cx);
            return self.open_telegram_link(sub.link, false, window, cx);
        }
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let mine = this.stars.subs.iter_mut().flatten().find(|own| own.id == sub.id);
            if let Some(own) = mine {
                match turn {
                    Turn::Rejoin => own.reuse = false,
                    _ => own.canceled = turn == Turn::Cancel,
                }
            }
            this.star_close(serial, window, cx);
        };
        let Some(client) = self.client() else { return done(self, window, cx) };
        let id = match self.star_page_of(|page| if let Page::Subscription(sub) = page { Some(sub) } else { None }) {
            Some(sub) => sub.id.clone(),
            None => return,
        };
        let request = async move {
            match turn {
                // PLACE OF PAYMENT: from the next date on the subscription takes stars again, or no longer
                Turn::Renew | Turn::Cancel => functions::edit_star_subscription(id, turn == Turn::Cancel, client).await,
                _ => functions::reuse_star_subscription(id, client).await,
            }
        };
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(()) => {
                done(this, window, cx);
                this.star_load_subs(cx);
            }
            Err(error) => {
                let message = error.message.as_str();
                this.star_tell(serial, say("own_it_did_not_work", &[("message", &message)]), cx);
            }
        });
    }
}

/// The number of a transaction is copied by a click.
const ID: &str = "lng_credits_box_history_entry_id";

#[cfg(test)]
mod tests {
    use super::*;

    fn star(count: i64, nanos: i32, kind: Star) -> Deal {
        let star_amount = types::StarAmount { star_count: count, nanostar_count: nanos };
        Deal::of_stars(types::StarTransaction { id: "1".into(), star_amount, is_refund: false, date: 100, r#type: kind }).0
    }

    #[test]
    fn a_transaction_says_what_it_was() {
        let sent = types::StarTransactionTypeChannelPaidReactionSend { chat_id: 7, message_id: 9 };
        let deal = star(-50, 0, Star::ChannelPaidReactionSend(sent));
        assert_eq!((deal.peer, deal.signed(), deal.color()), (7, format!("\u{2212}50 {STAR}"), "attentionButtonFg"));
        assert!(deal.rows.contains(&("lng_credits_box_history_entry_message", Cell::Post(7, 9))));
        assert_eq!(deal.names("Channel"), ["Channel".to_string(), deal.what.clone()]);
        // The message may be gone.
        let sent = types::StarTransactionTypeChannelPaidReactionSend { chat_id: 7, message_id: 0 };
        assert!(star(-50, 0, Star::ChannelPaidReactionSend(sent)).rows.is_empty());
        // Of 100 stars Telegram has kept 15.
        let got = types::StarTransactionTypePaidMessageReceive {
            sender_id: sender(3, true),
            message_count: 2,
            commission_per_mille: 150,
            commission_star_amount: types::StarAmount { star_count: 14, nanostar_count: 500_000_000 },
        };
        let deal = star(85, 500_000_000, Star::PaidMessageReceive(got));
        assert_eq!(deal.signed(), format!("+85,5 {STAR}"));
        assert_eq!(deal.rows[0].1, Cell::Text(format!("100 {STAR}")));
        assert!(deal.about.contains("85%"));
    }

    #[test]
    fn a_withdrawal_tells_how_far_it_is() {
        let of = |state| {
            let kind = Star::FragmentWithdrawal(types::StarTransactionTypeFragmentWithdrawal { withdrawal_state: state });
            star(-1000, 0, kind)
        };
        assert_eq!(of(Some(RevenueWithdrawalState::Pending)).color(), "creditsStroke");
        assert_eq!(of(Some(RevenueWithdrawalState::Failed)).stage, Stage::Failed);
        let done = types::RevenueWithdrawalStateSucceeded { date: 5, url: "https://tonviewer.com/1".into() };
        let deal = of(Some(RevenueWithdrawalState::Succeeded(done)));
        assert!(deal.state().is_none() && deal.rows.iter().any(|(_, cell)| matches!(cell, Cell::Link(_))));
    }

    #[test]
    fn commissions_are_written_exactly() {
        assert_eq!([150, 25, 1000, 5].map(commission), ["15%", "2,5%", "100%", "0,5%"]);
    }

    #[test]
    fn a_list_grows_without_doubles() {
        let deal = |id: &str| Deal { id: id.into(), ..Deal::default() };
        let mut ledger = Ledger::default();
        ledger.add(vec![deal("a"), deal("b")], "2".into());
        ledger.add(vec![deal("b"), deal("c"), Deal { refund: true, ..deal("a") }], String::new());
        let ids: Vec<_> = ledger.deals.iter().map(|deal| deal.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "a"]);
        assert!(ledger.next.is_none() && !ledger.loading);
    }

    #[test]
    fn a_subscription_offers_what_it_can() {
        let mut sub = super::super::demo::subscriptions().remove(0);
        (sub.until, sub.canceled, sub.by_bot, sub.reuse, sub.link) = (100, false, false, false, "x".into());
        assert_eq!(sub.turn(50), Some(Turn::Cancel));
        sub.canceled = true;
        assert_eq!(sub.turn(50), Some(Turn::Renew));
        assert_eq!(sub.turn(100), Some(Turn::Buy));
        sub.reuse = true;
        assert_eq!(sub.turn(50), Some(Turn::Rejoin));
        sub.by_bot = true;
        assert_eq!(sub.turn(50), None);
    }
}
