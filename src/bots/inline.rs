//! Bots that answer while a message is being written: `@bot question`.

use crate::{
    bots::webapp::{From, Launch},
    kit::{emoji, icons::icon, lang::t, scroll, theme::c},
    media::{playback::Action, viewer::Shot},
    telegram::model::{Card, CardKind, ChatKind, Media, MediaKind, Message, StickerItem, duration, file_size, transferred},
    telegram::td,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, ScrollHandle, Stateful, Window, div, img,
    prelude::*, px,
};
use std::{cell::RefCell, collections::HashMap, time::Duration};
use tdlib_rs::{
    enums::{
        self, InlineQueryResult as Answer, InlineQueryResults, InlineQueryResultsButtonType,
        InputMessageReplyTo, UserType,
    },
    functions,
    types::{self, TargetChatTypes},
};

/// Typing pauses this long before a bot is asked.
const PAUSE: Duration = Duration::from_millis(400);
const ROW: f32 = 56.;
const TILE: f32 = 96.; // inlineMediaHeight
/// How many moving pictures are loaded at once
const FILMS: usize = 12;

#[derive(Default)]
pub struct Inline {
    /// The name and the question that the list belongs to
    asked: Option<(String, String)>,
    /// What is known about names: the bot and what it wants to be asked
    bots: HashMap<String, Option<(i64, String)>>,
    /// Telegram's number of the answer
    id: i64,
    found: Vec<Found>,
    /// Where more answers begin
    next: String,
    /// The button over the answers: it starts the bot or opens an app of it.
    start: Option<(String, InlineQueryResultsButtonType)>,
    waiting: bool,
    failed: bool,
    /// Closed by hand until the question changes
    shut: bool,
    scroll: ScrollHandle,
    /// Changes with every question
    number: u64,
    /// Bots that were used, the latest first
    pub recent: Option<Vec<i64>>,
}

