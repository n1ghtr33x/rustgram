//! Calls of groups: video chats in groups and broadcasts in channels. What the
//! user sees of them is in `group_view`, the sound itself in `call_helper`.

use crate::kit::lang::{say, tf};
use crate::{
    calls::link_call::Step,
    calls::call_video::{OWN, Picture, THEIRS},
    calls::call_view::{Films, Images},
    calls::call::{Awake, Helper, Tune, tune},
    kit::boxes::Dialog,
    kit::lang::t,
    calls::loudness::{self, Heard, Own},
    stickers::panel::EmojiRow,
    telegram::model::{self, ChatKind},
    ui::Rustgram,
};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{Context, Pixels, Point, Window};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tdlib_rs::{
    enums::{self, GroupCallVideoQuality, InputGroupCall, MessageSender},
    functions, types,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SPACE};

/// What is known about the call of a chat, joined or not
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub title: String,
    pub count: i32,
    /// When it is going to begin, or zero
    pub start: i64,
    /// Whether the user wants to be told then
    pub remind: bool,
    pub active: bool,
    pub joined: bool,
    pub lost: bool,
    pub manages: bool,
    /// Whether the user may show something
    pub films: bool,
    /// Whether it comes from a program for broadcasts
    pub stream: bool,
    /// Whether newcomers have to be allowed to speak, and may that be changed
    pub quiet: bool,
    pub may_quiet: bool,
    /// Whether people may write there, may the user, and may the user change that
    pub words: bool,
    pub may_write: bool,
    pub may_words: bool,
    /// Who has spoken last, and whether they speak now
    pub recent: Vec<(i64, bool)>,
    /// Whether an administrator records it, and the pictures too
    pub recorded: bool,
    pub filmed: bool,
    /// For calls by link: the link, whether the user has made it, who has its
    /// keys, and what everybody sees if nobody listens in
    pub link: String,
    pub owned: bool,
    pub keys: Vec<i64>,
    pub emojis: Vec<String>,
}

impl Info {
    fn read(call: &types::GroupCall) -> Self {
        Self {
            title: call.title.clone(),
            count: call.participant_count,
            start: call.scheduled_start_date as i64,
            remind: call.enabled_start_notification,
            active: call.is_active,
            joined: call.is_joined,
            lost: call.need_rejoin,
            manages: call.can_be_managed,
            films: call.can_enable_video,
            stream: call.is_rtmp_stream,
            quiet: call.mute_new_participants,
            may_quiet: call.can_toggle_mute_new_participants,
            words: call.are_messages_allowed,
            may_write: call.can_send_messages,
            may_words: call.can_toggle_are_messages_allowed,
            recent: call.recent_speakers.iter().map(|one| (sender(&one.participant_id), one.is_speaking)).collect(),
            recorded: call.record_duration > 0,
            filmed: call.is_video_recorded,
            link: call.invite_link.clone(),
            owned: call.is_owned,
            // These come on their own.
            keys: Vec::new(),
            emojis: Vec::new(),
        }
    }
}

/// The camera or the screen of somebody
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub name: String,
    groups: Value,
    /// Its last picture stays, for a while nothing comes.
    pub paused: bool,
}

impl Film {
    fn read(info: &Option<types::GroupCallParticipantVideoInfo>) -> Option<Self> {
        let info = info.as_ref()?;
        let group = |group: &types::GroupCallVideoSourceGroup| {
            json!({ "semantics": group.semantics, "sources": group.source_ids })
        };
        let groups = info.source_groups.iter().map(group).collect();
        Some(Self { name: info.endpoint_id.clone(), groups, paused: info.is_paused })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// A person, or a chat that speaks for itself
    pub id: i64,
    pub source: i32,
    /// The sound of their screen
    pub screen_source: i32,
    pub about: String,
    pub me: bool,
    pub speaking: bool,
    pub hand: bool,
    pub muted: bool,
    /// Muted, but able to speak whenever they want
    pub free: bool,
    /// Muted for the user alone
    pub silenced: bool,
    /// In hundredths of a percent
    pub volume: i32,
    /// What the user may do with them: mute and unmute for all, or only here
    pub may: [bool; 4],
    pub camera: Option<Film>,
    pub screen: Option<Film>,
    /// The higher, the closer to the top
    pub order: String,
}

impl Member {
    fn read(raw: &types::GroupCallParticipant) -> Self {
        Self {
            id: sender(&raw.participant_id),
            source: raw.audio_source_id,
            screen_source: raw.screen_sharing_audio_source_id,
            about: raw.bio.clone(),
            me: raw.is_current_user,
            speaking: raw.is_speaking,
            hand: raw.is_hand_raised,
            muted: raw.is_muted_for_all_users,
            free: raw.can_unmute_self,
            silenced: raw.is_muted_for_current_user,
            volume: raw.volume_level,
            may: [
                raw.can_be_muted_for_all_users,
                raw.can_be_unmuted_for_all_users,
                raw.can_be_muted_for_current_user,
                raw.can_be_unmuted_for_current_user,
            ],
            camera: Film::read(&raw.video_info),
            screen: Film::read(&raw.screen_sharing_video_info),
            order: raw.order.clone(),
        }
    }

    pub fn films(&self) -> impl Iterator<Item = &Film> {
        self.screen.iter().chain(&self.camera)
    }

    /// Whether they are heard now. Who holds a key to speak stays muted for
    /// the server, as `Rustgram::room_talk` does.
    pub fn speaks(&self) -> bool {
        self.speaking && (!self.muted || self.free)
    }
}

/// So many films are watched at once.
/// ponytail: Telegram Desktop has no limit but that of the server, which is 30.
/// The more there are, the smaller the helper makes them, see `Outlet::put_frame`.
const MOST: usize = 16;

/// What is watched: the pinned film alone, or as many as there is room for.
/// Those that are watched already keep their places.
fn choose(members: &[Member], before: &[Film], pinned: Option<&str>, blind: bool) -> Vec<Film> {
    let films = || members.iter().filter(|m| !m.me).flat_map(Member::films);
    if let Some(film) = pinned.and_then(|name| films().find(|film| film.name == name)) {
        return vec![film.clone()];
    }
    if blind {
        return Vec::new();
    }
    let old = |film: &Film| before.iter().any(|old| old.name == film.name);
    let kept = before.iter().filter_map(|old| films().find(|film| film.name == old.name));
    kept.chain(films().filter(|film| !old(film))).take(MOST).cloned().collect()
}

/// confirmLeaveCurrent: from a call of two, or from a video chat that is in a
/// channel or not, to one that is
fn leaves(from: Option<bool>, to: bool) -> &'static str {
    match (from, to) {
        (None, true) => "lng_call_leave_to_other_sure_channel",
        (None, _) => "lng_call_leave_to_other_sure",
        (Some(true), true) => "lng_group_call_leave_channel_to_other_sure_channel",
        (Some(true), _) => "lng_group_call_leave_channel_to_other_sure",
        (_, true) => "lng_group_call_leave_to_other_sure_channel",
        _ => "lng_group_call_leave_to_other_sure",
    }
}

/// When a call begins that is not going on yet
pub fn begins(date: i64) -> String {
    say("own_starts", &[("to_lowercase", &model::day_label(date).to_lowercase()), ("value", &model::clock(date))])
}

/// The words about a recording that has begun or ended, in a broadcast or not
pub fn recording(begun: bool, filmed: bool, channel: bool) -> &'static str {
    match (begun, channel) {
        (true, true) => "lng_group_call_recording_started_channel",
        (true, _) if filmed => "lng_group_call_recording_started_video",
        (true, _) => "lng_group_call_recording_started",
        (false, true) => "lng_group_call_recording_stopped_channel",
        (false, _) => "lng_group_call_recording_stopped",
    }
}

/// kSpacePushToTalkDelay
const TALK_ENDS: Duration = Duration::from_millis(250);

/// Whether the space bar is down. This also ends when the window has lost the
/// keyboard meanwhile and hears nothing of the key any more.
fn is_space_held() -> bool {
    // SAFETY: a plain question about a key.
    unsafe { GetAsyncKeyState(VK_SPACE.0 as i32) < 0 }
}

