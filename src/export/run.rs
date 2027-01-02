//! The work of an export: export_controller.cpp and data/export_api_wrap.cpp.
//! It only reads from Telegram, and writes nowhere but in the folder that the
//! user has chosen. TDLib has no takeout session, see `mod.rs`.

use super::{
    Take, What, json, names,
    page::{self, About, Entry, Had, Line, Sort, Why, number},
    paper::{self, Me, Paper, Sheet},
};
use crate::{
    kit::lang::{say, t, tf},
    telegram::{
        model::{self, Card, CardKind, MediaKind, Message},
        td::{self, CHANNELS},
    },
    ui::Rustgram,
};
use gpui::{AsyncApp, WeakEntity};
use serde_json::{Map, Value, json};
use std::{
    cell::Cell,
    future::{Future, poll_fn},
    io,
    path::{Path, PathBuf},
    pin::pin,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    task::Poll,
    time::{Duration, Instant},
};
use tdlib_rs::{enums, functions, types};

/// How often the buttons and the progress are looked at
const TICK: Duration = Duration::from_millis(200);
/// kMigratedMessagesIdShift: what was written before a group became larger
const SHIFT: i64 = 1_000_000_000;

/// What TDLib says when nobody counts who is written to most
const NO_TOP: &str = "Top chat computation is disabled";

/// Why the work is over before its end
#[derive(Debug)]
pub enum Fail {
    /// The user has pressed the button, or the account is gone.
    Stopped,
    /// The chat does not let anything be copied.
    Protected,
    Disk(io::Error),
    Telegram(types::Error),
}

impl From<io::Error> for Fail {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

impl Fail {
    /// Whether it is about one chat and not about everything
    fn is_local(&self) -> bool {
        match self {
            Self::Protected => true,
            // 401 is the end of the session, and 500 that of TDLib.
            Self::Telegram(error) => matches!(error.code, 400 | 403 | 404 | 406),
            Self::Stopped | Self::Disk(_) => false,
        }
    }
}

/// How long Telegram asks to wait, in seconds
fn told_to_wait(error: &types::Error) -> Option<u64> {
    error.message.strip_prefix("Too Many Requests: retry after ")?.trim().parse().ok()
}

/// What was done
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub files: usize,
    pub bytes: u64,
    /// How many files could not be taken, and which chats not at all
    pub lost: usize,
    pub missed: Vec<String>,
}

impl Done {
    /// How the end is told
    pub fn words(&self) -> &'static str {
        t(if self.gaps(0).is_empty() { "lng_export_finished" } else { "own_export_partly" })
    }

    /// What is not there although the work was done to its end, with at most
    /// `names` of the chats
    pub fn gaps(&self, names: usize) -> Vec<String> {
        let lost = (self.lost > 0).then(|| say("own_export_files_lost", &[("count", &self.lost)]));
        let missed = (!self.missed.is_empty()).then(|| {
            let shown = self.missed.iter().take(names).cloned().collect::<Vec<_>>().join(", ");
            let rest = self.missed.len().saturating_sub(names);
            say("own_export_chats_lost", &[("names", &if rest > 0 { format!("{shown} +{rest}") } else { shown })])
        });
        [lost, missed].into_iter().flatten().collect()
    }
}

/// A line of the progress: its name, what stands at its end, and how far it is
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub label: String,
    pub info: String,
    pub part: f32,
}

/// The file of a message, if it is wanted at all
struct Wanted {
    file: i32,
    folder: &'static str,
    /// What it is called, without its ending if only the disk knows that
    name: String,
    on: bool,
}

/// `photo_12@31-12-2026_23-59-59`: Data::PreparePhotoFileName
fn dated(kind: &str, id: i64, date: i64) -> String {
    let (year, month, day) = model::civil(model::day(date));
    let time = json::date(date)[11..].replace(':', "-");
    format!("{kind}_{}@{day:02}-{month:02}-{year}_{time}", number(id))
}

fn wanted(message: &Message, media: &[bool; 7]) -> Option<Wanted> {
    let [photos, films, voices, circles, stickers, gifs, files] = *media;
    let named = |on, file, folder, kind: &str| {
        Some(Wanted { file, folder, name: dated(kind, message.id, message.date), on })
    };
    let wanted = if let Some(media) = &message.media {
        let clip = media.clip.as_ref().map(|clip| clip.file);
        match media.kind {
            MediaKind::Photo => named(photos, if media.full != 0 { media.full } else { media.file }, "photos", "photo"),
            MediaKind::Video => named(films, clip?, "video_files", "video"),
            MediaKind::Gif => named(gifs, clip?, "animations", "animation"),
            MediaKind::Circle => named(circles, clip?, "round_video_messages", "round_video"),
            MediaKind::Sticker => named(stickers, media.motion.unwrap_or(media.file), "stickers", "sticker"),
        }
    } else {
        let Card { file, kind, .. } = message.card.as_ref()?;
        match kind {
            CardKind::Voice { .. } => named(voices, *file, "voice_messages", "audio"),
            CardKind::Document { name, .. } | CardKind::Song { name, .. } => {
                let name = names::plain(name);
                let name = if name.is_empty() { dated("file", message.id, message.date) } else { name };
                Some(Wanted { file: *file, folder: "files", name, on: files })
            }
            _ => None,
        }
    };
    wanted.filter(|wanted| wanted.file != 0)
}

/// Of a message that the program does not let anybody copy only the time and
/// the author are told, and that it is left out. HistoryItem::forbidsSaving is
/// the same rule; the export of Telegram Desktop asks the whole chat only. The
/// file of a message that deletes itself `timer` seconds after it was opened is
/// not taken, however long that is: ParseMedia.
fn guarded(message: Message, mut more: Map<String, Value>, timer: Option<i32>) -> Entry {
    if message.kept {
        let Message { id, date, sender_id, sender, .. } = message;
        let message = Message { id, date, sender_id, sender, kept: true, ..Message::default() };
        return Entry { message, file: None, more: Map::new() };
    }
    let file = timer.and_then(|_| wanted(&message, &[true; 7])).map(|_| Err(Why::Timer));
    if let Some(timer) = timer {
        more.insert("self_destruct_period_seconds".into(), timer.into());
    }
    Entry { message, file, more }
}

/// The same, before it goes to the disk for a while. What an answer quotes is
/// never written, and it may come from a message that is not for copying.
fn bared(mut message: types::Message) -> types::Message {
    if let Some(enums::MessageReplyTo::Message(reply)) = &mut message.reply_to {
        (reply.quote, reply.content) = (None, None);
    }
    if !td::is_kept(&message) {
        return message;
    }
    types::Message {
        // Any that has nothing in it
        content: enums::MessageContent::MessageExpiredPhoto,
        reply_to: None,
        reply_markup: None,
        forward_info: None,
        import_info: None,
        fact_check: None,
        author_signature: String::new(),
        ..message
    }
}

