//! Group calls that belong to no chat: making a link, coming in by one, asking
//! people in and being asked. The call itself is in `group_call`, and TDLib seals
//! what is said there, see `call_seal`.

use crate::kit::lang::{say, word};
use crate::{
    kit::boxes::Dialog,
    calls::call::Tune,
    kit::emoji,
    calls::group_call::{Info, sender},
    kit::icons::icon,
    kit::input::TextInput,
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
const SERVICES: [i64; 3] = [777000, 1271266957, 489000];

/// What a box asks about such a call
#[derive(Clone)]
pub enum Step {
    /// The link is there; does the user want to come in too?
    Made { link: String },
    Join { way: InputGroupCall, count: i32, ids: Vec<i64> },
    /// Asks people in; those of the group, if they are known. With a link
    /// the chats are chosen that it is sent to.
    Invite { room: i32, link: String, members: Vec<i64>, find: Entity<TextInput>, to: Vec<i64> },
    Remove { room: i32, user: i64 },
    NewLink { room: i32 },
}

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
        let Some(client) = self.link_client() else {
            return self.know_members(room, self.demo_people(), cx);
        };
        cx.spawn(async move |this, cx| {
            // ponytail: the first 200; a large group needs a request for each search
            let found = functions::search_chat_members(chat, String::new(), 200, None, client).await;
            let Ok(enums::ChatMembers::ChatMembers(found)) = found else { return };
            let ids = found.members.iter().map(|member| sender(&member.member_id)).collect();
            let _ = this.update(cx, |this, cx| this.know_members(room, ids, cx));
        })
        .detach();
    }

    fn know_members(&mut self, of: i32, ids: Vec<i64>, cx: &mut Context<Self>) {
        if let Some(Dialog::LinkCall(Step::Invite { room, members, to, .. })) = &mut self.dialog
            && *room == of
        {
            // Who is not in the list any more could not be taken back.
            to.retain(|id| ids.contains(id));
            *members = ids;
            cx.notify();
        }
    }

    /// With a link it asks where that is sent: ShareInviteLinkBox.
    pub fn ask_whom(&mut self, room: i32, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.observe(&find, |_, _, cx| cx.notify()).detach();
        let step = Step::Invite { room, link, members: Vec::new(), find, to: Vec::new() };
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
            Step::Invite { room, to, .. } => {
                let Some(client) = client else {
                    self.notify_user(say("own_invited", &[("value", &self.names(&to))]), cx);
                    return;
                };
                // Calls of chats tell the members in the chat instead of ringing.
                if self.group.as_ref().is_some_and(|g| g.room == room && g.way.is_none()) {
                    // At most ten at a time
                    for some in to.chunks(10) {
                        let request = functions::invite_video_chat_participants(room, some.to_vec(), client);
                        self.attempt(t("own_could_not_invite"), cx, request);
                    }
                    return;
                }
                for user in to {
                    self.call_in(room, user, client, cx);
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

    fn call_in(&self, room: i32, user: i64, client: i32, cx: &mut Context<Self>) {
        use InviteGroupCallParticipantResult as Done;
        let name = self.member_name(user);
        cx.spawn(async move |this, cx| {
            let done = functions::invite_group_call_participant(room, user, false, client).await;
            let text = match done {
                Ok(Done::Success(_)) => say("own_the_invitation_is_sent", &[("name", &name)]),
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

    /// People who can be asked in: the members of the group, or contacts and
    /// those the user writes with
    fn guests(&self, members: &[i64], query: &str) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let inside =
            |id: i64| self.group.as_ref().is_some_and(|group| group.members.iter().any(|m| m.id == id));
        let mut found: Vec<_> = self
            .people
            .iter()
            .filter(|(id, person)| {
                let near = match self.chat(**id) {
                    Some(chat) => chat.kind == ChatKind::Private,
                    None => person.contact,
                };
                let near = if members.is_empty() { near } else { members.contains(*id) };
                near && !person.bot && **id != self.me && !SERVICES.contains(*id) && !inside(**id)
            })
            .map(|(id, person)| (person.name.to_lowercase(), *id))
            .filter(|(name, _)| !name.is_empty() && name.contains(&query))
            .collect();
        found.sort();
        found.into_iter().map(|(_, id)| id).collect()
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
            Step::Invite { find, to, members, link, .. } => {
                let share = !link.is_empty();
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
                    false => self.picker(self.guests(members, &query), to, cx, pick),
                };
                let field = div()
                    .mt(px(10.))
                    .pb(px(6.))
                    .border_b_2()
                    .border_color(c("activeLineFg"))
                    .child(find.clone());
                let (title, action) = match share {
                    true => (t("lng_group_call_share"), t("lng_group_invite_share")),
                    false => (t("own_invite_to_the_call"), t("own_invite")),
                };
                let action = if to.is_empty() { "" } else { action };
                (title, div().child(field).child(list.mt(px(8.))), action, "lightButtonFg")
            }
            Step::Remove { user, .. } => {
                let name = self.member_name(*user);
                let note = say("own_remove_from_the_call_coming", &[("name", &name)]);
                (t("own_removing_a_member"), crate::kit::boxes::label(&note), t("lng_box_delete"), "attentionButtonFg")
            }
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
        self.guests(&[], "").into_iter().take(3).collect()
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
