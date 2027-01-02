//! An export for programs: export_output_json.cpp. The keys, the kinds and
//! the words in brackets are the same in every language, as they are there.

use super::page::{About, Entry, Had, Sort, Why, number};
use crate::{
    messages::rich::{Entity, Kind, Link},
    stars::sender_id,
    telegram::{
        model::{self, CardKind, MediaKind, Press, ReactionKind},
        td::CHANNELS,
    },
};
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use tdlib_rs::{
    enums::{CallDiscardReason, ChatTheme, MessageContent, MessageReplyTo},
    types,
};

/// SerializeDate: the time of this computer
pub fn date(unix: i64) -> String {
    let (year, month, day) = model::civil(model::day(unix));
    let time = (unix + model::utc_offset(unix)).rem_euclid(86400);
    format!("{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60)
}

/// Both ways in which a date is given
pub fn put_date(to: &mut Map<String, Value>, key: &str, unix: i64) {
    to.insert(key.into(), date(unix).into());
    to.insert(format!("{key}_unixtime"), unix.to_string().into());
}

/// peerToUser, peerToChat and peerToChannel: the number without its kind
pub fn bare(id: i64) -> i64 {
    match id {
        0.. => id,
        id if id < CHANNELS => CHANNELS - id,
        id => -id,
    }
}

/// wrapPeerId
fn peer(id: i64) -> String {
    let kind = match id {
        0.. => "user",
        id if id < CHANNELS => "channel",
        _ => "chat",
    };
    format!("{kind}{}", bare(id))
}

/// StringAllowNull
pub fn or_null(text: &str) -> Value {
    if text.is_empty() { Value::Null } else { text.into() }
}

/// pushPath: where a file lies, or why it does not
pub fn path(had: &Had) -> &str {
    match had {
        Ok(path) => path,
        Err(Why::Off) => "(File not included. Change data exporting settings to download.)",
        Err(Why::Large) => "(File exceeds maximum size. Change data exporting settings to download.)",
        Err(Why::Lost | Why::Timer) => "(File unavailable, please try again later)",
    }
}

/// ParseText: one part after the other. What begins inside of a part that
/// stands already is left out, as there.
fn parts(text: &str, entities: &[Entity]) -> Vec<Value> {
    let mut order: Vec<&Entity> = entities.iter().collect();
    // The longest of those that begin together is around the others.
    order.sort_by_key(|entity| (entity.range.start, std::cmp::Reverse(entity.range.end)));
    let (mut list, mut at) = (Vec::new(), 0);
    let plain = |from: usize, to: usize| {
        let text = text.get(from..to).filter(|text| !text.is_empty())?;
        Some(json!({ "type": "plain", "text": text }))
    };
    for Entity { range, kind } in order {
        let Some(words) = text.get(range.clone()).filter(|words| !words.is_empty() && range.start >= at) else { continue };
        list.extend(plain(at, range.start));
        at = range.end;
        let (name, more) = match kind {
            Kind::Bold => ("bold", None),
            Kind::Italic => ("italic", None),
            Kind::Underline => ("underline", None),
            Kind::Strike => ("strikethrough", None),
            Kind::Spoiler => ("spoiler", None),
            Kind::Code => ("code", None),
            Kind::Pre(language) => ("pre", Some(("language", language.to_string().into()))),
            Kind::Quote(folded) => ("blockquote", Some(("collapsed", (*folded).into()))),
            Kind::Custom(id) => ("custom_emoji", Some(("document_id", id.to_string().into()))),
            Kind::Link(link) => match link {
                Link::Url(_) => ("link", None),
                Link::Hidden(url) => ("text_link", Some(("href", url.as_str().into()))),
                Link::Mention(_) => ("mention", None),
                Link::User(id) => ("mention_name", Some(("user_id", (*id).into()))),
                Link::Tag(tag) => (if tag.starts_with('$') { "cashtag" } else { "hashtag" }, None),
                Link::Command(_) => ("bot_command", None),
                Link::Email(_) => ("email", None),
                Link::Phone(_) => ("phone", None),
                Link::Time(_) => ("unknown", None),
            },
        };
        let mut part = json!({ "type": name, "text": words });
        if let Some((key, value)) = more {
            part[key] = value;
        }
        list.push(part);
    }
    list.extend(plain(at, text.len()));
    list
}

/// SerializeText: plain text is a string, and any other one is a list where
/// the plain parts are strings.
fn words(parts: &[Value]) -> Value {
    let short = |part: &Value| if part["type"] == "plain" { part["text"].clone() } else { part.clone() };
    match parts {
        [] => "".into(),
        [one] if one["type"] == "plain" => one["text"].clone(),
        parts => parts.iter().map(short).collect(),
    }
}

/// HistoryMessageMarkupButton::TypeToString and what goes with it
fn button(button: &model::Button) -> Value {
    let (kind, data) = match &button.press {
        Press::Text(_) => ("default", None),
        Press::Url(url) => ("url", Some(url)),
        Press::Login { url, .. } => ("auth", Some(url)),
        Press::Callback(data) => ("callback", Some(data)),
        Press::Secret(data) => ("callback_with_password", Some(data)),
        Press::Copy(text) => ("copy_text", Some(text)),
        Press::User(_) => ("user_profile", None),
        Press::Phone => ("request_phone", None),
        Press::Place => ("request_location", None),
        Press::Poll { .. } => ("request_poll", None),
        Press::Hand { .. } => ("request_peer", None),
        // The program puts it under the message itself, and Telegram Desktop has
        // no name for it.
        Press::Suggest(_) => ("suggested_post", None),
        Press::App(url) => ("web_view", Some(url)),
        Press::KeyboardApp { url, .. } => ("simple_web_view", Some(url)),
        Press::Buy => ("buy", None),
        Press::Game => ("game", None),
        Press::Inline { question, to } => (if to.is_some() { "switch_inline" } else { "switch_inline_same" }, Some(question)),
    };
    let mut made = json!({ "type": kind, "text": button.text });
    match (&button.press, data) {
        // Base64UrlEncoding without the signs at the end
        (Press::Callback(data) | Press::Secret(data), _) => {
            made["dataBase64"] = data.replace('+', "-").replace('/', "_").trim_end_matches('=').into();
            made["data"] = "".into();
        }
        (_, Some(data)) if !data.is_empty() => made["data"] = data.as_str().into(),
        _ => {}
    }
    made
}

/// SerializeMessage
pub fn message(Entry { message: m, file, more }: &Entry) -> Value {
    let mut all = Map::new();
    let service = m.service.is_some();
    all.insert("id".into(), number(m.id).into());
    all.insert("type".into(), if service { "service" } else { "message" }.into());
    put_date(&mut all, "date", m.date);
    if m.edited != 0 {
        put_date(&mut all, "edited", m.edited);
    }
    let mut put = |key: &str, value: Value| drop(all.insert(key.into(), value));
    if m.sender_id != 0 {
        let who = if service { "actor" } else { "from" };
        put(who, or_null(&m.sender));
        put(&format!("{who}_id"), peer(m.sender_id).into());
    }
    if m.kept {
        put("skipped", "(Copying of this message is not allowed.)".into());
    }
    if !service {
        if !m.signature.is_empty() {
            put("author", m.signature.as_str().into());
        }
        if let Some(origin) = &m.origin {
            put("forwarded_from", or_null(&origin.name));
            if origin.id != 0 {
                put("forwarded_from_id", peer(origin.id).into());
            }
        }
        if let Some(reply) = m.reply.as_ref().filter(|reply| reply.message_id != 0) {
            put("reply_to_message_id", number(reply.message_id).into());
        }
        if !m.via.is_empty() {
            put("via_bot", format!("@{}", m.via).into());
        }
    }
    let file = file.as_ref().map(path);
    if let Some(media) = &m.media {
        let photo = media.kind == MediaKind::Photo;
        if let Some(file) = file {
            put(if photo { "photo" } else { "file" }, file.into());
        }
        let kind = match media.kind {
            MediaKind::Photo => None,
            MediaKind::Sticker => Some("sticker"),
            MediaKind::Video => Some("video_file"),
            MediaKind::Gif => Some("animation"),
            MediaKind::Circle => Some("video_message"),
        };
        if let Some(kind) = kind {
            put("media_type", kind.into());
        }
        if let Some(clip) = media.clip {
            put("duration_seconds", clip.seconds.into());
        }
        put("width", (media.width as i64).into());
        put("height", (media.height as i64).into());
    }
    if let Some(card) = &m.card {
        if let Some(file) = file {
            put("file", file.into());
        }
        match &card.kind {
            CardKind::Voice { seconds, .. } => {
                put("media_type", "voice_message".into());
                put("duration_seconds", (*seconds).into());
            }
            CardKind::Document { name, .. } => {
                put("file_name", name.as_str().into());
                put("file_size", card.size.into());
            }
            CardKind::Song { name, seconds, .. } => {
                put("media_type", "audio_file".into());
                put("title", name.as_str().into());
                put("duration_seconds", (*seconds).into());
            }
            CardKind::Place { latitude, longitude, title, about, .. } => {
                if !title.is_empty() {
                    put("place_name", title.as_str().into());
                    put("address", about.as_str().into());
                }
                put("location_information", json!({ "latitude": latitude, "longitude": longitude }));
            }
            CardKind::Contact { name, phone, .. } => {
                put("contact_information", json!({ "first_name": name, "last_name": "", "phone_number": phone }));
            }
            CardKind::Call { .. } => {}
        }
    }
    if let Some(poll) = &m.poll {
        let answers = poll.options.iter().map(|one| json!({ "text": one.text, "voters": one.votes, "chosen": one.chosen }));
        let answers: Vec<Value> = answers.collect();
        put("poll", json!({ "question": poll.question, "closed": poll.closed, "total_voters": poll.total, "answers": answers }));
    }
    if let Some(tasks) = &m.tasks {
        let list: Vec<Value> = tasks.list.iter().map(|task| json!({ "text": task.text, "id": task.id, "completed": task.done })).collect();
        put("todo_list", json!({
            "title": tasks.title,
            "others_can_append": tasks.open,
            "others_can_complete": tasks.shared,
            "answers": list,
        }));
    }
    for (key, value) in more {
        put(key, value.clone());
    }
    // Telegram Desktop says nothing else about what it does not know.
    if service {
        put("action_text", m.text.as_str().into());
        put("text", "".into());
        put("text_entities", json!([]));
    } else {
        let parts = parts(&m.text, &m.entities);
        put("text", words(&parts));
        put("text_entities", parts.into());
    }
    if !m.buttons.is_empty() {
        put("inline_bot_buttons", m.buttons.iter().map(|row| row.iter().map(button).collect::<Value>()).collect());
    }
    if !m.reactions.is_empty() {
        let list = m.reactions.iter().map(|reaction| match &reaction.kind {
            ReactionKind::Emoji(emoji) => json!({ "type": "emoji", "count": reaction.count, "emoji": emoji }),
            ReactionKind::Custom(id) => json!({ "type": "custom_emoji", "count": reaction.count, "document_id": id.to_string() }),
            ReactionKind::Paid => json!({ "type": "paid", "count": reaction.count }),
        });
        put("reactions", list.collect());
    }
    Value::Object(all)
}

/// `messageChatSetTheme` as `chat_set_theme`, for what has no name in Telegram
/// Desktop either
fn snake(kind: &str) -> String {
    let mut name = String::new();
    for ch in kind.strip_prefix("message").unwrap_or(kind).chars() {
        if ch.is_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.extend(ch.to_lowercase());
    }
    name
}

/// What a message tells beside what the chat shows of it: the sizes and the
/// kinds of its files, and what has been done in the chat.
pub fn more(m: &types::Message, name: &dyn Fn(i64) -> String) -> Map<String, Value> {
    use MessageContent::*;
    let names = |ids: &[i64]| -> Value { ids.iter().map(|id| or_null(&name(*id))).collect() };
    let film = |name: &str, file: &types::File, mime: &str| {
        json!({ "file_name": name, "file_size": file.size, "mime_type": mime })
    };
    let action = |name: &str| json!({ "action": name });
    let mut told = match &m.content {
        MessagePhoto(c) => {
            let size = c.photo.sizes.last();
            let size = size.map(|size| json!({ "photo_file_size": size.photo.size, "width": size.width, "height": size.height }));
            size.unwrap_or_default()
        }
        MessageVideo(c) => film(&c.video.file_name, &c.video.video, &c.video.mime_type),
        MessageAnimation(c) => film(&c.animation.file_name, &c.animation.animation, &c.animation.mime_type),
        MessageDocument(c) => film(&c.document.file_name, &c.document.document, &c.document.mime_type),
        MessageAudio(c) => {
            let mut song = film(&c.audio.file_name, &c.audio.audio, &c.audio.mime_type);
            song["performer"] = c.audio.performer.as_str().into();
            song["title"] = c.audio.title.as_str().into();
            song
        }
        MessageVoiceNote(c) => json!({ "file_size": c.voice_note.voice.size, "mime_type": c.voice_note.mime_type }),
        MessageVideoNote(c) => json!({ "file_size": c.video_note.video.size, "mime_type": "video/mp4" }),
        MessageSticker(c) => json!({ "file_size": c.sticker.sticker.size, "sticker_emoji": c.sticker.emoji }),
        MessageLocation(c) if c.live_period > 0 => json!({ "live_location_period_seconds": c.live_period }),
        MessageContact(c) => {
            let c = &c.contact;
            let mut person = json!({ "first_name": c.first_name, "last_name": c.last_name, "phone_number": c.phone_number });
            if !c.vcard.is_empty() {
                person["vcard"] = c.vcard.as_str().into();
            }
            json!({ "contact_information": person })
        }
        MessageGame(c) => json!({ "game_title": c.game.title, "game_description": c.game.description }),
        MessageInvoice(c) => json!({ "invoice_information": {
            "title": c.product_info.title,
            "description": c.product_info.description.text,
            "amount": c.total_amount,
            "currency": c.currency,
        } }),
        MessageDice(c) => json!({ "dice": { "emoji": c.emoji, "value": c.value } }),
        MessageStory(c) => json!({ "story": { "from_id": peer(c.story_poster_chat_id), "id": c.story_id } }),
        MessagePaidMedia(c) => json!({ "paid_stars_amount": c.star_count }),
        MessageCall(c) => json!({
            "action": "phone_call",
            "duration_seconds": c.duration,
            "discard_reason": match c.discard_reason {
                CallDiscardReason::Declined => "busy",
                CallDiscardReason::Disconnected => "disconnect",
                CallDiscardReason::HungUp => "hangup",
                CallDiscardReason::Missed => "missed",
                CallDiscardReason::UpgradeToGroupCall(_) => "migrate_conference_all",
                CallDiscardReason::Empty => "",
            },
        }),
        MessageGroupCall(c) => json!({
            "action": "conference_call", "duration_seconds": c.duration, "is_active": c.is_active, "is_missed": c.was_missed,
        }),
        MessageBasicGroupChatCreate(c) => json!({ "action": "create_group", "title": c.title, "members": names(&c.member_user_ids) }),
        MessageSupergroupChatCreate(c) => json!({ "action": "create_channel", "title": c.title }),
        MessageChatChangeTitle(c) => json!({ "action": "edit_group_title", "title": c.title }),
        MessageChatChangePhoto(_) => action("edit_group_photo"),
        MessageChatDeletePhoto => action("delete_group_photo"),
        MessageChatAddMembers(c) => json!({ "action": "invite_members", "members": names(&c.member_user_ids) }),
        MessageChatDeleteMember(c) => json!({ "action": "remove_members", "members": names(&[c.user_id]) }),
        MessageChatJoinByLink => action("join_group_by_link"),
        MessageChatJoinByRequest => action("join_group_by_request"),
        MessageChatUpgradeTo(_) => action("migrate_to_supergroup"),
        MessageChatUpgradeFrom(c) => json!({ "action": "migrate_from_group", "title": c.title }),
        MessagePinMessage(c) => json!({ "action": "pin_message", "message_id": number(c.message_id) }),
        MessageScreenshotTaken => action("take_screenshot"),
        MessageGameScore(c) => {
            json!({ "action": "score_in_game", "game_message_id": number(c.game_message_id), "score": c.score })
        }
        MessagePaymentSuccessful(c) => json!({
            "action": "send_payment", "amount": c.total_amount, "currency": c.currency,
            "invoice_message_id": number(c.invoice_message_id),
        }),
        MessagePaymentRefunded(c) => {
            let id = sender_id(&c.owner_id);
            json!({
                "action": "refunded_payment", "amount": c.total_amount, "currency": c.currency,
                "peer_name": or_null(&name(id)), "peer_id": peer(id),
            })
        }
        MessageContactRegistered => action("joined_telegram"),
        MessageProximityAlertTriggered(c) => {
            let (from, to) = (sender_id(&c.traveler_id), sender_id(&c.watcher_id));
            json!({
                "action": "proximity_reached", "from": or_null(&name(from)), "from_id": peer(from),
                "to": or_null(&name(to)), "to_id": peer(to), "distance": c.distance,
            })
        }
        MessageVideoChatStarted(_) => action("group_call"),
        MessageVideoChatEnded(c) => json!({ "action": "group_call", "duration": c.duration }),
        MessageVideoChatScheduled(c) => json!({ "action": "group_call_scheduled", "schedule_date": c.start_date }),
        MessageInviteVideoChatParticipants(c) => json!({ "action": "invite_to_group_call", "members": names(&c.user_ids) }),
        MessageChatSetMessageAutoDeleteTime(c) => json!({ "action": "set_messages_ttl", "period": c.message_auto_delete_time }),
        MessageChatSetTheme(c) => {
            let mut told = action("edit_chat_theme");
            if let Some(ChatTheme::Emoji(theme)) = &c.theme {
                told["emoticon"] = theme.name.as_str().into();
            }
            told
        }
        MessageForumTopicCreated(c) => json!({ "action": "topic_created", "title": c.name }),
        MessageForumTopicEdited(c) => json!({ "action": "topic_edit", "new_title": c.name }),
        MessageSuggestProfilePhoto(_) => action("suggest_profile_photo"),
        MessageWebAppDataSent(c) => json!({ "action": "send_webview_data", "button_text": c.button_text }),
        MessageGiftedPremium(c) => {
            json!({ "action": "send_premium_gift", "amount": c.amount, "currency": c.currency, "days": c.day_count })
        }
        MessageChatBoost(c) => json!({ "action": "boost_apply", "boosts": c.boost_count }),
        MessagePaidMessagesRefunded(c) => {
            json!({ "action": "paid_messages_refund", "messages_count": c.message_count, "stars_count": c.star_count })
        }
        MessagePaidMessagePriceChanged(c) => {
            json!({ "action": "paid_messages_price_change", "price_stars": c.paid_message_star_count })
        }
        MessageCustomServiceAction(c) => json!({ "information_text": c.text }),
        MessageText(_) | MessageVenue(_) | MessageLocation(_) | MessagePoll(_) | MessageChecklist(_) | MessageAnimatedEmoji(_) => {
            Value::Null
        }
        // Whatever it is, its kind is told.
        other => match serde_json::to_value(other).unwrap_or_default()["@type"].as_str() {
            Some(kind) => action(&snake(kind)),
            None => Value::Null,
        },
    };
    let hidden = match &m.content {
        MessagePhoto(c) => c.has_spoiler,
        MessageVideo(c) => c.has_spoiler,
        MessageAnimation(c) => c.has_spoiler,
        _ => false,
    };
    if hidden {
        told["media_spoiler"] = true.into();
    }
    let mut told = match told {
        Value::Object(told) => told,
        _ => Map::new(),
    };
    if let Some(MessageReplyTo::Message(reply)) = &m.reply_to
        && reply.chat_id != m.chat_id
        && reply.chat_id != 0
    {
        told.insert("reply_to_peer_id".into(), peer(reply.chat_id).into());
    }
    told
}

/// What a chat is called in the file
fn sort(sort: Sort) -> &'static str {
    match sort {
        Sort::Saved => "saved_messages",
        Sort::Replies => "replies",
        Sort::Codes => "verification_codes",
        Sort::Person => "personal_chat",
        Sort::Bot => "bot_chat",
        Sort::Group => "private_group",
        Sort::Supergroup => "private_supergroup",
        Sort::OpenGroup => "public_supergroup",
        Sort::Channel => "private_channel",
        Sort::OpenChannel => "public_channel",
    }
}