fn timer(raw: &types::Message) -> Option<i32> {
    raw.self_destruct_type.as_ref().map(|way| match way {
        enums::MessageSelfDestructType::Timer(timer) => timer.self_destruct_time,
        enums::MessageSelfDestructType::Immediately => i32::MAX,
    })
}

/// Both groups are one chat in an export, where the messages of the `old` one
/// have their numbers before all of the new one. So does whatever leads there,
/// but not what leads to another chat: AdjustMigrateMessageIds.
fn shifted(raw: &mut types::Message, old: i64) {
    use enums::MessageContent::{MessageGameScore, MessagePaymentSuccessful, MessagePinMessage};
    let chat = raw.chat_id;
    // Zero is no message.
    let shift = |to: i64, id: &mut i64| {
        if to == old && *id != 0 {
            *id -= SHIFT << 20;
        }
    };
    shift(chat, &mut raw.id);
    if let Some(enums::MessageReplyTo::Message(reply)) = &mut raw.reply_to
        && reply.chat_id == old
    {
        shift(old, &mut reply.message_id);
        reply.chat_id = chat;
    }
    match &mut raw.content {
        MessagePinMessage(told) => shift(chat, &mut told.message_id),
        MessageGameScore(told) => shift(chat, &mut told.game_message_id),
        MessagePaymentSuccessful(told) => shift(told.invoice_chat_id, &mut told.invoice_message_id),
        _ => {}
    }
}

/// A message as it is written
fn entry(mut raw: types::Message, this: &Rustgram, old: Option<i64>) -> Entry {
    if let Some(old) = old {
        shifted(&mut raw, old);
    }
    let (more, timer) = (json::more(&raw, &|id| this.chat_name(id)), timer(&raw));
    if matches!(raw.content, enums::MessageContent::MessagePinMessage(_)) {
        // Of no chat, so that the pinned message is not found and its words do
        // not stand here: it may be one that is not for copying.
        raw.chat_id = 0;
    }
    guarded(td::convert(&raw, &this.chats, &this.people), more, timer)
}

/// From which message the next part is asked for, or nothing when there is no
/// more. A search tells that itself, with a zero at its end, and may find
/// nothing in between. A history does not: there TDLib may find nothing once
/// where it has to look further, so only nothing twice is its end.
fn next(told: Option<i64>, from: i64, oldest: Option<i64>, again: bool) -> Option<i64> {
    match told {
        Some(next) => Some(next).filter(|next| *next != 0),
        None => oldest.or((!again).then_some(from)),
    }
}

/// Whether a chat is written after it was read, and then whether it is marked
/// as one that is not whole. Nothing is written of what the user does not wait
/// for, nor to a disk that takes nothing, and of a chat that could not be read
/// at all nothing is left but its name.
fn written(read: &Result<(), Fail>, count: usize) -> Option<bool> {
    match read {
        Ok(()) => Some(false),
        Err(Fail::Stopped | Fail::Disk(_)) => None,
        Err(fail) if fail.is_local() && count == 0 => None,
        Err(_) => Some(true),
    }
}

/// The ending comes from the disk when the name has none.
fn with_ending(name: &str, disk: &Path) -> String {
    let end = names::ending(disk);
    let has = Path::new(name).extension().is_some_and(|own| end.is_empty() || *own == end[1..]);
    if has { name.into() } else { names::plain(&format!("{name}{end}")) }
}

/// Where the messages of a chat are taken from
#[derive(Clone, Copy)]
struct Source {
    chat: i64,
    topic: Option<i32>,
    /// Only what this person has written
    by: Option<i64>,
}

impl Source {
    /// Whether a message of the chat belongs to what is taken
    fn has(self, message: &types::Message) -> bool {
        let topic = match &message.topic_id {
            Some(enums::MessageTopic::Forum(topic)) => Some(topic.forum_topic_id),
            _ => None,
        };
        let by = |id| matches!(&message.sender_id, enums::MessageSender::User(user) if user.user_id == id);
        (self.topic.is_none() || self.topic == topic) && self.by.is_none_or(by)
    }

    /// The messages before one of them, and from which one a search goes on
    async fn part(self, from: i64, client: i32) -> Result<(Vec<types::Message>, Option<i64>), types::Error> {
        let Self { chat, topic, by } = self;
        if by.is_some() || topic.is_none() {
            // What is searched for by its sender comes in the same order.
            if let Some(user_id) = by {
                let by = enums::MessageSender::User(types::MessageSenderUser { user_id });
                let found = functions::search_chat_messages(chat, None, String::new(), Some(by), from, 0, 100, None, client).await;
                return found.map(|enums::FoundChatMessages::FoundChatMessages(found)| (found.messages, Some(found.next_from_message_id)));
            }
            let found = functions::get_chat_history(chat, from, 0, 100, false, client).await;
            return found.map(|enums::Messages::Messages(found)| (found.messages.into_iter().flatten().collect(), None));
        }
        let found = functions::get_forum_topic_history(chat, topic.unwrap_or_default(), from, 0, 100, client).await;
        found.map(|enums::Messages::Messages(found)| (found.messages.into_iter().flatten().collect(), None))
    }
}

/// What the user can press while it goes on
#[derive(Clone, Default)]
pub struct Buttons {
    pub stop: Rc<Cell<bool>>,
    pub skip: Rc<Cell<bool>>,
}

pub struct Job {
    pub this: WeakEntity<Rustgram>,
    pub cx: AsyncApp,
    /// Nothing for the made-up chats
    pub client: Option<i32>,
    pub take: Take,
    pub buttons: Buttons,
    /// It is written to on another thread, one piece after the other.
    pub paper: Arc<Mutex<Paper>>,
    pub done: Done,
}

impl Job {
    fn with<T>(&mut self, act: impl FnOnce(&mut Rustgram, &mut gpui::Context<Rustgram>) -> T) -> Result<T, Fail> {
        self.this.update(&mut self.cx, act).map_err(|_| Fail::Stopped)
    }

    /// Shows how far it is, and that is where the user may stop it. `at` is the
    /// line; those below it are gone then.
    fn tell(&mut self, at: usize, label: impl Into<String>, info: String, part: f32) -> Result<(), Fail> {
        if self.buttons.stop.get() {
            return Err(Fail::Stopped);
        }
        let row = Row { label: label.into(), info, part };
        self.with(|this, cx| {
            this.export.rows.truncate(at);
            this.export.rows.resize_with(at, Row::default);
            this.export.rows.push(row);
            cx.notify();
        })
    }

    /// Waits for something, but not when the user wants to stop: without a
    /// connection TDLib answers only after it is back.
    async fn wait<T>(&mut self, call: impl Future<Output = T>, mut tick: impl FnMut(&mut Self) -> Result<(), Fail>) -> Result<T, Fail> {
        let mut call = pin!(call);
        loop {
            if self.buttons.stop.get() {
                return Err(Fail::Stopped);
            }
            let mut timer = pin!(self.cx.background_executor().timer(TICK));
            let found = poll_fn(|cx| match call.as_mut().poll(cx) {
                Poll::Ready(found) => Poll::Ready(Some(found)),
                Poll::Pending => timer.as_mut().poll(cx).map(|_| None),
            });
            if let Some(found) = found.await {
                return Ok(found);
            }
            tick(self)?;
        }
    }

