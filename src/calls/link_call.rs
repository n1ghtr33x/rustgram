//! Group calls that belong to no chat: making a link, coming in by one, asking
//! people in and being asked. The call itself is in `group_call`, and TDLib seals
//! what is said there, see `call_seal`.

use crate::kit::lang::{say, tf, tn, word};
use crate::{
    app::accounts::Shell,
    kit::boxes::Dialog,
    calls::Carried,
    calls::call::{Stage, Tune},
    calls::call_video::CAMERAS,
    calls::join_as::Selves,
    calls::stream::Stream,
    kit::emoji,
    kit::field::search,
    calls::group_call::{Info, Ring, sender, sender_of},
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::t,
    telegram::model::{self, ChatKind},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use futures::{StreamExt as _, channel::mpsc, executor::block_on};
use gpui::{AnyElement, Context, Div, Entity, FontWeight, MouseButton, Window, div, prelude::*, px};
use serde_json::{Value, json};
use std::{
    io::Write as _,
    process::ChildStdin,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicI32, Ordering::Relaxed},
    },
    time::Duration,
};
use tdlib_rs::{
    enums::{
        self, GroupCallDataChannel, InputGroupCall, InviteGroupCallParticipantResult, MessageContent,
        MessageSender,
    },
    functions, types,
};

/// Made-up calls have this number.
pub const DEMO: i32 = 900;
const DEMO_LINK: &str = "https://t.me/call/primer";
/// How long an invitation rings, in seconds
const PATIENCE: i64 = 60;

/// Telegram itself, Replies and Verification Codes: nobody to call
pub const SERVICES: [i64; 3] = [777000, 1271266957, 489000];

