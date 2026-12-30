//! Forwarding messages, and choosing a chat for them.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::{InputEvent, TextInput},
    telegram::model::{self, ALL, ChatKind, Message, Origin},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{MessageOrigin, Messages},
    functions, types,
};

/// What the user has chosen to forward.
#[derive(Clone)]
pub struct Parcel {
    pub from: i64,
    /// Oldest first
    pub messages: Vec<Message>,
    /// Send them as own messages, without the names of their authors
    pub nameless: bool,
    pub may_hide: bool,
}

/// Who wrote a forwarded message first.
pub fn origin(
    info: &types::MessageForwardInfo,
    name_of: impl Fn(i64) -> Option<String>,
) -> Origin {
    let (id, name) = match &info.origin {
        MessageOrigin::User(o) => (o.sender_user_id, name_of(o.sender_user_id)),
        MessageOrigin::HiddenUser(o) => (0, Some(o.sender_name.clone())),
        MessageOrigin::Chat(o) => (o.sender_chat_id, name_of(o.sender_chat_id)),
        MessageOrigin::Channel(o) => (o.chat_id, name_of(o.chat_id)),
    };
    let name = name.filter(|name| !name.is_empty()).unwrap_or_else(|| "неизвестного".into());
    Origin { id, name }
}

impl Rustgram {
    pub fn chat_name(&self, id: i64) -> String {
        if let Some(chat) = self.chat(id) {
            return chat.title.clone();
        }
        if id == self.me {
            return "Избранное".into();
        }
        self.people.get(&id).map(|person| person.name.clone()).unwrap_or_default()
    }

    pub fn ask_forward(&mut self, parcel: Parcel, window: &mut Window, cx: &mut Context<Self>) {
        let find =
            cx.new(|cx| TextInput::new("Поиск", cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        self.ask(Dialog::Forward { parcel, find, to: Vec::new() }, window, cx);
    }

    /// The chats that can be written to, the user's own notes first.
    fn targets(&self, query: &str) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let mut chats: Vec<(i64, i64)> = self
            .chats
            .iter()
            .filter(|chat| chat.kind != ChatKind::Channel || chat.power.post)
            .filter(|chat| chat.id != self.me)
            .filter(|chat| chat.joined || chat.kind == ChatKind::Private)
            .filter(|chat| chat.secret.is_none())
            .filter_map(|chat| {
                let place = chat.lists.get(&ALL).or(chat.lists.get(&model::ARCHIVE))?;
                Some((place.0, chat.id))
            })
            .collect();
        chats.sort_by_key(|place| std::cmp::Reverse(*place));
        let own = Some(self.me).filter(|_| self.td.is_some() || self.chat(self.me).is_some());
        own.into_iter()
            .chain(chats.into_iter().map(|(_, id)| id))
            .filter(|id| self.chat_name(*id).to_lowercase().contains(&query))
            .collect()
    }

    /// The list in a box where a chat is chosen.
    pub fn chat_picker(
        &self,
        query: &str,
        chosen: &[i64],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        self.picker(self.targets(query), chosen, cx, pick)
    }

    /// The same with other rows
    pub fn picker(
        &self,
        targets: Vec<i64>,
        chosen: &[i64],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let empty = targets.is_empty();
        // The arrows choose a row and Enter takes it: `kit/boxes.rs`.
        let (cursor, scroll) = {
            let taken: crate::app::keys::Pick = std::rc::Rc::new(pick.clone());
            let picker = &mut cx.global_mut::<crate::app::keys::Keys>().picker;
            picker.at = picker.at.filter(|at| *at < targets.len());
            (picker.rows, picker.pick) = (targets.clone(), Some(taken));
            (picker.at, picker.scroll.clone())
        };
        let rows = targets.into_iter().enumerate().map(|(at, id)| {
            let (title, pick) = (self.chat_name(id), pick.clone());
            let photo = self.chat(id).and_then(|chat| chat.photo.as_ref());
            let photo = photo.or_else(|| self.files.get(&self.people.get(&id)?.photo));
            let on = chosen.contains(&id);
            div()
                .id(("pick", id as u64))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(cursor == Some(at), |el| el.bg(c("windowBgOver")))
                .child(avatar(id, &title, photo, 36.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&title)),
                )
                .when(on, |el| {
                    el.child(div().flex_1()).child(crate::groups::manage::mark())
                })
                .on_click(cx.listener(move |this, _, window, cx| pick(this, id, window, cx)))
        });
        let list = div()
            .id("pick")
            .track_scroll(&scroll)
            .h(px(320.))
            .overflow_y_scroll()
            .mx(px(-24.))
            .children(rows)
            .child(crate::kit::scroll::bar(&scroll).solid().edges())
            .when(empty, |el| {
                el.child(
                    div()
                        .p(px(24.))
                        .text_color(c("windowSubTextFg"))
                        .child("Ничего не найдено"),
                )
            });
        div().child(list)
    }

