//! Suggested posts of the example: `--demo=9710` is a channel that the user
//! writes to, and chat 105 is the one of the user's own channel. Nothing is
//! sent there, and what is decided is told as Telegram would tell it.

use super::{Offer, Price, Terms, said, sheet::Accepting};
use crate::{
    groups::letters,
    stars::Amount,
    telegram::model::{self, Chat, ChatKind, Message},
    ui::Rustgram,
};
use gpui::Context;

const CHAT: i64 = 9710;
const CHANNEL: &str = "Погода и чай";

fn suggested(terms: Terms, open: bool) -> Offer {
    Offer { terms, accept: open, decline: open, news: None }
}

impl Rustgram {
    pub fn suggest_demo(&mut self) {
        let now = model::now();
        let mut chat = Chat::new(CHAT, ChatKind::Group, CHANNEL);
        (chat.loaded, chat.complete, chat.start, chat.joined) = (true, true, 0, true);
        chat.status = "сообщения каналу".into();
        chat.place(model::ALL, 1, false);
        let message = |id: i64, own: bool, text: &str, offer: Option<Offer>| Message {
            id,
            out: own,
            sender_id: if own { 1 } else { CHAT },
            sender: if own { "Вы" } else { CHANNEL }.into(),
            text: text.into(),
            date: now - 7200 + id * 600,
            buttons: offer.map(|offer| offer.buttons()).unwrap_or_default(),
            offer,
            ..Message::default()
        };
        let told = |id: i64, about: i64, text: String| Message {
            service: Some(about),
            decided: Some(text.clone()),
            ..message(id, false, &text.replace("**", ""), None)
        };
        let first = Terms { price: Price::Stars(50), at: now + 86400 };
        let asks = Terms { price: Price::Stars(120), at: 0 };
        let mut all = vec![
            message(1, true, "Расскажите подписчикам про новую чайную на набережной: открытие в субботу.", Some(suggested(first, false))),
            told(2, 1, said::approved(CHANNEL, None, first.price, first.at)),
            message(3, true, "Продаю самовар, почти новый.", Some(suggested(Terms::default(), false))),
            told(4, 3, said::declined(CHANNEL, "Объявления о продаже мы не публикуем")),
            message(5, true, "Мастер-класс по завариванию улуна, вход свободный.", Some(suggested(Terms { price: Price::Ton(150), at: 0 }, false))),
            message(6, false, "Мастер-класс по завариванию улуна, вход свободный.", Some(suggested(asks, true))),
        ];
        let reply = all[4].as_reply();
        all[5].reply = Some(reply);
        (chat.last, chat.messages) = (all.last().cloned(), all);
        self.chats.push(chat);
        self.letters.note_group(CHAT, true, false);
        // The last post of the own channel was paid for, and deleting it warns.
        if let Some(chat) = self.chat_mut(104)
            && let Some(last) = chat.messages.last().cloned()
        {
            let text = "Мастер-класс по каллиграфии в субботу, приходите!".into();
            let post = Message { id: last.id + 1, text, date: now - 10800, sold: Some(false), ..last };
            chat.messages.push(post.clone());
            chat.last = Some(post);
        }
        // The same from the other side: somebody suggests a post to the user's channel.
        let offer = suggested(Terms { price: Price::Stars(100), at: 0 }, true);
        if let Some(chat) = self.chat_mut(letters::DEMO) {
            let who = 33;
            let message = Message {
                id: chat.messages.last().map_or(1, |message| message.id + 1),
                sender_id: who,
                sender: "Лена Соколова".into(),
                text: "Собираем команду на субботник в парке, приходите в десять утра!".into(),
                date: now - 3600,
                thread: who,
                buttons: offer.buttons(),
                offer: Some(offer),
                ..Message::default()
            };
            chat.messages.push(message.clone());
            chat.last = Some(message);
        }
        if std::env::args().any(|arg| arg == "--unsent") {
            self.suggest_demo_unsent(CHAT);
        }
        // One of these chats may be open already.
        self.rebuild();
    }

    /// The offer of the field goes with a message that is made up.
    pub fn suggest_demo_offer(&mut self, chat: i64) -> Option<Offer> {
        let terms = self.suggest.terms(chat)?;
        self.suggest.draft = None;
        Some(suggested(terms, false))
    }

    /// A message that is suggested anew. It answers the one it was before.
    pub(super) fn suggest_made_up(&mut self, chat: i64, made: Message, terms: Terms, cx: &mut Context<Self>) {
        let old = self.message(chat, made.id).cloned().unwrap_or_default();
        let (thread, me) = (old.thread, self.me);
        let Some(found) = self.chat_mut(chat) else { return };
        let made = Message {
            id: found.messages.last().map_or(1, |message| message.id + 1),
            out: true,
            sender_id: me,
            sender: "Вы".into(),
            date: model::now(),
            reply: Some(old.as_reply()),
            buttons: Vec::new(),
            offer: Some(suggested(terms, false)),
            thread,
            ..made
        };
        found.messages.push(made.clone());
        found.last = Some(made);
        // What is suggested anew is not decided about as it was.
        self.suggest_made_closed(chat, old.id);
        self.rebuild();
        cx.notify();
    }

    fn suggest_made_closed(&mut self, chat: i64, message: i64) {
        let terms = self.message(chat, message).and_then(|message| message.offer).map(|offer| offer.terms);
        if let Some(terms) = terms {
            self.on_offer(chat, message, suggested(terms, false));
        }
    }

    pub(super) fn suggest_made_decision(&mut self, accept: &Accepting, cx: &mut Context<Self>) {
        let (chat, message, price, at, payer) = accept.told();
        if let (None, Price::Stars(count)) = (&payer, price) {
            self.stars.own = Some(self.stars.balance() - Amount::whole(count));
        }
        let channel = self.chat_name(chat);
        let at = if at == 0 { model::now() } else { at };
        self.suggest_made_service(chat, message, said::approved(&channel, payer.as_deref(), price, at), cx);
    }

    pub(super) fn suggest_made_refusal(&mut self, chat: i64, message: i64, comment: &str, cx: &mut Context<Self>) {
        let channel = self.chat_name(chat);
        self.suggest_made_service(chat, message, said::declined(&channel, comment), cx);
    }

    fn suggest_made_service(&mut self, chat: i64, about: i64, text: String, cx: &mut Context<Self>) {
        self.suggest_made_closed(chat, about);
        let thread = self.message(chat, about).map_or(0, |message| message.thread);
        let Some(found) = self.chat_mut(chat) else { return };
        let id = found.messages.last().map_or(1, |message| message.id + 1);
        let made = Message { id, text: text.replace("**", ""), decided: Some(text), service: Some(about), thread, date: model::now(), ..Message::default() };
        found.messages.push(made.clone());
        found.last = Some(made);
        self.rebuild();
        cx.notify();
    }
}
