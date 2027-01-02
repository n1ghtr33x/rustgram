//! Made-up chats for `--demo`, and what sending does in them.

use super::*;
use crate::{
    media::attach::Attachment,
    messages::quotes::Replied,
    stickers::footer::Part,
    kit::boxes::Dialog,
    app::layout::Layout,
    telegram::model::{
        CustomEmoji,
        self, Card, CardKind, ChatKind, Clip, Media, MediaKind, Message,
    },
    people::profile::Person,
    stories::story::Stories,
};
use crate::telegram::written::Written;
use gpui::{
    Context, Focusable, Window, };
use std::{
    path::PathBuf,
    rc::Rc,
    time::Instant,
};

impl Rustgram {
    /// Opens the made-up chats, showing the chat `open` or else the first one.
    pub fn show_demo(&mut self, open: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.login = None;
        self.safety.asks = crate::app::safety::demo_asks();
        self.chats = model::demo();
        self.folders = model::demo_folders();
        self.recent = crate::chats::recent::Recent::demo();
        self.names = crate::people::names::Names {
            active: vec!["example".into(), "example_two".into()],
            idle: vec!["example_old".into()],
        };
        self.me = 1;
        self.add_demo_saved();
        let person = |name: &str, status: &str| Person {
            name: name.into(),
            first: name.into(),
            status: status.into(),
            phone: "999660000000".into(),
            username: "example".into(),
            ..Person::default()
        };
        for chat in &self.chats {
            for m in &chat.messages {
                self.people.insert(m.sender_id, person(&m.sender, "был(а) недавно"));
            }
        }
        for chat in self.chats.iter().filter(|chat| chat.kind == ChatKind::Private) {
            let contact = [3, 13].contains(&chat.id);
            let person = Person { contact, ..person(&chat.title, &chat.status) };
            self.people.insert(chat.id, person);
        }
        self.people.insert(self.me, person("Вы", "в сети"));
        // One has a username, the other can only be mentioned by name.
        for (id, username) in [(21, "kirill_r"), (33, "")] {
            if let Some(person) = self.people.get_mut(&id) {
                person.username = username.into();
            }
        }
        if let Some(bot) = self.people.get_mut(&120) {
            bot.bot = true;
        }
        for (chat, order, read, ids) in [(3, 5, 1, vec![1, 2]), (12, 4, 0, vec![4]), (55, 3, 9, vec![9])] {
            self.place_stories(Stories { chat, order, read, ids });
        }
        let dir = crate::telegram::td::root().join("assets").join("demo");
        self.files =
            Rc::new(model::DEMO_FILES.iter().map(|(id, name)| (*id, dir.join(name))).collect());
        let (latitude, longitude) = model::DEMO_PLACE;
        self.maps = Rc::new([(crate::messages::places::key(latitude, longitude), 77)].into());
        self.layout = Layout::for_demo();
        self.selected = open.or(self.chats.first().map(|chat| chat.id));
        self.panel.clear_stickers();
        self.panel.add_stickers(crate::kit::lang::t("lng_recent_title").into(), &model::demo_stickers());
        for (id, title, _) in crate::stickers::sets::SETS {
            self.panel.add_part(Part::made_up(id, title, true), &model::demo_stickers());
        }
        for (id, title, mine) in [(101, "Ракеты 🚀", true), (102, "Котики", true), (141, "Весёлые лисы", false)] {
            let many = crate::stickers::panel_find::made_up_custom().into_iter().cycle().take(11);
            self.panel.add_pack(Part::made_up(id, title, mine), many.collect());
        }
        let gif = model::demo_media(MediaKind::Gif);
        let square = Media { width: 400., height: 400., ..gif.clone() };
        self.panel.set_gifs(&[gif.clone(), square, gif]);
        window.focus(&self.composer.focus_handle(cx), cx);
        if let Some(chat) = self.chats.iter().find(|chat| chat.forum) {
            self.forums.add_demo(chat);
        }
        Rc::make_mut(&mut self.custom).insert(
            model::DEMO_EMOJI,
            CustomEmoji { emoji: "🚀".into(), media: Some(model::demo_stickers()[2].media()) },
        );
        self.add_demo_transfer(cx);
        self.add_demo_media(cx);
        self.add_demo_effects(cx);
        self.add_demo_bots(cx);
        self.add_demo_stars();
        self.add_demo_gifts();
        self.rebuild();
        self.load_pins(cx);
        self.typing.show(12, "Лена Соколова");
        self.chat_rows_demo_busy(cx);
        self.add_demo_room();
        self.add_demo_badges();
        self.linked.insert(101, model::DEMO_COMMENTS);
        self.add_demo_letters();
        self.suggest_demo();
        self.make_up_effects();
        crate::people::tints::make_up(3);
        // `--free` is somebody without Premium.
        self.premium.free = std::env::args().any(|arg| arg == "--free");
        // `--share` shows where a text from a link goes.
        if std::env::args().any(|arg| arg == "--share") {
            let text = "Посмотри, какая статья\nhttps://blog.rust-lang.org".to_string();
            self.dialog = Some(Dialog::SendText(crate::telegram::written::Written::new(text, &[])));
        }
        // `--strangers` shows what is offered with unknown people and sign-ins.
        if let Some(which) = std::env::args().find(|arg| arg.starts_with("--strangers")) {
            if let Some(chat) = self.selected.and_then(|id| self.chat_mut(id)) {
                let which = which.split('=').nth(1).unwrap_or_default();
                chat.offer = Some(crate::people::strangers::Offer::demo(chat.kind, which));
            }
            let place = "Pixel 9, Германия".to_string();
            self.entrance = Some(crate::people::strangers::Entrance { id: 1, place });
            self.birthdays = vec![3, 13];
            if let Some(chat) = self.chat_mut(3) {
                let mut own = chat.messages.iter_mut().rev().filter(|m| m.out);
                own.next().unwrap().way = model::Way::Failed;
                own.next().unwrap().way = model::Way::Sending;
                chat.last = chat.messages.last().cloned();
            }
            self.refresh();
            self.link = Some(("lng_connecting", Instant::now()));
        }
        // `--touchpad` takes the wheel for two fingers.
        self.chat_list.touchpad = std::env::args().any(|arg| arg == "--touchpad");
        // `--many` adds a thousand chats to the list.
        if std::env::args().any(|arg| arg == "--many") {
            self.chats_demo_many();
        }
        // `--loading` shows the list while its first chats are on their way.
        if std::env::args().any(|arg| arg == "--loading") {
            self.chats.clear();
            self.selected = None;
            self.chats_demo_loading();
            self.rebuild();
        }
        if let Some(id) = self.selected {
            self.ad_load(id, cx);
        }
        cx.notify();
    }