thread_local! {
    /// A question for a bot on its way into the field of a chat, by the
    /// account and the chat: that one may open in another window.
    static CARRY: RefCell<Option<(u32, i64, String)>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct Found {
    id: String,
    title: String,
    about: String,
    /// File of a small picture, or zero
    face: i32,
    /// Shown as a picture alone
    tile: Option<Media>,
    /// What can be played or looked at before it is sent, as a message that
    /// is in no chat. Its number is negative.
    play: Option<Message>,
}

/// The bot and the question in what is being written
pub fn asked(text: &str) -> Option<(&str, &str)> {
    let (name, question) = text.strip_prefix('@')?.split_once([' ', '\n'])?;
    let right = (3..=32).contains(&name.len())
        && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    right.then(|| (name, question.trim()))
}

fn read(answer: &Answer) -> Found {
    let small = |thumbnail: &Option<types::Thumbnail>| {
        thumbnail.as_ref().and_then(td::still_file).map_or(0, |file| file.id)
    };
    let row = |id: &str, title: &str, about: &str, face: i32| Found {
        id: id.into(),
        title: title.into(),
        about: about.replace('\n', " "),
        face,
        tile: None,
        play: None,
    };
    let or = |text: &str, other: &str| if text.is_empty() { other.into() } else { text.to_string() };
    match answer {
        Answer::Article(m) => row(&m.id, &or(&m.title, &m.url), &m.description, small(&m.thumbnail)),
        Answer::Contact(m) => {
            let name = format!("{} {}", m.contact.first_name, m.contact.last_name);
            row(&m.id, name.trim(), &m.contact.phone_number, small(&m.thumbnail))
        }
        Answer::Location(m) => row(&m.id, &or(&m.title, t("lng_info_location_label")), "", small(&m.thumbnail)),
        Answer::Venue(m) => row(&m.id, &m.venue.title, &m.venue.address, small(&m.thumbnail)),
        Answer::Game(m) => {
            let face = td::photo_media(&m.game.photo.sizes, &None).map_or(0, |(media, _)| media.thumb);
            row(&m.id, &m.game.title, &m.game.description, face)
        }
        Answer::Audio(m) => {
            let audio = &m.audio;
            let title = or(&audio.title, &audio.file_name);
            let play = Some(sound(&title, td::song(audio).0));
            Found { play, ..row(&m.id, &title, &audio.performer, small(&audio.album_cover_thumbnail)) }
        }
        Answer::Document(m) => {
            let title = or(&m.title, &m.document.file_name);
            let file = &m.document.document;
            let kind = CardKind::Document { name: m.document.file_name.clone(), thumb: None };
            let play = Some(sound(&title, Card { file: file.id, size: file.size.max(file.expected_size), kind }));
            Found { play, ..row(&m.id, &title, &m.description, small(&m.document.thumbnail)) }
        }
        Answer::Video(m) => {
            let title = or(&m.title, t("lng_media_video"));
            let media = td::video_media(&m.video).0;
            let file = media.clip.map_or(0, |clip| clip.file);
            let play = Message { id: -i64::from(file), sender: title.clone(), media: Some(media), ..Message::default() };
            Found { play: Some(play), ..row(&m.id, &title, &m.description, small(&m.video.thumbnail)) }
        }
        Answer::VoiceNote(m) => {
            let (note, title) = (&m.voice_note, or(&m.title, t("lng_media_audio")));
            // What is only heard here says nothing about what was sent.
            let kind = CardKind::Voice { seconds: note.duration, shape: Vec::new(), heard: true };
            let play = Some(sound(&title, Card { file: note.voice.id, size: note.voice.size, kind }));
            Found { play, ..row(&m.id, &title, "", 0) }
        }
        Answer::Animation(m) => {
            Found { tile: Some(td::gif_media(&m.animation)), ..row(&m.id, &m.title, "", 0) }
        }
        Answer::Photo(m) => {
            let media = td::photo_media(&m.photo.sizes, &m.photo.minithumbnail).map(|(media, _)| {
                // The small version is enough here.
                Media { file: media.thumb, ..media }
            });
            Found { tile: media, ..row(&m.id, &or(&m.title, t("lng_attach_photo")), &m.description, 0) }
        }
        Answer::Sticker(m) => {
            let item: Option<StickerItem> =
                td::sticker_items(std::slice::from_ref(&m.sticker)).into_iter().next();
            Found { tile: item.map(|item| item.media()), ..row(&m.id, t("lng_in_dlg_sticker"), "", 0) }
        }
    }
}

/// A file of an answer as a message in no chat
fn sound(title: &str, card: Card) -> Message {
    Message { id: -i64::from(card.file), sender: title.into(), card: Some(card), ..Message::default() }
}

/// The number of a result and what it looks like in short, for a message that
/// a bot has made ready
pub(super) fn brief(answer: &Answer) -> (String, String) {
    let found = read(answer);
    let url = if let Answer::Article(article) = answer { article.url.as_str() } else { "" };
    let lines = [found.title.as_str(), found.about.as_str(), url].into_iter().filter(|line| !line.is_empty());
    (found.id.clone(), lines.collect::<Vec<_>>().join("\n"))
}

/// The bot behind a name, if it answers questions
async fn look_up(name: &str, client: i32) -> Option<(i64, String)> {
    let enums::Chat::Chat(chat) =
        functions::search_public_chat(name.to_string(), client).await.ok()?;
    let enums::ChatType::Private(person) = chat.r#type else { return None };
    let enums::User::User(user) = functions::get_user(person.user_id, client).await.ok()?;
    match user.r#type {
        UserType::Bot(bot) if bot.is_inline => Some((user.id, bot.inline_query_placeholder)),
        _ => None,
    }
}

