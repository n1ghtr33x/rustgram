//! Putting things in order: pinned topics and parts of «Избранное», revoked links, people written to
//! most and recent stickers.

use crate::kit::lang::say;
use crate::{
    chats::{recent::Forget, secret::Ask},
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::t,
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, DragMoveEvent, FontWeight, Render, Stateful, Window, div,
    prelude::*, px,
};
use tdlib_rs::{enums, functions};

/// A pinned topic that follows the mouse, or a pinned part of «Избранное»
#[derive(Clone)]
pub struct DragTopic {
    chat: i64,
    id: i64,
    name: String,
    width: f32,
}

impl Render for DragTopic {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(self.width))
            .h(px(54.))
            .px(px(39.))
            .rounded(px(8.))
            .opacity(0.9)
            .bg(c("dialogsBgOver"))
            .shadow(crate::kit::shadow::menu())
            .flex()
            .items_center()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("dialogsNameFg"))
            .child(div().truncate().child(emoji::text(&self.name)))
    }
}

impl Rustgram {
    /// Makes the row of a pinned topic movable, or its tab, which stands
    /// `beside` the others.
    pub fn movable_topic(
        &self,
        row: Stateful<Div>,
        (chat, id): (i64, i64),
        name: String,
        width: f32,
        beside: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = id;
        let line = self.pin_over.filter(|(over, _)| *over == key && cx.has_active_drag());
        let view = cx.weak_entity();
        row.relative()
            .on_drag(DragTopic { chat, id, name, width }, move |drag, _, _, cx| {
                let _ = view.update(cx, |this, _| this.pin_over = None);
                cx.new(|_| drag.clone())
            })
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DragTopic>, _, cx| {
                let at = event.event.position;
                if !event.bounds.contains(&at) {
                    return;
                }
                let middle = event.bounds.center();
                let over = Some((key, if beside { at.x > middle.x } else { at.y > middle.y }));
                if this.pin_over != over {
                    this.pin_over = over;
                    cx.notify();
                }
            }))
            .children(line.map(|(_, after)| {
                let line = div().absolute().rounded_full().bg(c("windowBgActive"));
                match (beside, after) {
                    (true, true) => line.top(px(8.)).bottom(px(8.)).w(px(2.)).right_0(),
                    (true, false) => line.top(px(8.)).bottom(px(8.)).w(px(2.)).left_0(),
                    (false, true) => line.left(px(8.)).right(px(8.)).h(px(2.)).bottom_0(),
                    (false, false) => line.left(px(8.)).right(px(8.)).h(px(2.)).top_0(),
                }
            }))
    }

    pub fn drop_topic_here(&mut self, drag: &DragTopic, cx: &mut Context<Self>) {
        cx.notify();
        let Some((target, after)) = self.pin_over.take() else { return };
        let chat = drag.chat;
        if chat == self.me {
            return self.arrange_saved(drag.id, target, after, cx);
        }
        let Some((old, new)) = self.forums.arrange(chat, drag.id as i32, target as i32, after) else {
            return;
        };
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Err(error) = functions::set_pinned_forum_topics(chat, new, client).await else {
                return;
            };
            eprintln!("TDLib: {} {}", error.code, error.message);
            let _ = this.update(cx, |this, cx| {
                this.forums.put_in_order(chat, &old);
                this.notify_user(t("own_could_not_change_the_order_of").into(), cx);
            });
        })
        .detach();
    }

    pub fn unpin_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let request = functions::unpin_all_forum_topic_messages(chat, id, client);
            self.attempt(t("own_could_not_unpin"), cx, request);
        }
    }

    /// The menu of a face among the people written to most
    pub fn render_frequent_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chat, at) = self.recent.menu?;
        let words = t("own_remove_from_frequent");
        let item = menu_item("frequent-drop", "menu_remove", words, scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.recent.menu = None;
                this.recent.top.retain(|id| *id != chat);
                if let Some(client) = this.client() {
                    let kind = enums::TopChatCategory::Users;
                    let request = functions::remove_top_chat(kind, chat, client);
                    this.attempt(t("own_could_not_remove_the_contact"), cx, request);
                }
                cx.notify();
            }),
        );
        let words = t("lng_recent_hide_top");
        let hide = menu_item("frequent-hide", "menu_cancel", words, scale).text_color(c("attentionButtonFg"));
        let hide = hide.on_click(cx.listener(|this, _, window, cx| {
            this.recent.menu = None;
            this.ask(Dialog::Secret(Ask::Forget(Forget::People)), window, cx);
        }));
        Some(popup(
            at,
            vec![item, hide],
            cx.listener(|this, _, _, cx| {
                this.recent.menu = None;
                cx.notify();
            }),
        ))
    }

    pub fn clear_stickers(&mut self, cx: &mut Context<Self>) {
        self.thing_menu = None;
        cx.notify();
        let Some(client) = self.client() else {
            return self.notify_user(t("own_the_recent_stickers_are").into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let done = functions::clear_recent_stickers(false, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.reload_stickers(cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_pinned_topics_trade_places() {
        let mut forums = crate::chats::forum::Forums::default();
        for (id, order, pinned) in [(1, 9, true), (2, 5, true), (3, 7, false)] {
            forums.add_test(8, id, order, pinned);
        }
        assert_eq!(forums.arrange(8, 1, 2, true), Some((vec![1, 2], vec![2, 1])));
        assert_eq!(forums.arrange(8, 1, 2, true), None);
        assert_eq!(forums.arrange(8, 1, 3, true), None);
        forums.put_in_order(8, &[1, 2]);
        assert_eq!(forums.arrange(8, 2, 1, false), Some((vec![1, 2], vec![2, 1])));
    }
}