pub fn sender(id: &MessageSender) -> i64 {
    match id {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

pub fn sender_of(id: i64) -> MessageSender {
    if id > 0 {
        MessageSender::User(types::MessageSenderUser { user_id: id })
    } else {
        MessageSender::Chat(types::MessageSenderChat { chat_id: id })
    }
}

/// Puts somebody into the list, or takes them out.
fn place(members: &mut Vec<Member>, member: Member) {
    members.retain(|known| known.id != member.id);
    if !member.order.is_empty() {
        members.push(member);
        members.sort_by(|a, b| b.order.cmp(&a.order).then(a.id.cmp(&b.id)));
    }
}

/// How loud everybody is to be, by the numbers of their sound
fn volumes(members: &[Member]) -> Value {
    let volume = |m: &Member| if m.silenced { 0. } else { m.volume as f64 / 10_000. };
    let named = members.iter().filter(|m| !m.me && volume(m) != 1.);
    let sources = named.flat_map(|m| [m.source, m.screen_source].map(|source| (source, volume(m))));
    let known = sources.filter(|(source, _)| *source != 0);
    known.map(|(source, volume)| (source.to_string(), json!(volume))).collect::<serde_json::Map<_, _>>().into()
}

/// Whose sound is whose, which calls by link have to know to open it
fn voices(members: &[Member]) -> Value {
    let named = members.iter().filter(|m| !m.me);
    let mut pairs: Vec<_> = named.flat_map(|m| [(m.id, m.source), (m.id, m.screen_source)]).collect();
    pairs.retain(|(_, source)| *source != 0);
    pairs.sort();
    json!(pairs)
}

/// The call of a group that the user has joined
pub struct Group {
    /// Zero while the number of a call by link is not known yet
    pub room: i32,
    /// Zero for a call by link
    pub chat: i64,
    /// How to come into a call by link
    pub way: Option<InputGroupCall>,
    /// As whom the user is there, and who they may be
    pub who: i64,
    pub may_be: Vec<i64>,
    /// It is planned and has not begun: only its panel is there.
    pub waits: bool,
    /// Nothing is broadcast: emptyRtmp
    pub empty: bool,
    /// When the last picture of a broadcast came
    filmed: Instant,
    /// Who is called into it now, and the message that asks them
    pub rings: Vec<Ring>,
    /// The number for those who seal and open
    sealed: Arc<AtomicI32>,
    voices: Value,
    /// Who came before the number was known
    early: Vec<(i32, Member)>,
    pub connected: bool,
    /// Whether it was connected before
    joined: bool,
    /// The sound of connecting
    tune: Option<Tune>,
    pub muted: bool,
    /// The space bar is held: heard for a moment though `muted`
    pub talking: bool,
    /// Requests to be heard or not that Telegram has not answered yet
    asking: u32,
    /// Only the strip is shown.
    pub small: bool,
    pub members: Vec<Member>,
    helper: Option<Helper>,
    volumes: Value,
    /// Whether it is listened to in pieces, which allows no speaking
    pub pieces: bool,
    /// How often the connection was lost in a row
    lost: u32,
    /// Answers for an older helper are of no use.
    pub number: u64,
    /// The own camera, and beside it a screen or a window
    pub showing: Option<String>,
    pub sharing: Option<String>,
    pub films: Arc<Films>,
    pub shown: Images,
    pub watching: Vec<Film>,
    /// The name of the film that is watched alone
    pub pinned: Option<String>,
    /// Whether the list stands beside the film in a wide window
    pub column: bool,
    /// The voices of the members, and the own one in the button of the microphone
    pub heard: HashMap<i64, Rc<RefCell<Heard>>>,
    pub own: Rc<RefCell<Own>>,
    /// The user wants to see no film.
    blind: bool,
    _awake: Option<Awake>,
    /// The menu of somebody, and the one of the call
    pub menu: Option<(i64, Point<Pixels>)>,
    pub more: Option<Point<Pixels>>,
    /// What people have written, and the field for writing
    pub words: Vec<crate::calls::room_chat::Word>,
    pub field: gpui::Entity<crate::kit::input::TextInput>,
    pub scroll: gpui::ScrollHandle,
    /// The rows of the emoji for that field, while they are shown
    pub smiles: Option<(Rc<Vec<EmojiRow>>, gpui::ListState)>,
}

/// Somebody who is called in: Rustgram::call_in
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub user: i64,
    pub chat: i64,
    pub message: i64,
}

impl Group {
    pub fn me(&self) -> Option<&Member> {
        self.members.iter().find(|member| member.me)
    }

    /// Whether nobody hears the user
    pub fn silent(&self) -> bool {
        self.muted && !self.talking
    }

    /// Whether an administrator has to allow the user to speak
    pub fn forbidden(&self) -> bool {
        self.me().is_some_and(|me| me.muted && !me.free)
    }

    pub fn tell(&mut self, message: Value) {
        if let Some(helper) = &mut self.helper {
            helper.send(message);
        }
    }
}

/// In a group the screen has a place of its own.
fn share_message(source: &Option<String>, sound: bool) -> Value {
    let mut message = crate::calls::call_video::show_message(source, sound);
    message["screen"] = json!(true);
    message
}

pub fn failure(message: &str) -> String {
    match message {
        "GROUPCALL_FORBIDDEN" | "GROUPCALL_INVALID" => t("own_it_has_already_ended").into(),
        "GROUPCALL_ANONYMOUS_FORBIDDEN" => t("own_you_cant_join_anonymously").into(),
        "GROUPCALL_PARTICIPANTS_TOO_MUCH" => t("own_too_many_participants").into(),
        message => message.into(),
    }
}

impl Rustgram {
    fn room_client(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    /// What such a call is named in this chat
    pub fn room_word(&self, chat: i64) -> &'static str {
        match self.chat(chat).map(|chat| chat.kind) {
            None if chat == 0 => t("lng_confcall_join_title"),
            Some(ChatKind::Channel) => t("lng_admin_log_filter_voice_chats_channel"),
            _ => t("lng_menu_start_group_call_options"),
        }
    }

    /// A planned one keeps nobody from anything.
    pub fn in_room(&self) -> bool {
        self.group.as_ref().is_some_and(|group| !group.waits)
    }

    /// The call of a chat, if there is one and it is known
    pub fn room_of(&self, chat: i64) -> Option<(i32, &Info)> {
        let room = self.chat(chat)?.room;
        Some((room, self.rooms.get(&room)?)).filter(|(_, info)| info.active || info.start != 0)
    }

    /// Asks about the call of a chat. What is asked about is told of from then
    /// on, such as who speaks there.
    pub fn want_room(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(room) = self.chat(chat).map(|chat| chat.room).filter(|room| *room != 0) else { return };
        let Some(client) = self.room_client() else { return };
        cx.spawn(async move |this, cx| {
            if let Ok(enums::GroupCall::GroupCall(call)) = functions::get_group_call(room, client).await {
                let _ = this.update(cx, |this, cx| this.on_room(call, cx));
            }
        })
        .detach();
    }

    pub fn on_chat_room(&mut self, chat: i64, room: i32, cx: &mut Context<Self>) {
        let calling = self.chat_mut(chat).is_some_and(|chat| {
            (chat.room, chat.speaking) = (room, chat.speaking && chat.calling);
            chat.calling
        });
        if calling || self.selected == Some(chat) {
            self.want_room(chat, cx);
        }
        cx.notify();
    }

    pub fn on_room(&mut self, call: types::GroupCall, cx: &mut Context<Self>) {
        let speaking = call.is_active && call.recent_speakers.iter().any(|speaker| speaker.is_speaking);
        if let Some(chat) = self.chats.iter_mut().find(|chat| chat.room == call.id) {
            chat.speaking = speaking;
        }
        let mut info = Info::read(&call);
        if let Some(before) = self.rooms.get(&call.id) {
            (info.keys, info.emojis) = (before.keys.clone(), before.emojis.clone());
        }
        let before = self.rooms.insert(call.id, info.clone());
        cx.notify();
        let Some(group) = self.group.as_ref().filter(|group| group.room == call.id) else { return };
        let (chat, connected, waits) = (group.chat, group.connected, group.waits);
        let word = self.room_word(chat);
        if before.as_ref().is_some_and(|before| before.title != info.title && (connected || waits)) {
            self.room_renamed(chat, &info.title, cx);
        }
        if waits && info.start != 0 {
            return;
        }
        // The planned one has begun.
        if waits && info.active {
            self.group = None;
            return self.begin_room(call.id, chat, None, cx);
        }
        let recorded = before.as_ref().map_or(info.recorded, |before| before.recorded);
        if info.active && connected && recorded != info.recorded {
            if info.recorded {
                let _ = tune!("group_call_recording_start", None);
            }
            // What is said at the end knows only what is recorded now.
            let channel = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Channel);
            self.notify_user(t(recording(info.recorded, info.filmed, channel)).into(), cx);
        }
        if !info.active {
            self.close_room(Some(say("own_ended", &[("word", &word)])), cx);
        } else if info.lost && !before.as_ref().is_some_and(|before| before.lost) {
            self.enter_room(cx);
        } else if connected && before.is_some_and(|b| b.joined) && !info.joined && !info.lost {
            self.close_room(Some(say("own_you_are_no_longer", &[("word", &word)])), cx);
        }
    }

    pub fn on_room_member(&mut self, room: i32, raw: &types::GroupCallParticipant, cx: &mut Context<Self>) {
        let member = Member::read(raw);
        match &mut self.group {
            Some(group) if group.room == 0 => group.early.push((room, member)),
            _ => self.put_member(room, member, cx),
        }
    }

    pub fn on_room_keys(&mut self, room: i32, users: Vec<i64>, cx: &mut Context<Self>) {
        self.rooms.entry(room).or_default().keys = users;
        cx.notify();
    }

    pub fn on_room_emojis(&mut self, room: i32, emojis: Vec<String>, cx: &mut Context<Self>) {
        self.rooms.entry(room).or_default().emojis = emojis;
        cx.notify();
    }

    fn put_member(&mut self, room: i32, member: Member, cx: &mut Context<Self>) {
        let photo = self.people.get(&member.id).map(|person| person.photo);
        let Some(group) = self.group.as_mut().filter(|group| group.room == room) else { return };
        // An administrator has muted the user.
        let hushed = member.me && member.muted && !group.muted && group.asking == 0;
        let forbidden = group.forbidden();
        group.rings.retain(|ring| ring.user != member.id);
        place(&mut group.members, member);
        if hushed || group.talking && group.forbidden() {
            (group.muted, group.talking) = (true, false);
            group.tell(json!({ "mute": true }));
        }
        let allowed = forbidden && group.me().is_some() && !group.forbidden();
        let volumes = volumes(&group.members);
        if group.volumes != volumes {
            group.tell(json!({ "volumes": volumes }));
            group.volumes = volumes;
        }
        let voices = voices(&group.members);
        if group.way.is_some() && group.voices != voices {
            group.tell(json!({ "voices": voices }));
            group.voices = voices;
        }
        if hushed {
            self.notify_user(t("own_an_admin_has_muted").into(), cx);
        }
        if allowed {
            let _ = tune!("group_call_allowed", None);
            let chat = self.group.as_ref().map_or(0, |group| group.chat);
            let words = match chat {
                0 => t("lng_group_call_can_speak_here").into(),
                chat => tf("lng_group_call_can_speak", &[("chat", &self.chat_name(chat))]),
            };
            self.notify_user(words, cx);
        }
        self.want_files(&[photo.unwrap_or(0)], cx);
        self.choose_film(cx);
        cx.notify();
    }

    /// How loud some voices are now, by the numbers of their sound; the user is
    /// number zero.
    fn hear_room(&mut self, levels: &serde_json::Map<String, Value>, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        let now = Instant::now();
        for (source, level) in levels {
            let (Ok(source), Some(level)) = (source.parse::<i32>(), level.as_f64()) else { continue };
            let own = source == 0;
            let level = if own && group.silent() { 0. } else { level as f32 };
            if own {
                group.own.borrow_mut().hear(level);
            }
            let theirs = |m: &&Member| if own { m.me } else { [m.source, m.screen_source].contains(&source) };
            let Some(member) = group.members.iter().find(theirs) else { continue };
            if level >= loudness::SPEAKS {
                group.heard.entry(member.id).or_insert_with(|| Rc::new(RefCell::new(Heard::new(now))));
            }
            if let Some(heard) = group.heard.get(&member.id) {
                heard.borrow_mut().hear(level, now);
            }
        }
        // Without animations nothing shows how loud somebody is.
        if !group.small && !crate::kit::anim::STILL.load(Relaxed) {
            cx.notify();
        }
    }

    /// Watches what somebody shows, unless the user does not want to.
    fn choose_film(&mut self, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        let next = choose(&group.members, &group.watching, group.pinned.as_deref(), group.blind);
        if group.pinned.as_ref().is_some_and(|pinned| next.iter().all(|film| film.name != *pinned)) {
            group.pinned = None;
        }
        if group.watching != next {
            group.watching = next;
            self.watch_films(cx);
        }
    }

    /// Tells the helper what is watched, and forgets the pictures of the rest.
    fn watch_films(&mut self, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        if group.connected {
            let user = |film: &Film| {
                let whose = |m: &&Member| m.films().any(|other| other.name == film.name);
                group.members.iter().find(whose).map_or(0, |m| m.id)
            };
            let film = |f: &Film| json!({ "endpoint": f.name, "groups": f.groups, "user": user(f) });
            let films: Vec<Value> = group.watching.iter().filter(|film| !film.paused).map(film).collect();
            group.tell(json!({ "watch": films }));
        }
        let gone = |name: &&String| *name != OWN && group.watching.iter().all(|film| film.name != **name);
        let gone: Vec<String> = group.shown.keys().filter(gone).cloned().collect();
        gone.iter().for_each(|name| self.drop_room_picture(name, cx));
        cx.notify();
    }

    /// Pins a camera or a screen, so that it is watched alone, or lets it go.
    pub fn pin_film(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        let pinned = group.pinned.as_deref() != Some(name);
        group.pinned = pinned.then(|| name.to_string());
        (group.blind, group.menu) = (false, None);
        // setupToasts: with one film alone there is nothing to tell apart.
        let films = group.members.iter().filter(|m| !m.me).flat_map(|m| m.films().map(move |film| (m, film)));
        let films: Vec<_> = films.collect();
        let whose = films.iter().find(|(_, film)| film.name == name).filter(|_| films.len() > 1);
        let whose = whose.map(|(m, film)| (m.id, m.screen.as_ref() == Some(film)));
        if let Some((id, screen)) = whose {
            let key = match (pinned, screen) {
                (true, true) => "lng_group_call_pinned_screen",
                (true, _) => "lng_group_call_pinned_camera",
                (_, true) => "lng_group_call_unpinned_screen",
                _ => "lng_group_call_unpinned_camera",
            };
            self.notify_user(tf(key, &[("user", &self.member_name(id))]), cx);
        }
        self.choose_film(cx);
        cx.notify();
    }

    /// Watches nothing until a film of the list is clicked.
    pub fn close_films(&mut self, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        (group.blind, group.pinned) = (true, None);
        self.choose_film(cx);
    }

    // ---- Coming and going ----

    /// groupCallsEnabled: for those who can start one, and while nobody is in
    /// it and there is no strip. One with a time has its strip for everything.
    pub fn has_room_button(&self, chat: i64) -> bool {
        let starts = self.chat(chat).is_some_and(|chat| chat.joined && chat.power.calls);
        self.room_of(chat).map_or(starts, |(_, info)| info.start == 0 && (starts || info.count == 0))
    }

    /// startOrJoinGroupCall
    pub fn press_room_button(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.room_of(chat).is_some() {
            return self.join_room(chat, cx);
        }
        let room = self.chat(chat).map_or(0, |chat| chat.room);
        let Some(client) = self.room_client().filter(|_| room != 0 && !self.rooms.contains_key(&room)) else {
            return self.ask_to_start(chat, window, cx);
        };
        // There is one, and nothing is known of it yet.
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_group_call(room, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // It was another one that was asked about.
                if this.chat(chat).is_some_and(|chat| chat.room != room) {
                    return this.press_room_button(chat, window, cx);
                }
                match found {
                    Ok(enums::GroupCall::GroupCall(call)) => this.on_room(call, cx),
                    Err(error) => return this.notify_user(failure(&error.message), cx),
                }
                match this.room_of(chat) {
                    Some(_) => this.join_room(chat, cx),
                    None => this.ask_to_start(chat, window, cx),
                }
            });
        })
        .detach();
    }

    fn ask_to_start(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat(chat).is_some_and(|chat| chat.power.calls) {
            self.ask(Dialog::LinkCall(Step::Start { chat }), window, cx);
        } else {
            self.notify_user(t("own_it_has_already_ended").into(), cx);
        }
    }

    pub fn join_room(&mut self, chat: i64, cx: &mut Context<Self>) {
        if self.room_to_main(move |main, cx| main.join_room(chat, cx), cx) {
            return;
        }
        let Some(room) = self.room_of(chat).map(|(room, _)| room) else { return };
        if let Some(group) = self.group.as_mut().filter(|group| group.room == room) {
            group.small = false;
            cx.notify();
            return;
        }
        self.begin_room(room, chat, None, cx);
    }

    /// A link has led to the video chat: joinConfirm, JoinConfirm::Always.
    pub fn room_by_link(&mut self, chat: i64, hash: String, cx: &mut Context<Self>) {
        let there = hash.clone();
        if self.room_to_main(move |main, cx| main.room_by_link(chat, there, cx), cx) || self.room_of(chat).is_none() {
            return;
        }
        let key = match self.room_in_channel(chat) {
            true => "lng_group_call_join_confirm_channel",
            false => "lng_group_call_join_confirm",
        };
        let words = tf(key, &[("chat", &self.chat_name(chat))]);
        self.call_sure("", words, t("lng_group_call_join"), "lightButtonFg", move |this, cx| {
            // Who only listens there comes in anew and may speak: rejoinWithHash.
            let listens = |group: &Group| {
                group.chat == chat && !group.waits && (group.forbidden() || group.pieces)
            };
            if !hash.is_empty() && this.group.as_ref().is_some_and(listens) {
                this.leave_room(None, cx);
            }
            this.calling.hash = (this.room_of(chat).map_or(0, |(room, _)| room), hash.clone());
            this.join_room(chat, cx)
        }, cx);
    }

    pub fn join_link_call(&mut self, way: InputGroupCall, cx: &mut Context<Self>) {
        let there = way.clone();
        if self.room_to_main(move |main, cx| main.join_link_call(there, cx), cx) {
            return;
        }
        // The user may be in this one already.
        if let (InputGroupCall::Link(link), Some(group)) = (&way, &mut self.group)
            && self.rooms.get(&group.room).is_some_and(|info| info.link == link.link)
        {
            group.small = false;
            cx.notify();
            return;
        }
        let room = if self.td.is_none() { crate::calls::link_call::DEMO } else { 0 };
        self.begin_room(room, 0, Some(way), cx);
    }

    pub fn begin_room(&mut self, room: i32, chat: i64, way: Option<InputGroupCall>, cx: &mut Context<Self>) {
        if self.others_call(cx) {
            self.notify_user(t("own_end_the_other_call").into(), cx);
            return;
        }
        if self.in_call() {
            let from = self.group.as_ref().map(|group| self.room_in_channel(group.chat));
            let action = if from.is_some() { "lng_group_call_leave" } else { "lng_call_bar_hangup" };
            let words = t(leaves(from, self.room_in_channel(chat))).into();
            self.call_sure("", words, t(action), "lightButtonFg", move |this, cx| {
                if this.in_room() { this.leave_room(None, cx) } else { this.hang_up(cx) }
                this.begin_room(room, chat, way.clone(), cx)
            }, cx);
            return;
        }
        // A planned one is only looked at until it begins.
        if chat == 0 || self.rooms.get(&room).is_some_and(|info| info.start != 0) {
            self.open_room(room, chat, way, self.me, Vec::new(), cx);
        } else {
            self.join_as_whom(room, chat, cx);
        }
    }

    /// It is known who the user is there.
    pub fn open_room(
        &mut self,
        room: i32,
        chat: i64,
        way: Option<InputGroupCall>,
        who: i64,
        may_be: Vec<i64>,
        cx: &mut Context<Self>,
    ) {
        let waits = self.rooms.get(&room).is_some_and(|info| info.start != 0);
        // A second click may have asked twice, and another account may be in a
        // call since it was asked who the user is.
        if self.in_call() && !waits {
            return;
        }
        if !waits && self.others_call(cx) {
            return self.notify_user(t("own_end_the_other_call").into(), cx);
        }
        if !waits {
            self.pause_for_call(cx);
        }
        // What is not a call yet, or not any more, would lie over this one.
        if !self.in_call() {
            self.call = None;
        }
        // Who comes from a call of two is heard at once, as there.
        let muted = self.calling.carried.as_ref().is_none_or(|carried| carried.muted);
        let field = self.room_field(cx);
        self.group = Some(Group {
            words: Vec::new(),
            smiles: None,
            field,
            scroll: Default::default(),
            room,
            chat,
            way,
            who,
            may_be,
            waits,
            empty: false,
            filmed: Instant::now(),
            rings: Vec::new(),
            sealed: Arc::new(AtomicI32::new(room)),
            voices: json!([]),
            early: Vec::new(),
            connected: false,
            joined: false,
            tune: None,
            // Nobody is heard without meaning to.
            muted,
            talking: false,
            asking: 0,
            small: false,
            members: Vec::new(),
            helper: None,
            volumes: json!({}),
            pieces: false,
            lost: 0,
            number: 0,
            showing: None,
            sharing: None,
            films: Default::default(),
            shown: Default::default(),
            watching: Vec::new(),
            pinned: None,
            column: true,
            heard: HashMap::new(),
            own: Rc::new(RefCell::new(Own::new())),
            blind: false,
            _awake: if waits { None } else { Awake::start() },
            menu: None,
            more: None,
        });
        if waits {
            cx.notify();
        } else {
            self.enter_room(cx);
        }
    }

    /// Starts the sound, now or once more.
    pub fn enter_room(&mut self, cx: &mut Context<Self>) {
        self.call_number += 1;
        let number = self.call_number;
        let demo = self.td.is_none();
        let devices = self.call_devices();
        let clean = self.layout.clean();
        let (me, client) = (self.me, self.room_client());
        let Some(group) = &mut self.group else { return };
        (group.number, group.connected, group.asking) = (number, false, 0);
        group.helper = None;
        group.talking = false;
        // kPlayConnectingEach: as long as it takes
        group.tune = tune!("group_call_connect", Some(2000));
        group.own.borrow_mut().hear(0.);
        cx.notify();
        if demo {
            self.pretend_room(number, cx);
            return;
        }
        let secrets = client.filter(|_| group.way.is_some()).map(|client| (client, group.sealed.clone()));
        let sealed = group.way.is_some().then_some(me);
        let (sender, mut events) = mpsc::unbounded();
        let mut helper = match Helper::start_sealed(sender, group.films.clone(), secrets) {
            Ok(helper) => helper,
            Err(error) => {
                eprintln!("call: {error:#}");
                self.close_room(Some(t("own_could_not_turn_the").into()), cx);
                return;
            }
        };
        helper.send(json!({ "start": {
            "group": true, "microphone": devices.0, "speaker": devices.1, "clean": clean,
            "sealed": sealed,
        }}));
        helper.send(json!({ "mute": group.muted }));
        helper.send(json!({ "volumes": group.volumes }));
        if group.way.is_some() {
            helper.send(json!({ "voices": group.voices }));
        }
        group.helper = Some(helper);
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let going = this.update(cx, |this, cx| {
                    let same = this.group.as_ref().is_some_and(|group| group.number == number);
                    if same {
                        this.on_room_helper(event, cx);
                    }
                    same
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Sends a request whose answer is meant for the helper that is running now.
    fn ask_for_helper<F>(&self, cx: &mut Context<Self>, request: F)
    where
        F: Future<Output = Value> + 'static,
    {
        let Some(number) = self.group.as_ref().map(|group| group.number) else { return };
        cx.spawn(async move |this, cx| {
            let answer = request.await;
            let _ = this.update(cx, |this, cx| {
                let same = this.group.as_mut().filter(|group| group.number == number);
                let Some(group) = same else { return };
                if let Some(error) = answer["error"].as_str() {
                    eprintln!("call: {error}");
                    if answer["screen"] == true {
                        this.share_in_room(None, cx);
                        this.notify_user(say("own_could_not_share_the", &[("error", &error)]), cx);
                    } else {
                        let text = say("own_could_not_sign_in", &[("value", &failure(error))]);
                        this.close_room(Some(text), cx);
                    }
                } else {
                    if let Some(clock) = answer["clock"].as_i64() {
                        let stops = clock == 0 && !std::mem::replace(&mut group.empty, clock == 0);
                        group.tell(answer);
                        if stops {
                            this.forget_film(cx);
                        }
                        return;
                    }
                    group.tell(answer);
                }
            });
        })
        .detach();
    }

    /// The last picture of a broadcast does not stay once it has stopped. What
    /// was kept of it is still shown.
    fn forget_film(&self, cx: &mut Context<Self>) {
        let Some(room) = self.group.as_ref().map(|group| group.room) else { return };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes = this.update(cx, |this, cx| {
                    let Some(group) = this.group.as_ref().filter(|group| group.room == room && group.empty) else {
                        return false;
                    };
                    if group.shown.contains_key(THEIRS) && group.filmed.elapsed() > Duration::from_secs(2) {
                        this.drop_room_picture(THEIRS, cx);
                    }
                    true
                });
                if !goes.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_room_helper(&mut self, event: Value, cx: &mut Context<Self>) {
        let (Some(group), Some(client)) = (&mut self.group, self.td.as_ref().map(|td| td.client)) else {
            return;
        };
        let room = group.room;
        let source = |join: &str| {
            let join: Value = serde_json::from_str(join).unwrap_or_default();
            join["ssrc"].as_i64().unwrap_or(0) as i32
        };
        if let Some(join) = event["join"].as_str() {
            let camera = group.showing.is_some();
            let parameters = types::GroupCallJoinParameters {
                audio_source_id: source(join),
                payload: join.into(),
                is_muted: group.muted,
                is_my_video_enabled: camera,
            };
            if let Some(way) = group.way.clone() {
                self.enter_link_call(way, parameters, client, cx);
                return;
            }
            let who = Some(group.who).filter(|who| *who != self.me).map(sender_of);
            let hash = Some(&self.calling.hash).filter(|(led, _)| *led == room);
            let hash = hash.map(|(_, hash)| hash.clone()).unwrap_or_default();
            self.ask_for_helper(cx, async move {
                let done = functions::join_video_chat(room, who, parameters, hash, client).await;
                match done {
                    Ok(enums::Text::Text(answer)) => json!({ "connect": answer.text }),
                    Err(error) => json!({ "error": error.message }),
                }
            });
        } else if let Some(join) = event["present"].as_str() {
            let (source, join) = (source(join), join.to_string());
            self.ask_for_helper(cx, async move {
                match functions::start_group_call_screen_sharing(room, source, join, client).await {
                    Ok(enums::Text::Text(answer)) => json!({ "connect": answer.text, "screen": true }),
                    Err(error) => json!({ "error": error.message, "screen": true }),
                }
            });
        } else if let Some(pieces) = event["pieces"].as_bool() {
            group.pieces = pieces;
        } else if let Some(source) = event["speaks"].as_i64() {
            let (source, on) = (source as i32, event["on"] == true);
            cx.spawn(async move |_, _| {
                let _ = functions::set_group_call_participant_is_speaking(room, source, on, client).await;
            })
            .detach();
        } else if let Some(levels) = event["levels"].as_object() {
            self.hear_room(levels, cx);
        } else if event.get("clock").is_some() {
            let stream = self.rooms.get(&room).is_some_and(|info| info.stream);
            self.ask_for_helper(cx, async move {
                if !stream {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                    return json!({ "clock": now.as_millis() as i64 });
                }
                let found = functions::get_group_call_streams(room, client).await;
                let last = found.ok().and_then(|enums::GroupCallStreams::GroupCallStreams(found)| {
                    found.streams.iter().map(|stream| stream.time_offset).max()
                });
                json!({ "clock": last.unwrap_or(0) })
            });
        } else if let Some(part) = event.get("part") {
            let mut part = part.clone();
            let number = |name: &str| part[name].as_i64().unwrap_or(0);
            let (time, channel) = (number("time"), number("channel") as i32);
            let quality = match part["quality"].as_str() {
                Some("full") => Some(GroupCallVideoQuality::Full),
                Some("medium") => Some(GroupCallVideoQuality::Medium),
                Some(_) => Some(GroupCallVideoQuality::Thumbnail),
                None => None,
            };
            self.ask_for_helper(cx, async move {
                let found =
                    functions::get_group_call_stream_segment(room, time, 0, channel, quality, client).await;
                match found {
                    Ok(enums::Data::Data(found)) => part["data"] = json!(found.data),
                    // It is only not there yet.
                    Err(error) => part["again"] = json!(!error.message.contains("TIME_TOO_BIG")),
                }
                json!({ "part": part })
            });
        } else if event.get("seen").is_some() {
            self.take_room_pictures(cx);
        } else if event.get("lost").is_some() {
            let screen = event["screen"] == true;
            let lost = if screen { &group.sharing } else { &group.showing };
            if let Some(source) = lost.clone() {
                if screen { self.share_in_room(None, cx) } else { self.show_in_room(None, cx) }
                self.notify_user(crate::calls::call_view::loss(&source).into(), cx);
            }
        } else if let Some(text) = event["trouble"].as_str().and_then(crate::kit::lang::maybe) {
            self.notify_user(text.into(), cx);
        } else if let Some(state) = event["state"].as_str() {
            eprintln!("call: group {state}");
            match state {
                "connected" => self.room_connected(cx),
                "connecting" => {}
                _ if group.lost < 3 => {
                    group.lost += 1;
                    let (number, wait) = (group.number, Duration::from_secs(group.lost as u64));
                    group.connected = false;
                    cx.notify();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = this.update(cx, |this, cx| {
                            if this.group.as_ref().is_some_and(|group| group.number == number) {
                                this.enter_room(cx);
                            }
                        });
                    })
                    .detach();
                }
                _ => self.leave_room(Some(t("own_the_connection_was_lost").into()), cx),
            }
        }
    }

    fn enter_link_call(
        &mut self,
        way: InputGroupCall,
        parameters: types::GroupCallJoinParameters,
        client: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(number) = self.group.as_ref().map(|group| group.number) else { return };
        cx.spawn(async move |this, cx| {
            let done = functions::join_group_call(way, parameters, client).await;
            let room = done.as_ref().ok().map(|enums::GroupCallInfo::GroupCallInfo(info)| info.group_call_id);
            let here = this.update(cx, |this, cx| {
                let Some(group) = this.group.as_mut().filter(|group| group.number == number) else {
                    // The user has gone meanwhile, unless only the sound starts anew.
                    return this.group.as_ref().is_some_and(|g| Some(g.room) == room);
                };
                match done {
                    Ok(enums::GroupCallInfo::GroupCallInfo(info)) => {
                        let room = info.group_call_id;
                        group.room = room;
                        group.sealed.store(room, Relaxed);
                        group.tell(json!({ "connect": info.join_payload }));
                        for (of, member) in std::mem::take(&mut group.early) {
                            if of == room {
                                this.put_member(room, member, cx);
                            }
                        }
                        this.want_link_room(room, cx);
                    }
                    Err(error) => {
                        eprintln!("call: {}", error.message);
                        this.close_room(Some(say("own_could_not_sign_in", &[("value", &failure(&error.message))])), cx);
                    }
                }
                true
            });
            if let (Some(room), Ok(false)) = (room, here) {
                let _ = functions::leave_group_call(room, client).await;
            }
        })
        .detach();
    }

    fn want_link_room(&self, room: i32, cx: &mut Context<Self>) {
        let Some(client) = self.room_client() else { return };
        cx.spawn(async move |this, cx| {
            if let Ok(enums::GroupCall::GroupCall(call)) = functions::get_group_call(room, client).await {
                let _ = this.update(cx, |this, cx| this.on_room(call, cx));
            }
        })
        .detach();
    }

    fn room_connected(&mut self, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        (group.connected, group.lost, group.tune) = (true, 0, None);
        if !std::mem::replace(&mut group.joined, true) {
            let _ = tune!("group_call_start", None);
        }
        let (room, watches) = (group.room, !group.watching.is_empty());
        if let Some(client) = client {
            cx.spawn(async move |_, _| {
                let _ = functions::load_group_call_participants(room, 100, client).await;
            })
            .detach();
        }
        // After a break everything has to be asked for again.
        if watches {
            self.watch_films(cx);
        }
        if let Some(group) = &mut self.group {
            if group.showing.is_some() {
                group.tell(json!({ "show": group.showing }));
            }
            if group.sharing.is_some() {
                group.tell(share_message(&group.sharing, self.layout.share_sound));
            }
        }
        self.call_carried(cx);
        self.watch_talk_key(cx);
        cx.notify();
    }

    /// The user goes, or the connection is gone for good.
    pub fn leave_room(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        // Without a number the user is not in yet; `enter_link_call` sees to that.
        if let (Some(group), Some(client)) = (&self.group, self.room_client())
            && group.room != 0
            && !group.waits
        {
            let room = group.room;
            cx.spawn(async move |_, _| {
                let _ = functions::leave_group_call(room, client).await;
            })
            .detach();
        }
        self.close_room(text, cx);
    }

    fn close_room(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        let shown = self.group.as_ref().map_or(Vec::new(), |group| group.shown.keys().cloned().collect());
        shown.iter().for_each(|name| self.drop_room_picture(name, cx));
        if let Some(group) = self.group.take() {
            if self.calling.hash.0 == group.room {
                self.calling.hash = Default::default();
            }
            if !group.waits {
                let _ = tune!("group_call_end", None);
            }
        }
        self.calling.carried = None;
        self.resume_after_call(cx);
        if let Some(text) = text {
            self.notify_user(text, cx);
        }
        cx.notify();
    }

    pub fn leave_room_at_exit(&mut self) -> impl Future<Output = ()> + use<> {
        let room = self.group.take().filter(|group| !group.waits).map(|group| group.room);
        let request = room.filter(|room| *room != 0).zip(self.room_client());
        async move {
            if let Some((room, client)) = request {
                let _ = functions::leave_group_call(room, client).await;
            }
        }
    }

    /// Begins a call in a chat and joins it.
    pub fn start_room(&mut self, chat: i64, cx: &mut Context<Self>) {
        self.make_room(chat, 0, false, cx);
    }

    /// The same at a later time, or for another program that broadcasts there
    pub fn make_room(&mut self, chat: i64, date: i64, stream: bool, cx: &mut Context<Self>) {
        if self.room_to_main(move |main, cx| main.make_room(chat, date, stream, cx), cx) {
            return;
        }
        let Some(client) = self.room_client() else {
            let info = Info {
                active: date == 0,
                start: date,
                count: 1,
                manages: true,
                films: !stream,
                stream,
                may_quiet: !stream,
                ..Info::default()
            };
            self.rooms.insert(chat as i32, info);
            self.on_chat_room(chat, chat as i32, cx);
            self.join_room(chat, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut made = functions::create_video_chat(chat, String::new(), date as i32, stream, client).await;
            if made.as_ref().is_err_and(|error| error.message.contains("GROUPCALL_ALREADY_STARTED")) {
                made = Err(types::Error { code: 400, message: t("own_it_is_already_on").into() });
            }
            let info = match made {
                Ok(enums::GroupCallId::GroupCallId(made)) => functions::get_group_call(made.id, client).await,
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| match info {
                Ok(enums::GroupCall::GroupCall(call)) => {
                    let room = call.id;
                    this.on_room(call, cx);
                    if let Some(chat) = this.chat_mut(chat) {
                        chat.room = room;
                    }
                    this.join_room(chat, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.room_not_made(chat, &error.message, cx);
                }
            });
        })
        .detach();
    }

    /// Ends the call for everybody.
    pub fn end_room(&mut self, room: i32, cx: &mut Context<Self>) {
        match self.room_client() {
            Some(client) => self.attempt(t("own_could_not_end_it"), cx, functions::end_group_call(room, client)),
            None => {
                self.rooms.remove(&room);
                self.chats.iter_mut().filter(|chat| chat.room == room).for_each(|chat| chat.room = 0);
                self.close_room(None, cx);
            }
        }
    }

    /// The button of a call that has not begun: starts it, or reminds of it.
    pub fn await_room(&mut self, room: i32, cx: &mut Context<Self>) {
        let Some(info) = self.rooms.get_mut(&room) else { return };
        let (manages, remind) = (info.manages, !info.remind);
        match self.td.as_ref().map(|td| td.client) {
            Some(client) if manages => {
                let request = functions::start_scheduled_video_chat(room, client);
                self.attempt(t("own_could_not_start_2"), cx, request);
            }
            Some(client) => {
                let request = functions::toggle_video_chat_enabled_start_notification(room, remind, client);
                self.attempt(t("own_could_not_change_the_reminder"), cx, request);
            }
            None if manages => {
                (info.active, info.start) = (true, 0);
                if let Some(chat) = self.group.take_if(|group| group.room == room).map(|group| group.chat) {
                    self.begin_room(room, chat, None, cx);
                }
            }
            None => info.remind = remind,
        }
        cx.notify();
    }

    // ---- The microphone ----

    /// The large button: speaks, stops speaking, or asks to be allowed to.
    pub fn toggle_room_microphone(&mut self, cx: &mut Context<Self>) {
        let me = self.me;
        let client = self.room_client();
        // Nobody is in a planned one yet.
        let Some(group) = self.group.as_mut().filter(|group| !group.waits) else { return };
        let room = group.room;
        if group.forbidden() {
            let raised = !group.me().is_some_and(|me| me.hand);
            let id = group.me().map_or(me, |me| me.id);
            if let Some(client) = client {
                let request = functions::toggle_group_call_participant_is_hand_raised(
                    room, sender_of(id), raised, client,
                );
                self.attempt(t("own_could_not_raise_your"), cx, request);
            } else if let Some(member) = group.members.iter_mut().find(|m| m.me) {
                member.hand = raised;
            }
            cx.notify();
            return;
        }
        // Only who wants to speak needs a microphone.
        if group.silent() && self.call_misses_microphone(cx) {
            return;
        }
        let Some(group) = &mut self.group else { return };
        // While the space bar is held, the click ends that.
        (group.muted, group.talking) = (!group.silent(), false);
        let muted = group.muted;
        group.tell(json!({ "mute": muted }));
        cx.notify();
        let id = group.me().map_or(me, |me| me.id);
        let Some(client) = client else {
            if let Some(member) = group.members.iter_mut().find(|m| m.me) {
                (member.muted, member.free) = (muted, true);
            }
            return;
        };
        if group.pieces && !muted {
            // Who only listens has a connection of another kind.
            self.enter_room(cx);
            return;
        }
        group.asking += 1;
        let number = group.number;
        cx.spawn(async move |this, cx| {
            let done =
                functions::toggle_group_call_participant_is_muted(room, sender_of(id), muted, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(group) = this.group.as_mut().filter(|group| group.number == number) else { return };
                group.asking = group.asking.saturating_sub(1);
                if let Err(error) = done {
                    // What is shown is always what is sent.
                    group.muted = true;
                    group.tell(json!({ "mute": true }));
                    this.notify_user(say("own_could_not_switch_the", &[("message", &error.message)]), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// GroupCall::pushToTalk: while the space bar is held, the user is heard.
    /// Telegram Desktop promises it in every video chat, by the tip of the
    /// microphone, though its panel listens to the key in broadcasts only.
    /// Returns whether the key was meant for the call. The server is told
    /// nothing, as in Telegram Desktop: the user stays muted for it.
    pub fn room_talk(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let free = self.root_focus.is_focused(window);
        let Some(group) = self.group.as_mut().filter(|group| !group.small && free) else { return false };
        if !group.may_talk() {
            return true;
        }
        group.talking = true;
        group.tell(json!({ "mute": false }));
        let number = group.number;
        cx.spawn_in(window, async move |this, cx| {
            let begun = Instant::now();
            let mut held = begun;
            while held.elapsed() < TALK_ENDS {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                // The keys of a hidden window are not those of the keyboard.
                let made_up = crate::app::hidden::on() && begun.elapsed().as_millis() < 1000;
                // Nobody talks from behind another window or the passcode.
                let here = this.update_in(cx, |this, window, _| {
                    let open = this.group.as_ref().is_some_and(|group| !group.small);
                    open && this.shown && window.is_window_active() && !crate::app::lock::on()
                });
                if made_up || here.unwrap_or(false) && is_space_held() {
                    held = Instant::now();
                }
            }
            let _ = this.update(cx, |this, cx| {
                let same = this.group.as_mut().filter(|group| group.number == number && group.talking);
                let Some(group) = same else { return };
                group.talking = false;
                if group.muted {
                    group.tell(json!({ "mute": true }));
                    group.own.borrow_mut().hear(0.);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// The devices were changed.
    pub fn tell_room(&mut self, message: Value) {
        if let Some(group) = &mut self.group {
            group.tell(message);
        }
    }

    pub fn mute_member(&mut self, id: i64, muted: bool, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        group.menu = None;
        if let Some(client) = client {
            let request =
                functions::toggle_group_call_participant_is_muted(group.room, sender_of(id), muted, client);
            self.attempt(t("own_could_not_change_the_sound"), cx, request);
        } else if let Some(member) = group.members.iter_mut().find(|m| m.id == id) {
            (member.muted, member.free, member.hand) = (muted, !muted, false);
            member.speaking &= !muted;
        }
        cx.notify();
    }

    /// An administrator sends the hand of somebody down without a word for them.
    pub fn lower_hand(&mut self, id: i64, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        group.menu = None;
        if let Some(client) = client {
            let request =
                functions::toggle_group_call_participant_is_hand_raised(group.room, sender_of(id), false, client);
            self.attempt(t("own_could_not_change_the_sound"), cx, request);
        } else if let Some(member) = group.members.iter_mut().find(|m| m.id == id) {
            member.hand = false;
        }
        cx.notify();
    }

    /// The slider is pulled to so many percent, or let go there. Without any
    /// sound the member is silenced for the user: MenuVolumeItem.
    pub fn set_member_volume(&mut self, id: i64, percent: i32, done: bool, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        let Some(member) = group.members.iter_mut().find(|m| m.id == id) else { return };
        let [.., hush, hear] = member.may;
        let least = if member.silenced || hush { 0 } else { 1 };
        let percent = percent.clamp(least, 200);
        let turned = done && (percent == 0) != member.silenced && (hush || hear);
        // At nothing the loudness from before is kept for later.
        let level = if done && percent == 0 { 10_000 } else { percent * 100 };
        member.volume = level;
        if turned && client.is_none() {
            member.silenced = percent == 0;
        }
        let (room, menu) = (group.room, group.menu);
        let volumes = volumes(&group.members);
        if !done || percent > 0 {
            group.tell(json!({ "volumes": volumes }));
            group.volumes = volumes;
        }
        if turned && client.is_some() {
            self.mute_member(id, percent == 0, cx);
            if let Some(group) = &mut self.group {
                group.menu = menu;
            }
        }
        if let Some(client) = client.filter(|_| done && percent > 0) {
            let request = functions::set_group_call_participant_volume_level(room, sender_of(id), level, client);
            self.attempt(t("own_could_not_change_the_volume"), cx, request);
        }
        cx.notify();
    }

    /// Whether newcomers may speak at once
    pub fn toggle_room_quiet(&mut self, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        group.more = None;
        let room = group.room;
        let Some(info) = self.rooms.get_mut(&room) else { return };
        let quiet = !info.quiet;
        match client {
            Some(client) => {
                let request = functions::toggle_video_chat_mute_new_participants(room, quiet, client);
                self.attempt(t("own_could_not_change_the_setting"), cx, request);
            }
            None => info.quiet = quiet,
        }
        cx.notify();
    }

    /// Copies the link of the call, or asks which chats it is sent to.
    /// Whoever comes by the one that `speaks` is not muted there.
    pub fn take_room_link(&mut self, share: bool, speaks: bool, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        group.more = None;
        let room = group.room;
        let known = match (group.way.is_some(), client) {
            (true, _) => Some(self.rooms.get(&room).map(|info| info.link.clone()).unwrap_or_default()),
            (false, None) if speaks => Some("https://t.me/primer?videochat=slovo".into()),
            (false, None) => Some("https://t.me/primer?videochat".into()),
            (false, Some(_)) => None,
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = match (known, client) {
                (Some(link), _) if link.is_empty() => Err(t("own_the_link_is_not").to_string()),
                (Some(link), _) => Ok(link),
                (None, client) => functions::get_video_chat_invite_link(room, speaks, client.unwrap_or(0))
                    .await
                    .map(|enums::HttpUrl::HttpUrl(link)| link.url)
                    .map_err(|error| say("own_could_not_get_the", &[("message", &error.message)])),
            };
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(link) if share => this.ask_whom(room, link, window, cx),
                Ok(link) => {
                    crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(link));
                    this.notify_user(t("lng_username_copied").into(), cx);
                }
                Err(text) => this.notify_user(text, cx),
            });
        })
        .detach();
    }

    // ---- Pictures ----

    /// Shows a camera, the screen or a window to the group, or nothing.
    /// Whether the user may show anything; says so if not.
    fn may_show(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = &self.group else { return false };
        let may = !group.pieces && self.rooms.get(&group.room).is_some_and(|info| info.films);
        if !may {
            self.notify_user(t("own_you_cant_show_video").into(), cx);
        }
        may
    }

    /// Turns the camera on or off; a screen that is shown stays.
    pub fn show_in_room(&mut self, camera: Option<String>, cx: &mut Context<Self>) {
        if camera.is_some() && !self.may_show(cx) {
            return;
        }
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        let changed = group.showing.is_some() != camera.is_some();
        let on = camera.is_some();
        group.films.set_mirror(on);
        group.showing = camera;
        group.tell(json!({ "show": group.showing }));
        let room = group.room;
        self.drop_room_picture(OWN, cx);
        if let Some(client) = client.filter(|_| changed) {
            cx.spawn(async move |_, _| {
                let _ = functions::toggle_group_call_is_my_video_enabled(room, on, client).await;
            })
            .detach();
        }
    }

    /// Shows a screen or a window, or nothing; the camera stays.
    pub fn share_in_room(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        if source.is_some() && !self.may_show(cx) {
            return;
        }
        let client = self.room_client();
        let Some(group) = &mut self.group else { return };
        let before = std::mem::replace(&mut group.sharing, source).is_some();
        group.tell(share_message(&group.sharing, self.layout.share_sound));
        let (room, alone) = (group.room, group.showing.is_none());
        if alone {
            self.drop_room_picture(OWN, cx);
        }
        cx.notify();
        if let Some(client) = client.filter(|_| before) {
            cx.spawn(async move |_, _| {
                let _ = functions::end_group_call_screen_sharing(room, client).await;
            })
            .detach();
        }
    }

    fn take_room_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        // A broadcast has one film, which is always there.
        let stream = self.rooms.get(&group.room).is_some_and(|info| info.stream);
        let own = group.showing.is_some() || group.sharing.is_some();
        for (name, image) in group.films.take() {
            let wanted = match name.as_str() {
                OWN => own,
                THEIRS => stream,
                name => group.watching.iter().any(|film| film.name == name),
            };
            if name == THEIRS {
                group.filmed = Instant::now();
            }
            if wanted && let Some(old) = group.shown.insert(name, image) {
                cx.drop_image(old, None);
            }
        }
        cx.notify();
    }

    fn drop_room_picture(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(group) = &mut self.group
            && let Some(old) = group.shown.remove(name)
        {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    // ---- Made-up chats ----

    pub fn add_demo_room(&mut self) {
        let going = Info {
            active: true,
            count: 5,
            manages: true,
            films: true,
            may_quiet: true,
            words: true,
            may_write: true,
            may_words: true,
            recorded: true,
            recent: vec![(3, true), (4, false), (5, false)],
            ..Info::default()
        };
        let start = model::now() + 86_400;
        self.rooms.insert(12, going);
        self.rooms.insert(101, Info { start, ..Info::default() });
        for chat in self.chats.iter_mut().filter(|chat| [12, 101].contains(&chat.id)) {
            chat.room = chat.id as i32;
            chat.calling = chat.id == 12;
        }
    }

    fn pretend_room(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(chat) = self.group.as_ref().map(|group| group.chat) else { return };
        let mut ids: Vec<i64> = self.chat(chat).map_or(Vec::new(), |chat| {
            chat.messages.iter().map(|m| m.sender_id).filter(|id| *id > 0 && *id != self.me).collect()
        });
        ids.sort();
        ids.dedup();
        ids.truncate(4);
        if chat == 0 {
            ids = self.demo_people();
        }
        // `--room --room=many`: everybody shows something.
        let many = std::env::args().any(|arg| arg == "--room=many");
        let stream = self.group.as_ref().and_then(|group| self.rooms.get(&group.room)).is_some_and(|info| info.stream);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            for step in 0.. {
                let going = this.update(cx, |this, cx| {
                    if this.group.as_ref().is_none_or(|group| group.number != number) {
                        return false;
                    }
                    let room = this.group.as_ref().map_or(0, |group| group.room);
                    if step == 0 {
                        let me = this.me;
                        for (i, id) in ids.iter().chain([&me]).enumerate() {
                            let film = |name: &str| {
                                Some(Film { name: name.into(), groups: json!([]), paused: name == "other" })
                            };
                            let member = Member {
                                id: *id,
                                me: *id == me,
                                source: if *id == me { 0 } else { i as i32 + 1 },
                                order: format!("{}", 9 - i),
                                volume: 10_000,
                                muted: i != 0,
                                free: i != 1,
                                hand: i == 1,
                                camera: match i {
                                    0 if !stream => film("face"),
                                    1 if !stream => film("other"),
                                    _ if many => film(&format!("camera-{i}")),
                                    _ => None,
                                },
                                screen: match i {
                                    2 if !stream => film("screen"),
                                    _ if many => film(&format!("screen-{i}")),
                                    _ => None,
                                },
                                may: [*id != me, *id != me, *id != me, *id != me],
                                ..Member::default()
                            };
                            this.put_member(room, member, cx);
                        }
                        this.room_connected(cx);
                        for (id, who) in (1..).zip(ids.iter().take(2)) {
                            let text = if id == 1 { "Всем привет! 👋" } else { "Меня хорошо слышно?" };
                            let word = crate::calls::room_chat::Word { id, who: *who, text: text.into() };
                            this.hear_word(room, word, cx);
                        }
                    }
                    if step % 60 == 5
                        && let Some(group) = &mut this.group
                        && let Some(first) = group.members.first_mut().filter(|first| !first.muted)
                    {
                        first.speaking = !first.speaking;
                    }
                    if step % 2 == 0
                        && let Some(group) = &this.group
                    {
                        let voice = |on: bool| if on { 0.3 + 0.7 * (step as f32 * 0.4).sin().abs() } else { 0. };
                        let first = group.members.first().is_some_and(|first| first.speaking);
                        let levels = json!({ "1": voice(first), "0": voice(!group.silent()) });
                        this.hear_room(levels.as_object().unwrap(), cx);
                    }
                    let Some(group) = &this.group else { return false };
                    for (at, film) in group.watching.iter().enumerate() {
                        if film.paused && group.shown.contains_key(&film.name) {
                            continue;
                        }
                        group.films.put(&film.name, &Picture::sample((640, 360), step + at * 20));
                    }
                    if group.showing.is_some() || group.sharing.is_some() {
                        group.films.put(OWN, &Picture::sample((320, 180), step));
                    }
                    // For a while nothing is broadcast.
                    if stream && step > 120 {
                        group.films.put(THEIRS, &Picture::sample((640, 360), step));
                    }
                    this.take_room_pictures(cx);
                    true
                });
                if !going.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(66)).await;
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64, order: &str) -> Member {
        Member { id, order: order.into(), source: id as i32, volume: 10_000, ..Member::default() }
    }

    #[test]
    fn members_keep_their_order() {
        let mut all = Vec::new();
        for (id, order) in [(1, "05"), (2, "9"), (3, "1")] {
            place(&mut all, member(id, order));
        }
        let ids = |all: &[Member]| all.iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids(&all), [2, 3, 1]);
        place(&mut all, member(1, "99"));
        assert_eq!(ids(&all), [1, 2, 3]);
        // Who has no place any more has gone.
        place(&mut all, member(2, ""));
        assert_eq!(ids(&all), [1, 3]);
    }

    #[test]
    fn only_changed_volumes_are_told() {
        let mut all = vec![member(1, "1"), member(2, "2"), member(-3, "3"), member(4, "4")];
        all[1].volume = 5_000;
        all[2].silenced = true;
        all[2].screen_source = 77;
        (all[3].me, all[3].volume) = (true, 100);
        assert_eq!(volumes(&all), json!({ "2": 0.5, "-3": 0.0, "77": 0.0 }));
    }

    #[test]
    fn everybody_has_their_voices() {
        let mut all = vec![member(9, "1"), member(2, "2"), member(4, "4")];
        (all[0].screen_source, all[2].me) = (-7, true);
        assert_eq!(voices(&all), json!([[2, 2], [9, -7], [9, 9]]));
    }

    #[test]
    fn films_can_pause() {
        let mut info = types::GroupCallParticipantVideoInfo {
            source_groups: vec![types::GroupCallVideoSourceGroup {
                semantics: "SIM".into(),
                source_ids: vec![-5, 7],
            }],
            endpoint_id: "a".into(),
            is_paused: false,
        };
        let film = Film::read(&Some(info.clone())).unwrap();
        assert_eq!((film.groups, film.paused), (json!([{ "semantics": "SIM", "sources": [-5, 7] }]), false));
        info.is_paused = true;
        // It keeps its place among the others.
        assert!(Film::read(&Some(info)).unwrap().paused);
    }

    #[test]
    fn a_pinned_film_is_watched_alone() {
        let film = |name: &str| Some(Film { name: name.into(), groups: json!([]), paused: false });
        let mut all: Vec<_> = (1..=MOST as i64 + 2).map(|id| member(id, "1")).collect();
        all.iter_mut().for_each(|m| m.camera = film(&format!("camera-{}", m.id)));
        (all[0].me, all[1].screen) = (true, film("screen-2"));
        let names = |films: &[Film]| films.iter().map(|film| film.name.clone()).collect::<Vec<_>>();
        let four = choose(&all, &[], None, false);
        // Nobody watches themselves, and there is a limit.
        assert_eq!(names(&four)[..4], ["screen-2", "camera-2", "camera-3", "camera-4"]);
        assert_eq!(four.len(), MOST);
        // Another order of the members moves nothing.
        all.reverse();
        assert_eq!(choose(&all, &four, None, false), four);
        // Who has stopped makes room for another one, at the end.
        all.retain(|member| member.id != 3);
        let next = names(&choose(&all, &four, None, false));
        assert_eq!((next[2].as_str(), next.len()), ("camera-4", MOST));
        assert_eq!(next[MOST - 1], format!("camera-{}", MOST + 2));
        assert_eq!(names(&choose(&all, &four, Some("camera-6"), true)), ["camera-6"]);
        assert_eq!(choose(&all, &four, Some("camera-3"), true), []);
        assert_eq!(choose(&all, &four, Some("camera-3"), false).len(), MOST);
    }

    #[test]
    fn who_holds_a_key_to_speak_is_seen_speaking() {
        let mut one = Member { speaking: true, muted: true, free: true, ..member(1, "1") };
        assert!(one.speaks());
        one.free = false;
        assert!(!one.speaks());
    }

    #[test]
    fn people_and_chats_can_speak() {
        for id in [7, -1_001_234] {
            assert_eq!(sender(&sender_of(id)), id);
        }
    }
}