/// What a box asks about such a call
#[derive(Clone)]
pub enum Step {
    /// The link is there; does the user want to come in too?
    Made { link: String },
    Join { way: InputGroupCall, count: i32, ids: Vec<i64> },
    /// Asks people in; those of the group, if they are known. With a link
    /// the chats are chosen that it is sent to.
    Invite { room: i32, link: String, members: Vec<i64>, find: Entity<TextInput>, to: Vec<i64>, film: bool },
    Remove { room: i32, user: i64 },
    NewLink { room: i32 },
    /// As whom to join a video chat
    As(Selves),
    /// Begins one in a chat.
    Start { chat: i64 },
    /// Closes the panel of a planned one, and takes it away too if that is `also`.
    Close { room: i32, also: bool },
    /// Where another program has to broadcast
    Stream(Stream),
    /// What of a video chat to record, and how to name that
    Record { room: i32, filmed: bool, upright: bool },
    RecordName { room: i32, filmed: bool, upright: bool, name: Entity<TextInput> },
    /// A question with one button besides the one that closes it
    Sure { title: &'static str, words: String, action: &'static str, color: &'static str, then: Then },
}

pub type Then = Rc<dyn Fn(&mut Rustgram, &mut Context<Rustgram>)>;

/// The number of a call that the one of two becomes with the first guest
const GROWN: i32 = -1;

/// Somebody asks the user into a call.
pub struct Invited {
    chat: i64,
    message: i64,
    user: i64,
    video: bool,
    _tune: Option<Tune>,
}

/// Whether a message is an invitation that has to ring
fn rings(call: &types::MessageGroupCall, out: bool, age: i64) -> bool {
    !out && age < PATIENCE && !call.is_active && !call.was_missed && call.duration == 0
}

fn people(count: i32) -> String {
    format!("{count} {}", word(count, "own_word_members"))
}

/// Passes to TDLib what the helper wants to have sealed or opened. This must not
/// wait for the window, or the sound would break off whenever it is busy.
pub fn keep_secrets(
    client: i32,
    room: Arc<AtomicI32>,
    input: Arc<Mutex<ChildStdin>>,
) -> mpsc::UnboundedSender<Value> {
    let (sender, questions) = mpsc::unbounded::<Value>();
    std::thread::spawn(move || {
        block_on(questions.for_each_concurrent(None, |question| {
            let (room, input) = (room.load(Relaxed), input.clone());
            async move {
                let text = |name: &str| question[name].as_str().map(str::to_string);
                let done = if let Some(data) = text("seal") {
                    let open = question["open"].as_i64().unwrap_or(0) as i32;
                    functions::encrypt_group_call_data(room, GroupCallDataChannel::Main, data, open, client)
                        .await
                } else {
                    let user_id = question["from"].as_i64().unwrap_or(0);
                    let from = MessageSender::User(types::MessageSenderUser { user_id });
                    let data = text("data").unwrap_or_default();
                    functions::decrypt_group_call_data(room, from, None, data, client).await
                };
                let data = done.ok().map(|enums::Data::Data(data)| data.data);
                let answer = json!({ "secret": question["number"], "data": data });
                let mut input = input.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = writeln!(input, "{answer}").and_then(|()| input.flush());
            }
        }));
    });
    sender
}

impl Rustgram {
    fn link_client(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    /// Does what needs a window: that of the call if the call is what the user
    /// is busy with, or else the main one.
    pub fn call_with(
        &self,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(call) = self.windows.call.flatten().filter(|_| self.call_asks()) else {
            return self.call_main(act, cx);
        };
        let view = cx.entity();
        cx.defer(move |cx| {
            let _ = call.update(cx, |_, window, cx| view.update(cx, |this, cx| act(this, window, cx)));
        });
    }

    /// The same in the main window, which has the chats.
    pub fn call_main(
        &self,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity();
        cx.defer(move |cx| {
            let main = cx.windows().into_iter().find(|window| window.downcast::<Shell>().is_some());
            let Some(main) = main else { return };
            let _ = main.update(cx, |_, window, cx| view.update(cx, |this, cx| act(this, window, cx)));
        });
    }

    /// Asks before something is done.
    pub fn call_sure(
        &self,
        title: &'static str,
        words: String,
        action: &'static str,
        color: &'static str,
        then: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let step = Step::Sure { title, words, action, color, then: Rc::new(then) };
        self.call_with(|this, window, cx| this.ask(Dialog::LinkCall(step), window, cx), cx);
    }

    /// Panel::addPeople: a call of two becomes one of many.
    pub fn ask_more_people(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(call) = self.call.as_ref().filter(|call| call.stage == Stage::Talking) {
            self.calling.grows = call.number;
            self.ask_whom(GROWN, String::new(), window, cx);
        } else {
            self.notify_user(t("lng_call_error_add_not_started").into(), cx);
        }
    }

    /// Makes the call of many, and sends the other one over there: migrating.
    fn grow_call(&mut self, guests: Vec<i64>, cx: &mut Context<Self>) {
        // It may be over by now, and another one may go on.
        let number = self.calling.grows;
        let goes = move |call: &crate::calls::call::Call| call.number == number && call.stage == Stage::Talking;
        if !self.call.as_ref().is_some_and(goes) {
            return self.notify_user(t("own_it_has_already_ended").into(), cx);
        }
        let Some(client) = self.link_client() else {
            self.add_demo_link();
            self.carry_call(guests, cx);
            let way = types::InputGroupCallLink { link: DEMO_LINK.into() };
            return self.join_link_call(InputGroupCall::Link(way), cx);
        };
        cx.spawn(async move |this, cx| {
            let made = async {
                let enums::GroupCallInfo::GroupCallInfo(made) = functions::create_group_call(None, client).await?;
                functions::get_group_call(made.group_call_id, client).await
            };
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                if !this.call.as_ref().is_some_and(goes) {
                    return;
                }
                match made {
                    Ok(enums::GroupCall::GroupCall(call)) => {
                        let link = call.invite_link.clone();
                        this.on_room(call, cx);
                        if let Some(request) = this.discard_for(false, link.clone()) {
                            cx.spawn(async move |_, _| request.await).detach();
                        }
                        this.carry_call(guests, cx);
                        this.join_link_call(InputGroupCall::Link(types::InputGroupCallLink { link }), cx);
                        // Whatever keeps the user out, the next call is not that one.
                        if this.group.is_none() {
                            this.calling.carried = None;
                        }
                    }
                    Err(error) => {
                        this.notify_user(say("own_could_not_create_the_call", &[("message", &error.message)]), cx)
                    }
                }
            });
        })
        .detach();
    }