    /// A chat with a film that is on its way for ever, so that the arc of a
    /// transfer is seen: `--demo=9100` opens it.
    fn add_demo_transfer(&mut self, cx: &Context<Self>) {
        const CHAT: i64 = 9100;
        const FILE: i32 = 9100;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Загрузка файла");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let media = Media { clip: Some(Clip { file: FILE, seconds: 3 }), ..model::demo_media(MediaKind::Video) };
        crate::media::download_bar::make_up(cx.entity_id(), CHAT, FILE, media.file);
        chat.messages.push(Message {
            id: 1,
            sender_id: CHAT,
            sender: chat.title.clone(),
            date: model::now() - 7200,
            media: Some(media),
            ..Message::default()
        });
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
        self.progress = Rc::new([(FILE, (3 << 20, 8 << 20))].into());
    }

    /// A chat for what moves in messages: reactions, spoilers, a poll and the
    /// button of a bot. `--demo=9200` opens it.
    fn add_demo_effects(&mut self, cx: &mut Context<Self>) {
        use crate::messages::rich::{Entity, Kind};
        use model::{Button, ButtonLook, Poll, PollChoice, Press, Reaction, ReactionKind};
        const CHAT: i64 = 9200;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Витрина эффектов");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let reaction = |emoji: &str, count, chosen| Reaction { kind: ReactionKind::Emoji(emoji.into()), count, chosen };
        let covered = |text: &str, part: &str| {
            let start = text.find(part).unwrap_or(0);
            (text.to_string(), vec![Entity { range: start..start + part.len(), kind: Kind::Spoiler }])
        };
        let preview = Some(crate::messages::thumb::made_up());
        let veiled = Media { veiled: true, preview, ..model::demo_media(MediaKind::Photo) };
        let long = covered(
            "В новом сезоне убийцей оказался дворецкий, а сад он подстриг заранее, чтобы спрятать следы. Досмотри сам!",
            "убийцей оказался дворецкий, а сад он подстриг заранее, чтобы спрятать следы",
        );
        let short = covered("Пароль от вайфая: 12345678", "12345678");
        let choice = |text: &str, votes, percent| PollChoice { text: text.into(), votes, percent, chosen: false };
        let poll = Poll {
            question: "Когда встречаемся?".into(),
            options: vec![choice("В пятницу", 6, 60), choice("В субботу", 3, 30), choice("В другой раз", 1, 10)],
            total: 10,
            anonymous: false,
            closed: false,
            multiple: false,
            quiz: None,
        };
        let button = Button { text: "Спросить бота".into(), look: ButtonLook::Usual, press: Press::Callback("ask".into()) };
        let messages = vec![
            Message { poll: Some(poll), ..Message::default() },
            Message { media: Some(veiled.clone()), ..Message::default() },
            Message { media: Some(veiled), text: "Подпись под спойлером".into(), out: true, ..Message::default() },
            Message { text: long.0, entities: long.1, ..Message::default() },
            Message { text: short.0, entities: short.1, out: true, ..Message::default() },
            Message { text: "Нажми на кнопку".into(), buttons: vec![vec![button]], ..Message::default() },
            Message {
                text: "Тут две реакции, твоя и моя".into(),
                reactions: vec![reaction("❤", 2, true), reaction("🔥", 1, false)],
                ..Message::default()
            },
            Message { text: "Поставь реакцию".into(), ..Message::default() },
            Message { text: "Это сообщение можно удалить".into(), out: true, ..Message::default() },
        ];
        for (i, message) in messages.into_iter().enumerate() {
            chat.messages.push(Message {
                id: i as i64 + 1,
                sender_id: if message.out { self.me } else { CHAT },
                sender: if message.out { "Вы".into() } else { chat.title.clone() },
                date: model::now() - 7200 + i as i64 * 600,
                ..message
            });
        }
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);

