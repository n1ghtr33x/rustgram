//! Telegram Stars and Toncoins: what the user has, how it is got, and what it
//! is given for. Everything that pays is a box of `sheet.rs`: nothing is spent
//! without a press of its button, on which the sum stands.
//! data/components/credits.h, settings/settings_credits.cpp

pub mod amount;
pub mod card;
pub mod demo;
pub mod earn;
pub mod graph;
pub mod ledger;
pub mod media;
pub mod messages;
pub mod post;
pub mod react;
pub mod sheet;
pub mod topup;

pub use amount::Amount;
use crate::ui::Rustgram;
use gpui::{Context, Window};
use std::collections::{HashMap, HashSet};
use tdlib_rs::{
    enums::{self, ChatMemberStatus, MessageSender, PaidReactionType, Update, UserType},
    functions, types,
};

/// What stands in the words of Telegram for a star and for a Toncoin. Both are
/// drawn as pictures.
pub const STAR: &str = "⭐";
pub const GEM: &str = "💎";

/// All of it belongs to one account and goes with it.
#[derive(Default)]
pub struct State {
    /// The number of the last box
    pub serial: u64,
    /// Nothing until Telegram has told
    pub own: Option<Amount>,
    pub ton: Option<Amount>,
    /// The bots that the user has let take money, until the program ends
    pub trusted: HashSet<i64>,
    /// The codes and names of the countries, for cards and addresses
    countries: Vec<(String, String)>,
    pub books: HashMap<ledger::Book, ledger::Ledger>,
    pub subs: Option<Vec<ledger::Subscription>>,
    /// The list of transactions in the settings
    pub way: ledger::Way,
    /// Stars that are given to a message and can still be taken back
    pub sent: HashMap<(i64, i64), react::Sent>,
    /// As whom the user gave them last
    pub shown_as: Option<PaidReactionType>,
    /// What a message costs in a chat for everybody, as TDLib tells of it,
    /// and what this user pays, where that is known
    pub prices: HashMap<i64, i64>,
    pub fees: HashMap<i64, i64>,
    /// The chats where the user pays without a question, and up to how much
    pub always: HashMap<i64, i64>,
    /// The same for what is being sent right now
    pub once: HashMap<i64, i64>,
    pub once_of: usize,
    /// The readers of the channels of the user who write for free: the chat
    /// and the topic
    pub free_talks: HashSet<(i64, i64)>,
    /// How much the photos and videos that wait to be sent will cost
    pub price: i64,
    /// The channels where media with a price can be sent, those with a page
    /// about money, and whether those of the user show ads
    pub sells: HashSet<i64>,
    pub earns: HashSet<i64>,
    pub ads: HashMap<i64, bool>,
    /// Whoever pays for every message to the user, as TDLib tells of them
    pub payers: HashMap<i64, i64>,
}

impl State {
    pub fn balance(&self) -> Amount {
        self.own.unwrap_or_default()
    }

    /// How many stars are missing for a price. Before the balance is known
    /// nothing is: Telegram says then that there are not enough.
    pub fn lacks(&self, price: i64) -> i64 {
        self.own.map_or(0, |own| own.lacks(price))
    }

    pub fn country_name(&self, code: &str) -> String {
        let found = self.countries.iter().find(|(iso, _)| iso.eq_ignore_ascii_case(code));
        found.map_or(code.to_string(), |(_, name)| name.clone())
    }

    /// The code of a country by its name or by the code itself
    pub fn country_code(&self, typed: &str) -> Option<String> {
        let typed = typed.trim().to_lowercase();
        let found = self.countries.iter().find(|(iso, name)| iso.to_lowercase() == typed || name.to_lowercase() == typed);
        // Two letters may be a code even before the list has come.
        let code = typed.len() == 2 && self.countries.is_empty() && typed.bytes().all(|byte| byte.is_ascii_lowercase());
        found.map(|(iso, _)| iso.clone()).or_else(|| code.then(|| typed.to_uppercase()))
    }

    /// The first countries whose names begin like what was typed
    pub fn countries_like(&self, typed: &str) -> Vec<String> {
        let typed = typed.trim().to_lowercase();
        if typed.is_empty() || self.country_code(&typed).is_some() {
            return Vec::new();
        }
        let names = self.countries.iter().map(|(_, name)| name);
        names.filter(|name| name.to_lowercase().starts_with(&typed)).take(3).cloned().collect()
    }
}

impl State {
    /// Only bots of the user can be edited, and only those have a balance to look at.
    pub fn note_user(&mut self, user: &types::User) {
        self.note_price(user.id, user.paid_message_star_count);
        if matches!(&user.r#type, UserType::Bot(bot) if bot.can_be_edited) {
            self.earns.insert(user.id);
        }
    }

    /// The administrators write for nothing.
    pub fn note_group(&mut self, chat: i64, group: &types::Supergroup) {
        let runs = matches!(group.status, ChatMemberStatus::Creator(_) | ChatMemberStatus::Administrator(_));
        self.note_price(chat, if runs { 0 } else { group.paid_message_star_count });
    }

