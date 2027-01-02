//! The company of the example

use super::{Area, Intro, auto::{Auto, When}, bots::Bot, hours::DAY, recipients::{Chats, Who}, replies::made_up_item};
use crate::{
    settings::window::Page,
    telegram::model::{self, Chat, ChatKind},
    ui::Rustgram,
};
use gpui::{Context, Window};
use tdlib_rs::types;

/// The bot of the company
const HELPER: i64 = 130;
/// A chat with another one
const SHOP: i64 = 9500;

impl Rustgram {
    /// `--premium=business:hours` and the like
    pub fn business_demo_open(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        let area = match page {
            "greeting" => Area::Hello,
            "away" => Area::Away,
            "replies" => Area::Replies,
            "hours" => Area::Hours,
            "location" => Area::Place,
            "links" => Area::Links,
            "intro" => Area::Intro,
            "bots" => Area::Bots,
            _ => Area::Home,
        };
        self.open_settings(window, cx);
        self.turn_to(Page::Business(area), window, cx);
    }

    pub fn business_demo(&mut self, cx: &mut Context<Self>) {
        let span = |day: i32, from: i32, to: i32| types::BusinessOpeningHoursInterval {
            start_minute: day * DAY + from * 60,
            end_minute: day * DAY + to * 60,
        };
        let mut week: Vec<_> = (0..4).flat_map(|day| [span(day, 9, 13), span(day, 14, 18)]).collect();
        // Until two in the night, and a day without an end
        week.extend([span(4, 12, 26), span(5, 0, 24)]);
        let replies = [
            ("hello", vec!["Здравствуйте! Чем можем помочь?"]),
            ("адрес", vec!["Мы на Примерной улице, 12, вход со двора.", "Рядом есть парковка."]),
            ("цены", vec!["Цены на сайте: https://example.com/prices"]),
        ];
        for (name, messages) in replies {
            for message in messages {
                self.business_reply_made_up(name, made_up_item(message));
            }
        }
        let who = Who { all_but: true, excluded: Chats { kinds: [false, false, true, false], users: vec![13] }, ..Who::default() };
        let hello = Auto { on: true, who, shortcut: 1, ..Auto::greeting(None) };
        let away = Auto { when: When::Outside, ..Auto::away(None) };
        let info = types::BusinessInfo {
            location: Some(types::BusinessLocation { location: None, address: "Примерная улица, 12".into() }),
            opening_hours: Some(types::BusinessOpeningHours { time_zone_id: "Europe/Kyiv".into(), opening_hours: week }),
            local_opening_hours: None,
            next_open_in: 0,
            next_close_in: 0,
            greeting_message_settings: hello.greeting_wire(),
            away_message_settings: away.away_wire(),
            start_page: Some(types::BusinessStartPage {
                title: "Мастерская".into(),
                message: "Напишите, что нужно починить, и мы ответим.".into(),
                sticker: None,
            }),
        };
        self.business_told(Some(&info), cx);
        let link = |link: &str, title: &str, text: &str, view_count| types::BusinessChatLink {
            link: format!("https://t.me/m/{link}"),
            text: types::FormattedText { text: text.into(), entities: Vec::new() },
            title: title.into(),
            view_count,
        };
        let links = vec![
            link("example1", "", "Здравствуйте! Хочу заказать доставку", 0),
            link("example0", "Вывеска", "Сколько стоит ремонт?", 42),
        ];
        self.business_links_told(links, cx);
        // `--demo=9500`: nobody has written to this company yet.
        let mut shop = Chat::new(SHOP, ChatKind::Private, "Цветы на углу");
        (shop.loaded, shop.complete, shop.start) = (true, true, 0);
        shop.status = "был(а) недавно".into();
        shop.place(model::ALL, 1, false);
        self.chats.push(shop);
        let page = Intro {
            title: "Соберём букет за час".into(),
            message: "Напишите повод и сумму, остальное за нами.".into(),
            sticker: model::demo_stickers().pop(),
        };
        self.greeting_told(SHOP, page, cx);
        // Somebody to be found as «shop_helper_bot» and to manage one chat; the
        // other bot of the example cannot do that.
        let helper = crate::people::profile::Person {
            name: "Помощник магазина".into(),
            username: "shop_helper_bot".into(),
            bot: true,
            ..Default::default()
        };
        self.people.insert(HELPER, helper);
        self.business_knows(Area::Bots, super::Form::Bot(Bot::nobody()), cx);
        let bar = types::BusinessBotManageBar {
            bot_user_id: HELPER,
            manage_url: "https://example.com/manage".into(),
            is_bot_paused: false,
            can_bot_reply: true,
        };
        self.business_bar_told(13, Some(bar), cx);
    }
}
