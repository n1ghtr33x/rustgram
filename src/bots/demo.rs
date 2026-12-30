//! Chats for looking at what bots can do without an account: `--demo=9300`
//! and the numbers after it open them.

use super::about::About;
use crate::{
    messages::rich::{Entity, Kind, Link},
    people::profile::Person,
    telegram::model::{self, Chat, ChatKind, MediaKind},
    ui::Rustgram,
};

/// A chat with a bot where nothing was said yet
const EMPTY: i64 = 9300;

impl Rustgram {
    pub fn add_demo_bots(&mut self) {
        let mut chat = Chat::new(EMPTY, ChatKind::Private, "Кулинарный бот");
        (chat.loaded, chat.complete, chat.start, chat.bot) = (true, true, 0, true);
        chat.status = "бот".into();
        chat.place(model::ALL, 1, false);
        self.chats.push(chat);
        let person = |name: &str, username: &str| Person {
            name: name.into(),
            first: name.into(),
            username: username.into(),
            bot: true,
            ..Person::default()
        };
        self.people.insert(EMPTY, person("Кулинарный бот", "cooking_bot"));
        let text = "Подскажу, что приготовить из того, что есть дома.\n\nНапишите продукты через запятую, а я \
            пришлю рецепт. Подробнее: https://example.com/cooking";
        let start = text.find("https").unwrap_or_default();
        let link = Entity { range: start..text.len(), kind: Kind::Link(Link::Url(text[start..].into())) };
        let media = Some(model::demo_media(MediaKind::Photo));
        self.bots.about.insert(EMPTY, About { text: text.into(), links: vec![link], media });
    }
}
