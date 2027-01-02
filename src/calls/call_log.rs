//! The calls of the last time, from all chats.

use crate::kit::lang::t;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    messages::later::small,
    telegram::model::{self, CardKind},
    kit::theme::c,
    telegram::td::CHANNELS,
    ui::{Rustgram, avatar, menu_item, popup},
};
use gpui::{Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, Window, div, prelude::*, px};
use std::collections::HashSet;
use tdlib_rs::{
    enums::{FoundMessages, MessageContent},
    functions, types,
};

const PAGE: i32 = 50;

#[derive(Clone, Debug, PartialEq)]
struct Talk {
    chat: i64,
    title: String,
    lost: bool,
    date: i64,
    seconds: i32,
    message: i64,
}

#[derive(Clone, Default)]
pub struct Log {
    missed: bool,
    talks: Vec<Talk>,
    /// Where the next page begins; empty at the end
    next: String,
    loading: bool,
    failed: bool,
    /// Which chats with a video chat going on everybody can find
    open: HashSet<i64>,
    /// The record whose menu is open, by its place, and where
    menu: Option<(usize, Point<Pixels>)>,
    /// Late answers to another question are dropped.
    number: u32,
}

fn talk(message: &types::Message) -> Option<Talk> {
    read(message.chat_id, message.id, message.is_outgoing, message.date as i64, &message.content)
}

fn read(chat: i64, message: i64, out: bool, date: i64, content: &MessageContent) -> Option<Talk> {
    let MessageContent::MessageCall(call) = content else { return None };
    let CardKind::Call { title, lost, seconds, .. } = crate::calls::call::note(call, out) else {
        return None;
    };
    Some(Talk { chat, title, lost, date, seconds, message })
}

impl Rustgram {
    fn log(&mut self) -> Option<&mut Log> {
        match &mut self.dialog {
            Some(Dialog::Calls(log)) => Some(log),
            _ => None,
        }
    }

