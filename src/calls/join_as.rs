//! As whom the user joins a video chat, themselves or a channel of theirs:
//! calls_choose_join_as.cpp

use crate::{
    calls::{
        group_call::{failure, sender, sender_of},
        link_call::Step,
    },
    kit::{
        boxes::{Dialog, label},
        emoji,
        lang::{say, t, tf},
        theme::c,
        toggles,
    },
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use tdlib_rs::{enums, functions};

/// The choice in the box
#[derive(Clone)]
pub struct Selves {
    pub room: i32,
    pub chat: i64,
    /// Who the user may be, and who is chosen
    pub ids: Vec<i64>,
    pub who: i64,
    /// The user is there already as somebody else.
    pub inside: bool,
}

/// Who the user is there at first, and whether they have to be asked.
fn first(ids: &[i64], known: Option<i64>, me: i64) -> (i64, bool) {
    let known = known.filter(|id| ids.contains(id));
    let who = known.or_else(|| ids.iter().copied().find(|id| *id == me)).or(ids.first().copied()).unwrap_or(me);
    let only_me = ids.iter().all(|id| *id == me);
    (who, !only_me && known.is_none())
}

impl Rustgram {
    /// processList: the user joins at once if there is nothing to choose, or if
    /// it was chosen before.
    pub fn join_as_whom(&mut self, room: i32, chat: i64, cx: &mut Context<Self>) {
        // StartRtmpProcess: the broadcast of another program is that of the channel.
        let own = self.chat(chat).is_some_and(|chat| chat.power.owner);
        if own && self.rooms.get(&room).is_some_and(|info| info.stream) {
            return self.open_room(room, chat, None, chat, Vec::new(), cx);
        }
        let Some(client) = self.client() else {
            let own = self.chats.iter().filter(|other| other.kind == crate::telegram::model::ChatKind::Channel && other.power.calls);
            let ids: Vec<_> = [self.me].into_iter().chain(own.map(|chat| chat.id).take(2)).collect();
            // In the first group it was chosen before.
            let known = (chat == 12).then_some(self.me);
            return self.join_as_known(room, chat, ids, known, cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_video_chat_available_participants(chat, client).await;
            let ids = match found {
                Ok(enums::MessageSenders::MessageSenders(found)) => found.senders.iter().map(sender).collect(),
                // Nobody is let in under a name that they have not chosen.
                Err(error) => {
                    let words = say("own_could_not_sign_in", &[("value", &failure(&error.message))]);
                    let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
                    return;
                }
            };
            let known = functions::get_chat(chat, client).await.ok();
            let known = known.and_then(|enums::Chat::Chat(chat)| chat.video_chat.default_participant_id);
            let _ = this.update(cx, |this, cx| {
                this.join_as_known(room, chat, ids, known.as_ref().map(sender), cx)
            });
        })
        .detach();
    }

    fn join_as_known(&mut self, room: i32, chat: i64, ids: Vec<i64>, known: Option<i64>, cx: &mut Context<Self>) {
        let (who, ask) = first(&ids, known, self.me);
        let selves = Selves { room, chat, ids, who, inside: false };
        if ask {
            self.call_with(|this, window, cx| this.ask(Dialog::LinkCall(Step::As(selves)), window, cx), cx);
        } else {
            self.join_as(selves, cx);
        }
    }

    /// The box was agreed to, or there was nothing to ask.
    pub fn join_as(&mut self, selves: Selves, cx: &mut Context<Self>) {
        let Selves { room, chat, ids, who, inside } = selves;
        if let Some(client) = self.client().filter(|_| ids.len() > 1) {
            cx.spawn(async move |_, _| {
                let _ = functions::set_video_chat_default_participant(chat, sender_of(who), client).await;
            })
            .detach();
        }
        if !inside {
            return self.open_room(room, chat, None, who, ids, cx);
        }
        // rejoinAs
        let Some(group) = self.group.as_mut().filter(|group| group.room == room && group.who != who) else { return };
        group.who = who;
        group.members.retain(|member| !member.me);
        self.enter_room(cx);
        let words = if self.room_in_channel(chat) {
            "lng_group_call_join_as_changed_channel"
        } else {
            "lng_group_call_join_as_changed"
        };
        self.notify_user(tf(words, &[("name", &self.member_name(who))]), cx);
    }

    /// Title, body, button and its colour
    pub fn join_as_box(&self, selves: &Selves, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let channel = self.room_in_channel(selves.chat);
        let title = match (selves.inside, channel) {
            (true, _) => "lng_group_call_display_as_header",
            (_, true) => "lng_group_call_join_as_header_channel",
            _ => "lng_group_call_join_as_header",
        };
        let rows = selves.ids.iter().map(|id| {
            let (id, on) = (*id, *id == selves.who);
            let name = self.member_name(id);
            let photo = match self.people.get(&id) {
                Some(person) => self.files.get(&person.photo),
                None => self.chat(id).and_then(|chat| chat.photo.as_ref()),
            };
            let about = match self.chat(id).filter(|_| id != self.me) {
                Some(chat) => chat.status.clone(),
                None => t("lng_group_call_join_as_personal").into(),
            };
            div()
                .id(("room-as", id as u64))
                .mx(px(-24.))
                .px(px(24.))
                .h(px(52.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(toggles::radio("radio", on))
                .child(avatar(id, &name, photo, 36.))
                .child(
                    div()
                        .min_w_0()
                        .line_height(px(18.))
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                        .child(div().truncate().text_color(c("windowSubTextFg")).child(about)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Dialog::LinkCall(Step::As(selves))) = &mut this.dialog {
                        selves.who = id;
                    }
                    cx.notify();
                }))
        });
        let list = div().id("room-as-list").mt(px(8.)).max_h(px(312.)).overflow_y_scroll().children(rows);
        let body = label(t("lng_group_call_join_as_about")).child(list);
        let action = if selves.inside { "lng_settings_save" } else { "lng_continue" };
        (t(title), body, t(action), "lightButtonFg")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_has_no_choice_is_not_asked() {
        assert_eq!(first(&[7], None, 7), (7, false));
        assert_eq!(first(&[], None, 7), (7, false));
        assert_eq!(first(&[-3, 7], None, 7), (7, true));
        assert_eq!(first(&[-3, 7], Some(-3), 7), (-3, false));
        // The channel is not theirs any more.
        assert_eq!(first(&[-3, 7], Some(-9), 7), (7, true));
        // Who may only be a channel there
        assert_eq!(first(&[-3], None, 7), (-3, true));
    }
}
