//! Forwarding messages, and choosing a chat for them.

use crate::kit::lang::{say, t, tf};
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::{InputEvent, TextInput},
    messages::passing::{Request, Waiting, request},
    telegram::model::{self, ALL, Chat, ChatKind, Message, Origin},
    messages::long::Letter,
    telegram::written::Written,
    telegram::requests::thread_of,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, FontWeight, MouseButton, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{InputMessageContent, MessageOrigin, MessageTopic, Messages},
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
    /// The moment from which the only one of them, a film, is to begin
    pub at: Option<i32>,
}

/// Who wrote a forwarded message first.
pub fn origin(
    info: &types::MessageForwardInfo,
    name_of: impl Fn(i64) -> Option<String>,
) -> Origin {
    let (id, name, author) = match &info.origin {
        MessageOrigin::User(o) => (o.sender_user_id, name_of(o.sender_user_id), ""),
        MessageOrigin::HiddenUser(o) => (0, Some(o.sender_name.clone()), ""),
        MessageOrigin::Chat(o) => (o.sender_chat_id, name_of(o.sender_chat_id), &*o.author_signature),
        MessageOrigin::Channel(o) => (o.chat_id, name_of(o.chat_id), &*o.author_signature),
    };
    let name = name.filter(|name| !name.is_empty()).unwrap_or_else(|| t("own_an_unknown_one").into());
    Origin { id, name: signed(&name, author) }
}

/// HistoryMessageForwarded::phrase: a post may tell who of the channel wrote it.
/// ponytail: a part of the name, so the strip over the field shows it too.
pub fn signed(name: &str, author: &str) -> String {
    match author {
        "" => name.into(),
        author => tf("lng_forwarded_signed", &[("channel", name), ("user", author)]),
    }
}

/// The field over a list that it filters
pub fn finding(cx: &mut Context<Rustgram>) -> Entity<TextInput> {
    let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
    cx.subscribe(&find, |_, _, event, cx| {
        if matches!(event, InputEvent::Changed) {
            cx.notify();
        }
    })
    .detach();
    find
}

/// What is around the list in the box with the most of it: the title, the
/// search, the folders, the mark below and the buttons
const AROUND: f32 = 380.;

impl Rustgram {
    pub fn chat_name(&self, id: i64) -> String {
        if let Some(chat) = self.chat(id) {
            return chat.title.clone();
        }
        if id == self.me {
            return t("lng_saved_messages").into();
        }
        self.people.get(&id).map(|person| person.name.clone()).unwrap_or_default()
    }

    pub fn ask_forward(&mut self, parcel: Parcel, window: &mut Window, cx: &mut Context<Self>) {
        // The menus do not offer it; this is for the ways around them.
        let stays = |message: &Message| message.kept || message.vanishes || self.is_file_kept(parcel.from, message.id);
        if parcel.messages.iter().any(stays) {
            return self.tell_kept(cx);
        }
        let find = finding(cx);
        self.passing_begin(window, cx);
        self.ask(Dialog::Forward { parcel, find, to: Vec::new() }, window, cx);
    }

    /// Whether messages can be passed on to a chat.
    pub fn is_target(&self, chat: &Chat) -> bool {
        let posts = chat.kind != ChatKind::Channel || chat.power.post;
        posts && (chat.joined || chat.kind == ChatKind::Private) && chat.secret.is_none()
    }

    /// The chats of a folder that can be written to, the user's own notes first.
    fn targets(&self, query: &str, folder: i32) -> Vec<i64> {
        let query = query.trim().to_lowercase();
        let mut chats: Vec<(i64, i64)> = self
            .chats
            .iter()
            .filter(|chat| chat.id != self.me && self.is_target(chat))
            .filter(|chat| folder == ALL || chat.lists.contains_key(&folder))
            .filter_map(|chat| {
                let place = chat.lists.get(&ALL).or(chat.lists.get(&model::ARCHIVE))?;
                Some((place.0, chat.id))
            })
            .collect();
        chats.sort_by_key(|place| std::cmp::Reverse(*place));
        let known = self.chat(self.me);
        let own = Some(self.me).filter(|_| self.td.is_some() || known.is_some());
        let own = own.filter(|_| folder == ALL || known.is_some_and(|chat| chat.lists.contains_key(&folder)));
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
        if !matches!(self.dialog, Some(Dialog::Forward { .. })) {
            return self.picker(self.targets(query, ALL), chosen, cx, pick);
        }
        // While something is looked for, all the folders are.
        let looking = !query.trim().is_empty();
        let targets = self.targets(query, if looking { ALL } else { self.passing.folder });
        let marked = !chosen.is_empty();
        let list = self.picker(targets, chosen, cx, move |this, id, window, cx| match marked {
            true if this.passing_parts(id) => {}
            true => pick(this, id, window, cx),
            false => this.passing_choose(id, window, cx),
        });
        div()
            .children(self.chips(cx))
            .children(self.passing_folders(cx).filter(|_| !looking))
            .child(list)
            .child(self.passing_below(marked, 2., cx))
    }