        // A group: who has reacted, and what stands beside a name.
        const GROUP: i64 = 9201;
        let mut group = model::Chat::new(GROUP, ChatKind::Group, "Кто есть кто");
        (group.loaded, group.complete, group.start) = (true, true, 0);
        group.status = "5 участников".into();
        group.place(model::ALL, 1, false);
        let said = |id: i64, sender_id: i64, sender: &str, text: &str, reactions: Vec<Reaction>| Message {
            id,
            sender_id,
            sender: sender.into(),
            text: text.into(),
            reactions,
            out: sender_id == 1,
            date: model::now() - 7200 + id * 60,
            ..Message::default()
        };
        group.messages = vec![
            said(1, 21, "Кирилл", "Я владелец этой группы", vec![reaction("👍", 7, false), reaction("🔥", 3, true)]),
            said(2, 33, "Лена Соколова", "А я тут за порядком слежу", vec![reaction("❤", 2, false)]),
            said(3, 47, "Марат", "Просто читаю", vec![reaction("😁", 1, false)]),
            said(4, 1, "Вы", "И я тоже", vec![reaction("👏", 2, false)]),
            said(5, 9213, "Вера", "У меня звезда у имени", Vec::new()),
            said(6, 9212, "Тимур", "А у меня эмодзи", Vec::new()),
        ];
        // Of a few reactions it is known whose they are.
        for (message, given) in group.messages[1..4].iter_mut().zip([vec![21, 47], vec![33], vec![21, 33]]) {
            message.given = vec![(message.reactions[0].kind.clone(), given)];
        }
        let star = crate::kit::badges::Badge { premium: true, ..Default::default() };
        let emoji = crate::kit::badges::Badge { emoji: Some(model::DEMO_EMOJI), ..star };
        self.badges.extend([(9213, star), (9212, emoji)]);
        group.last = group.messages.last().cloned();
        self.chats.push(group);

