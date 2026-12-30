//! Chats for looking at what bots can do without an account: `--demo=9300`
//! and the numbers after it open them.

use super::about::About;
use crate::{
    messages::rich::{Entity, Kind, Link},
    people::profile::Person,
    telegram::model::{self, Button, ButtonLook, Chat, ChatKind, Keyboard, MediaKind, Message, Press},
    ui::Rustgram,
};
use gpui::Context;
use std::rc::Rc;
use tdlib_rs::types::{AttachmentMenuBot, TargetChatTypes};

/// A chat with a bot where nothing was said yet; the bot is of the user.
const EMPTY: i64 = 9300;
/// A bot with a keyboard that stays and takes all the place
const KEYS: i64 = 9301;
/// A group with bots, where one of them waits for an answer
const GROUP: i64 = 9302;
/// The icon of a bot in the menus
const ICON: i32 = 9300;

fn link(text: &str, part: &str, link: Link) -> Entity {
    let start = text.find(part).unwrap_or_default();
    Entity { range: start..start + part.len(), kind: Kind::Link(link) }
}

impl Rustgram {
    pub fn add_demo_bots(&mut self, cx: &mut Context<Self>) {
        let person = |name: &str, username: &str| Person {
            name: name.into(),
            first: name.into(),
            username: username.into(),
            status: "бот".into(),
            bot: true,
            joins: true,
            ..Person::default()
        };
        let made = |id, kind, title: &str, place| {
            let mut chat = Chat::new(id, kind, title);
            (chat.loaded, chat.complete, chat.start, chat.bot) = (true, true, 0, kind == ChatKind::Private);
            chat.status = if chat.bot { "бот".into() } else { "4 участника".into() };
            chat.place(model::ALL, place, false);
            chat
        };
        let said = |id: i64, bot: i64, sender: &str, text: &str| Message {
            id,
            sender_id: bot,
            sender: sender.into(),
            text: text.into(),
            date: model::now() - 7200 + id * 60,
            ..Message::default()
        };
        let button = |text: &str, press| Button { text: text.into(), look: ButtonLook::Usual, press };
        let words = |text: &str| button(text, Press::Text(text.into()));

        let mut empty = made(EMPTY, ChatKind::Private, "Кулинарный бот", 1);
        empty.main_app = true;
        self.people.insert(EMPTY, Person { edited: true, ..person("Кулинарный бот", "cooking_bot") });
        self.chats.push(empty);
        let text = "Подскажу, что приготовить из того, что есть дома.\n\nНапишите продукты через запятую, а я \
            пришлю рецепт. Подробнее: https://example.com/cooking";
        let links = vec![link(text, "https://example.com/cooking", Link::Url("https://example.com/cooking".into()))];
        let media = Some(model::demo_media(MediaKind::Photo));
        self.bots.about.insert(EMPTY, About { text: text.into(), links, media });

        let mut keys = made(KEYS, ChatKind::Private, "Бот доставки", 1);
        self.people.insert(KEYS, person("Бот доставки", "delivery_bot"));
        let text = "Что привезти?\n\nОткрыть приложение можно так или скрыто.\nВойти на сайт.";
        let app = |start: &str| format!("tg://resolve?domain=cooking_bot&startapp={start}");
        let mut hello = said(1, KEYS, "Бот доставки", text);
        hello.entities = vec![
            link(text, "так", Link::Url(app("open"))),
            link(text, "скрыто", Link::Hidden(app("hidden"))),
            link(text, "Войти на сайт", Link::Hidden("tg://oauth?token=demo".into())),
        ];
        let every = TargetChatTypes { allow_user_chats: true, allow_group_chats: true, ..Default::default() };
        hello.buttons = vec![
            vec![button("Спросить в другом чате", Press::Inline { question: "пицца".into(), to: Some(every) })],
            vec![button("Спросить здесь", Press::Inline { question: "пицца".into(), to: None })],
        ];
        keys.messages = vec![hello];
        keys.last = keys.messages.last().cloned();
        keys.keyboard = Some(Keyboard {
            message: 1,
            rows: vec![vec![words("Пицца"), words("Суши")], vec![words("Повторить прошлый заказ")]],
            lasting: true,
            tall: true,
            hint: "Или напишите, что хочется".into(),
            ..Keyboard::default()
        });
        self.chats.push(keys);

        let mut group = made(GROUP, ChatKind::Group, "Дача", 1);
        (group.joined, group.power) = (true, crate::groups::manage::Power::ALL);
        group.messages = vec![
            said(1, 9303, "Погода", "Завтра снег, −3°"),
            said(2, KEYS, "Бот доставки", "Напишите адрес одним сообщением"),
        ];
        group.last = group.messages.last().cloned();
        group.keyboard =
            Some(Keyboard { message: 2, force: true, hint: "Улица и дом".into(), ..Keyboard::default() });
        self.people.insert(9303, person("Погода", "weather_bot"));
        self.chats.push(group);
        self.want_group_commands(GROUP, cx);

        let dir = crate::telegram::td::root().join("assets").join("demo");
        Rc::make_mut(&mut self.files).insert(ICON, dir.join("bot.svg"));
        self.attaching.bots = vec![AttachmentMenuBot {
            bot_user_id: EMPTY,
            show_in_side_menu: true,
            show_in_attachment_menu: true,
            is_added: true,
            supports_user_chats: true,
            supports_bot_chats: true,
            supports_group_chats: true,
            name: "Кулинарный бот".into(),
            default_icon: Some(tdlib_rs::types::File { id: ICON, ..Default::default() }),
            ..Default::default()
        }];
    }
}
