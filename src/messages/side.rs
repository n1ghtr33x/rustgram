//! The round button beside a message: a post is passed on, a saved message
//! leads to where it was saved from, a pinned one to its place in the chat,
//! and a post without a bubble to its comments. Message::displayFastShare,
//! displayGoToOriginal and displayRightActionComments of
//! history_view_message.cpp.

use crate::{
    kit::{backdrop, icons::icon, theme::c},
    messages::{
        forward::{Parcel, signed},
        interact,
    },
    telegram::{
        model::{self, Chat, ChatKind, MediaKind, Message, Origin, Way, demo_media},
        requests::wait_for_chat,
    },
    ui::{Row, Rustgram},
};
use gpui::{
    AnyElement, Bounds, Canvas, ClickEvent, ContentMask, Context, FontWeight, Pixels, Window, canvas, div, point, prelude::*, px, size,
};
use tdlib_rs::{
    enums::{MessageOrigin, MessageProperties},
    functions,
};

/// historyFastShareSize, historyFastShareLeft and historyFastShareBottom
const SIZE: f32 = 31.;
const LEFT: f32 = 13.;
const BOTTOM: f32 = 5.;
/// The height of semiboldFont
const LINE: f32 = 18.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Share,
    Original,
    Comments(i32),
}

/// What a message has at its side. `(kind, bot, saved, pins)` tell of the chat,
/// `post` whether the message was passed on from a channel.
fn side(message: &Message, (kind, bot, saved, pins): (ChatKind, bool, bool, bool), kept: bool, post: bool) -> Option<Side> {
    if message.service.is_some() || message.way != Way::Sent {
        return None;
    }
    if pins {
        return (!message.out || kind == ChatKind::Channel).then_some(Side::Original);
    }
    if saved {
        return message.origin.is_some().then_some(Side::Original);
    }
    let lone = |message| crate::ui::alone_or_round(message, &crate::ui::lone_emoji(message));
    if let Some(count) = message.comments.filter(|_| lone(message)) {
        return Some(Side::Comments(count));
    }
    let share = match kind {
        ChatKind::Channel => true,
        ChatKind::Private if message.out => false,
        ChatKind::Private => post || bot && (message.media.is_some() || message.page.is_some()),
        ChatKind::Group => false,
    };
    (share && !kept).then_some(Side::Share)
}

