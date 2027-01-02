//! What the example shows of ads: `--demo=9700` opens a channel with two of
//! them, channel 101 has one with a picture and the bot 120 one over its
//! chat. A search of four letters finds a chat that was paid for.

use super::{Ad, found::Found};
use crate::{
    messages::rich::{Entity, Kind, Link},
    telegram::model::{self, Chat, ChatKind, MediaKind, Message, demo_media},
    ui::Rustgram,
};

pub const CHAT: i64 = 9700;
const SCHOOL: i64 = 9701;

/// The ads of a made-up chat, and how many messages lie between them
pub fn ads(chat: i64) -> (Vec<Ad>, usize) {
    let bold = |text: &str, part: &str, kind| {
        let from = text.find(part).unwrap_or(0);
        Entity { range: from..from + part.len(), kind }
    };
    let payer = vec!["ООО «Пример», ИНН 0000000000".to_string(), "erid: 2VtzqwExample".to_string()];
    let school = || {
        let text = "Курс для тех, кто уже пишет код: владение, заимствование и асинхронность на живых задачах. \
                    Первый урок бесплатный, остальное решите после него.";
        Ad {
            id: 1,
            reported: true,
            title: "Школа Rust".into(),
            entities: vec![bold(text, "Первый урок бесплатный", Kind::Bold)],
            text: text.into(),
            button: "Открыть канал".into(),
            url: "https://t.me/example".into(),
            payer: payer.clone(),
            photo: Some(1),
            color: 3,
            ..Ad::default()
        }
    };
    let film = || {
        let text = "Кофейня на углу печёт круассаны с шести утра. Подробности на сайте example.com";
        Ad {
            id: 2,
            recommended: true,
            title: "Кофейня «Пример»".into(),
            entities: vec![bold(text, "example.com", Kind::Link(Link::Url("example.com".into())))],
            text: text.into(),
            button: "Перейти на сайт".into(),
            url: "https://example.com/".into(),
            media: Some(demo_media(MediaKind::Gif)),
            color: 2,
            ..Ad::default()
        }
    };
    match chat {
        101 => (vec![Ad { photo: None, media: Some(demo_media(MediaKind::Photo)), ..school() }], 0),
        120 => {
            // So long that the bar over a narrow chat has to be scrolled
            let text = format!(
                "{} Занятия идут вечером, записи остаются насовсем, а на вопросы отвечают те, кто пишет на Rust каждый \
                 день. В конце каждый собирает свою программу и показывает её остальным. Следующий набор в феврале.",
                school().text
            );
            (vec![Ad { text, ..school() }], 0)
        }
        CHAT => (vec![school(), film()], 20),
        _ => (Vec::new(), 0),
    }
}

pub fn found() -> Vec<Found> {
    vec![Found { id: 7, chat: SCHOOL, payer: vec!["ООО «Пример», ИНН 0000000000".into()] }]
}

impl Rustgram {
    pub fn ad_demo(&mut self) {
        // The user of the example has Premium and keeps the ads.
        self.ads.wanted = Some(true);
        let mut chat = Chat::new(CHAT, ChatKind::Channel, "Погода и чай");
        (chat.loaded, chat.complete, chat.start, chat.joined) = (true, true, 0, true);
        chat.status = "4 812 подписчиков".into();
        chat.place(model::ALL, 1, false);
        let words = ["Утром туман, к обеду солнце.", "Заварили улун, пьём на балконе.", "Вечером дождь, зонт не забудьте."];
        let message = |id: i64| Message {
            id,
            sender_id: CHAT,
            sender: chat.title.clone(),
            text: format!("День {id}. {}", words[id as usize % words.len()]),
            date: model::now() - (40 - id) * 5400,
            views: 900 + 17 * id as i32,
            ..Message::default()
        };
        chat.messages = (1..=40).map(message).collect();
        chat.last = chat.messages.last().cloned();
        // It is in no list: only what was paid for leads there.
        let mut school = Chat::new(SCHOOL, ChatKind::Channel, "Школа Rust");
        (school.loaded, school.complete, school.start) = (true, true, 0);
        school.status = "18 204 подписчика".into();
        let hello = Message {
            id: 1,
            sender_id: SCHOOL,
            sender: school.title.clone(),
            text: "Первый урок уже здесь. Второй выйдет в понедельник.".into(),
            date: model::now() - 7200,
            ..Message::default()
        };
        (school.last, school.messages) = (Some(hello.clone()), vec![hello]);
        self.chats.extend([chat, school]);
    }
}