impl Rustgram {
    /// Looks at what is being written.
    pub fn update_inline(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        let chat = self.selected.and_then(|id| self.chat(id));
        let open = chat.is_some_and(|chat| chat.secret.is_none())
            && self.editing.is_none()
            && self.can_write();
        let Some((name, question)) = asked(&text).filter(|_| open) else {
            return self.close_inline();
        };
        let new = (name.to_lowercase(), question.to_string());
        if self.inline.asked.as_ref() == Some(&new) {
            return;
        }
        if self.inline.asked.as_ref().is_none_or(|(name, _)| *name != new.0) {
            self.close_inline();
        }
        self.inline.asked = Some(new.clone());
        self.inline.shut = false;
        if self.inline.bots.get(&new.0) == Some(&None) {
            return;
        }
        self.inline.number += 1;
        let number = self.inline.number;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            return self.make_up_answers(&new.0, &new.1);
        };
        self.inline.waiting = self.inline.bots.contains_key(&new.0);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let current = |this: &Self| this.inline.number == number;
            let Ok(Some(known)) = this.update(cx, |this, _| {
                current(this).then(|| this.inline.bots.get(&new.0).cloned())
            }) else {
                return;
            };
            let known = match known {
                Some(known) => known,
                None => {
                    let found = look_up(&new.0, client).await;
                    let _ = this.update(cx, |this, cx| {
                        this.inline.bots.insert(new.0.clone(), found.clone());
                        this.inline.waiting = found.is_some() && current(this);
                        cx.notify();
                    });
                    found
                }
            };
            if known.is_some() {
                let _ = this.update(cx, |this, cx| {
                    if current(this) {
                        this.ask_inline(String::new(), cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Asks the bot, from the beginning or for what follows.
    fn ask_inline(&mut self, offset: String, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let (Some(chat), Some((name, question))) = (self.selected, self.inline.asked.clone()) else {
            return;
        };
        let Some(Some((bot, _))) = self.inline.bots.get(&name).cloned() else { return };
        let number = self.inline.number;
        self.inline.waiting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let first = offset.is_empty();
            let answer =
                functions::get_inline_query_results(bot, chat, None, question, offset, client).await;
            let _ = this.update(cx, |this, cx| {
                if this.inline.number != number || this.selected != Some(chat) {
                    return;
                }
                this.inline.waiting = false;
                this.inline.failed = answer.is_err();
                match answer {
                    Ok(InlineQueryResults::InlineQueryResults(answer)) => {
                        let found: Vec<Found> = answer.results.iter().map(read).collect();
                        let start = answer.button.map(|button| (button.text, button.r#type));
                        let stills: Vec<i32> = found
                            .iter()
                            .flat_map(|one| [one.face, one.tile.as_ref().map_or(0, |t| t.file)])
                            .collect();
                        let films: Vec<i32> = found
                            .iter()
                            .filter_map(|one| one.tile.as_ref()?.motion)
                            .take(FILMS)
                            .collect();
                        this.want_files(&stills, cx);
                        this.want_files(&films, cx);
                        if first {
                            this.inline.found.clear();
                            this.inline.scroll = ScrollHandle::new();
                            this.inline.start = start;
                        }
                        this.inline.id = answer.inline_query_id;
                        this.inline.found.extend(found);
                        this.inline.next = answer.next_offset;
                    }
                    Err(error) => {
                        eprintln!("inline: {} {}", error.code, error.message);
                        if first {
                            this.inline.found.clear();
                        }
                        this.inline.next.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Answers for the made-up chats
    fn make_up_answers(&mut self, name: &str, question: &str) {
        let known = matches!(name, "gif" | "wiki" | "music");
        let bot = known.then(|| (120, t("own_searching").to_string()));
        self.inline.bots.insert(name.into(), bot);
        let row = |id: usize, title: String, about: &str| Found {
            id: id.to_string(),
            title,
            about: about.into(),
            face: 0,
            tile: None,
            play: None,
        };
        self.inline.found = match name {
            "gif" => (0..7)
                .map(|i| {
                    let kind = if i % 3 == 1 { MediaKind::Photo } else { MediaKind::Gif };
                    let tile = Some(crate::telegram::model::demo_media(kind));
                    Found { tile, ..row(i, "GIF".into(), "") }
                })
                .collect(),
            "wiki" if question == "нет" => Vec::new(),
            "wiki" => [t("own_article"), t("own_history"), t("own_in_culture")]
                .iter()
                .enumerate()
                .map(|(i, what)| {
                    let title = if question.is_empty() { t("own_main_page") } else { question };
                    row(i, format!("{title}: {what}"), t("own_a_short_description_of"))
                })
                .collect(),
            // Everything that can be played or looked at from the list
            "music" => {
                let made = |id: usize, title: &str, about: &str, play: Message| {
                    Found { play: Some(play), ..row(id, title.into(), about) }
                };
                let card = |file, kind| Card { file, size: 3_400_000, kind };
                let song = CardKind::Song { name: "Дорога домой".into(), seconds: 187, cover: None };
                let note = CardKind::Voice { seconds: 12, shape: Vec::new(), heard: true };
                let paper = CardKind::Document { name: "Ноты.pdf".into(), thumb: None };
                let film = crate::telegram::model::demo_media(MediaKind::Video);
                let film = Message { id: -73, sender: "Клип".into(), media: Some(film), ..Message::default() };
                vec![
                    made(1, "Дорога домой", "Северный ветер", sound("Дорога домой", card(70, song))),
                    made(2, t("own_voice_recording"), "", sound(t("own_voice_recording"), card(71, note))),
                    made(3, "Ноты.pdf", "Для фортепиано", sound("Ноты.pdf", card(72, paper))),
                    made(4, "Клип", "Снят этой зимой", film),
                ]
            }
            _ => Vec::new(),
        };
        self.inline.start = match name {
            "wiki" => {
                let start = types::InlineQueryResultsButtonTypeStartBot { parameter: "settings".into() };
                Some((t("own_set_up_the_bot").into(), InlineQueryResultsButtonType::StartBot(start)))
            }
            "music" => {
                let app = types::InlineQueryResultsButtonTypeWebApp { url: super::webapp::DEMO.into() };
                Some(("Открыть плеер".into(), InlineQueryResultsButtonType::WebApp(app)))
            }
            _ => None,
        };
    }

    pub fn close_inline(&mut self) {
        // An answer that is on its way is not wanted any more.
        self.inline.number += 1;
        self.inline.asked = None;
        self.inline.found.clear();
        self.inline.next.clear();
        self.inline.start = None;
        (self.inline.waiting, self.inline.failed) = (false, false);
    }

    /// Whether a bot is being asked
    fn asks_bot(&self) -> bool {
        let name = self.inline.asked.as_ref().map(|(name, _)| name);
        !self.inline.shut
            && name.is_some_and(|name| matches!(self.inline.bots.get(name), Some(Some(_))))
    }

    /// Returns whether there was something to close. What is written stays.
    pub fn take_inline(&mut self) -> bool {
        let open = self.asks_bot();
        self.inline.shut |= open;
        open
    }

    /// Bots that were asked lately, for the names after `@`
    pub fn load_inline_bots(&mut self, cx: &mut Context<Self>) {
        if self.inline.recent.is_some() {
            return;
        }
        self.inline.recent = Some(Vec::new());
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Users::Users(found)) = functions::get_recent_inline_bots(client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.inline.recent = Some(found.user_ids);
                this.update_hints(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn send_answer(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.inline.found.get(at).filter(|_| self.can_write()).cloned() else { return };
        let (id, name) = (self.inline.id, self.inline.asked.as_ref().map(|(name, _)| name.clone()).unwrap_or_default());
        window.focus(&self.composer.focus_handle(cx), cx);
        let again = (found.clone(), name.clone());
        if !self.topic_first(cx, move |this, cx| this.post_answer(again.0, id, again.1, cx)) {
            self.post_answer(found, id, name, cx);
        }
    }

    fn post_answer(&mut self, found: Found, id: i64, name: String, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.filter(|_| self.can_write()) else { return };
        let again = (found.clone(), name.clone());
        let again = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if this.selected == Some(chat) {
                this.post_answer(again.0.clone(), id, again.1.clone(), cx);
            }
        };
        if !self.star_may_send(&[chat], 1, cx, again) {
            return;
        }
        let (result, title, tile) = (found.id, found.title, found.tile);
        let bot = self.inline.bots.get(&name).cloned().flatten().map_or(0, |(bot, _)| bot);
        let topic = self.topic(chat);
        let options = self.how_for(chat).options();
        let reply = self.reply_to.take();
        let (answered, quoted) = (reply.as_ref().map(|message| message.id), self.quoted.clone());
        self.close_inline();
        self.composer.update(cx, |field, cx| field.take(cx));
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let text = if tile.is_some() { String::new() } else { title };
            self.add_demo_message(chat, text, tile, None, reply);
            if let Some(message) = self.chat_mut(chat).and_then(|chat| chat.messages.last_mut()) {
                message.via = name;
            }
            self.rebuild();
            return;
        };
        if let Some(recent) = &mut self.inline.recent {
            recent.retain(|other| *other != bot);
            recent.insert(0, bot);
        }
        let reply = reply.map(|message| {
            InputMessageReplyTo::Message(types::InputMessageReplyToMessage {
                message_id: message.id,
                quote: self.take_quote(message.id),
                checklist_task_id: 0,
            })
        });
        let root = crate::telegram::requests::thread_of(&topic);
        cx.spawn(async move |this, cx| {
            let sent = functions::send_inline_query_result_message(
                chat, topic, reply, options, id, result, false, client,
            );
            if let Err(error) = sent.await {
                let _ = this.update(cx, |this, cx| {
                    this.answer_back(chat, root, answered, quoted, cx);
                    this.tell_not_sent(chat, &error, cx)
                });
            }
        })
        .detach();
    }

    /// A button of a bot that begins a question, here or in another chat
    pub fn switch_inline(
        &mut self,
        bot: i64,
        question: String,
        here: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.selected.filter(|_| here && self.can_write()) {
            Some(chat) => self.ask_bot_in(chat, bot, question, window, cx),
            None => {
                let every = TargetChatTypes {
                    allow_user_chats: true,
                    allow_bot_chats: true,
                    allow_group_chats: true,
                    allow_channel_chats: true,
                };
                self.ask_switch(bot, question, every, window, cx)
            }
        }
    }

    /// Opens a chat with the question to the bot in its field.
    pub(super) fn ask_bot_in(
        &mut self,
        chat: i64,
        bot: i64,
        question: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.people.get(&bot).map(|person| person.username.clone()).unwrap_or_default();
        if name.is_empty() {
            return self.notify_user(t("own_bot_without_name").into(), cx);
        }
        let text = format!("@{name} {question}");
        CARRY.set(Some((self.number, chat, text)));
        if self.selected != Some(chat) {
            self.section_forward();
            return self.open(chat, window, cx);
        }
        self.put_carried(cx);
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    /// The question for a bot has come into its chat.
    pub fn put_carried(&mut self, cx: &mut Context<Self>) {
        let here = |(number, chat, _): &mut (u32, i64, String)| (*number, Some(*chat)) == (self.number, self.selected);
        if let Some((.., text)) = CARRY.with_borrow_mut(|carried| carried.take_if(here)) {
            self.composer.update(cx, |field, cx| field.set(&text, cx));
        }
    }

    /// What an answer of the list plays, for the player and the viewer
    pub fn answer_message(&self, message: i64) -> Option<&Message> {
        self.inline.found.iter().filter_map(|found| found.play.as_ref()).find(|play| play.id == message)
    }

    /// The round button or the picture of an answer: plays or shows it, and
    /// sends nothing.
    fn play_answer(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(play) = self.inline.found.get(at).and_then(|found| found.play.clone()) else { return };
        if let Some(media) = play.media {
            let shot = Shot {
                chat,
                message: play.id,
                title: play.sender,
                date: 0,
                caption: String::new(),
                media,
                vanishes: false,
            };
            return self.view(vec![shot], play.id, window, cx);
        }
        let Some(card) = play.card else { return };
        let action = match card.kind {
            CardKind::Document { .. } if self.files.contains_key(&card.file) => Action::Reveal,
            CardKind::Document { .. } => Action::Load,
            _ => Action::Play,
        };
        self.press(chat, play.id, card.file, action, cx);
    }

    /// The round button of a sound or a file: File::paint of
    /// inline_bot_layout_internal.cpp
    fn answer_button(&self, at: usize, play: &Message, card: &Card, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let playing = self.playing.borrow();
        let sounds = !matches!(card.kind, CardKind::Document { .. });
        let runs = playing.as_ref().is_some_and(|player| {
            player.plays(self.selected.unwrap_or_default(), play.id) && !player.state.paused
        });
        let name = match () {
            _ if self.answer_comes(card).is_some() => "history_file_cancel",
            _ if runs => "history_file_pause",
            _ if sounds => "history_file_play",
            _ if self.files.contains_key(&card.file) => "history_file_document",
            _ => "history_file_download",
        };
        div()
            .id(("inline-play", at))
            .relative()
            .size(px(44.)) // inlineFileSize
            .rounded(px(22.))
            .bg(c("msgFileInBg"))
            .hover(|s| s.bg(c("msgFileInBgOver")))
            .flex()
            .items_center()
            .justify_center()
            .children(self.answer_comes(card).map(|(done, all)| {
                let share = done as f32 / all.max(1) as f32;
                let radial = crate::kit::radial::radial(("inline-radial", at), share, c("historyFileInRadialFg"));
                radial.absolute().inset(px(1.5))
            }))
            .child(icon(name, c("historyFileInIconFg"), scale))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.play_answer(at, window, cx)
            }))
    }

    fn answer_comes(&self, card: &Card) -> Option<(i64, i64)> {
        self.progress.get(&card.file).copied()
    }

    /// What is under the name of a sound or a file: updateStatusText
    fn answer_status(&self, found: &Found, play: &Message, card: &Card) -> String {
        if let Some((done, all)) = self.answer_comes(card) {
            return transferred(done, all);
        }
        let playing = self.playing.borrow();
        let player = playing.as_ref().filter(|player| player.plays(self.selected.unwrap_or_default(), play.id));
        let seconds = match card.kind {
            CardKind::Song { seconds, .. } | CardKind::Voice { seconds, .. } => Some(seconds),
            _ => None,
        };
        match (player, seconds) {
            (Some(player), Some(seconds)) => {
                let whole = if seconds > 0 { seconds } else { player.state.duration as i32 };
                format!("{} / {}", duration(player.state.position as i32), duration(whole))
            }
            _ if !found.about.is_empty() => found.about.clone(),
            (_, Some(seconds)) => format!("{}, {}", duration(seconds), file_size(card.size)),
            _ => file_size(card.size),
        }
    }

    /// The list above the field
    pub fn render_inline(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.asks_bot() || !self.hints_closed() {
            return None;
        }
        let inline = &self.inline;
        let (_, question) = inline.asked.as_ref()?;
        let tiles = !inline.found.is_empty() && inline.found.iter().all(|one| one.tile.is_some());
        let nothing = match () {
            _ if !inline.found.is_empty() || inline.start.is_some() => None,
            _ if inline.waiting => Some(t("own_the_bot_is_searching")),
            _ if inline.failed => Some(t("own_the_bot_did_not")),
            // Closed by hand, or the bot waits for a question
            _ if question.is_empty() || inline.id == 0 => return None,
            _ => Some(t("own_nothing_found")),
        };
        let cells: Vec<Stateful<Div>> = (0..inline.found.len())
            .map(|at| {
                let el = if tiles { self.answer_tile(at, scale) } else { self.answer_row(at, scale, cx) };
                el.on_click(cx.listener(move |this, _, window, cx| this.send_answer(at, window, cx)))
            })
            .collect();
        let button = |id: &'static str, text: String| {
            div()
                .id(id)
                .flex_none()
                .w_full()
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|s| s.bg(c("windowBgOver")))
                .child(emoji::text(&text))
        };
        let start = inline.start.clone().map(|(text, what)| {
            button("inline-start", text).on_click(cx.listener(move |this, _, window, cx| {
                let Some((name, _)) = this.inline.asked.clone() else { return };
                match &what {
                    InlineQueryResultsButtonType::StartBot(start) => {
                        this.open_public(name, Some(start.parameter.clone()), window, cx)
                    }
                    // Source::InlineSwitch
                    InlineQueryResultsButtonType::WebApp(app) => {
                        let Some(Some((bot, _))) = this.inline.bots.get(&name) else { return };
                        let from = From::Switch { url: app.url.clone() };
                        let launch = Launch { chat: this.selected.unwrap_or(*bot), bot: *bot, from };
                        this.launch(launch, window, cx);
                    }
                }
            }))
        });
        let more = (!inline.next.is_empty() && !inline.waiting).then(|| {
            button("inline-more", t("lng_view_button_full_article").into()).on_click(cx.listener(|this, _, _, cx| {
                let next = this.inline.next.clone();
                this.ask_inline(next, cx);
            }))
        });
        let list = div()
            .id("inline")
            .max_h(px(330.))
            .overflow_y_scroll()
            .track_scroll(&inline.scroll)
            .children(start)
            .children(nothing.map(|text| {
                div().p(px(14.)).text_color(c("windowSubTextFg")).child(text)
            }))
            .child(
                div()
                    .flex()
                    .when(tiles, |el| el.flex_wrap().gap(px(3.)).p(px(4.)))
                    .when(!tiles, |el| el.flex_col())
                    .children(cells),
            )
            .children(more);
        let frame = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .bg(c("windowBg"))
            .text_color(c("windowFg"))
            .border_t_1()
            .border_color(c("shadowFg"));
        Some(frame.child(list).child(scroll::bar(&inline.scroll).solid().edges()).into_any_element())
    }

    fn answer_tile(&self, at: usize, scale: f32) -> Stateful<Div> {
        let place = div().id(("inline-tile", at)).flex_none().h(px(TILE)).cursor_pointer();
        let Some(media) = &self.inline.found[at].tile else { return place };
        let width = TILE * (media.width / media.height.max(1.)).clamp(0.5, 2.5);
        let size = (width * scale, width / media.width.max(1.) * media.height * scale);
        let frame = media
            .motion
            .and_then(|file| self.motions.show(file, self.files.get(&file)?, size))
            .map(img)
            .or_else(|| self.files.get(&media.file).map(|path| img(path.clone())))
            .or_else(|| media.preview.clone().map(img));
        let fit = match media.kind {
            MediaKind::Sticker => gpui::ObjectFit::Contain,
            _ => gpui::ObjectFit::Cover,
        };
        place
            .w(px(width))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(c("windowBgOver"))
            .hover(|s| s.opacity(0.85))
            .children(frame.map(|el| el.size_full().rounded(px(4.)).object_fit(fit)))
    }

    fn answer_row(&self, at: usize, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let found = &self.inline.found[at];
        let play = found.play.as_ref();
        let about = match play.and_then(|play| Some((play, play.card.as_ref()?))) {
            Some((play, card)) => self.answer_status(found, play, card),
            None => found.about.clone(),
        };
        let face = found.tile.as_ref().map_or(found.face, |tile| tile.file);
        let face = match self.files.get(&face) {
            Some(path) => {
                let picture = img(path.clone()).size_full().rounded(px(4.));
                div().size(px(40.)).child(picture.object_fit(gpui::ObjectFit::Cover))
            }
            None => avatar(at as i64, &found.title, None, 40.),
        };
        let face = match play {
            Some(play @ Message { card: Some(card), .. }) => self.answer_button(at, play, card, scale, cx),
            // Video::paint: a click on the picture shows the film.
            Some(Message { media: Some(media), .. }) => {
                let length = media.clip.map_or(0, |clip| clip.seconds);
                let plate = div()
                    .absolute()
                    .bottom(px(1.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(4.))
                            .rounded(px(6.))
                            .bg(c("msgDateImgBg"))
                            .text_color(c("msgDateImgFg"))
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .child(duration(length)),
                    );
                div()
                    .id(("inline-play", at))
                    .relative()
                    .child(face)
                    .child(plate)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.play_answer(at, window, cx)
                    }))
            }
            _ => div().id(("inline-face", at)).child(face),
        };
        div()
            .id(("inline-row", at))
            .flex_none()
            .h(px(ROW))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(face.flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(emoji::text(&found.title)),
                    )
                    .when(!about.is_empty(), |el| {
                        el.child(
                            div()
                                .truncate()
                                .text_color(c("windowSubTextFg"))
                                .child(emoji::text(&about)),
                        )
                    }),
            )
    }

    /// Whether suggestions for names may show bots in this chat
    pub fn inline_names(&self, kind: ChatKind, start: usize) -> Vec<i64> {
        let recent = self.inline.recent.iter().flatten().copied();
        if start == 0 && kind != ChatKind::Channel { recent.collect() } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::asked;

    #[test]
    fn a_question_follows_the_name_of_a_bot() {
        assert_eq!(asked("@gif "), Some(("gif", "")));
        assert_eq!(asked("@wiki рыжий кот "), Some(("wiki", "рыжий кот")));
        assert_eq!(asked("@gif"), None);
        assert_eq!(asked("привет @gif кот"), None);
        assert_eq!(asked("@ab кот"), None);
        assert_eq!(asked("@кот привет"), None);
        assert_eq!(asked("@anna, привет"), None);
    }
}