impl Rustgram {
    /// The buttons of the messages in sight and where they are. The rows have
    /// written down by then where their bubbles are.
    fn side_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<(AnyElement, Bounds<Pixels>)> {
        let scale = window.scale_factor();
        let Some(chat) = self.selected.and_then(|id| self.chat(id)).filter(|_| self.chosen.ids.is_empty()) else {
            return Vec::new();
        };
        let known = (chat.kind, chat.bot, chat.id == self.me, self.pins_open());
        let shown = &self.bar.shown;
        let (spots, bodies) = (shown.spots.borrow(), shown.bodies.borrow());
        let rows = spots.keys().filter_map(|ix| match self.rows.get(*ix)? {
            Row::Message { message, .. } => Some(message),
            _ => None,
        });
        let buttons = rows.filter_map(|message| {
            let from = message.origin.as_ref().and_then(|origin| self.chat(origin.id));
            let post = from.is_some_and(|from| from.kind == ChatKind::Channel);
            let side = side(message, known, self.is_kept(message.id), post)?;
            let mut body = *bodies.get(&message.id)?;
            body.size.height -= px(interact::below(message));
            // rightActionSize: the number of comments stands under the icon.
            let count = match side {
                Side::Comments(count @ 1..) => interact::short_count(count),
                _ => String::new(),
            };
            let (width, height) = match count.is_empty() {
                true => (SIZE, SIZE),
                false => {
                    let words = crate::ui::measure(&count, 4000., FontWeight::SEMIBOLD, window).0;
                    (SIZE.max(2. * BOTTOM + words), SIZE + BOTTOM + LINE)
                }
            };
            let skip = ((body.size.height - px(height)) / 2.).clamp(px(0.), px(BOTTOM));
            // hasRightLayout
            let right = message.out && !shown.wide.get() && chat.kind != ChatKind::Channel;
            // calculateFullRight: the time stands beside what has no bubble.
            let time = match crate::ui::alone_or_round(message, &crate::ui::lone_emoji(message)) {
                true => crate::ui::measure(&message.stamp(), 200., FontWeight::NORMAL, window).0 + crate::ui::pin_width(message),
                false => 0.,
            };
            let left = if right { body.left() - px(LEFT + width) } else { body.right() + px(LEFT + time) };
            let place = Bounds::new(point(left, body.bottom() - skip - px(height)), size(px(width), px(height)));
            let name = match side {
                Side::Share => "fast_share",
                Side::Original => "fast_to_original",
                Side::Comments(_) => "fast_comments",
            };
            let (message, chat) = (message.clone(), chat.id);
            let button = div()
                .id(("side", message.id as u64))
                .size_full()
                .rounded(px(SIZE / 2.))
                .flex()
                .flex_col()
                .items_center()
                .cursor_pointer()
                .bg(backdrop::service_bg())
                .child(div().h(px(SIZE)).flex().items_center().child(icon(name, c("msgServiceFg"), scale)))
                .when(!count.is_empty(), |el| {
                    let words = div().line_height(px(LINE)).font_weight(FontWeight::SEMIBOLD).child(count);
                    el.child(words.text_color(c("msgServiceFg")))
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    match side {
                        Side::Share => this.side_share(chat, &message, event.modifiers().control, window, cx),
                        Side::Original if this.pins_open() => {
                            // The way back leads to this message.
                            this.thread.iter_mut().for_each(|thread| thread.post = message.id);
                            this.go_back(window, cx);
                        }
                        Side::Original => this.side_origin(chat, &message, true, window, cx),
                        Side::Comments(_) => this.open_comments(chat, message.id, window, cx),
                    }
                }));
            Some((button.into_any_element(), place))
        });
        buttons.collect()
    }

    /// What lies over the list for these buttons.
    pub fn side_layer(&self, cx: &mut Context<Self>) -> Canvas<Vec<AnyElement>> {
        let view = cx.weak_entity();
        let layer = canvas(
            move |bounds, window, cx| {
                let found = view.update(cx, |this, cx| this.side_view(window, cx)).unwrap_or_default();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let buttons = found.into_iter().map(|(mut button, place)| {
                        button.prepaint_as_root(place.origin, place.size.into(), window, cx);
                        button
                    });
                    buttons.collect()
                })
            },
            |bounds, mut buttons: Vec<AnyElement>, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    buttons.iter_mut().for_each(|button| button.paint(window, cx));
                });
            },
        );
        layer.absolute().inset_0()
    }

    /// FastShareMessage, and with Ctrl FastShareMessageToSelf
    fn side_share(&mut self, from: i64, message: &Message, own: bool, window: &mut Window, cx: &mut Context<Self>) {
        let whole = self.chat(from).map(|chat| crate::media::album::members(&chat.messages, message.id));
        let messages = whole.filter(|found| !found.is_empty()).unwrap_or(vec![message.clone()]);
        let client = self.client();
        let id = message.id;
        cx.spawn_in(window, async move |this, cx| {
            let (may, may_hide) = match client {
                None => (true, true),
                Some(client) => match functions::get_message_properties(from, id, client).await {
                    Ok(MessageProperties::MessageProperties(found)) => (found.can_be_forwarded, found.can_be_copied),
                    Err(_) => (false, false),
                },
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let parcel = Parcel { from, messages, nameless: false, may_hide, at: None };
                match own {
                    _ if !may => this.tell_kept(cx),
                    true => this.forward(parcel, vec![this.me], Default::default(), cx),
                    false => this.ask_forward(parcel, window, cx),
                }
            });
        })
        .detach();
    }

    /// Posts that have no bubble, and one that somebody signed: `--demo=9402`
    pub fn add_demo_posts(&mut self) {
        let mut chat = Chat::new(9402, ChatKind::Channel, "Посты без пузыря");
        chat.status = "640 подписчиков".into();
        let post = |id: i64, comments| Message {
            id,
            sender_id: 9402,
            sender: "Посты без пузыря".into(),
            comments: Some(comments),
            date: model::now() - (9 - id) * 1200,
            ..Message::default()
        };
        let media = |kind| Some(demo_media(kind));
        let from = signed("Новости Rust", "Редакция");
        chat.messages = vec![
            Message { origin: Some(Origin { id: 101, name: from }), text: "Вышла новая сборка".into(), ..post(1, 2) },
            Message { media: media(MediaKind::Sticker), ..post(2, 0) },
            Message { media: media(MediaKind::Circle), ..post(3, 1250) },
            Message { text: "🚀".into(), ..post(4, 14) },
        ];
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        chat.place(model::ALL, 1, false);
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
    }

    /// Goes to where a message was passed on from: with `saved` to the chat it
    /// was saved from, or else to the channel whose post it is.
    pub fn side_origin(&mut self, chat: i64, message: &Message, saved: bool, window: &mut Window, cx: &mut Context<Self>) {
        let author = message.origin.as_ref().map_or(0, |origin| origin.id);
        let Some(client) = self.client() else {
            return match author {
                0 => self.notify_user(crate::kit::lang::t("lng_forwarded_hidden").into(), cx),
                _ => self.open_profile(author, cx),
            };
        };
        let id = message.id;
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_message(chat, id, client).await;
            let info = found.ok().and_then(|tdlib_rs::enums::Message::Message(found)| found.forward_info);
            let post = info.and_then(|info| {
                let saved = info.source.filter(|_| saved).map(|source| (source.chat_id, source.message_id));
                let origin = match info.origin {
                    MessageOrigin::Channel(origin) => Some((origin.chat_id, origin.message_id)),
                    _ => None,
                };
                [saved, origin].into_iter().flatten().find(|(chat, message)| *chat != 0 && *message != 0)
            });
            let there = match post {
                Some((chat, _)) => functions::get_chat(chat, client).await.is_ok() && wait_for_chat(&this, chat, cx).await,
                None => false,
            };
            let _ = this.update_in(cx, |this, window, cx| match post.filter(|_| there) {
                Some((chat, message)) => {
                    this.section_forward();
                    this.show_message(chat, message, window, cx);
                }
                None if author != 0 => this.open_profile(author, cx),
                None => this.notify_user(crate::kit::lang::t("lng_forwarded_hidden").into(), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_some_messages_have_a_button() {
        let plain = Message { id: 1, text: "a".into(), ..Message::default() };
        let out = Message { out: true, ..plain.clone() };
        let passed = Message { origin: Some(Origin { id: 5, name: "b".into() }), ..plain.clone() };
        let channel = (ChatKind::Channel, false, false, false);
        let person = (ChatKind::Private, false, false, false);
        assert_eq!(side(&plain, channel, false, false), Some(Side::Share));
        // A protected channel gives nothing away.
        assert_eq!(side(&plain, channel, true, false), None);
        assert_eq!(side(&plain, person, false, false), None);
        assert_eq!(side(&passed, person, false, true), Some(Side::Share));
        assert_eq!(side(&passed, (ChatKind::Private, false, true, false), false, false), Some(Side::Original));
        assert_eq!(side(&plain, (ChatKind::Group, false, false, false), false, true), None);
        assert_eq!(side(&plain, (ChatKind::Group, false, false, true), true, false), Some(Side::Original));
        assert_eq!(side(&out, (ChatKind::Group, false, false, true), false, false), None);
        // The way to the comments is in the bubble, if there is one.
        let post = Message { comments: Some(3), ..plain.clone() };
        assert_eq!(side(&post, channel, false, false), Some(Side::Share));
        let sticker = Message { media: Some(demo_media(MediaKind::Sticker)), text: String::new(), ..post };
        assert_eq!(side(&sticker, channel, true, false), Some(Side::Comments(3)));
    }
}
