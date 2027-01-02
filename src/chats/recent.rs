//! Chats that were found lately, shown under the empty search field, and the
//! wait between messages in groups with slow mode.

use crate::kit::lang::say;
use crate::{
    app::keys::Keys,
    chats::secret::Ask,
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::t,
    groups::manage::Page,
    telegram::model::{Chat, ChatKind, Message},
    telegram::td::CHANNELS,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, Context, Div, Focusable, FontWeight, ScrollHandle, Window, div, prelude::*, px};
use std::time::{Duration, Instant};
use tdlib_rs::{
    enums::{self, Chats, SupergroupFullInfo},
    functions, types,
};

const MOST: usize = 30;

#[derive(Default)]
pub struct Recent {
    /// Newest first
    chats: Vec<i64>,
    /// People the user writes to most
    pub top: Vec<i64>,
    /// The person whose menu is open, and where
    pub menu: Option<(i64, gpui::Point<gpui::Pixels>)>,
    /// Whether all of those people are shown, and not only one line of them
    all: bool,
    /// Which of them the arrows have come to, and how their line is scrolled
    pub at: Option<usize>,
    line: ScrollHandle,
    /// Whether the search field is being used
    open: bool,
    /// When the user left it
    left: Option<Instant>,
}

/// What is forgotten after a question
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Forget {
    Chats,
    People,
}

impl Recent {
    pub fn demo() -> Self {
        Self { chats: vec![13, 101, 12], top: vec![3, 13, 15], ..Self::default() }
    }

    pub fn closed(&mut self) -> Self {
        let top = std::mem::take(&mut self.top);
        Self { chats: std::mem::take(&mut self.chats), top, ..Self::default() }
    }
}

/// Where a key leads from the strip with people or into it
#[derive(Debug, PartialEq)]
enum Walk {
    /// To one of the people
    To(usize),
    /// To the list below them
    Down,
    /// To nobody
    Out,
}

/// The keys of a strip with `count` people, `inrow` of them in a line: `at` is
/// where they are in it, and `below` in the list under it. Nothing for a key
/// that is not for the strip. selectJumpChats and selectByKeyboard.
fn strolled(key: &str, at: Option<usize>, below: Option<usize>, count: usize, inrow: usize) -> Option<Walk> {
    let last = count.checked_sub(1)?;
    Some(match (key, at) {
        ("down" | "right", None) if below.is_none() => Walk::To(0),
        ("up", None) if below == Some(0) => Walk::To(last / inrow * inrow),
        ("left", Some(at)) => Walk::To(at.saturating_sub(1)),
        ("right", Some(at)) => Walk::To((at + 1).min(last)),
        ("up", Some(at)) => at.checked_sub(inrow).map_or(Walk::Out, Walk::To),
        ("down", Some(at)) if at / inrow < last / inrow => Walk::To((at + inrow).min(last)),
        ("down" | "pagedown", Some(_)) => Walk::Down,
        ("pageup", Some(_)) => Walk::Out,
        _ => return None,
    })
}

/// Puts a chat first and forgets the oldest ones.
fn put_first(chats: &mut Vec<i64>, id: i64) {
    chats.retain(|other| *other != id);
    chats.insert(0, id);
    chats.truncate(MOST);
}

/// What is left to wait, as on a clock
fn clock(left: Duration) -> String {
    let left = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    format!("{}:{:02}", left / 60, left % 60)
}

