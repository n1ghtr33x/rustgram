//! A chat that is looked into without opening it: history_view_chat_preview.cpp
//! and window_chat_preview.cpp. Nothing here tells Telegram that the messages
//! were seen, and nothing in them answers a click.

use super::*;
use crate::{
    app::keys::Keys,
    chats::{list::Menu as ListMenu, rows::{Special, photo_of}},
    kit::{
        backdrop::{self, Lines},
        emoji,
        lang::t,
        theme::c,
    },
    telegram::td::HISTORY,
};
use gpui::{AnyElement, FontWeight, ListOffset, MouseButton, Task, div, list};
use std::cell::Cell;
use tdlib_rs::{enums::Messages, functions, types};

/// kChatPreviewDelay
const HOLD: Duration = Duration::from_millis(1000);
/// previewMenu: its width and maxHeight
const SIZE: (f32, f32) = (380., 420.);
/// previewTop.height and previewMarkRead.height
const HEAD: f32 = 52.;
const FOOT: f32 = 39.;
/// How many rows before the first one the older messages are asked for
const NEAR: usize = 12;

pub struct Preview {
    pub chat: i64,
    /// The first message from which on none is missing, and whether there
    /// is anything before it
    start: i64,
    complete: bool,
    loading: bool,
    list: ListState,
    /// Where the rows began when they were drawn last
    drawn: Cell<i64>,
}

/// A press on the photo of a chat, which shows the preview when it lasts
pub struct Hold {
    pub chat: i64,
    _task: Task<()>,
}

impl Rustgram {
    /// SessionController::showChatPreview
    pub fn preview_show(&mut self, id: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let demo = self.td.is_none();
        let Some(chat) = self.chat(id) else { return };
        // What is loaded up to the newest message can be seen at once.
        let whole = demo || chat.loaded && chat.end == i64::MAX;
        let preview = Preview {
            chat: id,
            start: if whole { if demo { 0 } else { chat.start } } else { i64::MAX },
            complete: demo || whole && chat.complete,
            loading: false,
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            drawn: Cell::new(i64::MAX),
        };
        (self.menu, self.chat_menu) = (None, None);
        self.chat_list.hold = None;
        // The button that is still down was not pressed to open the chat, nor to
        // carry it.
        self.pins_forget();
        self.carry_forget();
        self.chat_list.spent = true;
        self.chat_list.archive_menu = Some((ListMenu::Preview, at));
        self.chat_list.preview = Some(preview);
        if !whole {
            self.preview_load(cx);
        }
        cx.notify();
    }