/// The file while it is written: an object of sections, one of which may be
/// open and hold a list.
pub struct Book<W: Write> {
    to: W,
    /// What closes each open level, and whether something stands there already
    levels: Vec<(char, bool)>,
}

impl<W: Write> Book<W> {
    pub fn new(to: W) -> Self {
        Self { to, levels: Vec::new() }
    }

    fn next(&mut self, key: Option<&str>) -> io::Result<()> {
        let deep = self.levels.len();
        if let Some((_, had)) = self.levels.last_mut() {
            write!(self.to, "{}\n{:deep$}", if *had { "," } else { "" }, "")?;
            *had = true;
        }
        match key {
            Some(key) => write!(self.to, "{}: ", Value::from(key)),
            None => Ok(()),
        }
    }

    /// A whole value: under a name in an object, and without one in a list
    pub fn put(&mut self, key: Option<&str>, value: &Value) -> io::Result<()> {
        match value {
            Value::Object(map) if !map.is_empty() => {
                self.open(key, '{')?;
                for (key, value) in map {
                    self.put(Some(key), value)?;
                }
                self.close()
            }
            Value::Array(list) if !list.is_empty() => {
                self.open(key, '[')?;
                for value in list {
                    self.put(None, value)?;
                }
                self.close()
            }
            value => {
                self.next(key)?;
                write!(self.to, "{value}")
            }
        }
    }