    /// The same with other rows
    pub fn picker(
        &self,
        targets: Vec<i64>,
        chosen: &[i64],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        self.picker_of(targets, t("own_nothing_found"), cx, pick, |id, row| {
            let title = self.chat_name(id);
            let photo = self.chat(id).and_then(|chat| chat.photo.as_ref());
            let photo = photo.or_else(|| self.files.get(&self.people.get(&id)?.photo));
            let on = chosen.contains(&id);
            row.gap(px(12.))
                .px(px(24.))
                .py(px(6.))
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
        })
    }

    /// The same with rows of another kind: `face` fills each of them, and
    /// `nothing` is said when there are none.
    pub fn picker_of(
        &self,
        targets: Vec<i64>,
        nothing: &'static str,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + Clone + 'static,
        face: impl Fn(i64, Stateful<Div>) -> Stateful<Div>,
    ) -> Div {
        let empty = targets.is_empty();
        // The arrows choose a row and Enter takes it: `kit/boxes.rs`.
        let (cursor, scroll, whole) = {
            let taken: crate::app::keys::Pick = std::rc::Rc::new(pick.clone());
            let picker = &mut cx.global_mut::<crate::app::keys::Keys>().picker;
            picker.at = picker.at.filter(|at| *at < targets.len());
            (picker.rows, picker.pick) = (targets.clone(), Some(taken));
            (picker.at, picker.scroll.clone(), picker.window)
        };
        let rows = targets.into_iter().enumerate().map(|(at, id)| {
            let pick = pick.clone();
            let row = div()
                .id(("pick", id as u64))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(cursor == Some(at), |el| el.bg(c("windowBgOver")));
            face(id, row)
                .on_click(cx.listener(move |this, _, window, cx| pick(this, id, window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.passing_mark(id, event.position, cx)
                }))
        });
        let height = match &self.dialog {
            Some(Dialog::Forward { to, .. }) if to.is_empty() => 320. - 33.,
            Some(Dialog::Forward { .. }) => 180.,
            Some(Dialog::Hand(hand)) => hand.list_height(),
            _ => 320.,
        };
        // The box has to fit into the window with all that is around the list.
        let height = height.min((whole - AROUND).max(120.));
        let list = div()
            .id("pick")
            .track_scroll(&scroll)
            .h(px(height))
            .overflow_y_scroll()
            .mx(px(-24.))
            .children(rows)
            .child(crate::kit::scroll::bar(&scroll).solid().edges())
            .when(empty, |el| {
                el.child(
                    div()
                        .p(px(24.))
                        .text_color(c("windowSubTextFg"))
                        .child(nothing),
                )
            });
        // The box that forwards has its folders between the two.
        let folders = matches!(self.dialog, Some(Dialog::Forward { .. }));
        div().children(if folders { None } else { self.chips(cx) }).child(list)
    }

    /// Passes the messages on to several chats, each with a comment before
    /// them: ShareBox::DefaultForwardCallback.
    pub fn forward(&mut self, parcel: Parcel, to: Vec<i64>, comment: Written, cx: &mut Context<Self>) {
        let sent = match to[..] {
            [one] => say("own_forwarded", &[("value", &self.chat_name(one))]),
            _ => say("own_forwarded_to_chats", &[("value", &to.len())]),
        };
        self.chosen_done();
        // The mark in the box may have brought the names back.
        let bare = std::mem::take(&mut self.passing.bare) && parcel.nameless;
        for to in to {
            let first = self.letter(comment.clone());
            if self.td.is_none() {
                first.words().for_each(|part| self.add_demo_message(to, part, None, None, None));
            }
            let waiting = Waiting { parcel: parcel.clone(), bare };
            self.forward_to(waiting, to, None, Some(first), Some(sent.clone()), cx);
        }
    }