    /// ChatPreviewManager::schedule: the press on a photo has to last.
    pub fn preview_hold(&mut self, id: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            let _ = this.update(cx, |this, cx| this.preview_show(id, at, cx));
        });
        self.chat_list.hold = Some(Hold { chat: id, _task: task });
    }

    /// The keys ask for the chat that the arrows are at, or else for the one
    /// under the mouse: computeChosenRow.
    pub fn preview_by_key(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let mouse = window.mouse_position();
        let area = self.chat_list.scroll.bounds();
        let cursor = cx.global::<Keys>().cursor;
        let under = || self.row_under(mouse).filter(|_| area.contains(&mouse));
        let Some(id) = cursor.or_else(under).filter(|_| self.forums.open.is_none()) else { return false };
        let at = match self.row_middle(id).filter(|_| cursor.is_some()) {
            Some(y) => gpui::point(area.left() + px(68.), px(y)),
            None => mouse,
        };
        self.preview_show(id, at, cx);
        true
    }

    /// Asks for the messages before those that are there. They come among the
    /// others of the chat, whose own place in its history stays as it is.
    fn preview_load(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(preview) = &mut self.chat_list.preview else { return };
        let Some(client) = client.filter(|_| !preview.loading && !preview.complete) else { return };
        preview.loading = true;
        let (id, start) = (preview.chat, preview.start);
        cx.spawn(async move |this, cx| {
            let mut found: Vec<types::Message> = Vec::new();
            let mut whole = false;
            // The first answer may hold only what is already on the computer.
            while found.len() < HISTORY && !whole {
                let from = found.last().map_or(if start == i64::MAX { 0 } else { start }, |m| m.id);
                let left = (HISTORY - found.len()) as i32;
                let Ok(Messages::Messages(page)) = functions::get_chat_history(id, from, 0, left, false, client).await
                else {
                    break;
                };
                let before = found.len();
                found.extend(page.messages.into_iter().flatten().filter(|m| from == 0 || m.id < from));
                whole = found.len() == before;
            }
            let _ = this.update(cx, |this, cx| {
                // Another chat, or that of another account, may be here by now.
                let same = this.client() == Some(client);
                let Some(preview) = this.chat_list.preview.as_mut().filter(|preview| same && preview.chat == id) else {
                    return;
                };
                preview.loading = false;
                // After an error the next frame would ask again at once.
                preview.complete = whole || found.is_empty();
                preview.start = found.last().map_or(preview.start, |m| m.id);
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Goes on with the preview, with every frame: it is gone together with
    /// its menu, and older messages come when its top is near.
    pub fn preview_follow(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.chat_list.archive_menu, Some((ListMenu::Preview, _))) {
            self.chat_list.preview = None;
        }
        let Some(preview) = &self.chat_list.preview else { return };
        let (count, top) = (preview.list.item_count(), preview.list.logical_scroll_top().item_ix);
        if count > 0 && top < NEAR.min(count) {
            self.preview_load(cx);
        }
    }

    /// The arrows scroll the preview, and Enter opens its chat.
    pub fn preview_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(preview) = &self.chat_list.preview else { return false };
        match key {
            "up" => preview.list.scroll_by(px(-20.)),
            "down" => preview.list.scroll_by(px(20.)),
            "pageup" => preview.list.scroll_by(px(-(SIZE.1 - HEAD - FOOT))),
            "pagedown" => preview.list.scroll_by(px(SIZE.1 - HEAD - FOOT)),
            "enter" => {
                self.preview_open(0, window, cx);
                Keys::spend(cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Opens the chat, at a message if there is one.
    fn preview_open(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.archive_menu = None;
        let Some(preview) = self.chat_list.preview.take() else { return };
        self.open_at(preview.chat, message != 0, window, cx);
        if message != 0 && self.selected == Some(preview.chat) {
            self.jump_to(message, cx);
        }
    }

    /// The rows of the preview: `update_rows` for a chat that is not open.
    // ponytail: made anew with every frame while the preview is there; that
    // of the open chat could make them for both, with the chat as a parameter.
    fn preview_rows(&self, chat: &Chat, start: i64) -> Vec<Row> {
        let messages: Vec<&Message> = chat.messages.iter().filter(|m| m.id >= start).collect();
        // In made-up chats the last message that is read follows from the count.
        let incoming = || chat.messages.iter().rev().filter(|m| !m.out);
        let after = match self.td.is_some() {
            _ if chat.unread == 0 => 0,
            true => chat.read_inbox,
            false => incoming().nth(chat.unread as usize).map_or(0, |m| m.id),
        };
        let unread = crate::messages::unread::first_unread(&messages, after);
        let (mut rows, mut next) = (Vec::new(), 0);
        while let Some(&message) = messages.get(next) {
            let before = next.checked_sub(1).map(|i| messages[i]);
            let count = crate::media::album::length(messages[next..].iter().copied());
            let album: Vec<Message> = match count {
                1 => Vec::new(),
                count => messages[next..next + count].iter().map(|m| (*m).clone()).collect(),
            };
            next += count;
            if before.is_none_or(|b| model::day(b.date) != model::day(message.date)) {
                rows.push(Row::Day(model::day_label(message.date)));
            }
            let line = unread == Some(message.id);
            if line {
                rows.push(Row::Unread);
            }
            rows.push(Row::Message {
                first: line || !before.is_some_and(|b| attached(b, message)),
                last: !messages.get(next).is_some_and(|a| attached(message, a) && unread != Some(a.id)),
                read: messages[next - 1].id <= chat.read_outbox,
                face: self.people.get(&message.sender_id).and_then(|person| self.files.get(&person.photo)).cloned(),
                message: match album.is_empty() {
                    true => message.clone(),
                    false => crate::media::album::speaker(&album),
                },
                album,
            });
        }
        rows
    }

    /// For messages that are shown somewhere else than in their open chat: in
    /// a preview and in the recent actions. Nothing in them moves by itself.
    pub fn plain_context(&self, chat: &Chat, width: f32, scale: f32, cx: &mut Context<Self>) -> RowContext {
        RowContext {
            chat: chat.id,
            covered: self.viewer_covers() || self.story.is_some(),
            // Everybody has a name and a photo here, also in a channel.
            kind: ChatKind::Group,
            width,
            wide: width >= ADAPTIVE_WIDE && !self.layout.no_wide,
            scale,
            files: self.files.clone(),
            progress: self.progress.clone(),
            motions: self.motions.clone(),
            fresh: HashMap::new(),
            leaving: HashMap::new(),
            burst: None,
            effects: self.effects.clone(),
            flash: None,
            playing: self.playing.clone(),
            view: cx.weak_entity(),
            waiting: None,
            picks: self.picks.clone(),
            custom: self.custom.clone(),
            maps: self.maps.clone(),
            strangers: self.strangers_shown(),
            bubble: None,
            selecting: self.selecting.clone(),
            marked: None,
            chosen: None,
            kept: self.media_kept(chat.id),
        }
    }

    /// The popup itself. `at` is where the pointer was.
    pub fn preview_popup(&self, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preview = self.chat_list.preview.as_ref()?;
        let chat = self.chat(preview.chat)?;
        let id = chat.id;
        let rows = Rc::new(self.preview_rows(chat, preview.start));
        let old = preview.list.item_count();
        let start = preview.drawn.replace(preview.start);
        if old == 0 {
            preview.list.reset(rows.len());
            if let Some(item_ix) = rows.iter().position(|row| matches!(row, Row::Unread)) {
                preview.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
            }
        } else if start != preview.start && rows.len() > old {
            // Older ones have come before the first day, which may go on there.
            preview.list.splice(0..1, rows.len() - old + 1);
        } else if rows.len() != old {
            preview.list.reset(rows.len());
        }
        let context = Rc::new(RowContext {
            // No film goes on in a preview.
            covered: true,
            kind: chat.kind,
            wide: false,
            // Its own: a spoiler that was opened in the chat is closed here.
            selecting: Selected::default(),
            strangers: Default::default(),
            ..self.plain_context(chat, SIZE.0, scale, cx)
        });
        let (view, own) = (cx.weak_entity(), cx.entity_id());
        let more = Rc::new(RowMore::default());
        let group = chat.kind == ChatKind::Group;
        let messages = list(preview.list.clone(), move |ix, window, _| {
            crate::messages::reactions::note_window(own, window);
            let Some(row) = rows.get(ix) else { return div().into_any_element() };
            let (message, face) = match row {
                Row::Day(label) => {
                    let place = div().w_full().h(px(crate::messages::floating::ROW)).pt(px(10.));
                    return place.flex().justify_center().items_start().child(service(label.clone())).into_any_element();
                }
                Row::Unread => return crate::messages::unread::line(false).into_any_element(),
                // It is seen only where it can be clicked.
                Row::Ad(_) => return div().into_any_element(),
                Row::Message { message, face, last, .. } => {
                    let shown = group && *last && !message.out && message.service.is_none();
                    (message, shown.then(|| avatar(message.sender_id, &message.sender, face.as_ref(), 33.)))
                }
            };
            let (view, id) = (view.clone(), message.id);
            let cover = div().id(("previewed", id as u64)).absolute().inset_0().block_mouse_except_scroll().on_click(
                move |event, window, cx| {
                    if event.click_count() == 2 {
                        let _ = view.update(cx, |this, cx| this.preview_open(id, window, cx));
                    }
                },
            );
            div()
                .relative()
                .w_full()
                .child(message_row(row, &context, &more, window))
                // historyPhotoLeft, and msgMargin.bottom under it
                .children(face.map(|face| face.absolute().left(px(14.)).bottom(px(2.))))
                .child(cover)
                .into_any_element()
        });
        let special = Special::of(chat, self.me);
        let doing = self.typing_in(id);
        let lively = chat.online || doing.is_some();
        let status = match doing {
            Some(doing) => doing,
            None => crate::people::strangers::with_online(&chat.status, chat.present),
        };
        let name = div()
            .flex()
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().min_w_0().truncate().child(emoji::text(special.map_or(&chat.title, |special| special.name()))))
            .children(self.badge(chat.peer, false, scale));
        let head = div()
            .id("preview-head")
            .flex_none()
            .h(px(HEAD))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded_t(px(8.))
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .cursor_pointer()
            .child(photo_of(chat, self.me, 40., scale))
            .child(
                div().flex_1().min_w_0().child(name).when(id != self.me, |el| {
                    let color = c(if lively { "windowActiveTextFg" } else { "windowSubTextFg" });
                    el.child(div().truncate().text_color(color).child(emoji::text(&status)))
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chat_list.archive_menu = None;
                this.open_profile(id, cx);
                cx.notify();
            }));
        // A group with topics has no mark of its own.
        let unread = chat.is_unread();
        let foot = (!chat.forum && !chat.lists.is_empty()).then(|| {
            div()
                .id("preview-read")
                .relative()
                .flex_none()
                .h(px(FOOT))
                .flex()
                .items_center()
                .justify_center()
                .rounded_b(px(8.))
                .bg(c("historyComposeButtonBg"))
                .hover(|s| s.bg(c("historyComposeButtonBgOver")))
                .border_t_1()
                .border_color(c("shadowFg"))
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg"))
                .child(t(if unread { "lng_context_mark_read" } else { "lng_context_mark_unread" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.chat_list.archive_menu = None;
                    match unread {
                        true => this.read_chat(id, cx),
                        false => this.mark_chat(id, true, cx),
                    }
                    cx.notify();
                }))
        });
        let paper = backdrop::common(&self.layout);
        let tint = self.layout.has_backdrop();
        let wall = backdrop::layer("preview", 0, paper.as_ref(), 0, tint, Lines::High);
        let history = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(wall)
            .child(messages.size_full().relative())
            // A double click beside the messages opens the chat as it is.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                if event.click_count == 2 && this.chat_list.preview.as_ref().is_some_and(|p| p.list.item_count() == 0) {
                    this.preview_open(0, window, cx);
                }
            }));
        let body = div()
            .id("chat-preview")
            // popupMenu has scrollPadding around its entries, and previewMenu none.
            .my(px(-5.))
            .w(px(SIZE.0))
            .h(px(SIZE.1))
            .flex()
            .flex_col()
            .whitespace_normal()
            .child(head)
            .child(history)
            .children(foot);
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.chat_list.archive_menu = None;
            cx.notify();
        });
        Some(popup_of(at, vec![body], close))
    }
}