    /// Begins a chat, after which its messages come one by one.
    pub fn talk(&mut self, about: &About) -> io::Result<()> {
        self.open(None, '{')?;
        // pushes no name for these three
        if !matches!(about.sort, Sort::Saved | Sort::Replies | Sort::Codes) {
            self.put(Some("name"), &or_null(&about.name))?;
        }
        self.put(Some("type"), &sort(about.sort).into())?;
        self.put(Some("id"), &bare(about.id).into())?;
        if about.mine {
            self.put(Some("only_my_messages"), &true.into())?;
        }
        self.open(Some("messages"), '[')
    }

    /// Ends it. `cut` when not all of its messages are there.
    pub fn talked(&mut self, cut: bool) -> io::Result<()> {
        self.close()?;
        if cut {
            self.put(Some("not_finished"), &true.into())?;
        }
        self.close()
    }

    pub fn open(&mut self, key: Option<&str>, sign: char) -> io::Result<()> {
        self.next(key)?;
        self.levels.push((if sign == '{' { '}' } else { ']' }, false));
        write!(self.to, "{sign}")
    }

    pub fn close(&mut self) -> io::Result<()> {
        let Some((sign, _)) = self.levels.pop() else { return Ok(()) };
        write!(self.to, "\n{:1$}{sign}", "", self.levels.len())
    }

