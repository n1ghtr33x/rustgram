//! Those who ask to be let in: answering them, and the bar above the chat.
//! edit_peer_requests_box.cpp and history_view_requests_bar.cpp.

use super::*;
use crate::kit::lang::{tf, tn};
use gpui::FontWeight;

/// historyRequestsHeight and historyRequestsUserpics. The bar is as high as
/// the pinned one, because it folds with it.
const HEIGHT: f32 = crate::messages::pinned::HEIGHT;
const FACE: f32 = 22.;
const STEP: f32 = 8.;

impl Rustgram {
    /// More or fewer people ask to be let in.
    pub fn on_asks(&mut self, id: i64, count: i32, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.requests = count;
        }
        let closed = self.asks_closed.get(&id).copied().unwrap_or(0);
        // The bar comes back for new people only.
        if count < closed {
            self.asks_closed.insert(id, count);
        }
        self.want_asks(id, cx);
        let open = |m: &mut Manage| m.chat == id && m.page == Page::Crew(Role::Asking) && !m.busy && m.crew.fewer(count);
        if self.manage().is_some_and(open) {
            self.crew_again(cx);
        }
    }

    /// Asks who are the last that want to join, for the bar above the chat.
    pub fn want_asks(&mut self, id: i64, cx: &mut Context<Self>) {
        let may = self.chat(id).is_some_and(|chat| chat.power.invite && chat.requests > 0);
        if !may {
            return;
        }
        let Some(client) = self.client() else { return self.load_known(id, cx) };
        cx.spawn(async move |this, cx| {
            // TDLib keeps the chat, so this asks nobody else.
            let Ok(enums::Chat::Chat(raw)) = functions::get_chat(id, client).await else { return };
            let asking = raw.pending_join_requests.map(|asks| asks.user_ids).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.known.entry(id).or_default().asking = asking;
                this.asks_faces(id, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn asks_faces(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(known) = self.known.get(&id) else { return };
        let people = known.asking.iter().filter_map(|id| self.people.get(id));
        let faces: Vec<i32> = people.map(|person| person.photo).filter(|id| *id != 0).collect();
        self.want_files(&faces, cx);
    }

    /// Lets one person in or turns them away; without a person, everybody.
    pub fn answer_asks(&mut self, chat: i64, person: Option<i64>, approve: bool, cx: &mut Context<Self>) {
        let done = match (person, approve) {
            (Some(id), true) => {
                let key = match self.is_channel(chat) {
                    true => "lng_group_requests_was_added_channel",
                    false => "lng_group_requests_was_added",
                };
                tf(key, &[("user", &self.name_seen(id))])
            }
            (Some(_), false) => String::new(),
            (None, true) => t("own_manage_everybody_in").into(),
            (None, false) => t("own_manage_everybody_out").into(),
        };
        let answered = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(manage) = this.manage() {
                manage.busy = false;
                manage.crew.forget(person);
            }
            if let Some(known) = this.known.get_mut(&chat) {
                known.asking.retain(|id| person.is_some_and(|person| person != *id));
            }
            if !done.is_empty() {
                this.notify_user(done, cx);
            }
            cx.notify();
        };
        let Some(client) = self.client() else {
            let left = self.chat(chat).map_or(0, |chat| chat.requests);
            if let Some(known) = self.known.get_mut(&chat).filter(|_| approve) {
                let new = known.asking.iter().filter(|id| person.is_none_or(|person| person == **id));
                let new: Vec<_> = new.map(|id| (*id, Status::Member(Default::default()))).collect();
                known.statuses.extend(new);
            }
            self.show_members(chat);
            answered(self, cx);
            return self.on_asks(chat, if person.is_some() { left - 1 } else { 0 }, cx);
        };
        let Some(manage) = self.manage().filter(|manage| !manage.busy) else { return };
        // Only those who have come by the link that the list is about
        let link = if manage.page == Page::Crew(Role::Asked) { manage.chosen.clone() } else { String::new() };
        (manage.busy, manage.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match person {
                Some(id) => functions::process_chat_join_request(chat, id, approve, client).await,
                None => functions::process_chat_join_requests(chat, link, approve, client).await,
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => answered(this, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.manage_failed(explain(&error.message), cx)
                }
            });
        })
        .detach();
    }

    /// The bar above a chat that people want to join
    pub fn asks_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.selected.filter(|_| self.thread.is_none())?;
        let chat = self.chat(id).filter(|chat| chat.power.invite)?;
        let count = chat.requests;
        if count <= self.asks_closed.get(&id).copied().unwrap_or(0) {
            return None;
        }
        // They came with the chat, so nothing has told of them yet.
        if !self.known.contains_key(&id) {
            let view = cx.weak_entity();
            cx.defer(move |cx| drop(view.update(cx, |this, cx| this.want_asks(id, cx))));
        }
        let asking = self.known.get(&id).map(|known| known.asking.as_slice()).unwrap_or_default();
        let label = match (count, asking.first()) {
            (1, Some(first)) => tf("lng_group_requests_pending_user", &[("user", &self.name_seen(*first))]),
            _ => tn("lng_group_requests_pending", count as i64, &[]),
        };
        // Every face covers a part of the one before it.
        let faces = asking.iter().take(3).enumerate().map(|(at, id)| {
            let face = div().flex_none().rounded_full().p(px(2.)).bg(c("historyComposeAreaBg"));
            face.when(at > 0, |el| el.ml(px(2. - STEP))).child(self.speaker_face(*id, FACE))
        });
        // What is around the faces: twice what is above them
        let side = HEIGHT - FACE;
        Some(
            div()
                .flex_none()
                .h(px(HEIGHT))
                .flex()
                .bg(c("historyComposeAreaBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("asks-bar")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pl(px(side - 2.))
                        .flex()
                        .items_center()
                        .gap(px(side - 2.))
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(div().flex_none().flex().items_center().children(faces))
                        .child(div().min_w_0().truncate().child(crate::kit::emoji::text(&label)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_manage(id, Page::Crew(Role::Asking), window, cx)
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