    pub fn forward(&mut self, parcel: Parcel, to: Vec<i64>, cx: &mut Context<Self>) {
        let sent = match to[..] {
            [one] => format!("Переслано: {}", self.chat_name(one)),
            _ => format!("Переслано в чаты: {}", to.len()),
        };
        for to in to {
            self.forward_to(parcel.clone(), to, sent.clone(), cx);
        }
    }

    fn forward_to(&mut self, parcel: Parcel, to: i64, sent: String, cx: &mut Context<Self>) {
        let Parcel { from, messages, nameless, .. } = parcel;
        self.chosen = Default::default();
        let name = self.chat_name(to);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            for message in messages {
                let Some(chat) = self.chat_mut(to) else { break };
                let origin = message.origin.clone().or(Some(Origin {
                    id: message.sender_id,
                    name: message.sender.clone(),
                }));
                let copy = Message {
                    id: chat.messages.last().map_or(1, |m| m.id + 1),
                    out: true,
                    sender_id: 1,
                    sender: "Вы".into(),
                    date: model::now(),
                    origin: origin.filter(|_| !nameless),
                    edited: false,
                    pinned: false,
                    reply: None,
                    reactions: Vec::new(),
                    buttons: Vec::new(),
                    comments: None,
                    thread: 0,
                    album: if message.album == 0 { 0 } else { message.album + 1_000_000 + model::now() },
                    ..message
                };
                chat.last = Some(copy.clone());
                chat.messages.push(copy);
            }
            self.rebuild();
            self.notify_user(sent, cx);
            return;
        };
        let own = to == self.me;
        let ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
        let one = ids.len() == 1;
        let options = self.how_for(to).options();
        cx.spawn(async move |this, cx| {
            let result = async {
                if own {
                    // The notes may never have been opened here.
                    functions::create_private_chat(to, false, client).await?;
                }
                functions::forward_messages(
                    to,
                    None,
                    from,
                    ids,
                    options,
                    nameless,
                    false,
                    client,
                )
                .await
            }
            .await;
            let text = match result {
                Ok(Messages::Messages(found)) if found.messages.iter().any(Option::is_some) => {
                    if found.messages.iter().all(Option::is_some) {
                        sent
                    } else {
                        format!("Часть сообщений не удалось переслать: {name}")
                    }
                }
                Ok(_) if one => format!("Это сообщение нельзя переслать: {name}"),
                Ok(_) => format!("Эти сообщения нельзя переслать: {name}"),
                Err(error) => format!("Не удалось переслать ({name}): {}", error.message),
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_have_names() {
        let info = |origin| types::MessageForwardInfo {
            origin,
            date: 0,
            source: None,
            public_service_announcement_type: String::new(),
        };
        let user = |id| MessageOrigin::User(types::MessageOriginUser { sender_user_id: id });
        let names = |id| (id == 5).then(|| "Лена".to_string());
        assert_eq!(origin(&info(user(5)), names), Origin { id: 5, name: "Лена".into() });
        assert_eq!(origin(&info(user(6)), names).name, "неизвестного");
        let hidden = types::MessageOriginHiddenUser { sender_name: "Кто-то".into() };
        assert_eq!(
            origin(&info(MessageOrigin::HiddenUser(hidden)), names),
            Origin { id: 0, name: "Кто-то".into() }
        );
    }
}