    async fn pause(&mut self, time: Duration) -> Result<(), Fail> {
        let timer = self.cx.background_executor().timer(time);
        self.wait(timer, |_| Ok(())).await
    }

    /// Asks Telegram, and again when it wants to be asked later.
    async fn ask<T, F>(&mut self, call: impl Fn(i32) -> F) -> Result<T, Fail>
    where
        F: Future<Output = Result<T, types::Error>>,
    {
        let Some(client) = self.client else { return Err(Fail::Stopped) };
        loop {
            match self.wait(call(client), |_| Ok(())).await? {
                Ok(found) => return Ok(found),
                Err(error) => match told_to_wait(&error) {
                    Some(seconds) => self.pause(Duration::from_secs(seconds + 1)).await?,
                    None => return Err(Fail::Telegram(error)),
                },
            }
        }
    }

    /// Writes on another thread.
    async fn write<T: Send + 'static>(&mut self, act: impl FnOnce(&mut Paper) -> io::Result<T> + Send + 'static) -> Result<T, Fail> {
        let paper = self.paper.clone();
        let work = self.cx.background_executor().spawn(async move { act(&mut paper.lock().unwrap_or_else(PoisonError::into_inner)) });
        // It is not broken off: half a page would be worse than a wait.
        Ok(work.await?)
    }

    /// Brings a file and puts a copy of it into the folder. Only a full disk
    /// and the user end the work here; whatever else happens to a file is told
    /// in its place.
    async fn file(&mut self, file: i32, limit: u64, folder: String, name: &str) -> Result<Had, Fail> {
        self.buttons.skip.set(false);
        let Some(client) = self.client else {
            let found = self.with(|this, _| this.files.get(&file).cloned())?;
            return match found.filter(|path| path.exists()) {
                Some(path) => self.copy(path, folder, name).await,
                None => Ok(Err(Why::Lost)),
            };
        };
        let enums::File::File(about) = match self.ask(|client| functions::get_file(file, client)).await {
            Ok(about) => about,
            Err(fail) => return self.lose(fail),
        };
        let size = about.size.max(about.expected_size) as u64;
        if size > limit {
            return Ok(Err(Why::Large));
        }
        let had = about.local.is_downloading_completed;
        let begun = Instant::now();
        let label = name.to_string();
        let brought = loop {
            let call = functions::download_file(file, 1, 0, 0, true, client);
            let tick = |job: &mut Self| {
                if job.buttons.skip.get() {
                    // The answer to the download comes at once then.
                    let call = functions::cancel_download_file(file, false, client);
                    job.cx.spawn(async move |_| drop(call.await)).detach();
                }
                let (came, all) = job.with(|this, _| this.progress.get(&file).copied())?.unwrap_or((0, size as i64));
                let part = came as f32 / all.max(1) as f32;
                job.tell(2, label.as_str(), model::transferred(came, all), part)?;
                job.with(|this, _| this.export.may_skip = begun.elapsed() > super::SKIP_AFTER)
            };
            let answer = self.wait(call, tick).await;
            let _ = self.with(|this, _| this.export.may_skip = false);
            match answer {
                Ok(Ok(enums::File::File(file))) if file.local.is_downloading_completed => break PathBuf::from(file.local.path),
                // It was skipped.
                Ok(Ok(_)) => return self.lose(Fail::Protected),
                Ok(Err(error)) => match told_to_wait(&error) {
                    Some(seconds) => self.pause(Duration::from_secs(seconds + 1)).await?,
                    None => return self.lose(Fail::Telegram(error)),
                },
                Err(fail) => {
                    // Nobody needs the rest of it now.
                    let call = functions::cancel_download_file(file, false, client);
                    self.cx.spawn(async move |_| drop(call.await)).detach();
                    return Err(fail);
                }
            }
        };
        let copied = self.copy(brought, folder, name).await;
        // All the files of a chat would stay in the cache as well. What was
        // there before or is shown somewhere stays.
        if !had && !self.with(|this, _| this.td.as_ref().is_some_and(|td| td.wanted.contains(&file)))? {
            self.with(|this, _| drop(Rc::make_mut(&mut this.files).remove(&file)))?;
            let _ = functions::delete_file(file, client).await;
        }
        copied
    }

    async fn copy(&mut self, from: PathBuf, folder: String, name: &str) -> Result<Had, Fail> {
        let name = with_ending(name, &from);
        let copied = self.write(move |paper| paper.take(&from, &folder, &name).map(|path| (path, paper.files, paper.bytes))).await;
        match copied {
            Ok((path, files, bytes)) => {
                (self.done.files, self.done.bytes) = (files, bytes);
                Ok(Ok(path))
            }
            Err(fail) => self.lose(fail),
        }
    }

    /// A file that could not be had is told in its place, and the work goes on
    /// if there is a sense in that.
    fn lose(&mut self, fail: Fail) -> Result<Had, Fail> {
        match fail {
            Fail::Stopped => Err(fail),
            // Every other file would fail as well.
            Fail::Disk(ref error) if matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) || !self.is_there() => Err(fail),
            fail => {
                eprintln!("export: {fail:?}");
                self.done.lost += 1;
                Ok(Err(Why::Lost))
            }
        }
    }

    /// Whether the folder is still there: a stick may have been pulled out.
    fn is_there(&self) -> bool {
        self.paper.lock().unwrap_or_else(PoisonError::into_inner).root().is_dir()
    }

    /// Lays the messages between the chosen days down, those that are newer
    /// first, as they come. What came before something went wrong is there too.
    async fn read(&mut self, source: Source, count: &mut usize) -> Result<(), Fail> {
        let (first, last) = self.days();
        // Everything before this one is still to be read.
        let (mut from, mut before, mut again) = (0, i64::MAX, false);
        if self.take.till.is_some() {
            match self.ask(|client| functions::get_chat_message_by_date(source.chat, last as i32, client)).await {
                Ok(enums::Message::Message(newest)) => {
                    (from, before) = (newest.id, newest.id);
                    // Only those before it come then.
                    if source.has(&newest) {
                        self.lay(source.chat, vec![newest], count).await?;
                    }
                }
                // The chat is younger.
                Err(Fail::Telegram(error)) if error.code == 404 => return Ok(()),
                Err(fail) => return Err(fail),
            }
        }
        loop {
            let (part, told) = self.ask(|client| source.part(from, client)).await?;
            let part: Vec<types::Message> = part.into_iter().filter(|message| message.id < before).collect();
            let oldest = part.iter().map(|message| message.id).min();
            let over = part.iter().any(|message| i64::from(message.date) < first);
            let next = next(told, from, oldest, again);
            (before, again) = (oldest.unwrap_or(before), oldest.is_none());
            self.lay(source.chat, part, count).await?;
            match next {
                Some(next) if !over => from = next,
                _ => return Ok(()),
            }
        }
    }

    /// When the chosen days begin and end
    fn days(&self) -> (i64, i64) {
        let of = |day| crate::messages::dates::day_bounds(day, day);
        (self.take.from.map_or(0, |day| of(day).0), self.take.till.map_or(i64::MAX, |day| of(day).1))
    }

    async fn lay(&mut self, chat: i64, part: Vec<types::Message>, count: &mut usize) -> Result<(), Fail> {
        let (first, last) = self.days();
        let part = part.into_iter().filter(|message| (first..=last).contains(&message.date.into())).map(bared);
        let part: Vec<types::Message> = part.collect();
        if part.is_empty() {
            return Ok(());
        }
        *count += part.len();
        self.write(move |paper| paper.lay(&part)).await?;
        let label = self.with(|this, _| this.chat_name(chat))?;
        self.tell(1, label, crate::kit::lang::tn("lng_forum_messages", *count as i64, &[]), 0.)
    }

    /// The group that a larger one was made of: PeerId migratedFrom. Not to be
    /// told is not the same as that there was none.
    async fn before(&mut self, chat: i64) -> Result<Option<i64>, Fail> {
        let id = CHANNELS - chat;
        let asked = self.ask(|client| functions::get_supergroup_full_info(id, client)).await?;
        let enums::SupergroupFullInfo::SupergroupFullInfo(about) = asked;
        let old = about.upgraded_from_basic_group_id;
        if old == 0 {
            return Ok(None);
        }
        let enums::Chat::Chat(chat) = self.ask(|client| functions::create_basic_group_chat(old, false, client)).await?;
        Ok(Some(chat.id))
    }

    /// Reads one chat, and then writes it. When Telegram refuses, what is there
    /// by then is written too, and marked. When the user stops it, the work is
    /// over at once.
    async fn chat(&mut self, about: About, topic: Option<i32>) -> Result<(), Fail> {
        let me = self.with(|this, _| this.me)?;
        let source = Source { chat: about.id, topic, by: about.mine.then_some(me) };
        let (mut count, mut old, mut trouble) = (0, None, Ok(()));
        let mut made_up = Vec::new();
        if self.client.is_none() {
            made_up = self.made_up(source)?;
            count = made_up.len();
        } else {
            // What is laid down last is written first, and that is the old group.
            trouble = self.read(source, &mut count).await;
            if trouble.is_ok() && matches!(about.sort, Sort::Supergroup | Sort::OpenGroup) && topic.is_none() {
                trouble = match self.before(about.id).await {
                    Ok(None) => Ok(()),
                    Ok(Some(chat)) => {
                        old = Some(chat);
                        self.read(Source { chat, ..source }, &mut count).await
                    }
                    Err(fail) => Err(fail),
                };
            }
        }
        let Some(cut) = written(&trouble, count) else { return trouble };
        let name = about.name.clone();
        self.write(move |paper| paper.chat(about)).await?;
        let (mut made_up, mut done) = (made_up.into_iter(), 0);
        loop {
            let mut entries: Vec<Entry> = match self.client {
                None => made_up.by_ref().take(100).collect(),
                Some(_) => {
                    let part = self.write(Paper::pick).await?.unwrap_or_default();
                    self.with(|this, _| part.into_iter().map(|raw| entry(raw, this, old)).collect())?
                }
            };
            if entries.is_empty() {
                break;
            }
            self.files(&mut entries, &name, (done, count)).await?;
            done += entries.len();
            self.write(move |paper| paper.add(entries)).await?;
        }
        self.write(move |paper| paper.end(cut)).await?;
        trouble
    }

    /// The same of the made-up chats
    fn made_up(&mut self, source: Source) -> Result<Vec<Entry>, Fail> {
        let (first, last) = self.days();
        let all = self.with(|this, _| this.chat(source.chat).map(|chat| chat.messages.clone()).unwrap_or_default())?;
        let fits = |m: &Message| {
            (first..=last).contains(&m.date) && source.by.is_none_or(|_| m.out) && source.topic.is_none_or(|topic| m.thread == i64::from(topic))
        };
        let all = all.into_iter().filter(fits).map(|message| {
            let timer = message.vanishes.then_some(60);
            guarded(message, Map::new(), timer)
        });
        Ok(all.collect())
    }

    /// Brings the files of a part of a chat.
    async fn files(&mut self, entries: &mut [Entry], name: &str, (done, count): (usize, usize)) -> Result<(), Fail> {
        let (media, limit) = (self.take.media, self.take.bytes());
        let base = self.paper.lock().unwrap_or_else(PoisonError::into_inner).next_chat();
        for (at, entry) in entries.iter_mut().enumerate() {
            let now = done + at + 1;
            self.tell(1, name, format!("{now} / {count}"), now as f32 / count as f32)?;
            let Some(wanted) = wanted(&entry.message, &media).filter(|_| entry.file.is_none()) else { continue };
            entry.file = Some(match wanted.on {
                true => self.file(wanted.file, limit, format!("{base}{}", wanted.folder), &wanted.name).await?,
                false => Err(Why::Off),
            });
        }
        Ok(())
    }

    /// Everything, in the order of ExportController::fillExportSteps
    pub async fn run(&mut self, what: What) -> Result<(), Fail> {
        self.tell(0, t("lng_export_state_initializing"), String::new(), 0.)?;
        let What::Chat { chat, topic } = what else { return self.account().await };
        let about = self.about(chat).await?;
        let Some(mut about) = about else { return Err(Fail::Protected) };
        let name = self.with(|this, _| topic.and_then(|topic| Some(this.forums.topic(chat, topic)?.name.clone())))?;
        about.name = name.unwrap_or(about.name);
        self.chat(About { mine: false, ..about }, topic).await
    }

    /// What kind of chat it is, or nothing when none of it may be copied
    async fn about(&mut self, chat: i64) -> Result<Option<About>, Fail> {
        let (me, name) = self.with(|this, _| (this.me, this.chat_name(chat)))?;
        let sort = |sort| Ok(Some(About { id: chat, name: name.clone(), sort, mine: false }));
        if chat == me {
            return sort(Sort::Saved);
        }
        let [_, replies, codes] = crate::calls::link_call::SERVICES;
        if chat == replies || chat == codes {
            return sort(if chat == replies { Sort::Replies } else { Sort::Codes });
        }
        if self.client.is_none() {
            let (kind, bot, closed) = self.with(|this, _| {
                let chat = this.chat(chat);
                let bot = this.people.get(&chat.map_or(0, |chat| chat.peer)).is_some_and(|person| person.bot);
                (chat.map(|chat| chat.kind), bot, chat.is_some_and(|chat| chat.protected || chat.secret.is_some()))
            })?;
            return match kind {
                _ if closed => Ok(None),
                Some(model::ChatKind::Group) => sort(Sort::Supergroup),
                Some(model::ChatKind::Channel) => sort(Sort::OpenChannel),
                _ if bot => sort(Sort::Bot),
                _ => sort(Sort::Person),
            };
        }
        let enums::Chat::Chat(about) = self.ask(|client| functions::get_chat(chat, client)).await?;
        if about.has_protected_content {
            return Ok(None);
        }
        match about.r#type {
            enums::ChatType::Secret(_) => Ok(None),
            enums::ChatType::BasicGroup(_) => sort(Sort::Group),
            enums::ChatType::Private(person) => {
                let bot = self.with(|this, _| this.people.get(&person.user_id).is_some_and(|person| person.bot))?;
                sort(if bot { Sort::Bot } else { Sort::Person })
            }
            enums::ChatType::Supergroup(group) => {
                let asked = self.ask(|client| functions::get_supergroup(group.supergroup_id, client)).await?;
                let enums::Supergroup::Supergroup(group) = asked;
                let open = group.usernames.is_some_and(|names| !names.active_usernames.is_empty());
                sort(match (group.is_channel, open) {
                    (true, true) => Sort::OpenChannel,
                    (true, false) => Sort::Channel,
                    (false, true) => Sort::OpenGroup,
                    (false, false) => Sort::Supergroup,
                })
            }
        }
    }

    async fn account(&mut self) -> Result<(), Fail> {
        let take = self.take.clone();
        if take.info {
            self.personal().await?;
            self.photos().await?;
        }
        if take.stories {
            self.stories().await?;
        }
        if take.music {
            self.music().await?;
        }
        if take.contacts {
            self.contacts().await?;
        }
        if take.sessions {
            self.sessions().await?;
        }
        if !take.chats.contains(&true) {
            return Ok(());
        }
        self.tell(0, t("lng_export_state_chats_list"), String::new(), 0.)?;
        self.write(Paper::chats_begin).await?;
        let chats = self.chats(&take).await?;
        let count = chats.len();
        for (at, about) in chats.into_iter().enumerate() {
            self.tell(0, t("lng_export_state_chats"), format!("{} / {count}", at + 1), at as f32 / count as f32)?;
            self.tell(1, about.name.as_str(), String::new(), 0.)?;
            if self.client.is_none() {
                // The made-up chats are there at once, and nobody would see them go by.
                self.pause(Duration::from_millis(500)).await?;
            }
            let name = about.name.clone();
            match self.chat(about, None).await {
                Err(fail) if fail.is_local() => {
                    eprintln!("export: {fail:?}");
                    self.done.missed.push(name);
                }
                result => result?,
            }
        }
        Ok(())
    }

    /// The chats of the chosen kinds
    async fn chats(&mut self, take: &Take) -> Result<Vec<About>, Fail> {
        let mut ids: Vec<i64> = Vec::new();
        if self.client.is_none() {
            ids = self.with(|this, _| this.chats.iter().map(|chat| chat.id).collect())?;
        } else {
            for list in [enums::ChatList::Main, enums::ChatList::Archive] {
                loop {
                    match self.ask(|client| functions::load_chats(Some(list.clone()), 100, client)).await {
                        Ok(()) => {}
                        // There are no more.
                        Err(Fail::Telegram(error)) if error.code == 404 => break,
                        Err(fail) => return Err(fail),
                    }
                }
                let enums::Chats::Chats(found) = self.ask(|client| functions::get_chats(Some(list.clone()), i32::MAX, client)).await?;
                ids.extend(found.chat_ids);
            }
        }
        let mut chats = Vec::new();
        for id in ids {
            if self.with(|this, _| this.chat(id).is_some_and(|chat| chat.secret.is_some()))? {
                // They are only on this device, and the reference does not know them.
                continue;
            }
            let Some(mut about) = self.about(id).await? else {
                let name = self.with(|this, _| this.chat_name(id))?;
                self.done.missed.push(name);
                continue;
            };
            let kind = match about.sort {
                Sort::Saved | Sort::Replies | Sort::Codes | Sort::Person => 0,
                Sort::Bot => 1,
                Sort::Group | Sort::Supergroup => 2,
                Sort::Channel => 3,
                Sort::OpenGroup => 4,
                Sort::OpenChannel => 5,
            };
            if take.chats[kind] {
                about.mine = take.is_mine(kind);
                chats.push(about);
            }
        }
        Ok(chats)
    }

    async fn personal(&mut self) -> Result<(), Fail> {
        let (id, me) = self.with(|this, _| (this.me, this.people.get(&this.me).cloned().unwrap_or_default()))?;
        let bio = match self.client {
            Some(_) => {
                let enums::UserFullInfo::UserFullInfo(about) = self.ask(|client| functions::get_user_full_info(id, client)).await?;
                about.bio.map(|bio| bio.text).unwrap_or_default()
            }
            None => String::new(),
        };
        let first = if me.first.is_empty() { me.name } else { me.first };
        let me = Me { id, first, last: me.last, phone: me.phone, username: me.username, bio };
        self.write(move |paper| paper.personal(me)).await
    }

    async fn photos(&mut self) -> Result<(), Fail> {
        let me = self.with(|this, _| this.me)?;
        let (mut all, mut rows) = (Vec::new(), Vec::new());
        while self.client.is_some() {
            let asked = self.ask(|client| functions::get_user_profile_photos(me, all.len() as i32, 100, client)).await?;
            let enums::ChatPhotos::ChatPhotos(found) = asked;
            if found.photos.is_empty() {
                break;
            }
            all.extend(found.photos);
        }
        for (at, photo) in all.iter().enumerate() {
            let info = say("own_file_of", &[("value", &(at + 1)), ("value2", &all.len())]);
            self.tell(0, t("lng_export_state_userpics"), info, at as f32 / all.len() as f32)?;
            let Some(size) = photo.sizes.last() else { continue };
            let date = photo.added_date.into();
            let name = dated("photo", at as i64 + 1, date);
            let had = self.file(size.photo.id, u64::MAX, "profile_pictures".into(), &name).await?;
            if let Ok(path) = &had {
                let path = path.clone();
                self.write(move |paper| {
                    paper.own_face(path);
                    Ok(())
                })
                .await?;
            }
            rows.push((line(&had, t("lng_attach_photo"), date), paper::dated(&had, date, "photo", Map::new())));
        }
        let sheet = Sheet {
            file: "profile_pictures",
            key: "profile_pictures",
            sign: "photos",
            title: t("lng_export_state_userpics"),
            about: "",
        };
        self.write(move |paper| paper.list(&sheet, rows)).await
    }

    async fn stories(&mut self) -> Result<(), Fail> {
        let me = self.with(|this, _| this.me)?;
        let (mut all, mut rows, mut from): (Vec<types::Story>, _, _) = (Vec::new(), Vec::new(), 0);
        while self.client.is_some() {
            let enums::Stories::Stories(found) = self.ask(|client| functions::get_chat_archived_stories(me, from, 100, client)).await?;
            let Some(last) = found.stories.iter().map(|story| story.id).filter(|id| from == 0 || *id < from).min() else { break };
            all.extend(found.stories.into_iter().filter(|story| from == 0 || story.id < from));
            from = last;
        }
        let limit = self.take.bytes();
        for (at, story) in all.iter().enumerate() {
            let info = say("own_file_of", &[("value", &(at + 1)), ("value2", &all.len())]);
            self.tell(0, t("lng_export_option_stories"), info, at as f32 / all.len() as f32)?;
            let (file, kind, label) = match &story.content {
                enums::StoryContent::Photo(photo) => (photo.photo.sizes.last().map(|size| size.photo.id), "photo", t("lng_attach_photo")),
                enums::StoryContent::Video(film) => (Some(film.video.video.id), "video", t("lng_in_dlg_video")),
                _ => (None, "", ""),
            };
            let date = story.date.into();
            let had = match file {
                Some(file) => self.file(file, limit, "stories".into(), &dated(kind, story.id.into(), date)).await?,
                None => Err(Why::Lost),
            };
            let mut more = Map::new();
            more.insert("pinned".into(), story.is_posted_to_chat_page.into());
            more.insert("caption".into(), story.caption.text.as_str().into());
            rows.push((line(&had, label, date), paper::dated(&had, date, "media", more)));
        }
        let title = t("lng_export_option_stories");
        let sheet = Sheet { file: "stories", key: "stories", sign: "stories", title, about: "" };
        self.write(move |paper| paper.list(&sheet, rows)).await
    }

    async fn music(&mut self) -> Result<(), Fail> {
        let me = self.with(|this, _| this.me)?;
        let (mut all, mut rows): (Vec<types::Audio>, _) = (Vec::new(), Vec::new());
        while self.client.is_some() {
            let asked = self.ask(|client| functions::get_user_profile_audios(me, all.len() as i32, 100, client)).await?;
            let enums::Audios::Audios(found) = asked;
            if found.audios.is_empty() {
                break;
            }
            all.extend(found.audios);
        }
        let limit = self.take.bytes();
        for (at, song) in all.iter().enumerate() {
            let info = say("own_file_of", &[("value", &(at + 1)), ("value2", &all.len())]);
            self.tell(0, t("lng_export_option_profile_music"), info, at as f32 / all.len() as f32)?;
            let name = match names::plain(&song.file_name) {
                name if name.is_empty() => format!("audio_{}", at + 1),
                name => name,
            };
            let had = self.file(song.audio.id, limit, "profile_music".into(), &name).await?;
            let title = [song.performer.as_str(), &song.title].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" – ");
            let title = if title.is_empty() { song.file_name.clone() } else { title };
            let more = json!({
                "file_name": song.file_name, "file_size": song.audio.size, "media_type": "audio_file",
                "performer": song.performer, "title": song.title, "duration_seconds": song.duration,
            });
            let Value::Object(more) = more else { continue };
            let html = Line {
                face: page::entry_face(at as i64, &title),
                link: had.as_deref().ok(),
                name: &title,
                second: "",
                details: &[had.as_ref().map_or_else(|why| page::no_file(*why).to_string(), |_| model::duration(song.duration))],
                info: "",
            };
            rows.push((html.html(), paper::dated(&had, 0, "file", more)));
        }
        let title = t("lng_export_option_profile_music");
        let sheet = Sheet { file: "profile_music", key: "profile_music", sign: "music", title, about: "" };
        self.write(move |paper| paper.list(&sheet, rows)).await
    }

    async fn contacts(&mut self) -> Result<(), Fail> {
        self.tell(0, t("lng_export_option_contacts"), String::new(), 0.)?;
        let ids: Option<Vec<i64>> = match self.client {
            Some(_) => {
                let enums::Users::Users(found) = self.ask(functions::get_contacts).await?;
                Some(found.user_ids)
            }
            None => None,
        };
        let mut people = self.with(|this, _| {
            let found = this.people.iter().filter(|(id, person)| ids.as_ref().map_or(person.contact, |ids| ids.contains(id)));
            found.map(|(id, person)| (*id, person.clone())).collect::<Vec<_>>()
        })?;
        people.sort_by_key(|(_, person)| person.name.to_lowercase());
        let rows = people.iter().map(|(id, person)| {
            let html = Line {
                face: page::entry_face(*id, &person.name),
                link: None,
                name: &person.name,
                second: "",
                details: std::slice::from_ref(&person.phone),
                info: "",
            };
            let first = if person.first.is_empty() { &person.name } else { &person.first };
            let value = json!({ "user_id": id, "first_name": first, "last_name": person.last, "phone_number": person.phone });
            (html.html(), value)
        });
        let (title, about) = (t("lng_export_option_contacts"), t("lng_export_about_contacts"));
        let sheet = Sheet { file: "contacts", key: "contacts", sign: "contacts", title, about };
        let rows = rows.collect();
        self.write(move |paper| paper.list(&sheet, rows)).await?;
        // Those who are written to most, and the bots and calls of the same kind
        let kinds = [
            (enums::TopChatCategory::Users, "people"),
            (enums::TopChatCategory::InlineBots, "inline_bots"),
            (enums::TopChatCategory::Calls, "calls"),
        ];
        let (mut rows, asks) = (Vec::new(), self.client.is_some());
        for (kind, word) in kinds.into_iter().filter(|_| asks) {
            let asked = self.ask(|client| functions::get_top_chats(kind.clone(), 30, client)).await;
            let found = match asked {
                Ok(enums::Chats::Chats(found)) => found.chat_ids,
                // The user does not want them to be counted.
                Err(Fail::Telegram(error)) if error.message == NO_TOP => break,
                Err(fail) if fail.is_local() => {
                    eprintln!("export: {fail:?}");
                    self.done.missed.push(t("own_export_frequent").into());
                    break;
                }
                Err(fail) => return Err(fail),
            };
            for (at, id) in found.into_iter().enumerate() {
                let name = self.with(|this, _| this.chat_name(id))?;
                let html = Line { face: page::entry_face(id, &name), link: None, name: &name, second: "", details: &[], info: "" };
                // TDLib tells the order and not the rating itself.
                let value = json!({ "id": json::bare(id), "category": word, "type": "user", "name": json::or_null(&name), "place": at + 1 });
                rows.push((html.html(), value));
            }
        }
        let (title, about) = (t("own_export_frequent"), t("lng_export_about_frequent"));
        let sheet = Sheet { file: "frequent", key: "frequent_contacts", sign: "frequent", title, about };
        self.write(move |paper| paper.list(&sheet, rows)).await
    }

    async fn sessions(&mut self) -> Result<(), Fail> {
        self.tell(0, t("lng_export_option_sessions"), String::new(), 0.)?;
        let (mut devices, mut sites) = (Vec::new(), Vec::new());
        if self.client.is_some() {
            let enums::Sessions::Sessions(found) = self.ask(functions::get_active_sessions).await?;
            devices = found.sessions;
            let enums::ConnectedWebsites::ConnectedWebsites(found) = self.ask(functions::get_connected_websites).await?;
            sites = found.websites;
        } else if let Some(made_up) = self.with(|this, _| this.settings.as_ref().and_then(|settings| settings.sessions.clone()))? {
            devices = made_up;
        }
        let when = |date: i32| model::exact(date.into());
        let times = |active: i32, created: i32| {
            [tf("own_export_active", &[("date", &when(active))]), tf("own_export_created", &[("date", &when(created))])]
        };
        let rows = devices.iter().map(|one| {
            let [active, created] = times(one.last_active_date, one.log_in_date);
            let html = Line {
                face: page::entry_face(one.api_id.into(), &one.application_name),
                link: None,
                name: &format!("{} {}", one.application_name, one.application_version),
                second: &format!("{}, {} {}", one.device_model, one.platform, one.system_version),
                details: &[format!("{} – {}", one.ip_address, one.location), active, created],
                info: "",
            };
            let mut value = Map::new();
            json::put_date(&mut value, "last_active", one.last_active_date.into());
            let words = [
                ("last_ip", &one.ip_address),
                ("last_region", &one.location),
                ("application_name", &one.application_name),
                ("application_version", &one.application_version),
                ("device_model", &one.device_model),
                ("platform", &one.platform),
                ("system_version", &one.system_version),
            ];
            value.extend(words.map(|(key, text)| (key.to_string(), text.as_str().into())));
            json::put_date(&mut value, "created", one.log_in_date.into());
            (html.html(), value.into())
        });
        let (title, about) = (t("lng_export_option_sessions"), t("lng_export_about_sessions"));
        let sheet = Sheet { file: "sessions", key: "sessions", sign: "sessions", title, about };
        let rows = rows.collect();
        self.write(move |paper| paper.list(&sheet, rows)).await?;
        let mut rows = Vec::new();
        for one in &sites {
            let bot = self.with(|this, _| this.people.get(&one.bot_user_id).map(|bot| bot.username.clone()))?.unwrap_or_default();
            let [active, created] = times(one.last_active_date, one.log_in_date);
            let html = Line {
                face: page::entry_face(one.bot_user_id, &one.domain_name),
                link: None,
                name: &one.domain_name,
                second: &format!("{}, {}", one.platform, one.browser),
                details: &[format!("{} – {}", one.ip_address, one.location), active, created],
                info: &if bot.is_empty() { String::new() } else { format!("@{bot}") },
            };
            let mut value = Map::new();
            json::put_date(&mut value, "last_active", one.last_active_date.into());
            let words = [
                ("last_ip", &one.ip_address),
                ("last_region", &one.location),
                ("bot_username", &bot),
                ("domain_name", &one.domain_name),
                ("browser", &one.browser),
                ("platform", &one.platform),
            ];
            value.extend(words.map(|(key, text)| (key.to_string(), text.as_str().into())));
            json::put_date(&mut value, "created", one.log_in_date.into());
            rows.push((html.html(), value.into()));
        }
        let (title, about) = (t("own_signing_in_to_sites"), t("lng_export_about_web_sessions"));
        let sheet = Sheet { file: "web_sessions", key: "web_sessions", sign: "web", title, about };
        self.write(move |paper| paper.list(&sheet, rows)).await
    }
}

