//! What the example shows of Premium: `--demo=9300` opens a channel with a
//! giveaway, its winners and a gift code.

use super::giveaway::Raffle;
use crate::{
    gifts,
    telegram::{
        events::Scene,
        model::{self, Chat, ChatKind, Message},
        td,
    },
    ui::Rustgram,
};
use gpui::{Context, Window};
use tdlib_rs::{enums::MessageContent, types};

impl Rustgram {
    /// `--premium=tg://premium_offer` and the like: a link that the example
    /// knows, or what stands below.
    pub fn premium_demo_open(&mut self, what: String, window: &mut Window, cx: &mut Context<Self>) {
        match what.split_once(':') {
            Some(("boost", chat)) => self.ask_boosts(chat.parse().unwrap_or(9300), window, cx),
            Some(("boosters", chat)) => self.boost_overview(chat.parse().unwrap_or(9300), window, cx),
            Some(("need", name)) => {
                let about = crate::kit::lang::maybe(&format!("lng_premium_summary_about_{name}")).unwrap_or_default();
                self.premium_needed(name, about.into(), cx)
            }
            Some(("giveaway", chat)) => self.giveaway_make(chat.parse().unwrap_or(9300), None, window, cx),
            Some(("business", page)) => self.business_demo_open(page, window, cx),
            Some(("colors", chat)) => self.ask_colors(chat.parse().ok(), window, cx),
            Some(("limit", kind)) => {
                use super::limits::Kind;
                let kind = match kind {
                    "folders" => Kind::Folders,
                    "links" => Kind::Links,
                    "file" => Kind::File,
                    "channels" => Kind::Channels,
                    _ => Kind::Pins,
                };
                self.premium_limit(kind, cx)
            }
            _ => self.open_demo_link(what, false, window, cx),
        }
    }

    pub fn premium_demo(&mut self) {
        super::colors::make_up();
        const CHAT: i64 = 9300;
        let mut chat = Chat::new(CHAT, ChatKind::Channel, "Призы каждый день");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "1204 подписчика".into();
        chat.place(model::ALL, 1, false);
        let [start, end] = Raffle::examples(CHAT, vec![101], vec![21, 33, 47]);
        let code = types::MessagePremiumGiftCode {
            is_from_giveaway: true,
            month_count: 6,
            ..gifts::demo::code(crate::stars::sender(CHAT, false))
        };
        let (code, title) = (MessageContent::MessagePremiumGiftCode(code), chat.title.clone());
        let scene = Scene { name: &title, id: CHAT, out: false, channel: true, names: &|_| Some(title.clone()), said: &|_| None };
        let mut prize = Message { service: Some(0), ..Message::default() };
        td::fill(&mut prize, &code);
        prize.text = gifts::words::line(&code, &scene).unwrap_or_default();
        if let Some(told) = &mut prize.gift {
            told.with = title.clone();
        }
        let messages = [
            Message { raffle: Some(Box::new(start)), ..Message::default() },
            Message { raffle: Some(Box::new(end)), ..Message::default() },
            prize,
        ];
        chat.messages = messages
            .into_iter()
            .zip(1i64..)
            .map(|(message, id)| Message {
                id,
                sender_id: CHAT,
                sender: chat.title.clone(),
                date: model::now() - 7_200 + id * 600,
                ..message
            })
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
        self.translate_demo();
    }

    /// `--demo=9301`: a channel in another language
    fn translate_demo(&mut self) {
        const CHAT: i64 = 9301;
        const SAID: [&str; 8] = [
            "The new version of the compiler is out today, and it is faster than ever.",
            "We have collected the most important changes of this release for you.",
            "Closures can now be asynchronous, which everybody has been waiting for.",
            "The standard library has got several new functions to work with files.",
            "Remember to update your tools before you build your projects again.",
            "Our next meeting takes place on Thursday evening, and everybody is welcome.",
            "Tell us what you would like to hear about, we read all of your comments.",
            "Thank you for reading us this year, and see you in the next one!",
        ];
        let mut chat = Chat::new(CHAT, ChatKind::Channel, "Rust in English");
        (chat.loaded, chat.complete, chat.start, chat.translatable) = (true, true, 0, true);
        chat.status = "48 210 подписчиков".into();
        chat.place(model::ALL, 2, false);
        let post = |(text, id): (&str, i64)| Message {
            id,
            text: text.into(),
            sender_id: CHAT,
            sender: chat.title.clone(),
            date: model::now() - 9_000 + id * 600,
            ..Message::default()
        };
        chat.messages = SAID.into_iter().zip(1i64..).map(post).collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }
}