        // Photos on their way here and there
        const WAY: i64 = 9202;
        let mut way = model::Chat::new(WAY, ChatKind::Private, "Фото в пути");
        (way.loaded, way.complete, way.start) = (true, true, 0);
        way.status = "был(а) недавно".into();
        way.place(model::ALL, 1, false);
        let photo = model::demo_media(MediaKind::Photo);
        let (comes, goes) = (Media { file: 9202, ..photo.clone() }, Media { full: 9203, ..photo });
        way.messages = [(1, comes), (2, goes)]
            .map(|(id, media)| Message {
                id,
                sender_id: if id == 2 { 1 } else { WAY },
                sender: way.title.clone(),
                out: id == 2,
                date: model::now() - 7200 + id * 60,
                media: Some(media),
                ..Message::default()
            })
            .into();
        way.last = way.messages.last().cloned();
        self.chats.push(way);
        Rc::make_mut(&mut self.progress).extend([(9202, (1 << 20, 4 << 20)), (9203, (3 << 20, 4 << 20))]);
        // With `--alive` they arrive, and after a while they are on their way again.
        if std::env::args().any(|arg| arg == "--alive") {
            cx.spawn(async move |this, cx| {
                for step in 0.. {
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    let done = this.update(cx, |this, cx| {
                        for file in [9202, 9203] {
                            match step % 6 {
                                part @ 0..4 => drop(Rc::make_mut(&mut this.progress).insert(file, (part << 20, 4 << 20))),
                                4 => this.transfer_over(file, cx),
                                _ => {}
                            }
                        }
                        cx.notify();
                    });
                    if done.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        self.add_demo_hidden();
        self.add_demo_pins();
        self.add_demo_tabs();
        self.add_demo_posts();
        self.add_demo_shared();
        self.premium_demo();
        self.ad_demo();
        self.business_demo(cx);
    }

    /// A chat with words, a photo and a hidden photo that are pinned:
    /// `--demo=9210` opens it.
    fn add_demo_pins(&mut self) {
        const CHAT: i64 = 9210;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Закреплённое");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let photo = model::demo_media(MediaKind::Photo);
        let hidden = Media { veiled: true, ..photo.clone() };
        let pinned = [("Встреча в семь", None), ("Вот карта", Some(photo)), ("А это сюрприз", Some(hidden)), ("Ключ у охраны", None)];
        chat.messages = (1..)
            .zip(pinned)
            .map(|(id, (text, media))| Message {
                id,
                sender_id: CHAT,
                sender: chat.title.clone(),
                text: text.into(),
                media,
                pinned: true,
                date: model::now() - 7200 + id * 60,
                ..Message::default()
            })
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
        // Somebody who has deleted the account
        let mut gone = model::Chat::new(9211, ChatKind::Private, crate::kit::lang::t("lng_deleted"));
        (gone.loaded, gone.complete, gone.start) = (true, true, 0);
        gone.status = "аккаунт удалён".into();
        crate::kit::theme::note_gone(gone.id);
        gone.place(model::ALL, 1, false);
        self.chats.push(gone);
    }

    /// A chat where much has been sent over a year: `--demo=9220` opens it.
    fn add_demo_shared(&mut self) {
        const CHAT: i64 = 9220;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Общие медиа");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let page = |title: &str, text: &str| crate::messages::previews::Page {
            url: "https://www.rust-lang.org/".into(),
            site: "Rust".into(),
            title: title.into(),
            text: text.into(),
            picture: Some(model::demo_media(MediaKind::Photo)),
            large: false,
            film: false,
            above: false,
            instant: false,
            more: Vec::new(),
        };
        chat.messages = (1..=72)
            .map(|id| {
                let mut message = Message {
                    id,
                    sender_id: CHAT,
                    sender: chat.title.clone(),
                    date: model::now() - (72 - id) * 4 * 86400,
                    ..Message::default()
                };
                match id % 8 {
                    1 => message.media = Some(model::demo_media(MediaKind::Video)),
                    2 => message.media = Some(model::demo_media(MediaKind::Gif)),
                    3 => {
                        message.text = "https://www.rust-lang.org/".into();
                        message.page = Some(page("Rust Programming Language", "Язык для надёжных и быстрых программ."));
                    }
                    4 => message.text = format!("Заметка {id} про сборку: docs.rs/gpui и ещё пара слов о том, что там внутри"),
                    5 => {
                        let kind = CardKind::Document {
                            name: format!("Отчёт {id}.pdf"),
                            thumb: (id % 16 == 5).then(|| Box::new(model::demo_media(MediaKind::Photo))),
                        };
                        message.card = Some(model::Card { file: 9, size: 21959, kind });
                    }
                    7 if id % 16 == 7 => message.media = Some(model::demo_media(MediaKind::Circle)),
                    7 => {
                        let kind = CardKind::Voice { seconds: 3, shape: vec![9; 60], heard: true };
                        message.card = Some(model::Card { file: 8, size: 10941, kind });
                    }
                    _ => message.media = Some(model::demo_media(MediaKind::Photo)),
                }
                message
            })
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }

    /// What media can be besides the ordinary: `--demo=9230` opens it. A
    /// picture sent as a file that has not come, one with a long caption, those
    /// that are seen or heard once, a film with chapters, what is said, and a
    /// film that may not be saved.
    fn add_demo_media(&mut self, cx: &mut Context<Self>) {
        const CHAT: i64 = 9230;
        // The same film under another number, which is looked at only once
        const SECRET: i32 = 9233;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Лена Соколова");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let kind = |seconds, heard| CardKind::Voice { seconds, shape: (0..100).map(|i| (i * 7 % 31) as u8).collect(), heard };
        let voice = |heard| Some(Card { file: 8, size: 10941, kind: kind(3, heard) });
        let media = |kind| Some(model::demo_media(kind));
        let long = "Длинная подпись к фотографии, которой не хватает места под ней. ".repeat(30);
        let chapters = "0:00 Начало\n0:01 Середина пути\n0:02 Конец";
        let small = Media { width: 320., height: 214., ..model::demo_media(MediaKind::Photo) };
        let kind = CardKind::Document { name: "Фото 1.jpg".into(), thumb: Some(Box::new(small)) };
        let times = chapters.match_indices("0:0").zip(0..).map(|((at, _), seconds)| crate::messages::rich::Entity {
            range: at..at + 4,
            kind: crate::messages::rich::Kind::Link(crate::messages::rich::Link::Time(seconds)),
        });
        // As TDLib gives them: nothing but the blurred copy is there before.
        let covered = Some(Media { file: 0, thumb: 0, ..model::demo_media(MediaKind::Photo) });
        let clip = Some(crate::telegram::model::Clip { file: SECRET, seconds: 3 });
        let secret = Some(Media { file: 0, thumb: 0, full: 0, motion: Some(SECRET), clip, ..model::demo_media(MediaKind::Gif) });
        crate::media::autoplay::sized(cx.entity_id(), SECRET, 0, true);
        if let Some(film) = self.files.get(&6).cloned() {
            std::rc::Rc::make_mut(&mut self.files).insert(SECRET, film);
        }
        // An album behind a link, and an article with pictures
        let still = Media { clip: None, motion: None, kind: MediaKind::Photo, ..model::demo_media(MediaKind::Video) };
        let page = |url: &str, more: Vec<Media>| crate::messages::previews::Page {
            url: url.into(),
            site: "Example".into(),
            title: "Снимки с прогулки".into(),
            picture: media(MediaKind::Photo),
            large: true,
            instant: more.is_empty(),
            more,
            ..Default::default()
        };
        let mut unsaved = media(MediaKind::Video);
        if let Some(clip) = unsaved.as_mut().and_then(|media| media.clip.as_mut()) {
            clip.file = 9232;
        }
        let link = |url: &str, more| Message { text: url.into(), page: Some(page(url, more)), ..Message::default() };
        let messages = [
            // Its file comes only when it is asked for.
            Message { card: Some(Card { file: 9231, size: 21959, kind }), ..Message::default() },
            Message { media: media(MediaKind::Photo), text: long, ..Message::default() },
            Message { media: media(MediaKind::Video), text: chapters.into(), entities: times.collect(), ..Message::default() },
            Message { media: covered.clone(), vanishes: true, ..Message::default() },
            Message { media: covered, vanishes: true, ..Message::default() },
            Message { media: secret, vanishes: true, ..Message::default() },
            Message { card: voice(false), vanishes: true, ..Message::default() },
            Message { media: media(MediaKind::Circle), vanishes: true, ..Message::default() },
            Message { card: voice(true), vanishes: true, out: true, ..Message::default() },
            Message { card: voice(true), ..Message::default() },
            Message { card: voice(true), out: true, ..Message::default() },
            Message { media: media(MediaKind::Circle), ..Message::default() },
            Message { media: media(MediaKind::Circle), out: true, ..Message::default() },
            link("https://example.com/album", vec![still]),
            link("https://example.com/story", Vec::new()),
            Message { media: unsaved, kept: true, ..Message::default() },
        ];
        chat.messages = messages
            .into_iter()
            .zip(1..)
            .map(|(message, id)| Message {
                id,
                sender_id: if message.out { self.me } else { CHAT },
                sender: if message.out { "Вы".into() } else { chat.title.clone() },
                date: model::now() - 7200 + id * 60,
                ..message
            })
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }

    /// Where a hidden text is told of in one line, and emoji that are hidden:
    /// `--demo=9203` opens it.
    fn add_demo_hidden(&mut self) {
        use crate::messages::rich::{Entity, Kind};
        const CHAT: i64 = 9203;
        let mut chat = model::Chat::new(CHAT, ChatKind::Private, "Под спойлером");
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.status = "был(а) недавно".into();
        chat.place(model::ALL, 1, false);
        let said = |id: i64, text: &str, hidden: &[&str]| {
            let part = |part: &&str| text.find(*part).map(|at| at..at + part.len());
            let mut entities: Vec<Entity> =
                hidden.iter().filter_map(part).map(|range| Entity { range, kind: Kind::Spoiler }).collect();
            if let Some(at) = text.find("🚀") {
                entities.push(Entity { range: at..at + "🚀".len(), kind: Kind::Custom(model::DEMO_EMOJI) });
            }
            Message { id, text: text.into(), entities, date: model::now() - 7200 + id * 60, ..Message::default() }
        };
        let mut first = said(1, "Код от двери 4815 🚀", &["4815"]);
        (first.pinned, first.sender) = (true, chat.title.clone());
        let photo = Media { veiled: true, ..model::demo_media(MediaKind::Photo) };
        let second = Message { media: Some(photo), ..said(2, "На фото подарок Лене", &["подарок"]) };
        let (mut whole, mut part, mut own) =
            (said(3, "Запомню", &[]), said(4, "А это я уже знаю", &[]), said(6, "🙈🔥", &["🙈🔥"]));
        whole.reply = Some(first.as_reply());
        let (text, custom) = model::covered("двери 4815", &[Entity { range: 11..15, kind: Kind::Spoiler }]);
        part.reply = Some(model::Reply { text, custom, quote: Some(7), ..first.as_reply() });
        (whole.out, part.out, own.out) = (true, true, true);
        let messages = [first, second, whole, part, said(5, "🙈🔥", &["🙈🔥"]), own, said(7, "🙈🔥", &[])];
        chat.messages = messages
            .into_iter()
            .map(|message| Message {
                sender_id: if message.out { self.me } else { CHAT },
                sender: if message.out { "Вы".into() } else { chat.title.clone() },
                ..message
            })
            .collect();
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }

    /// What a message with a file looks like without an account
    pub fn make_up_media(
        &mut self,
        photo: Attachment,
        as_files: bool,
        veil: bool,
    ) -> (Option<Media>, Option<Card>) {
        let mut store = |path: PathBuf| {
            let file = 1000 + self.files.len() as i32;
            Rc::make_mut(&mut self.files).insert(file, path);
            file
        };
        if as_files || photo.plain {
            let kind = match photo.spoken.clone() {
                Some((seconds, shape)) => CardKind::Voice { seconds, shape, heard: true },
                None => {
                    let small = Media { file: photo.shown().cloned().map_or(0, &mut store), width: photo.width as f32, height: photo.height as f32, ..model::demo_media(MediaKind::Photo) };
                    CardKind::Document { name: photo.name(), thumb: (!photo.plain).then(|| Box::new(small)) }
                }
            };
            let card = Card { file: store(photo.original.clone()), size: photo.size, kind };
            return (None, Some(card));
        }
        let (kind, label) = match photo.film {
            Some(_) if photo.gif() => (MediaKind::Gif, "GIF"),
            Some(_) => (MediaKind::Video, "Видео"),
            None => (MediaKind::Photo, "Фотография"),
        };
        let file = photo.shown().cloned().map_or(0, &mut store);
        let clip = photo.film.as_ref().map(|film| Clip {
            file: store(photo.path.clone()),
            seconds: film.seconds as i32,
        });
        let media = Media {
            kind,
            label: label.into(),
            file,
            full: file,
            thumb: file,
            motion: None,
            clip,
            width: photo.width as f32,
            height: photo.height as f32,
            preview: None,
            veiled: veil,
        };
        (Some(media), None)
    }

    /// Puts another photo, video or file in a message that has been sent.
    #[allow(clippy::too_many_arguments)]
    pub fn swap_media(
        &mut self,
        chat: i64,
        message: Message,
        photo: Attachment,
        as_files: bool,
        veil: bool,
        caption: Written,
        cx: &mut Context<Self>,
    ) {
        let id = message.id;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let (media, card) = self.make_up_media(photo, as_files, veil);
            if let Some(chat) = self.chat_mut(chat) {
                if let Some(message) = chat.messages.iter_mut().find(|m| m.id == id) {
                    (message.media, message.card) = (media, card);
                    (message.text, message.entities) = (caption.text, caption.entities);
                    message.edited = model::now();
                }
                chat.last = chat.messages.last().cloned();
            }
            return self.rebuild();
        };
        self.notify_user("Загружаем новый файл...".into(), cx);
        cx.spawn(async move |this, cx| {
            let mut text = caption.write();
            crate::telegram::written::markdown(&mut text, client).await;
            let as_file = as_files || photo.plain;
            let content = crate::telegram::td::attachment_content(photo, as_file, Some(text), veil);
            let done = tdlib_rs::functions::edit_message_media(chat, id, content, client).await;
            if let Err(error) = done {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let text = format!("Не удалось заменить: {}", error.message);
                let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
            }
        })
        .detach();
    }

    /// Without an account messages only appear in the window.
    pub fn add_demo_message(
        &mut self,
        id: i64,
        text: impl Into<Written>,
        media: Option<Media>,
        card: Option<Card>,
        reply_to: Option<Message>,
    ) {
        let text = text.into();
        let away = |replied| if let Replied::Away(away) = replied { Some(away.1) } else { None };
        let reply_to = reply_to.or_else(|| self.replied(id, None).and_then(away));
        let reply = reply_to.map(|message| self.quote_in_demo(&message));
        let thread = self.thread.as_ref().filter(|t| t.chat == id).map_or(0, |t| t.root);
        let offer = self.suggest_demo_offer(id);
        let Some(chat) = self.chat_mut(id) else { return };
        let message = Message {
            id: chat.messages.last().map_or(1, |m| m.id + 1),
            out: true,
            sender_id: 1,
            sender: "Вы".into(),
            text: text.text,
            entities: text.entities,
            date: model::now(),
            reply,
            media,
            card,
            thread,
            effect: self.how.effect,
            offer,
            ..Message::default()
        };
        if let Some(at) = self.how.at {
            let waiting = self.later.entry(id).or_default();
            let number = waiting.iter().map(|m| m.id).max().unwrap_or(0) + 1;
            waiting.push(Message { id: number, date: at, ..message });
            waiting.sort_by_key(|message| message.date);
            return;
        }
        let Some(chat) = self.chat_mut(id) else { return };
        chat.last = Some(message.clone());
        chat.messages.push(message);
        self.rebuild();
    }
}
