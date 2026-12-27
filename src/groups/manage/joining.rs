//! Links to come in by, and those who ask to be let in.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    messages::later::small,
    telegram::model::{self},
    telegram::td::CHANNELS,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    Context, Div, Window, div, px,
};
use tdlib_rs::{
    enums::{
        ChatInviteLink, ChatInviteLinkMembers, ChatMemberStatus as Status,
    },
    functions,
};

impl Rustgram {
    /// Who has joined through a link
    pub fn show_came(&mut self, chat: i64, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let now = model::now();
            let people = vec![(21, now - 7200), (33, now - 90_000), (47, now - 400_000)];
            return self.ask(Dialog::Came { people }, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found =
                functions::get_chat_invite_link_members(chat, url, false, None, 100, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(ChatInviteLinkMembers::ChatInviteLinkMembers(found)) => {
                    let people = found.members.iter();
                    let people = people.map(|m| (m.user_id, m.joined_chat_date as i64)).collect();
                    this.ask(Dialog::Came { people }, window, cx);
                }
                Err(error) => {
                    this.notify_user(format!("Список не загрузился: {}", error.message), cx)
                }
            });
        })
        .detach();
    }

    pub fn create_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manage) = self.manage().cloned() else { return };
        let (chat, until, asks) = (manage.chat, until(manage.span), manage.ask);
        let limit = if asks { 0 } else { manage.uses };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                let until = until as i64;
                if let Some(url) = &manage.editing {
                    if let Some(link) = known.links.iter_mut().find(|link| link.url == *url) {
                        (link.until, link.limit, link.asks) = (until, limit, asks);
                    }
                    if let Some(manage) = self.manage() {
                        manage.editing = None;
                    }
                    return cx.notify();
                }
                let url = format!("https://t.me/+primer{}", known.links.len() + 1);
                known.links.push(Link { url, primary: false, until, limit, used: 0, asks });
            }
            return cx.notify();
        };
        if let Some(url) = manage.editing {
            return self.act("Ссылка изменена", Some(Page::Links), window, cx, async move {
                // The name was perhaps given elsewhere and has to stay.
                let ChatInviteLink::ChatInviteLink(old) =
                    functions::get_chat_invite_link(chat, url.clone(), client).await?;
                functions::edit_chat_invite_link(chat, url, old.name, until, limit, asks, client)
                    .await?;
                Ok(chat)
            });
        }
        self.act("Ссылка создана", Some(Page::Links), window, cx, async move {
            let name = String::new();
            functions::create_chat_invite_link(chat, name, until, limit, asks, client).await?;
            Ok(chat)
        });
    }

    pub fn set_approval(&mut self, chat: i64, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.approval = on;
            }
            return cx.notify();
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            functions::toggle_supergroup_join_by_request(CHANNELS - chat, on, client).await?;
            Ok(chat)
        });
    }

    pub fn on_asks(&mut self, id: i64, count: i32, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.requests = count;
        }
        let closed = self.asks_closed.get(&id).copied().unwrap_or(0);
        // The bar comes back for new people only.
        if count < closed {
            self.asks_closed.insert(id, count);
        }
        let open = |m: &mut Manage| m.chat == id && m.page == Page::Requests && !m.busy;
        if self.manage().is_some_and(open) {
            self.load_known(id, cx);
        }
    }

    /// Lets one person in or turns them away; without a person, everybody.
    pub fn answer_asks(
        &mut self,
        chat: i64,
        person: Option<i64>,
        approve: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done = match (person.is_some(), approve) {
            (true, true) => "Заявка принята",
            (true, false) => "Заявка отклонена",
            (false, true) => "Заявки приняты",
            (false, false) => "Заявки отклонены",
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                let answered = |ask: &Asking| person.is_none_or(|id| id == ask.user);
                for ask in known.asking.iter().filter(|ask| approve && answered(ask)) {
                    known.statuses.insert(ask.user, Status::Member(Default::default()));
                }
                known.asking.retain(|ask| !answered(ask));
                let left = known.asking.len() as i32;
                self.on_asks(chat, left, cx);
            }
            self.show_members(chat);
            return self.notify_user(done.into(), cx);
        };
        self.act(done, Some(Page::Requests), window, cx, async move {
            match person {
                Some(id) => functions::process_chat_join_request(chat, id, approve, client).await?,
                None => {
                    let every = String::new();
                    functions::process_chat_join_requests(chat, every, approve, client).await?
                }
            }
            Ok(chat)
        });
    }

    pub fn asks_page(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let asking = self.known.get(&chat).map(|known| known.asking.as_slice()).unwrap_or_default();
        if asking.is_empty() {
            return div().text_color(c("windowSubTextFg")).child("Новых заявок нет");
        }
        let rows: Vec<_> = asking
            .iter()
            .map(|ask| {
                let (id, name) = (ask.user, self.chat_name(ask.user));
                let photo = self.people.get(&id).and_then(|person| self.files.get(&person.photo));
                let answer = |key: &'static str, label, color: &str, approve| {
                    small((key, id as u64), label, color).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.answer_asks(chat, Some(id), approve, window, cx)
                        },
                    ))
                };
                div()
                    .flex()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(8.))
                    .child(avatar(id, &name, photo, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(emoji::text(&name)))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(c("windowSubTextFg"))
                                    .child(model::date_time(ask.date))
                                    .when(!ask.bio.is_empty(), |el| {
                                        el.child(div().line_clamp(2).child(emoji::text(&ask.bio)))
                                    }),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .flex()
                                    .gap(px(16.))
                                    .child(answer("ask-yes", "Принять", "windowActiveTextFg", true))
                                    .child(answer("ask-no", "Отклонить", "attentionButtonFg", false)),
                            ),
                    )
            })
            .collect();
        let every = |id: &'static str, label, color: &str, approve| {
            small(id, label, color).on_click(cx.listener(move |this, _, window, cx| {
                this.ask(Dialog::Sure(Sure::Everybody { chat, approve }), window, cx)
            }))
        };
        div()
            .child(
                crate::kit::scroll::scrolled("asks-scroll", div().id("asks").mx(px(-24.)).max_h(px(330.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
            )
            .when(asking.len() > 1, |el| {
                el.child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .gap(px(16.))
                        .child(every("asks-yes", "Принять все", "windowActiveTextFg", true))
                        .child(every("asks-no", "Отклонить все", "attentionButtonFg", false)),
                )
            })
    }

    /// The bar above a chat that people want to join
    pub fn asks_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.selected.filter(|_| self.thread.is_none())?;
        let chat = self.chat(id).filter(|chat| chat.power.invite)?;
        let count = chat.requests;
        if count <= self.asks_closed.get(&id).copied().unwrap_or(0) {
            return None;
        }
        let forms = ["заявка", "заявки", "заявок"];
        let label = format!("{count} {} на вступление", model::plural(count, forms));
        Some(
            div()
                .flex_none()
                .h(px(crate::messages::pinned::HEIGHT))
                .flex()
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("asks-bar")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pl(px(49.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // The list may have changed since it was loaded.
                            if this.td.is_some() {
                                this.known.remove(&id);
                            }
                            this.ask_manage(id, Page::Requests, window, cx)
                        })),
                )
                .child(
                    div()
                        .id("close-asks")
                        .flex_none()
                        .w(px(49.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(crate::kit::icons::icon("box_button_close", c("historyReplyCancelFg"), scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.asks_closed.insert(id, count);
                            cx.notify();
                        })),
                ),
        )
    }
}

/// The shortest offered span that does not end earlier than a moment
pub fn span_of(until: i64, now: i64) -> i32 {
    let left = until - now;
    let spans = SPANS.iter().map(|(span, _)| *span);
    match until {
        0 => 0,
        _ => spans.filter(|span| *span as i64 >= left && *span > 0).min().unwrap_or(30 * DAY),
    }
}

/// When a span from now ends; zero is never
pub fn until(span: i32) -> i32 {
    if span == 0 { 0 } else { model::now() as i32 + span }
}