    /// Sends a text, if there is one, and then the messages. `sent` is told
    /// to the user when it is done; mistakes always are, and what comes from
    /// the composer, which has no `sent`, is there again after them.
    pub fn forward_to(
        &mut self,
        waiting: Waiting,
        to: i64,
        topic: Option<MessageTopic>,
        mut first: Option<Letter>,
        sent: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let back = sent.is_none().then(|| waiting.clone());
        let Waiting { parcel, bare } = waiting;
        let how = self.how_for(to);
        let Request { ids, options, copy, bare } = request(&parcel, bare, how);
        let Parcel { from, messages, at, .. } = parcel;
        // A story that is passed on is no message yet.
        let story = messages.first().filter(|message| message.id == 0).and_then(|message| message.story);
        let name = self.chat_name(to);
        let Some(client) = self.client() else {
            self.forward_in_demo(messages, to, topic.is_some(), copy, bare);
            if let Some(sent) = sent {
                self.notify_user(sent, cx);
            }
            return;
        };
        let own = to == self.me;
        let one = ids.len() == 1;
        let root = thread_of(&topic);
        cx.spawn(async move |this, cx| {
            let result = async {
                if own {
                    // The notes may never have been opened here.
                    functions::create_private_chat(to, false, client).await?;
                }
                if let Some(first) = &mut first {
                    // One after the other: the text has to stand above them.
                    first.send(to, &topic, &how.options(), client).await?;
                }
                if let Some((story_poster_chat_id, story_id)) = story {
                    let story = types::InputMessageStory { story_poster_chat_id, story_id };
                    let content = InputMessageContent::InputMessageStory(story);
                    let sent = functions::send_message(to, topic, None, options, content, client).await?;
                    let tdlib_rs::enums::Message::Message(sent) = sent;
                    return Ok(Messages::Messages(types::Messages { total_count: 1, messages: vec![Some(sent)] }));
                }
                if let (Some(start), [message_id]) = (at, &ids[..]) {
                    let copy_options = copy.then(|| types::MessageCopyOptions {
                        send_copy: true,
                        replace_caption: bare,
                        ..Default::default()
                    });
                    let content = InputMessageContent::InputMessageForwarded(types::InputMessageForwarded {
                        from_chat_id: from,
                        message_id: *message_id,
                        in_game_share: false,
                        replace_video_start_timestamp: true,
                        new_video_start_timestamp: start,
                        copy_options,
                    });
                    let sent = functions::send_message(to, topic, None, options, content, client).await?;
                    let tdlib_rs::enums::Message::Message(sent) = sent;
                    return Ok(Messages::Messages(types::Messages { total_count: 1, messages: vec![Some(sent)] }));
                }
                functions::forward_messages(to, topic, from, ids, options, copy, bare, client).await
            }
            .await;
            let mut back = back;
            let text = match result {
                Ok(Messages::Messages(found)) if found.messages.iter().any(Option::is_some) => {
                    back = None;
                    if found.messages.iter().all(Option::is_some) {
                        sent
                    } else {
                        Some(say("own_some_of_the_messages", &[("name", &name)]))
                    }
                }
                Ok(_) if one => Some(say("own_this_message_cant_be", &[("name", &name)])),
                Ok(_) => Some(say("own_these_messages_cant_be", &[("name", &name)])),
                Err(error) => Some(say("own_could_not_forward", &[("name", &name), ("message", &error.message)])),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(back) = back {
                    this.passing_back(to, root, back);
                    if let Some(first) = first {
                        this.letter_back(to, root, first, cx);
                    }
                }
                if let Some(text) = text {
                    this.notify_user(text, cx);
                }
            });
        })
        .detach();
    }

    fn forward_in_demo(&mut self, messages: Vec<Message>, to: i64, here: bool, copy: bool, bare: bool) {
        let thread = self.thread.as_ref().filter(|thread| here && thread.chat == to).map_or(0, |thread| thread.root);
        for message in messages {
            let at = self.how.at;
            let Some(chat) = self.chat_mut(to) else { break };
            let origin = message.origin.clone().or(Some(Origin {
                id: message.sender_id,
                name: message.sender.clone(),
            }));
            let caption = message.media.is_some() || message.card.is_some();
            let (text, entities) = match bare && caption {
                true => Default::default(),
                false => (message.text, message.entities),
            };
            let copy = Message {
                id: chat.messages.last().map_or(1, |m| m.id + 1),
                out: true,
                sender_id: 1,
                sender: t("lng_from_you").into(),
                date: at.unwrap_or_else(model::now),
                origin: origin.filter(|_| !copy),
                text,
                entities,
                pinned: false,
                reply: None,
                reactions: Vec::new(),
                buttons: Vec::new(),
                comments: None,
                thread,
                album: if message.album == 0 { 0 } else { message.album + 1_000_000 + model::now() },
                ..message
            };
            if at.is_some() {
                let waiting = self.later.entry(to).or_default();
                let id = waiting.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                waiting.push(Message { id, ..copy });
                waiting.sort_by_key(|message| message.date);
                continue;
            }
            chat.last = Some(copy.clone());
            chat.messages.push(copy);
        }
        self.rebuild();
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
        let post = types::MessageOriginChannel { chat_id: 5, message_id: 1, author_signature: "Ира".into() };
        assert_eq!(origin(&info(MessageOrigin::Channel(post)), names).name, "Лена (Ира)");
        let hidden = types::MessageOriginHiddenUser { sender_name: "Кто-то".into() };
        assert_eq!(
            origin(&info(MessageOrigin::HiddenUser(hidden)), names),
            Origin { id: 0, name: "Кто-то".into() }
        );
    }
}
