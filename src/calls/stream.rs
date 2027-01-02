//! A broadcast from another program: where it has to send the picture and the
//! sound, and with which key: calls_group_rtmp.cpp

use crate::{
    calls::link_call::Step,
    kit::{
        boxes::{Dialog, label, label_rich},
        icons::icon,
        lang::{say, t},
        theme::c,
    },
    ui::Rustgram,
};
use gpui::{ClipboardItem, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// Whether the key can be read
#[derive(Clone, Copy, PartialEq)]
pub enum Seen {
    Hidden,
    /// The user reads first what the key is.
    Warned,
    Shown,
}

#[derive(Clone)]
pub struct Stream {
    chat: i64,
    /// Zero as long as the video chat has not begun
    room: i32,
    url: String,
    key: String,
    seen: Seen,
}

impl Rustgram {
    /// Asks Telegram for the address and the key, or for a new key.
    pub fn ask_stream(&mut self, chat: i64, room: i32, fresh: bool, cx: &mut Context<Self>) {
        self.close_room_menus();
        let show = move |this: &mut Self, url: String, key: String, cx: &mut Context<Self>| {
            let step = Step::Stream(Stream { chat, room, url, key, seen: Seen::Hidden });
            this.call_with(|this, window, cx| this.ask(Dialog::LinkCall(step), window, cx), cx);
        };
        let Some(client) = self.client() else {
            let key = if fresh { "654321:primer-novyj" } else { "123456:primer" };
            return show(self, "rtmps://dc4-1.rtmp.t.me/s/".into(), key.into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = if fresh {
                functions::replace_video_chat_rtmp_url(chat, client).await
            } else {
                functions::get_video_chat_rtmp_url(chat, client).await
            };
            let _ = this.update(cx, |this, cx| match found {
                // The user has left it, and is busy with something else.
                Ok(_) if room != 0 && this.group.as_ref().is_none_or(|group| group.room != room) => {}
                Ok(enums::RtmpUrl::RtmpUrl(types::RtmpUrl { url, stream_key })) => show(this, url, stream_key, cx),
                Err(error) => this.notify_user(say("own_could_not_get_the", &[("message", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// The main button: the broadcast begins, or it goes on already.
    pub fn use_stream(&mut self, stream: Stream, cx: &mut Context<Self>) {
        if stream.room == 0 {
            self.make_room(stream.chat, 0, true, cx);
        }
    }

    /// Title, body, button and its colour
    pub fn stream_box(&self, stream: &Stream, scale: f32, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let head = |text: &'static str| {
            div().mt(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg")).child(text)
        };
        let copy = |id: &'static str, what: &str, told: &'static str| -> Stateful<Div> {
            let what = what.to_string();
            press(id).child(icon("menu_copy", c("menuIconFg"), scale)).on_click(cx.listener(move |this, _, _, cx| {
                crate::app::hidden::copy(cx, ClipboardItem::new_string(what.clone()));
                this.notify_user(t(told).into(), cx);
            }))
        };
        let look = |id: &'static str, to: Seen| {
            press(id).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Dialog::LinkCall(Step::Stream(stream))) = &mut this.dialog {
                    stream.seen = to;
                }
                cx.notify();
            }))
        };
        let line = |text: SharedString| {
            div().h(px(32.)).flex().items_center().gap(px(4.)).child(div().flex_1().min_w_0().truncate().child(text))
        };
        let shown = stream.seen == Seen::Shown;
        let key = if shown { stream.key.clone() } else { "•".repeat(20) };
        let eye = if shown { "menu_mute" } else { "menu_show_in_chat" };
        let eye = look("stream-look", if shown { Seen::Hidden } else { Seen::Warned })
            .child(icon(eye, c("menuIconFg"), scale));
        let warning = (stream.seen == Seen::Warned).then(|| {
            div()
                .mt(px(6.))
                .child(label_rich(t("lng_group_call_rtmp_key_warning")))
                .child(
                    look("stream-understood", Seen::Shown)
                        .w_auto()
                        .text_color(c("windowActiveTextFg"))
                        .child(t("lng_from_request_understand")),
                )
        });
        let chat_room = (stream.chat, stream.room);
        let revoke = div()
            .id("stream-revoke")
            .mt(px(12.))
            .cursor_pointer()
            .text_color(c("attentionButtonFg"))
            .child(t("lng_group_call_rtmp_revoke"))
            .on_click(cx.listener(move |this, _, window, cx| {
                let (chat, room) = chat_room;
                this.close_dialog(window, cx);
                let words = t("lng_group_call_rtmp_revoke_sure").into();
                this.call_sure("", words, t("lng_group_invite_context_revoke"), "attentionButtonFg", move |this, cx| {
                    this.ask_stream(chat, room, true, cx)
                }, cx);
            }));
        let body = label(t("lng_group_call_rtmp_info"))
            .child(head(t("lng_group_call_rtmp_url_subtitle")))
            .child(line(stream.url.clone().into()).child(copy("stream-url", &stream.url, "lng_group_call_rtmp_url_copied")))
            .child(head(t("lng_group_call_rtmp_key_subtitle")))
            .child(line(key.into()).child(eye).child(copy("stream-key", &stream.key, "lng_group_call_rtmp_key_copied")))
            .children(warning)
            .child(revoke);
        // The bar is in the margin of the box and not over the words.
        let body = body.id("stream-list").px(px(24.)).max_h(px(340.)).overflow_y_scroll();
        let body = div().mx(px(-24.)).child(crate::kit::scroll::scrolled("stream-scroll", body, |bar| bar.solid().edges()));
        let action = if stream.room == 0 { t("lng_group_call_rtmp_start") } else { "" };
        (t("lng_group_call_rtmp_title"), body, action, "lightButtonFg")
    }
}

/// A small button beside a line
fn press(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(32.))
        .h(px(32.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
}
