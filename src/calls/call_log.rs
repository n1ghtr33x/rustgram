//! The calls of the last time, from all chats.

use crate::kit::lang::t;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    messages::later::small,
    telegram::model::{self, CardKind},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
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
}

#[derive(Clone, Default)]
pub struct Log {
    missed: bool,
    talks: Vec<Talk>,
    /// Where the next page begins; empty at the end
    next: String,
    loading: bool,
    failed: bool,
    /// Late answers to another question are dropped.
    number: u32,
}

fn talk(message: &types::Message) -> Option<Talk> {
    read(message.chat_id, message.is_outgoing, message.date as i64, &message.content)
}

fn read(chat: i64, out: bool, date: i64, content: &MessageContent) -> Option<Talk> {
    let MessageContent::MessageCall(call) = content else { return None };
    let CardKind::Call { title, lost, seconds, .. } = crate::calls::call::note(call, out) else {
        return None;
    };
    Some(Talk { chat, title, lost, date, seconds })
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
                .h(px(380.))
                .overflow_y_scroll()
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
        div().child(top).child(div().mt(px(10.)).mx(px(-24.)).child(list))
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
        let found = read(5, true, 9, &call).unwrap();
        assert_eq!((found.chat, found.seconds, found.lost), (5, 7, false));
        assert_eq!(found.title, "Исходящий видеозвонок");
        assert_eq!(read(5, true, 9, &MessageContent::MessageExpiredPhoto), None);
    }
}