    pub fn close_all(&mut self) -> io::Result<()> {
        while !self.levels.is_empty() {
            self.close()?;
        }
        Ok(())
    }

    pub fn done(mut self) -> io::Result<()> {
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::Message;
    use crate::telegram::model::{Button, ButtonLook, Origin, Poll, PollChoice, Reaction};

    fn written(make: impl FnOnce(&mut Book<&mut Vec<u8>>) -> io::Result<()>) -> String {
        let mut bytes = Vec::new();
        make(&mut Book::new(&mut bytes)).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    fn entry(message: Message) -> Entry {
        Entry { message, file: None, more: Map::new() }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let text = "раз \"два\" <b>\n\u{0}\u{2028} 😀 три";
        let bold = text.find("😀").unwrap();
        let asked = Poll {
            question: "a?".into(),
            options: vec![PollChoice { text: "b".into(), votes: 2, percent: 100, chosen: true }],
            total: 2,
            anonymous: true,
            closed: false,
            multiple: false,
            quiz: None,
        };
        let entries = [
            Entry {
                file: Some(Ok("photos/a.jpg".into())),
                ..entry(Message {
                    id: 7 << 20,
                    sender_id: -1_000_000_000_123,
                    sender: "Канал \"К\"".into(),
                    text: text.into(),
                    date: 1_600_000_000,
                    entities: vec![Entity { range: bold..bold + 4, kind: Kind::Bold }],
                    media: Some(model::demo_media(MediaKind::Photo)),
                    origin: Some(Origin { id: 5, name: String::new() }),
                    ..Message::default()
                })
            },
            entry(Message {
                id: 8 << 20,
                sender_id: -44,
                poll: Some(asked),
                buttons: vec![vec![Button { text: "x".into(), look: ButtonLook::Usual, press: Press::Callback("+/8=".into()) }]],
                reactions: vec![Reaction { kind: ReactionKind::Custom(9), count: 3, chosen: false }],
                ..Message::default()
            }),
        ];
        let about = About { id: -1_000_000_000_123, name: "Канал".into(), sort: Sort::OpenChannel, mine: false };
        let file = written(|book| {
            book.open(None, '{')?;
            book.put(Some("about"), &"x".into())?;
            book.open(Some("chats"), '{')?;
            book.open(Some("list"), '[')?;
            for cut in [true, false] {
                book.talk(&about)?;
                for entry in &entries {
                    book.put(None, &message(entry))?;
                }
                book.talked(cut)?;
            }
            book.close()?;
            book.close()?;
            book.close()
        });
        let read: Value = serde_json::from_str(&file).unwrap();
        let chats = read["chats"]["list"].as_array().unwrap();
        assert_eq!(chats.len(), 2);
        assert!(chats[0]["not_finished"] == true && chats[1]["not_finished"].is_null());
        assert_eq!((&chats[0]["id"], &chats[0]["type"]), (&json!(123), &json!("public_channel")));
        let first = &chats[1]["messages"][0];
        assert_eq!((&first["id"], &first["from_id"]), (&json!(7), &json!("channel123")));
        assert_eq!((&first["photo"], &first["forwarded_from"]), (&json!("photos/a.jpg"), &Value::Null));
        assert_eq!(first["date_unixtime"], "1600000000");
        // The parts together are the whole text.
        let parts = first["text_entities"].as_array().unwrap();
        let whole: String = parts.iter().filter_map(|part| part["text"].as_str()).collect();
        assert_eq!(whole, text);
        assert_eq!(first["text"][1], json!({ "type": "bold", "text": "😀" }));
        let second = &chats[0]["messages"][1];
        assert_eq!(second["poll"]["answers"][0], json!({ "text": "b", "voters": 2, "chosen": true }));
        assert_eq!(second["inline_bot_buttons"][0][0]["dataBase64"], "-_8");
        assert_eq!(second["reactions"][0]["document_id"], "9");
        assert_eq!((&second["from"], &second["from_id"], &second["text"]), (&Value::Null, &json!("chat44"), &json!("")));
        // One space for a level, as Telegram Desktop has it
        assert!(file.contains("\n    \"type\": \"public_channel\""), "{file}");
    }

    #[test]
    fn an_empty_list_is_closed_too() {
        let file = written(|book| {
            book.open(None, '{')?;
            book.open(Some("a"), '[')?;
            book.close()?;
            book.put(Some("b"), &1.into())?;
            book.close()
        });
        assert_eq!(serde_json::from_str::<Value>(&file).unwrap(), json!({ "a": [], "b": 1 }));
    }

    #[test]
    fn parts_never_overlap() {
        let of = |from, to, kind| Entity { range: from..to, kind };
        let crossed = [of(2, 6, Kind::Italic), of(0, 4, Kind::Bold), of(0, 2, Kind::Code), of(7, 99, Kind::Code)];
        let list = parts("abcdefgh", &crossed);
        assert_eq!(list, [json!({ "type": "bold", "text": "abcd" }), json!({ "type": "plain", "text": "efgh" })]);
        assert_eq!(words(&parts("ab", &[])), json!("ab"));
        assert_eq!(snake("messageChatSetTheme"), "chat_set_theme");
    }
}