    pub fn note_talk(&mut self, topic: &types::DirectMessagesChatTopic) {
        let talk = (topic.chat_id, topic.id);
        if topic.can_send_unpaid_messages {
            self.free_talks.insert(talk);
        } else {
            self.free_talks.remove(&talk);
        }
    }

    /// What the full information about a group or channel says about money
    pub fn note_full(&mut self, chat: i64, full: &types::SupergroupFullInfo) {
        self.fees.insert(chat, full.outgoing_paid_message_star_count);
        let put = |set: &mut HashSet<i64>, on| if on { set.insert(chat) } else { set.remove(&chat) };
        put(&mut self.sells, full.has_paid_media_allowed);
        put(&mut self.earns, full.can_get_revenue_statistics || full.can_get_star_revenue_statistics);
        self.ads.insert(chat, full.can_have_sponsored_messages);
    }
}

/// Whoever a sum belongs to, as TDLib wants it
fn sender(id: i64, is_person: bool) -> MessageSender {
    match is_person {
        true => MessageSender::User(types::MessageSenderUser { user_id: id }),
        false => MessageSender::Chat(types::MessageSenderChat { chat_id: id }),
    }
}

fn sender_id(sender: &MessageSender) -> i64 {
    match sender {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

impl Rustgram {
    /// What Telegram tells about stars on its own
    pub fn star_update(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::OwnedStarCount(own) => {
                let own = Amount::from(&own.star_amount);
                if self.stars.own.replace(own) != Some(own) {
                    self.star_books_changed(false, cx);
                }
            }
            Update::OwnedTonCount(own) => {
                let own = Amount::nanos(own.ton_amount);
                if self.stars.ton.replace(own) != Some(own) {
                    self.star_books_changed(true, cx);
                }
            }
            Update::DefaultPaidReactionType(kind) => self.stars.shown_as = Some(kind.r#type),
            Update::StarRevenueStatus(status) => {
                let owner = sender_id(&status.owner_id);
                self.star_earned(owner, |earn| earn.stars = Some(earn::Sums::of_stars(&status.status)));
            }
            Update::TonRevenueStatus(status) => {
                let me = self.me;
                self.star_earned(me, |earn| earn.ton = Some(earn::Sums::of_ton(&status.status)));
            }
            Update::ChatRevenueAmount(told) => {
                self.star_earned(told.chat_id, |earn| earn.ton = Some(earn::Sums::of_chat(&told.revenue_amount)));
            }
            Update::UserFullInfo(user) => {
                let (id, full) = (user.user_id, user.user_full_info);
                self.stars.payers.insert(id, full.incoming_paid_message_star_count);
                self.stars.fees.insert(id, full.outgoing_paid_message_star_count);
            }
            _ => return,
        }
        cx.notify();
    }

    /// Asks how much there is now: after a payment whose end is unknown, and
    /// when a box about stars opens. TDLib sends the answer to `star_update` too.
    pub fn star_reread(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let me = sender(self.me, true);
        cx.spawn(async move |this, cx| {
            let found = functions::get_star_transactions(me, String::new(), None, String::new(), 1, client).await;
            let Ok(enums::StarTransactions::StarTransactions(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                this.stars.own = Some(Amount::from(&found.star_amount));
                cx.notify();
            });
        })
        .detach();
    }

    /// Does something in the window of this account, from a place that does not
    /// know the window.
    pub fn star_with_window(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (id, this) = (cx.entity_id(), cx.weak_entity());
        cx.defer(move |cx| {
            cx.with_window(id, |window, cx| {
                let _ = this.update(cx, |this, cx| act(this, window, cx));
            });
        });
    }

    pub fn star_learn_countries(&mut self, cx: &mut Context<Self>) {
        if !self.stars.countries.is_empty() {
            return;
        }
        let Some(client) = self.client() else {
            self.stars.countries = demo::countries();
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Countries::Countries(found)) = functions::get_countries(client).await else { return };
            let _ = this.update(cx, |this, cx| {
                let found = found.countries.into_iter().filter(|country| !country.is_hidden);
                this.stars.countries = found.map(|country| (country.country_code, country.name)).collect();
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_are_found_by_name_and_code() {
        let mut state = State::default();
        assert_eq!(state.country_code("gb"), Some("GB".into()));
        assert_eq!(state.country_code("England"), None);
        state.countries = demo::countries();
        let (code, name) = state.countries[0].clone();
        assert_eq!(state.country_code(&name.to_uppercase()), Some(code.clone()));
        assert_eq!(state.country_name(&code), name);
        assert_eq!(state.country_code("zz"), None);
        let begin: String = name.chars().take(2).collect();
        assert!(state.countries_like(&begin).contains(&name));
        assert!(state.countries_like("").is_empty() && state.countries_like(&name).is_empty());
    }

    #[test]
    fn nothing_is_missing_before_the_balance_is_known() {
        let mut state = State::default();
        assert_eq!(state.lacks(100), 0);
        state.own = Some(Amount::whole(40));
        assert_eq!((state.lacks(100), state.lacks(40)), (60, 0));
    }
}