impl Rustgram {
    /// Follows whether the user is in the search field. Called with every frame.
    pub fn follow_search(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.chats_follow_list(window, cx);
        // A press in the list takes the focus before the click is over.
        const LINGER: Duration = Duration::from_millis(400);
        if self.search.focus_handle(cx).is_focused(window) || self.recent.menu.is_some() {
            (self.recent.open, self.recent.left) = (true, None);
        } else if self.recent.open {
            let left = *self.recent.left.get_or_insert_with(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LINGER).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                Instant::now()
            });
            if left.elapsed() >= LINGER {
                (self.recent.open, self.recent.left) = (false, None);
            }
        }
    }

    pub fn load_recent(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        self.chat_rows_load_paid(cx);
        cx.spawn(async move |this, cx| {
            let found =
                functions::search_recently_found_chats(String::new(), MOST as i32, client).await;
            if let Ok(Chats::Chats(found)) = found {
                let _ = this.update(cx, |this, cx| {
                    this.recent.chats = found.chat_ids;
                    cx.notify();
                });
            }
            // An error means that the user has turned this off.
            let top = functions::get_top_chats(enums::TopChatCategory::Users, 20, client).await;
            if let Ok(Chats::Chats(top)) = top {
                let _ = this.update(cx, |this, cx| {
                    this.recent.top = top.chat_ids;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The chats to show instead of the usual ones, if it is time for them
    pub fn recent_chats(&self) -> Vec<i64> {
        if !self.recent.open || self.search_elsewhere() {
            return Vec::new();
        }
        self.recent.chats.iter().copied().filter(|id| self.chat(*id).is_some()).collect()
    }

    pub fn add_recent(&mut self, id: i64, cx: &mut Context<Self>) {
        put_first(&mut self.recent.chats, id);
        self.recent.open = false;
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |_, _| {
            if let Err(error) = functions::add_recently_found_chat(id, client).await {
                eprintln!("TDLib: {} {}", error.code, error.message);
            }
        })
        .detach();
    }

    /// lng_recent_remove
    pub fn drop_recent(&mut self, id: i64, cx: &mut Context<Self>) {
        self.recent.chats.retain(|other| *other != id);
        cx.notify();
        if let Some(client) = self.client() {
            self.attempt(t("own_settings_failed"), cx, functions::remove_recently_found_chat(id, client));
        }
    }

    pub fn recent_box(&self, forget: Forget) -> (Div, &'static str) {
        let (words, button) = match forget {
            Forget::Chats => ("lng_recent_clear_sure", "lng_recent_clear"),
            Forget::People => ("lng_recent_hide_sure", "lng_recent_hide_button"),
        };
        (crate::kit::boxes::label(t(words)), t(button))
    }

    pub fn recent_forget(&mut self, forget: Forget, cx: &mut Context<Self>) {
        if forget == Forget::Chats {
            return self.clear_recent(cx);
        }
        self.recent.top.clear();
        cx.notify();
        if let Some(client) = self.client() {
            let on = enums::OptionValue::Boolean(types::OptionValueBoolean { value: true });
            let request = functions::set_option("disable_top_chats".into(), Some(on), client);
            self.attempt(t("own_settings_failed"), cx, request);
        }
    }

    fn clear_recent(&mut self, cx: &mut Context<Self>) {
        self.recent.chats.clear();
        cx.notify();
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::clear_recently_found_chats(client);
            self.attempt(t("own_could_not_clear_it"), cx, request);
        }
    }

    /// The people one writes to most, whether they do not all fit in one line,
    /// and how many do
    fn frequent_people(&self) -> (Vec<&Chat>, bool, usize) {
        let top: Vec<_> = self.recent.top.iter().filter_map(|id| self.chat(*id)).collect();
        let inrow = ((self.chat_list.scroll.bounds().size.width.as_f32() - 8.) / 66.) as usize;
        (top.clone(), top.len() > inrow, inrow)
    }

    /// The keys of that strip while the empty search field has the focus. `now`
    /// is the row of the list that the arrows are at.
    pub fn frequent_key(&mut self, key: &str, now: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.recent.open || self.searching(cx) {
            return false;
        }
        let (people, more, inrow) = self.frequent_people();
        let ids: Vec<i64> = people.iter().map(|chat| chat.id).collect();
        let inrow = if self.recent.all && more { inrow.max(1) } else { ids.len() };
        let at = self.recent.at.filter(|at| *at < ids.len());
        if let Some(at) = at.filter(|_| key == "enter") {
            if !Keys::repeats(cx) {
                self.add_recent(ids[at], cx);
                self.open(ids[at], window, cx);
                Keys::spend(cx);
            }
            return true;
        }
        let Some(walk) = strolled(key, at, now, ids.len(), inrow) else { return false };
        self.recent.at = None;
        match walk {
            Walk::To(at) => {
                self.recent.at = Some(at);
                self.recent.line.scroll_to_item(at);
                self.chat_list.scroll.set_offset(Default::default());
                cx.global_mut::<Keys>().cursor = None;
            }
            // The list takes the key as if nothing was chosen yet.
            Walk::Down => return false,
            Walk::Out => {}
        }
        cx.notify();
        true
    }

    /// Faces of the people one writes to most, above what was found lately
    pub fn frequent(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The faces that do not fit in one line can be shown under it.
        let (top, more, _) = self.frequent_people();
        let all = self.recent.all && more;
        if !self.recent.open || top.is_empty() {
            return None;
        }
        let faces: Vec<_> = top
            .into_iter()
            .enumerate()
            .map(|(at, chat)| {
                let id = chat.id;
                let first = chat.title.split_whitespace().next().unwrap_or_default().to_string();
                div()
                    .id(("frequent", id as u64))
                    .flex_none()
                    .w(px(66.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .when(self.recent.at == Some(at), |el| el.bg(c("windowBgOver")))
                    .child(avatar(chat.peer, &chat.title, chat.photo.as_ref(), 46.))
                    .child(
                        div()
                            .w_full()
                            .px(px(3.))
                            .text_center()
                            .text_size(px(12.))
                            .truncate()
                            .child(emoji::text(&first)),
                    )
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(
                        move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.recent.menu = Some((id, event.position));
                            cx.notify();
                        },
                    ))
                    // The middle button, as Ctrl: showInNewWindow
                    .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            this.room_ask_chat(id, window, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.modifiers().control {
                            return this.room_ask_chat(id, window, cx);
                        }
                        this.add_recent(id, cx);
                        this.open(id, window, cx)
                    }))
            })
            .collect();
        let head = div()
            .px(px(10.))
            .py(px(7.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowSubTextFg"))
            .flex()
            .justify_between()
            .child(t("lng_recent_frequent"))
            .when(more, |el| {
                let words = t(if all { "lng_recent_frequent_collapse" } else { "lng_recent_frequent_all" });
                el.child(
                    div()
                        .id("frequent-all")
                        .cursor_pointer()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(c("windowActiveTextFg"))
                        .child(words)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.recent.all = !this.recent.all;
                            cx.notify();
                        })),
                )
            });
        let faces = div()
            .id("frequent")
            .track_scroll(&self.recent.line)
            .flex()
            .map(|el| if all { el.flex_wrap() } else { el.overflow_x_scroll() })
            .px(px(4.))
            .children(faces);
        Some(div().flex_none().child(head).child(faces).into_any_element())
    }

    pub fn recent_head(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowSubTextFg"))
                    .child(t("own_recent")),
            )
            .child(
                div()
                    .id("clear-recent")
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child(t("lng_call_box_clear_button"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask(Dialog::Secret(Ask::Forget(Forget::Chats)), window, cx)
                    })),
            )
    }

    // Slow mode

    /// Learns how long the user has to wait in a chat that has been opened.
    pub fn want_slow(&mut self, chat: i64, cx: &mut Context<Self>) {
        // Channels are asked once, for the group where they are discussed.
        let group = self.chat(chat).is_some_and(|c| c.kind != ChatKind::Private)
            && (self.linked.get(&chat).is_none()
                || self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group));
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if !group || chat >= CHANNELS {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = functions::get_supergroup_full_info(CHANNELS - chat, client).await;
            if let Ok(SupergroupFullInfo::SupergroupFullInfo(info)) = found {
                let _ = this.update(cx, |this, cx| {
                    this.linked.insert(chat, info.linked_chat_id);
                    this.letters.note_channel(chat, info.direct_messages_chat_id);
                    if info.can_get_statistics {
                        this.counted.insert(chat);
                    }
                    this.known.entry(chat).or_default().slow = info.slow_mode_delay;
                    this.put_slow(chat, info.slow_mode_delay_expires_in, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn put_slow(&mut self, chat: i64, seconds: f64, cx: &mut Context<Self>) {
        if seconds.is_nan() || seconds <= 0. {
            if self.slow.remove(&chat).is_some() {
                cx.notify();
            }
            return;
        }
        let counting = self.slow_left(chat).is_some();
        let wait = Duration::from_secs_f64(seconds.min(86400.));
        self.slow.insert(chat, Instant::now() + wait);
        cx.notify();
        if counting {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let more = this.update(cx, |this, cx| {
                    if this.selected == Some(chat) {
                        cx.notify();
                    }
                    this.slow_left(chat).is_some()
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// What is left to wait before the next message
    pub fn slow_left(&self, chat: i64) -> Option<String> {
        let left = self.slow.get(&chat)?.checked_duration_since(Instant::now())?;
        (!left.is_zero()).then(|| clock(left))
    }

    /// Whether the user may send only one message at a time
    pub fn slow_mode(&self, chat: i64) -> bool {
        self.known.get(&chat).is_some_and(|known| known.slow > 0) && !self.chat(chat).is_some_and(|chat| chat.manages)
    }

    /// GetErrorForSending: why slow mode keeps the messages back, if it does.
    /// `words` go before those that are passed on.
    pub fn slow_refusal(&self, chat: i64, words: bool, passed: &[&Message]) -> Option<String> {
        if self.slow_mode(chat) && too_many(words, passed) {
            return Some(t("lng_slowmode_no_many").into());
        }
        // ignoreSlowmodeCountdown
        let left = self.slow_left(chat).filter(|_| self.how.at.is_none());
        left.map(|left| say("own_slow_mode_the_next", &[("left", &left)]))
    }

    // The group where a channel is discussed

    pub fn load_discussions(&mut self, cx: &mut Context<Self>) {
        self.discussions = None;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.discussions = Some(vec![12, 77]);
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_suitable_discussion_chats(client).await;
            let _ = this.update(cx, |this, cx| {
                this.discussions = Some(match found {
                    Ok(Chats::Chats(found)) => found.chat_ids,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        Vec::new()
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Zero takes the group away.
    pub fn set_discussion(
        &mut self,
        channel: i64,
        group: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&channel) {
                known.extra.linked = group;
            }
            return self.ask_manage(channel, Page::Main, window, cx);
        };
        self.act(t("own_saved"), Some(Page::Main), window, cx, async move {
            let group = if group == 0 { 0 } else { open_history(group, client).await? };
            functions::set_chat_discussion_group(channel, group, client).await?;
            Ok(channel)
        });
    }
}

/// In slow mode one message goes at a time, or one album without a word.
fn too_many(words: bool, passed: &[&Message]) -> bool {
    let album = passed.first().map_or(0, |first| first.album);
    let one = album != 0 && passed.iter().all(|message| message.album == album);
    passed.len() + words as usize > 1 && (words || !one)
}

/// Everybody has to see the old messages of a group where a channel is discussed.
async fn open_history(group: i64, client: i32) -> Result<i64, types::Error> {
    let group = crate::groups::manage::lift(group, client).await?;
    let id = CHANNELS - group;
    let SupergroupFullInfo::SupergroupFullInfo(info) =
        functions::get_supergroup_full_info(id, client).await?;
    let enums::Supergroup::Supergroup(about) = functions::get_supergroup(id, client).await?;
    if !info.is_all_history_available && about.usernames.is_none() {
        functions::toggle_supergroup_is_all_history_available(id, true, client).await?;
    }
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_through_the_faces_and_to_the_list() {
        let one = |key, at, below| strolled(key, at, below, 5, 5);
        assert_eq!(one("down", None, None), Some(Walk::To(0)));
        assert_eq!(one("left", None, None), None);
        assert_eq!(one("right", Some(4), None), Some(Walk::To(4)));
        assert_eq!(one("down", Some(2), None), Some(Walk::Down));
        assert_eq!(one("up", Some(2), None), Some(Walk::Out));
        assert_eq!(one("up", None, Some(0)), Some(Walk::To(0)));
        // A page leaves the faces: nobody of them stays chosen.
        assert_eq!((one("pagedown", Some(2), None), one("pageup", Some(2), None)), (Some(Walk::Down), Some(Walk::Out)));
        // The list has its own keys.
        assert_eq!((one("up", None, Some(1)), one("down", None, Some(0))), (None, None));
        let two = |key, at| strolled(key, at, None, 5, 3);
        assert_eq!((two("down", Some(1)), two("down", Some(2))), (Some(Walk::To(4)), Some(Walk::To(4))));
        assert_eq!((two("down", Some(3)), two("up", Some(4))), (Some(Walk::Down), Some(Walk::To(1))));
        assert_eq!(strolled("up", None, Some(0), 5, 3), Some(Walk::To(3)));
        assert_eq!(strolled("down", None, None, 0, 0), None);
    }

    #[test]
    fn the_newest_find_is_first_and_only_once() {
        let mut chats: Vec<i64> = (1..=MOST as i64).collect();
        put_first(&mut chats, 5);
        assert_eq!((chats[0], chats.len()), (5, MOST));
        assert_eq!(chats.iter().filter(|id| **id == 5).count(), 1);
        put_first(&mut chats, 99);
        assert_eq!((chats[0], chats[1], chats.len()), (99, 5, MOST));
    }

    #[test]
    fn slow_mode_lets_one_message_go() {
        let message = |album| Message { album, ..Message::default() };
        let (one, part, other) = (message(0), message(7), message(8));
        assert!(!too_many(true, &[]) && !too_many(false, &[&one]) && !too_many(false, &[&part, &part]));
        assert!(too_many(true, &[&one]) && too_many(false, &[&one, &one]));
        assert!(too_many(true, &[&part, &part]) && too_many(false, &[&part, &other]));
    }

    #[test]
    fn waiting_never_shows_zero() {
        assert_eq!(clock(Duration::from_millis(300)), "0:01");
        assert_eq!(clock(Duration::from_secs(30)), "0:30");
        assert_eq!(clock(Duration::from_millis(3_599_500)), "60:00");
    }
}
