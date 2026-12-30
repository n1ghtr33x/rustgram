//! Putting things in order: pinned topics and parts of «Избранное», revoked links, people written to
//! most and recent stickers.

use crate::kit::lang::say;
use crate::{
    chats::{recent::Forget, secret::Ask},
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::t,
    messages::later::small,
    groups::manage::Sure,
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
            .shadow_lg()
            .flex()
            .items_center()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("dialogsNameFg"))
            .child(div().truncate().child(emoji::text(&self.name)))
    }
}

impl Rustgram {
    /// Makes the row of a pinned topic movable.
    pub fn movable_topic(
        &self,
        row: Stateful<Div>,
        (chat, id): (i64, i64),
        name: String,
        width: f32,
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
                let over = Some((key, at.y > event.bounds.center().y));
                if this.pin_over != over {
                    this.pin_over = over;
                    cx.notify();
                }
            }))
            .children(line.map(|(_, after)| {
                div()
                    .absolute()
                    .left(px(8.))
                    .right(px(8.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(c("windowBgActive"))
                    .map(|el| if after { el.bottom_0() } else { el.top_0() })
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

    /// The links that no longer work, below the others
    pub fn revoked_links(&self, chat: i64, cx: &mut Context<Self>) -> Option<Div> {
        let links = self.known.get(&chat)?.revoked.clone();
        if links.is_empty() {
            return None;
        }
        let drop = |el: Stateful<Div>, link: Option<String>, cx: &mut Context<Self>| {
            el.on_click(cx.listener(move |this, _, window, cx| {
                let sure = Sure::DropRevoked { chat, link: link.clone() };
                this.ask(Dialog::Sure(sure), window, cx)
            }))
        };
        let rows: Vec<_> = links
            .into_iter()
            .enumerate()
            .map(|(i, url)| {
                div()
                    .py(px(5.))
                    .flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c("windowSubTextFg"))
                            .child(url.clone()),
                    )
                    .child(drop(
                        small(("revoked-drop", i), t("lng_box_delete"), "attentionButtonFg"),
                        Some(url),
                        cx,
                    ))
            })
            .collect();
        let head = div()
            .flex()
            .justify_between()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("own_revoked_links")))
            .child(drop(small("revoked-all", t("lng_group_invite_context_delete_all"), "attentionButtonFg"), None, cx));
        Some(
            div()
                .mt(px(16.))
                .child(head)
                .child(crate::kit::scroll::scrolled("revoked-scroll", div().id("revoked").mt(px(4.)).max_h(px(90.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges())),
        )
    }

    /// Forgets one revoked link, or all of them.
    pub fn drop_revoked(
        &mut self,
        chat: i64,
        link: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = crate::groups::manage::Page::Links;
        self.ask_manage(chat, page, window, cx);
        let (me, client) = (self.me, self.client());
        cx.spawn(async move |this, cx| {
            let done = match (client, link.clone()) {
                (None, _) => Ok(()),
                (Some(client), Some(link)) => {
                    functions::delete_revoked_chat_invite_link(chat, link, client).await
                }
                (Some(client), None) => {
                    functions::delete_all_revoked_chat_invite_links(chat, me, client).await
                }
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    if let Some(known) = this.known.get_mut(&chat) {
                        known.revoked.retain(|url| link.as_ref().is_some_and(|link| link != url));
                    }
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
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