    /// What of the call of two goes on in the next one. The call itself is over.
    pub fn carry_call(&mut self, guests: Vec<i64>, cx: &mut Context<Self>) {
        let Some(call) = &self.call else { return };
        let carried = Carried { muted: call.muted, showing: call.showing.clone(), guests };
        self.drop_pictures(cx);
        self.call = None;
        self.calling.carried = Some(carried);
    }

    /// The call of many goes on: those who were chosen for it are called.
    pub fn call_carried(&mut self, cx: &mut Context<Self>) {
        let Some(carried) = self.calling.carried.take() else { return };
        let Some(group) = &self.group else { return };
        let (room, showing) = (group.room, carried.showing);
        match showing {
            Some(source) if source.starts_with(CAMERAS) => self.show_in_room(Some(source), cx),
            Some(source) => self.share_in_room(Some(source), cx),
            None => {}
        }
        if !carried.guests.is_empty() {
            let find = cx.new(|cx| TextInput::new("", cx));
            let (link, to) = (String::new(), carried.guests);
            self.do_link_call(Step::Invite { room, link, members: Vec::new(), find, to, film: false }, cx);
        }
    }

    /// Makes a call that everybody with its link can join.
    pub fn make_link_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        cx.notify();
        let Some(client) = self.link_client() else {
            self.add_demo_link();
            self.ask(Dialog::LinkCall(Step::Made { link: DEMO_LINK.into() }), window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let made = async {
                let enums::GroupCallInfo::GroupCallInfo(made) =
                    functions::create_group_call(None, client).await?;
                functions::get_group_call(made.group_call_id, client).await
            };
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| match made {
                Ok(enums::GroupCall::GroupCall(call)) => {
                    let step = Step::Made { link: call.invite_link.clone() };
                    this.on_room(call, cx);
                    this.ask(Dialog::LinkCall(step), window, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_create_the_call", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// Shows who is in a call and offers to join it.
    pub fn ask_link_call(&mut self, way: InputGroupCall, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.link_client() else {
            self.add_demo_link();
            let ids = self.demo_people();
            let step = Step::Join { way, count: ids.len() as i32, ids };
            self.ask(Dialog::LinkCall(step), window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_group_call_participants(way.clone(), 5, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(enums::GroupCallParticipants::GroupCallParticipants(found)) => {
                    let ids = found.participant_ids.iter().map(sender).collect();
                    let step = Step::Join { way, count: found.total_count, ids };
                    this.ask(Dialog::LinkCall(step), window, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_this_call_has_already").into(), cx);
                }
            });
        })
        .detach();
    }

    /// A click on the message about a call
    pub fn ask_call_of(
        &mut self,
        chat_id: i64,
        message_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let way = InputGroupCall::Message(types::InputGroupCallMessage { chat_id, message_id });
        self.ask_link_call(way, window, cx);
    }

    pub fn ask_people_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_room_menus();
        let Some((room, chat)) = self.group.as_ref().map(|group| (group.room, group.chat)) else { return };
        self.ask_whom(room, String::new(), window, cx);
        if chat == 0 {
            return;
        }
        self.find_members(room, chat, String::new(), cx);
        // The first 200 are known; the rest of a large group is found by name.
        if let Some(Dialog::LinkCall(Step::Invite { find, .. })) = &self.dialog {
            let mut last = String::new();
            cx.subscribe(&find.clone(), move |this, find, event, cx| {
                let query = find.read(cx).text().trim().to_string();
                if matches!(event, InputEvent::Changed) && query != last {
                    last = query.clone();
                    this.find_members(room, chat, query, cx);
                }
            })
            .detach();
        }
    }

    fn find_members(&mut self, room: i32, chat: i64, query: String, cx: &mut Context<Self>) {
        let Some(client) = self.link_client() else {
            return self.know_members(room, self.demo_people(), cx);
        };
        cx.spawn(async move |this, cx| {
            // AutoSearchTimeout, if something was typed
            if !query.is_empty() {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let still = this.read_with(cx, |this, cx| match &this.dialog {
                    Some(Dialog::LinkCall(Step::Invite { find, .. })) => find.read(cx).text().trim() == query,
                    _ => false,
                });
                if !still.unwrap_or(false) {
                    return;
                }
            }
            let found = functions::search_chat_members(chat, query, 200, None, client).await;
            let Ok(enums::ChatMembers::ChatMembers(found)) = found else { return };
            let ids = found.members.iter().map(|member| sender(&member.member_id)).collect();
            let _ = this.update(cx, |this, cx| this.know_members(room, ids, cx));
        })
        .detach();
    }

    fn know_members(&mut self, of: i32, ids: Vec<i64>, cx: &mut Context<Self>) {
        if let Some(Dialog::LinkCall(Step::Invite { room, members, .. })) = &mut self.dialog
            && *room == of
        {
            let fresh: Vec<_> = ids.into_iter().filter(|id| !members.contains(id)).collect();
            members.extend(fresh);
            cx.notify();
        }
    }

    /// With a link it asks where that is sent: ShareInviteLinkBox.
    pub fn ask_whom(&mut self, room: i32, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.observe(&find, |_, _, cx| cx.notify()).detach();
        let step = Step::Invite { room, link, members: Vec::new(), find, to: Vec::new(), film: false };
        self.ask(Dialog::LinkCall(step), window, cx);
    }

    /// The main button of the box
    pub fn do_link_call(&mut self, step: Step, cx: &mut Context<Self>) {
        let client = self.link_client();
        match step {
            Step::Made { link } => {
                let way = InputGroupCall::Link(types::InputGroupCallLink { link });
                self.join_link_call(way, cx);
            }
            Step::Join { way, .. } => self.join_link_call(way, cx),
            Step::Invite { link, to, .. } if !link.is_empty() => {
                for chat in to {
                    match client {
                        Some(_) => self.answer_in(chat, 0, link.clone().into(), None, cx),
                        None => self.add_demo_message(chat, link.clone(), None, None, None),
                    }
                }
                self.notify_user(t("lng_share_done").into(), cx);
            }
            Step::Invite { room: GROWN, to, .. } => self.grow_call(to, cx),
            Step::Sure { then, .. } => then(self, cx),
            Step::As(selves) => self.join_as(selves, cx),
            Step::Start { chat } => self.start_room(chat, cx),
            Step::Close { room, also } => {
                // It may have begun since, and nobody was asked about that one.
                if self.group.as_ref().is_some_and(|group| group.room == room && group.waits) {
                    if also {
                        self.end_room(room, cx);
                    }
                    self.leave_room(None, cx);
                }
            }
            Step::Stream(stream) => self.use_stream(stream, cx),
            Step::Record { room, filmed, upright } => self.ask_record_name(room, filmed, upright, cx),
            Step::RecordName { room, filmed, upright, name } => {
                let title = name.read(cx).text().trim().to_string();
                self.record_room(room, Some((title, filmed, upright)), cx);
            }
            Step::Invite { room, to, members, film, .. } => {
                // Calls of chats tell the members in the chat instead of ringing.
                let chat = self.group.as_ref().filter(|g| g.room == room && g.way.is_none()).map(|g| g.chat);
                let Some(chat) = chat else {
                    to.into_iter().for_each(|user| self.call_in(room, user, film, cx));
                    return;
                };
                let strangers: Vec<_> = to.iter().copied().filter(|id| !members.contains(id)).collect();
                if strangers.is_empty() {
                    return self.invite_members(room, to, cx);
                }
                // They have to come into the group first.
                let group = self.chat_name(chat);
                let words = match strangers.len() {
                    1 => tf("lng_group_call_add_to_group_one", &[("user", &self.names(&strangers)), ("group", &group)]),
                    all if all == to.len() => tf("lng_group_call_add_to_group_all", &[("group", &group)]),
                    _ => tf("lng_group_call_add_to_group_some", &[("group", &group)]),
                };
                self.call_sure("", words, t("lng_group_call_invite_button"), "lightButtonFg", move |this, cx| {
                    this.add_and_invite(room, chat, strangers.clone(), to.clone(), cx)
                }, cx);
            }
            // Whoever is taken out of a video chat leaves the group too: kickParticipantSure
            Step::Remove { room, user } if self.group.as_ref().is_some_and(|g| g.room == room && g.way.is_none()) => {
                let chat = self.group.as_ref().map_or(0, |group| group.chat);
                match client {
                    Some(client) => self.attempt(t("own_could_not_remove_the"), cx, async move {
                        let status = enums::ChatMemberStatus::Banned(Default::default());
                        functions::set_chat_member_status(chat, sender_of(user), status, client).await
                    }),
                    None => {
                        if let Some(group) = &mut self.group {
                            group.members.retain(|member| member.id != user);
                        }
                    }
                }
            }
            Step::Remove { room, user } => match client {
                Some(client) => {
                    let request = functions::ban_group_call_participants(room, vec![user], client);
                    self.attempt(t("own_could_not_remove_the"), cx, request);
                }
                None => {
                    if let Some(group) = &mut self.group {
                        group.members.retain(|member| member.id != user);
                    }
                }
            },
            Step::NewLink { room } => self.change_link(room, cx),
        }
        cx.notify();
    }

    fn invite_members(&mut self, room: i32, to: Vec<i64>, cx: &mut Context<Self>) {
        let words = match to.len() {
            1 => tf("lng_group_call_invite_done_user", &[("user", &self.names(&to))]),
            count => tn("lng_group_call_invite_done_many", count as i64, &[]).replace("**", ""),
        };
        let Some(client) = self.link_client() else { return self.notify_user(words, cx) };
        cx.spawn(async move |this, cx| {
            // At most ten at a time
            for some in to.chunks(10) {
                let done = functions::invite_video_chat_participants(room, some.to_vec(), client).await;
                if let Err(error) = done {
                    let words = format!("{}: {}", t("own_could_not_invite"), error.message);
                    let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
        })
        .detach();
    }

    fn add_and_invite(&mut self, room: i32, chat: i64, strangers: Vec<i64>, to: Vec<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.link_client() else { return self.invite_members(room, to, cx) };
        cx.spawn(async move |this, cx| {
            let added = crate::groups::manage::add_people(chat, strangers, 100, client).await;
            let _ = this.update(cx, |this, cx| match added {
                Ok(refused) => {
                    let to: Vec<_> = to.into_iter().filter(|id| !refused.contains(id)).collect();
                    if !to.is_empty() {
                        this.invite_members(room, to, cx);
                    }
                    if !refused.is_empty() {
                        this.call_with(move |this, window, cx| this.offer_link(chat, refused, window, cx), cx);
                    }
                }
                Err(error) => this.notify_user(format!("{}: {}", t("own_could_not_invite"), error.message), cx),
            });
        })
        .detach();
    }

    /// Rings at somebody, with a picture or without.
    fn call_in(&mut self, room: i32, user: i64, film: bool, cx: &mut Context<Self>) {
        use InviteGroupCallParticipantResult as Done;
        let name = self.member_name(user);
        let Some(client) = self.link_client() else { return self.ring(room, Ring { user, chat: user, message: 1 }, cx) };
        cx.spawn(async move |this, cx| {
            let done = functions::invite_group_call_participant(room, user, film, client).await;
            if let Ok(Done::Success(sent)) = &done {
                let ring = Ring { user, chat: sent.chat_id, message: sent.message_id };
                let _ = this.update(cx, |this, cx| this.ring(room, ring, cx));
            }
            let text = match done {
                Ok(Done::Success(_)) => tf("lng_confcall_invite_done_user", &[("user", &name)]),
                Ok(Done::UserAlreadyParticipant) => say("own_already_in_the_call", &[("name", &name)]),
                Ok(Done::UserPrivacyRestricted) => {
                    say("own_cant_be_invited_because", &[("name", &name)])
                }
                Ok(Done::UserWasBanned) => say("own_access_to_this_call", &[("name", &name)]),
                Err(error) => say("own_could_not_invite_2", &[("name", &name), ("message", &error.message)]),
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    /// Somebody is in the list as called, until they come, refuse or do not answer.
    fn ring(&mut self, room: i32, ring: Ring, cx: &mut Context<Self>) {
        let Some(group) = self.group.as_mut().filter(|group| group.room == room) else { return };
        group.rings.retain(|old| old.user != ring.user);
        group.rings.push(ring);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(PATIENCE as u64)).await;
            let _ = this.update(cx, |this, cx| this.end_ring(ring.chat, &[ring.message], cx));
        })
        .detach();
    }

    fn end_ring(&mut self, chat: i64, messages: &[i64], cx: &mut Context<Self>) {
        if let Some(group) = &mut self.group {
            group.rings.retain(|ring| ring.chat != chat || !messages.contains(&ring.message));
            cx.notify();
        }
    }

    /// lng_group_call_context_stop_ringing
    pub fn stop_ringing(&mut self, ring: Ring, cx: &mut Context<Self>) {
        self.close_room_menus();
        self.end_ring(ring.chat, &[ring.message], cx);
        if let Some(client) = self.link_client() {
            let request = functions::decline_group_call_invitation(ring.chat, ring.message, client);
            self.attempt(t("own_could_not_decline"), cx, request);
        }
    }

    fn change_link(&mut self, room: i32, cx: &mut Context<Self>) {
        let Some(client) = self.link_client() else {
            self.notify_user(t("own_in_the_example_the_link").into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = async {
                functions::revoke_group_call_invite_link(room, client).await?;
                functions::get_group_call(room, client).await
            };
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(enums::GroupCall::GroupCall(call)) => {
                        this.on_room(call, cx);
                        t("own_the_old_link_no").into()
                    }
                    Err(error) => say("own_could_not_change_the_link", &[("message", &error.message)]),
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    fn names(&self, ids: &[i64]) -> String {
        let names: Vec<_> = ids.iter().map(|id| self.member_name(*id)).filter(|n| !n.is_empty()).collect();
        names.join(", ")
    }

    /// People who can be asked in: the members of the group, and contacts and
    /// those the user writes with, if there is no group or it is `open`
    fn guests(&self, members: &[i64], open: bool, query: &str) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let inside = |id: i64| {
            self.group.as_ref().is_some_and(|group| group.members.iter().any(|m| m.id == id))
                || self.call.as_ref().is_some_and(|call| call.user == id)
        };
        let mut found: Vec<_> = self
            .people
            .iter()
            .filter(|(id, person)| {
                let near = match self.chat(**id) {
                    Some(chat) => chat.kind == ChatKind::Private,
                    None => person.contact,
                };
                let near = members.contains(*id) || (members.is_empty() || open) && near;
                near && !person.bot && **id != self.me && !SERVICES.contains(*id) && !inside(**id)
            })
            .map(|(id, person)| (!members.contains(id), person.name.to_lowercase(), *id))
            .filter(|(_, name, _)| !name.is_empty() && name.contains(&query))
            .collect();
        // The members first
        found.sort();
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// Title, body, button and its colour
    pub fn link_call_box(
        &self,
        step: &Step,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        match step {
            Step::Made { link } => {
                let copied = link.clone();
                let line = div()
                    .id("call-link")
                    .mt(px(14.))
                    .px(px(12.))
                    .h(px(40.))
                    .rounded(px(6.))
                    .bg(c("windowBgOver"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c("windowActiveTextFg"))
                            .child(link.clone()),
                    )
                    .child(icon("menu_copy", c("menuIconFg"), scale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(copied.clone()));
                        this.notify_user(t("lng_username_copied").into(), cx);
                    }));
                let note = t("own_anyone_with_this_link");
                (t("own_call_by_link"), div().child(note).child(line), t("own_join"), "lightButtonFg")
            }
            Step::Join { count, ids, .. } => {
                let faces = ids.iter().take(5).map(|id| {
                    let name = self.member_name(*id);
                    let photo = self.people.get(id).and_then(|person| self.files.get(&person.photo));
                    avatar(*id, &name, photo, 44.)
                });
                let who = if *count == 0 { t("own_nobody_yet").to_string() } else { people(*count) };
                let body = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex().justify_center().gap(px(6.)).children(faces))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(who))
                    .child(div().text_center().line_clamp(2).child(emoji::text(&self.names(ids))))
                    .child(
                        div()
                            .text_center()
                            .text_color(c("windowSubTextFg"))
                            .child(t("own_the_participants_will_see")),
                    );
                (t("lng_confcall_join_title"), body, t("lng_iv_join_channel"), "lightButtonFg")
            }
            Step::Invite { find, to, members, link, room, film } => {
                let share = !link.is_empty();
                // Who may add people to the group may ask in others than its members.
                let group = self.group.as_ref().filter(|group| group.room == *room && group.chat != 0);
                let open = group.and_then(|group| self.chat(group.chat)).is_some_and(|chat| chat.power.invite);
                let rings = !share && group.is_none();
                let query = find.read(cx).text().to_string();
                let pick = |this: &mut Self, id: i64, _: &mut Window, cx: &mut Context<Self>| {
                    if let Some(Dialog::LinkCall(Step::Invite { to, .. })) = &mut this.dialog {
                        match to.iter().position(|other| *other == id) {
                            Some(at) => drop(to.remove(at)),
                            None => to.push(id),
                        }
                    }
                    cx.notify();
                };
                let list = match share {
                    true => self.chat_picker(&query, to, cx, pick),
                    false => self.picker(self.guests(members, open, &query), to, cx, pick),
                };
                let films = rings.then(|| {
                    crate::settings::window::toggle("invite-film", t("own_with_camera"), *film).mx(px(-24.)).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Dialog::LinkCall(Step::Invite { film, .. })) = &mut this.dialog {
                                *film = !*film;
                            }
                            cx.notify();
                        },
                    ))
                });
                let (title, action) = match share {
                    true => (t("lng_group_call_share"), t("lng_group_invite_share")),
                    false => (t("own_invite_to_the_call"), t("own_invite")),
                };
                let action = if to.is_empty() { "" } else { action };
                let find = div().mx(px(-24.)).child(search(find));
                (title, div().child(find).children(films).child(list.mt(px(8.))), action, "lightButtonFg")
            }
            Step::Remove { user, .. } => {
                let name = self.member_name(*user);
                let chat = self.group.as_ref().map_or(0, |group| group.chat);
                let note = match (chat, *user > 0, self.room_in_channel(chat)) {
                    (0, ..) => say("own_remove_from_the_call_coming", &[("name", &name)]),
                    (_, true, true) => tf("lng_profile_sure_kick_channel", &[("user", &name)]),
                    (_, true, _) => tf("lng_profile_sure_kick", &[("user", &name)]),
                    (_, _, true) => tf("lng_group_call_remove_channel_from_channel", &[("channel", &name)]),
                    _ => tf("lng_group_call_remove_channel", &[("channel", &name)]),
                };
                let title = if chat == 0 { t("own_removing_a_member") } else { "" };
                (title, crate::kit::boxes::label(&note), t("lng_box_remove"), "attentionButtonFg")
            }
            Step::As(selves) => self.join_as_box(selves, cx),
            Step::Start { chat } => self.start_box(*chat, cx),
            Step::Close { room, also } => self.close_planned_box(*room, *also, scale, cx),
            Step::Stream(stream) => self.stream_box(stream, scale, cx),
            Step::Record { filmed, upright, .. } => self.record_box(*filmed, *upright, scale, cx),
            Step::RecordName { name, .. } => self.record_name_box(name),
            Step::Sure { title, words, action, color, .. } => (title, crate::kit::boxes::label(words), action, color),
            Step::NewLink { .. } => (
                t("lng_chat_link_new_title"),
                div().child(t("own_nobody_will_be_able")),
                t("own_change"),
                "attentionButtonFg",
            ),
        }
    }

    // ---- Being asked in ----

    pub fn on_invitation(&mut self, message: &types::Message, cx: &mut Context<Self>) {
        let MessageContent::MessageGroupCall(call) = &message.content else { return };
        if !rings(call, message.is_outgoing, model::now() - message.date as i64) {
            return;
        }
        // Who is talking already finds the message later.
        if self.invited.is_some() || self.in_call() || self.in_room() || self.others_call(cx) {
            return;
        }
        self.invite(message.chat_id, message.id, sender(&message.sender_id), call.is_video, cx);
    }

    fn invite(&mut self, chat: i64, message: i64, user: i64, video: bool, cx: &mut Context<Self>) {
        self.invited = Some(Invited { chat, message, user, video, _tune: Tune::ring() });
        self.call_forward(cx);
        cx.emit(crate::app::accounts::Ask::Call);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(PATIENCE as u64)).await;
            let _ = this.update(cx, |this, cx| this.end_invitation(chat, &[message], cx));
        })
        .detach();
    }

    /// The message about the call has changed.
    pub fn on_invitation_changed(
        &mut self,
        chat: i64,
        message: i64,
        content: &MessageContent,
        cx: &mut Context<Self>,
    ) {
        if !matches!(content, MessageContent::MessageGroupCall(call) if rings(call, false, 0)) {
            self.end_invitation(chat, &[message], cx);
        }
    }

    pub fn end_invitation(&mut self, chat: i64, messages: &[i64], cx: &mut Context<Self>) {
        self.end_ring(chat, messages, cx);
        if self.invited.as_ref().is_some_and(|i| i.chat == chat && messages.contains(&i.message)) {
            self.invited = None;
            cx.notify();
        }
    }

    fn answer_invitation(&mut self, accept: bool, cx: &mut Context<Self>) {
        let Some(Invited { chat: chat_id, message: message_id, .. }) = self.invited.take() else { return };
        cx.notify();
        if accept {
            if self.td.is_none() {
                self.add_demo_link();
            }
            let way = InputGroupCall::Message(types::InputGroupCallMessage { chat_id, message_id });
            self.join_link_call(way, cx);
        } else if let Some(client) = self.link_client() {
            let request = functions::decline_group_call_invitation(chat_id, message_id, client);
            self.attempt(t("own_could_not_decline"), cx, request);
        }
    }

    pub fn invited_panel(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let invited = self.invited.as_ref()?;
        let name = self.member_name(invited.user);
        let photo = self.people.get(&invited.user).and_then(|person| self.files.get(&person.photo));
        let round = |id, name, color: &str, label: &'static str, accept: bool| {
            div()
                .id(id)
                .w(px(90.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .child(
                    div()
                        .size(px(50.)) // callButton
                        .rounded_full()
                        .bg(c(color))
                        .hover(|s| s.opacity(0.88))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(name, c("windowFgActive"), scale)),
                )
                .child(div().text_size(px(12.)).child(label))
                .on_click(cx.listener(move |this, _, _, cx| this.answer_invitation(accept, cx)))
        };
        let what = if invited.video { t("own_invites_you_to_a") } else { t("own_invites_you_to_a_group") };
        let card = div()
            .w(px(320.))
            .h(px(380.))
            .rounded(px(12.))
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::layer())
            .flex()
            .flex_col()
            .items_center()
            .pt(px(44.))
            .child(avatar(invited.user, &name, photo, 130.))
            .child(
                div()
                    .mt(px(18.))
                    .max_w(px(280.))
                    .truncate()
                    .text_size(px(18.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&name)),
            )
            .child(div().mt(px(2.)).text_color(c("windowSubTextFg")).child(what))
            .child(div().flex_1())
            .child(
                div()
                    .mb(px(20.))
                    .flex()
                    .gap(px(24.))
                    .child(round("invited-no", "calls_call_discard", "callHangupBg", t("lng_call_decline"), false))
                    .child(round("invited-yes", "calls_call_answer", "callAnswerBg", t("own_join"), true)),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(c("layerBg"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(card)
                .into_any_element(),
        )
    }

    // ---- Made-up chats ----

    fn add_demo_link(&mut self) {
        let info = Info {
            active: true,
            count: 4,
            films: true,
            owned: true,
            link: DEMO_LINK.into(),
            emojis: ["🐼", "🎈", "🚀", "🍉"].map(String::from).to_vec(),
            ..Info::default()
        };
        self.rooms.insert(DEMO, info);
    }

    pub fn demo_people(&self) -> Vec<i64> {
        self.guests(&[], false, "").into_iter().take(3).collect()
    }

    /// `--link=<what>` shows one of the parts.
    pub fn show_demo_link(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let way = InputGroupCall::Link(types::InputGroupCallLink { link: DEMO_LINK.into() });
        match what {
            "made" => self.make_link_call(window, cx),
            "join" => self.ask_link_call(way, window, cx),
            "invited" => {
                let user = self.demo_people().first().copied().unwrap_or_default();
                self.invite(user, 1, user, false, cx);
            }
            _ => {
                self.add_demo_link();
                self.join_link_call(way, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_invitations_ring() {
        let call = types::MessageGroupCall::default();
        assert!(rings(&call, false, 5));
        assert!(!rings(&call, true, 5));
        assert!(!rings(&call, false, 600));
        for call in [
            types::MessageGroupCall { is_active: true, ..call.clone() },
            types::MessageGroupCall { was_missed: true, ..call.clone() },
            types::MessageGroupCall { duration: 9, ..call.clone() },
        ] {
            assert!(!rings(&call, false, 5));
        }
    }
}