    pub fn ask_calls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        self.ask(Dialog::Calls(Log::default()), window, cx);
        self.load_calls(cx);
        // Only TDLib knows whether a group has a public name.
        let rooms: Vec<_> = self.live_rooms().map(|chat| chat.id).filter(|id| *id < CHANNELS).collect();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            for chat in rooms {
                let group = functions::get_supergroup(crate::telegram::requests::supergroup(chat), client).await;
                let Ok(tdlib_rs::enums::Supergroup::Supergroup(group)) = group else { continue };
                if group.usernames.is_some_and(|names| !names.active_usernames.is_empty()) {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(log) = this.log() {
                            log.open.insert(chat);
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
    }

    /// ChannelHasActiveCall: somebody is in the video chat of these.
    fn live_rooms(&self) -> impl Iterator<Item = &model::Chat> {
        self.chats.iter().filter(|chat| chat.room != 0 && chat.calling)
    }

    /// Messages were deleted, and calls among them.
    pub fn forget_talks(&mut self, chat: i64, messages: &[i64], cx: &mut Context<Self>) {
        if let Some(log) = self.open_box(|dialog| match dialog {
            Dialog::Calls(log) => Some(log),
            _ => None,
        }) {
            let count = log.talks.len();
            log.talks.retain(|talk| talk.chat != chat || !messages.contains(&talk.message));
            if log.talks.len() < count {
                log.menu = None;
                cx.notify();
            }
        }
    }

    /// BoxController::rowContextMenu
    fn talk_menu(&self, log: &Log, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (at, place) = log.menu?;
        let talk = log.talks.get(at)?;
        let (chat, message) = (talk.chat, talk.message);
        let close = |this: &mut Self| {
            if let Some(log) = this.log() {
                log.menu = None;
            }
        };
        let (drop, show) = (t("lng_context_delete_selected"), t("lng_context_to_msg"));
        let items = vec![
            menu_item("talk-delete", "menu_delete", drop, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    close(this);
                    let dialog = Dialog::Delete { chat, messages: vec![message], revoke: false, choice: true };
                    this.ask(dialog, window, cx);
                },
            )),
            menu_item("talk-show", "menu_show_in_chat", show, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    close(this);
                    this.close_boxes(window, cx);
                    this.show_message(chat, message, window, cx);
                },
            )),
        ];
        Some(popup(place, items, cx.listener(move |this, _, _, cx| {
            close(this);
            cx.notify()
        })))
    }

    fn turn_calls(&mut self, missed: bool, cx: &mut Context<Self>) {
        if let Some(log) = self.log().filter(|log| log.missed != missed) {
            *log = Log { missed, number: log.number + 1, ..Log::default() };
            self.load_calls(cx);
        }
    }

    fn load_calls(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(log) = self.log().filter(|log| !log.loading) else { return };
        let Some(client) = client else {
            let talk = |chat, title: &str, lost, hours: i64, seconds| Talk {
                message: 1,
                chat,
                title: title.into(),
                lost,
                date: model::now() - hours * 3600,
                seconds,
            };
            log.talks = [
                talk(3, t("lng_call_incoming"), false, 1, 252),
                talk(13, t("lng_call_missed"), true, 20, 0),
                talk(3, t("lng_call_video_outgoing"), false, 30, 1900),
            ]
            .into_iter()
            .filter(|talk| !log.missed || talk.lost)
            .collect();
            return cx.notify();
        };
        log.loading = true;
        let (missed, next, number) = (log.missed, log.next.clone(), log.number);
        cx.spawn(async move |this, cx| {
            let answer = functions::search_call_messages(next, PAGE, missed, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(log) = this.log().filter(|log| log.number == number) else { return };
                log.loading = false;
                match answer {
                    Ok(FoundMessages::FoundMessages(found)) => {
                        log.talks.extend(found.messages.iter().filter_map(talk));
                        log.next = found.next_offset;
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        log.failed = log.talks.is_empty();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn calls_box(&self, log: &Log, scale: f32, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        let rooms: Vec<_> = self
            .live_rooms()
            .map(|chat| {
                let id = chat.id;
                let status = match (chat.kind == model::ChatKind::Channel, log.open.contains(&id)) {
                    (true, true) => t("lng_create_public_channel_title"),
                    (true, _) => t("lng_create_private_channel_title"),
                    (_, true) => t("lng_create_public_group_title"),
                    _ => t("lng_create_private_group_title"),
                };
                let join = div()
                    .id(("room-join", id as u64))
                    .flex_none()
                    .p(px(4.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(c("windowBgRipple")))
                    .child(icon("menu_video_chat", c("windowActiveTextFg"), scale))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_boxes(window, cx);
                        this.join_room(id, cx);
                    }));
                div()
                    .id(("room", id as u64))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(avatar(id, &chat.title, chat.photo.as_ref(), 42.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&chat.title)))
                            .child(div().text_color(dim).child(status.to_lowercase())),
                    )
                    .child(join)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_far(id, window, cx);
                    }))
            })
            .collect();
        let head = |text: &'static str| {
            let head = div().px(px(24.)).pt(px(6.)).pb(px(4.)).font_weight(FontWeight::SEMIBOLD);
            head.text_color(c("windowActiveTextFg")).child(text)
        };
        let live = (!rooms.is_empty()).then(|| {
            // The calls come after a head of their own.
            let calls = head(t("lng_call_box_title"));
            div().child(head(t("lng_call_box_groupcalls_subtitle"))).children(rooms).child(calls)
        });
        let tabs = [(t("lng_filters_all_short"), false), (t("own_missed_2"), true)].map(|(label, missed)| {
            let on = log.missed == missed;
            small(label, label, if on { "windowActiveTextFg" } else { "windowSubTextFg" })
                .on_click(cx.listener(move |this, _, _, cx| this.turn_calls(missed, cx)))
        });
        let rows: Vec<_> = log
            .talks
            .iter()
            .enumerate()
            .map(|(at, talk)| {
                let id = talk.chat;
                let user = self.chat(id).map_or(id, |chat| chat.peer);
                let name = self.chat_name(id);
                let photo = self.chat(id).and_then(|chat| chat.photo.as_ref()).or_else(|| {
                    self.people.get(&user).and_then(|person| self.files.get(&person.photo))
                });
                let color = c(if talk.lost { "attentionButtonFg" } else { "windowSubTextFg" });
                let long = match talk.seconds {
                    0 => String::new(),
                    seconds => format!(", {}", model::duration(seconds)),
                };
                let about = format!("{}{long}", talk.title);
                div()
                    .id(("talk", at))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(avatar(user, &name, photo, 42.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(emoji::text(&name)),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(dim)
                                            .child(model::list_date(talk.date)),
                                    ),
                            )
                            .child(div().truncate().text_color(color).child(about)),
                    )
                    .child(
                        div()
                            .id(("talk-again", at))
                            .flex_none()
                            .p(px(4.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(c("windowBgRipple")))
                            .child(icon("menu_calls_receive", c("windowActiveTextFg"), scale))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_boxes(window, cx);
                                this.open_call(user, cx);
                            })),
                    )
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        if let Some(log) = this.log() {
                            log.menu = Some((at, event.position));
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_far(id, window, cx);
                    }))
            })
            .collect();
        let note = match (log.loading, log.failed, rows.is_empty()) {
            (true, _, true) => Some(t("lng_community_chat_loading")),
            (_, true, _) => Some(t("own_could_not_load_the")),
            (_, _, true) => Some(t("own_no_calls_yet")),
            _ => None,
        };
        let more = !log.next.is_empty();
        let clear = (!log.talks.is_empty()).then(|| {
            small("clear-calls", t("lng_call_box_clear_button"), "attentionButtonFg").on_click(cx.listener(
                |this, _, window, cx| {
                    let sure = crate::groups::manage::Sure::DropCalls { revoke: false };
                    this.ask(Dialog::Sure(sure), window, cx);
                },
            ))
        });
        let top = div().flex().gap(px(20.)).children(tabs).child(div().flex_1()).children(clear);
        let list = {
            div()
                .id("talks")
                .h(px(320.))
                .overflow_y_scroll()
                .children(live)
                .children(note.map(|note| div().px(px(24.)).text_color(dim).child(note)))
                .children(rows)
                .when(more, |el| {
                    let label = if log.loading { t("lng_community_chat_loading") } else { t("lng_view_button_full_article") };
                    el.child(
                        div().px(px(24.)).py(px(10.)).child(
                            small("more-calls", label, "windowActiveTextFg")
                                .on_click(cx.listener(|this, _, _, cx| this.load_calls(cx))),
                        ),
                    )
                })
        };
        let list = crate::kit::scroll::scrolled("talks-scroll", list, |bar| bar.solid().edges());
        div().child(top).child(div().mt(px(10.)).mx(px(-24.)).child(list)).children(self.talk_menu(log, scale, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::enums::CallDiscardReason;

    #[test]
    fn only_calls_are_in_the_log() {
        let call = MessageContent::MessageCall(types::MessageCall {
            is_video: true,
            discard_reason: CallDiscardReason::HungUp,
            duration: 7,
        });
        let found = read(5, 4, true, 9, &call).unwrap();
        assert_eq!((found.chat, found.message, found.seconds, found.lost), (5, 4, 7, false));
        assert_eq!(found.title, "Исходящий видеозвонок");
        assert_eq!(read(5, 4, true, 9, &MessageContent::MessageExpiredPhoto), None);
    }
}