/// A photo or a story in its list
fn line(had: &Had, label: &str, date: i64) -> String {
    let face = match had {
        Ok(path) if !path.ends_with(".mp4") => page::photo_face(path, "../", 48),
        _ => page::entry_face(0, label),
    };
    let missing: Vec<String> = had.as_ref().err().map(|why| page::no_file(*why).to_string()).into_iter().collect();
    Line { face, link: had.as_deref().ok(), name: label, second: "", details: &missing, info: &model::exact(date) }.html()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::journal::raw;

    fn error(code: i32, message: &str) -> types::Error {
        types::Error { code, message: message.into() }
    }

    #[test]
    fn one_bad_chat_does_not_end_the_rest() {
        assert!(Fail::Telegram(error(400, "CHANNEL_PRIVATE")).is_local() && Fail::Protected.is_local());
        for all in [Fail::Telegram(error(401, "Unauthorized")), Fail::Telegram(error(500, "Request aborted")), Fail::Stopped] {
            assert!(!all.is_local(), "{all:?}");
        }
        assert!(!Fail::from(io::Error::from(io::ErrorKind::StorageFull)).is_local());
        assert_eq!(told_to_wait(&error(429, "Too Many Requests: retry after 17")), Some(17));
        assert_eq!(told_to_wait(&error(400, "retry after 17")), None);
    }

    #[test]
    fn a_file_of_a_message_goes_to_its_folder() {
        let message = Message { id: 12 << 20, ..Message::default() };
        let of = |message: &Message, on: bool| wanted(message, &[on; 7]).map(|w| (w.folder, w.name, w.on));
        let photo = Message { media: Some(model::demo_media(MediaKind::Photo)), ..message.clone() };
        let (folder, name, on) = of(&photo, true).unwrap();
        assert!(folder == "photos" && name.starts_with("photo_12@") && on, "{name}");
        assert!(names::plain(&name) == name && !of(&photo, false).unwrap().2);
        let card = |name: &str| Some(Card { file: 3, size: 1, kind: CardKind::Document { name: name.into(), thumb: None } });
        let evil = Message { card: card("..\\..\\CON"), ..message.clone() };
        assert_eq!(of(&evil, true).unwrap().1, "_._CON");
        assert!(of(&Message { card: card("..."), ..message.clone() }, true).unwrap().1.starts_with("file_12@"));
        assert!(of(&message, true).is_none());
        assert_eq!(with_ending("отчёт.PDF", Path::new("C:/x/file_7.PDF")), "отчёт.PDF");
        assert_eq!(with_ending("photo_1@1", Path::new("a/b.jpg")), "photo_1@1.jpg");
        // What it is called cannot hide what it is.
        assert_eq!(with_ending("photo.jpg", Path::new("a/b.exe")), "photo.jpg.exe");
    }

    fn text(text: &str) -> types::FormattedText {
        types::FormattedText { text: text.into(), entities: Vec::new() }
    }

    fn answer(chat_id: i64, message_id: i64, quote: Option<types::TextQuote>, content: Option<enums::MessageContent>) -> enums::MessageReplyTo {
        enums::MessageReplyTo::Message(types::MessageReplyToMessage {
            chat_id,
            message_id,
            quote,
            checklist_task_id: 0,
            origin: None,
            origin_send_date: 0,
            content,
        })
    }

    /// 5 is the group of today, 4 the one that it was made of, and 3 another chat.
    #[test]
    fn only_what_leads_to_the_old_group_is_moved() {
        use enums::MessageContent::{self as Content, MessageGameScore, MessagePaymentSuccessful, MessagePinMessage};
        let (here, moved) = (7i64 << 20, (7i64 - SHIFT) << 20);
        let of = |chat: i64, to: i64, content: Option<Content>| {
            let mut raw = raw(9 << 20, chat, 9, 1, "x");
            raw.reply_to = Some(answer(to, here, None, None));
            raw.content = content.unwrap_or(raw.content);
            shifted(&mut raw, 4);
            let Some(enums::MessageReplyTo::Message(reply)) = raw.reply_to.clone() else { panic!() };
            (number(raw.id), reply.chat_id, reply.message_id, json::more(&raw, &|_| String::new()))
        };
        let (id, chat, to, more) = of(4, 4, None);
        assert_eq!((id, chat, to), (9 - SHIFT, 4, moved));
        assert!(more.is_empty());
        // An answer of the new group to the old one leads into the same export.
        let (id, chat, to, more) = of(5, 4, None);
        assert_eq!((id, chat, to), (9, 5, moved));
        assert!(more.is_empty());
        let (id, chat, to, more) = of(4, 3, None);
        assert_eq!((id, chat, to), (9 - SHIFT, 3, here));
        assert!(more.contains_key("reply_to_peer_id"));
        assert_eq!(of(5, 5, None).2, here);

        let pin = |id| MessagePinMessage(types::MessagePinMessage { message_id: id });
        let score = MessageGameScore(types::MessageGameScore { game_message_id: here, game_id: 1, score: 3 });
        let paid = |chat| {
            MessagePaymentSuccessful(types::MessagePaymentSuccessful {
                invoice_chat_id: chat,
                invoice_message_id: here,
                currency: "EUR".into(),
                ..Default::default()
            })
        };
        let told = |chat, content, key: &str| of(chat, chat, Some(content)).3[key].as_i64().unwrap();
        for (chat, wanted) in [(4, 7 - SHIFT), (5, 7)] {
            assert_eq!(told(chat, pin(here), "message_id"), wanted);
            assert_eq!(told(chat, score.clone(), "game_message_id"), wanted);
            assert_eq!(told(chat, paid(chat), "invoice_message_id"), wanted);
        }
        assert_eq!(told(4, paid(3), "invoice_message_id"), 7);
        // The pinned message is not known.
        assert_eq!(told(4, pin(0), "message_id"), 0);
    }

    #[test]
    fn what_may_not_be_copied_is_not_there() {
        let mut raw = raw(7 << 20, 5, 9, 1_600_000_000, "a secret");
        raw.author_signature = "a secret".into();
        raw.can_be_saved = true;
        assert_eq!(bared(raw.clone()), raw);
        // An answer to such a message may be copied, but not what it quotes.
        let quote = types::TextQuote { text: text("a secret"), position: 0, is_manual: true };
        raw.reply_to = Some(answer(5, 6 << 20, Some(quote), Some(raw.content.clone())));
        let mut wanted = raw.clone();
        wanted.reply_to = Some(answer(5, 6 << 20, None, None));
        assert_eq!(bared(raw.clone()), wanted);
        raw.can_be_saved = false;
        // Neither in the file in between nor in what is written
        let message = Message { text: "a secret".into(), sender: "Аня".into(), ..td::convert(&raw, &[], &Default::default()) };
        assert!(message.kept && !serde_json::to_string(&bared(raw)).unwrap().contains("a secret"));
        let message = Message { media: Some(model::demo_media(MediaKind::Photo)), reply: Some(message.as_reply()), ..message };
        let entry = guarded(message, json!({ "file_name": "a secret" }).as_object().unwrap().clone(), None);
        assert!(entry.file.is_none() && entry.more.is_empty());
        let told = json::message(&entry);
        assert!(!told.to_string().contains("a secret"), "{told}");
        assert!(told["id"] == 7 && told["from"] == "Аня" && told["skipped"].is_string());
    }

    #[test]
    fn the_file_of_what_deletes_itself_is_not_taken() {
        let photo = Message { text: "x".into(), media: Some(model::demo_media(MediaKind::Photo)), ..Message::default() };
        // The chat shows the one with a long time as any other photo.
        for (seconds, vanishes) in [(30, true), (3600, false)] {
            let way = types::MessageSelfDestructTypeTimer { self_destruct_time: seconds };
            let mut raw = raw(1, 5, 9, 1, "");
            raw.self_destruct_type = Some(enums::MessageSelfDestructType::Timer(way));
            let entry = guarded(Message { vanishes, ..photo.clone() }, Map::new(), timer(&raw));
            assert_eq!(entry.file, Some(Err(Why::Timer)));
            let told = json::message(&entry);
            assert!(told["self_destruct_period_seconds"] == seconds && told["text"] == "x", "{told}");
        }
        assert!(guarded(photo.clone(), Map::new(), None).file.is_none());
        assert!(guarded(Message { media: None, ..photo }, Map::new(), Some(5)).file.is_none());
    }

    #[test]
    fn nothing_found_is_not_always_the_end() {
        // A history ends when there is nothing twice.
        assert_eq!(next(None, 90, Some(40), false), Some(40));
        assert_eq!(next(None, 40, None, false), Some(40));
        assert_eq!(next(None, 40, None, true), None);
        assert_eq!(next(None, 40, Some(30), true), Some(30));
        // A search goes on where it was told to, whatever it has found.
        assert_eq!(next(Some(25), 90, Some(40), false), Some(25));
        assert_eq!(next(Some(25), 90, None, true), Some(25));
        assert_eq!(next(Some(0), 90, Some(40), false), None);
    }

    #[test]
    fn what_could_not_be_read_is_marked() {
        assert_eq!(written(&Ok(()), 0), Some(false));
        // The old group of a larger one was refused, and the new one is there.
        let refused = Err(Fail::Telegram(error(400, "CHANNEL_PRIVATE")));
        assert_eq!((written(&refused, 5), written(&refused, 0)), (Some(true), None));
        assert_eq!(written(&Err(Fail::Telegram(error(500, "Request aborted"))), 0), Some(true));
        // The user does not wait for what was read by then.
        assert_eq!(written(&Err(Fail::Stopped), 5), None);
        assert_eq!(written(&Err(io::Error::from(io::ErrorKind::StorageFull).into()), 5), None);
    }

    #[test]
    fn only_what_is_asked_for_is_taken_from_a_day() {
        let source = Source { chat: 5, topic: None, by: None };
        let mut raw = raw(1, 5, 9, 1, "");
        assert!(source.has(&raw) && Source { by: Some(9), ..source }.has(&raw) && !Source { by: Some(8), ..source }.has(&raw));
        assert!(!Source { topic: Some(3), ..source }.has(&raw));
        raw.topic_id = Some(enums::MessageTopic::Forum(types::MessageTopicForum { forum_topic_id: 3 }));
        assert!(Source { topic: Some(3), ..source }.has(&raw) && !Source { topic: Some(4), ..source }.has(&raw));
    }
}
