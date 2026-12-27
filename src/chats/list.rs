//! The list of chats around its rows: the archive in one line and its menu,
//! the empty list, the way back up, more chats when the end is reached, and
//! the plate that tells about the connection.

use crate::{
    groups::manage::Sure,
    kit::anim,
    kit::boxes::Dialog,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind, Promo},
    telegram::td::list_of,
    ui::{LINE, Rustgram, active_button, badge, menu_item, popup},
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Div, Focusable, FontWeight, MouseButton,
    PathBuilder, Pixels, Point, ScrollHandle, Stateful, Window, canvas, div, point, prelude::*, px,
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{StarSubscriptionType, StarSubscriptions},
    functions,
};

/// dialogsImportantBarHeight: the archive in one line
const FOLDED: f32 = 37.;
/// How close to the end more chats are asked for
const NEAR: f32 = 600.;
/// kMaxUnreadWithoutConfirmation: more unread messages are not read without a question
const MANY_UNREAD: i64 = 1000;
/// dialogsFilterSlideDuration: the chats of one folder come in place of another's
pub const FILTER_SLIDE: u64 = 200;

/// The chats of the folder that was shown before, while those of the next one
/// slide into their place: startChatsFilterSlide
pub struct Slide {
    pub from: i32,
    /// Where they were scrolled to
    pub scroll: ScrollHandle,
    /// The new folder stands before the old one and comes from the left.
    pub left: bool,
    pub start: Instant,
}

#[derive(Default)]
pub struct ListState {
    /// Where the chats are scrolled to, and the folder that they are of
    pub scroll: ScrollHandle,
    folder: i32,
    /// Whether the chats were drawn in the last frame. `dialogs` says so, and
    /// the next frame takes it: without it `scroll` tells of an older time.
    pub drawn: std::cell::Cell<bool>,
    /// Whether the search field has the focus
    pub focused: bool,
    /// Where the menu of the archive is open
    pub archive_menu: Option<Point<Pixels>>,
    /// The stories are shown large, above the chats
    pub stories_open: bool,
    /// Folders whose chats have all come, and those that more is asked for
    full: HashSet<i32>,
    asking: HashSet<i32>,
    /// Bots with an app of their own, and channels that the user pays for:
    /// both are known before their chats
    pub apps: HashSet<i64>,
    pub paid: HashSet<i64>,
    pub slide: Option<Slide>,
}

impl Rustgram {
    /// A bot is known, or has changed.
    pub fn chat_rows_note_bot(&mut self, user: i64, bot: bool, app: bool) {
        match app {
            true => self.chat_list.apps.insert(user),
            false => self.chat_list.apps.remove(&user),
        };
        let private = |chat: &&mut Chat| chat.kind == ChatKind::Private && chat.peer == user;
        for chat in self.chats.iter_mut().filter(private) {
            (chat.bot, chat.main_app) = (bot, app);
        }
    }

    /// Learns which channels the user pays stars for. The first page of them
    /// is enough for the signs on their photos.
    pub fn chat_rows_load_paid(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_star_subscriptions(false, String::new(), client).await;
            let Ok(StarSubscriptions::StarSubscriptions(found)) = found else { return };
            let now = crate::telegram::model::now();
            // Bots are paid for as well, but only a channel has the star.
            let lasts = |paid: &tdlib_rs::types::StarSubscription| {
                matches!(paid.r#type, StarSubscriptionType::Channel(_)) && paid.expiration_date as i64 > now
            };
            let paid: HashSet<i64> =
                found.subscriptions.iter().filter(|paid| lasts(paid)).map(|paid| paid.chat_id).collect();
            let _ = this.update(cx, |this, cx| {
                for chat in &mut this.chats {
                    chat.subscribed = paid.contains(&chat.id);
                }
                this.chat_list.paid = paid;
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes an announcement of Telegram's out of the list of chats. The chat
    /// leaves the list when TDLib tells its new place.
    pub fn hide_news_chat(&mut self, id: i64, cx: &mut Context<Self>) {
        let news = |chat: &Chat| matches!(chat.promo, Some(Promo::News(_)));
        if !self.chat(id).is_some_and(news) {
            return;
        }
        let Some(client) = self.client() else {
            if let Some(chat) = self.chat_mut(id) {
                chat.promo = None;
                chat.place(ALL, 0, false);
            }
            return cx.notify();
        };
        // For an announcement TDLib only hides it (help.hidePromoData) and
        // leaves its messages. For any other chat the same request deletes
        // the history, so the check above has to stay.
        let request = functions::delete_chat_history(id, true, false, client);
        self.attempt(t("own_news_hide_failed"), cx, request);
    }

    /// How far down the chats are scrolled, and how far they can be.
    fn chats_scrolled(&self) -> (f32, f32) {
        let scroll = &self.chat_list.scroll;
        (-scroll.offset().y.as_f32(), scroll.max_offset().y.as_f32())
    }

    /// Keeps the list in step with the window. Called with every frame.
    pub fn chats_follow_list(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.chat_list.focused = self.search.focus_handle(cx).is_focused(window);
        self.forum_rows_preload(cx);
        let folder = self.folder;
        let drawn = self.chat_list.drawn.take();
        // Another folder is shown from its first chat. The topics of a group
        // are not scrolled here, so the way back from them finds the old place.
        let before = std::mem::replace(&mut self.chat_list.folder, folder);
        let moved = before != folder;
        if moved {
            // switchToChatsFilter: one folder slides over another by their
            // order, if the chats of the old one were there to be seen.
            let place = |id: i32| self.folders.iter().position(|folder| folder.id == id);
            // Only where the folders are tabs above the chats: _chatFilters.
            let tabs = crate::app::layout::is_single(window) && self.folders.len() > 1;
            let plain = tabs && drawn && self.search.read(cx).text().trim().is_empty();
            let was = ScrollHandle::new();
            was.set_offset(self.chat_list.scroll.offset());
            self.chat_list.slide = match (place(before), place(folder)) {
                (Some(old), Some(new)) if plain => {
                    Some(Slide { from: before, scroll: was, left: new < old, start: Instant::now() })
                }
                _ => None,
            };
            self.chat_list.scroll.set_offset(point(px(0.), px(0.)));
        }
        if let Some(slide) = &self.chat_list.slide {
            match anim::progress(slide.start, FILTER_SLIDE) < 1. {
                true => window.request_animation_frame(),
                false => self.chat_list.slide = None,
            }
        }
        let (top, most) = self.chats_scrolled();
        // The large stories leave with the first chat: dialogsRowHeight.
        if top > 62. {
            self.chat_list.stories_open = false;
        }
        // How far the chats can be scrolled is known from the last frame. It
        // says nothing if they were not drawn then, because a chat or the
        // topics of a group stood in their place, or if the folder is new.
        let known = drawn && !moved;
        // A list that is shorter than the window asks too: visibleTopBottomUpdated.
        let near = known && most - top < NEAR;
        // What is found, and what was found lately, stands in the place of the
        // chats and is scrolled like them: its end is not theirs.
        if near && self.search.read(cx).text().trim().is_empty() && self.recent_chats().is_empty() {
            self.chats_load_more(folder, cx);
        }
    }

    /// Asks for the next chats of a folder, until Telegram has no more.
    fn chats_load_more(&mut self, folder: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let state = &mut self.chat_list;
        if self.login.is_some() || state.full.contains(&folder) || !state.asking.insert(folder) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let loaded = functions::load_chats(Some(list_of(folder)), 100, client).await;
            // loadChats answers 404 when every chat has been loaded. After
            // another error the next try waits, or there would be one a frame.
            let all = matches!(&loaded, Err(error) if error.code == 404);
            if loaded.is_err() && !all {
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.chat_list.asking.remove(&folder);
                if all {
                    this.chat_list.full.insert(folder);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// dialogsToUp: the round button that leads back to the first chat. It is
    /// there after half of historyToDownShownAfter.
    pub fn chats_up_button(&self, narrow: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let (top, most) = self.chats_scrolled();
        let shown = !narrow && top > 240. && top < most;
        let button = div()
            .id("chats-up")
            .absolute()
            .right(px(17.)) // historyToDownPosition and rippleAreaPosition
            .bottom(px(7.)) // connectingMargin and what its 62 leave under the circle
            .size(px(42.)) // rippleAreaSize
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // The chat below it is not clicked.
            .occlude()
            .shadow(crate::kit::shadow::button())
            .bg(c("historyToDownBg"))
            .hover(|s| s.bg(c("historyToDownBgOver")))
            .child(icon("history_up_arrow", c("historyToDownFg"), scale))
            .on_click(cx.listener(|this, _, _, cx| {
                this.chat_list.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }));
        // historyToDownDuration, linearly
        anim::follow("chats-up-in", [f32::from(shown)], anim::QUICK, button, |el, [p]| {
            if p < 0.02 {
                return el.size(px(0.)).invisible();
            }
            // updateScrollUpPosition: it leaves by its height of 62 and
            // connectingMargin, and does not fade.
            el.bottom(px(7. - 64. * (1. - p)))
        })
            .into_any_element()
    }

    /// What an empty list says, in a block of dialogsEmptyHeight.
    pub fn chats_empty(&self, cx: &mut Context<Self>) -> Div {
        let folder = self.folder;
        let block = div().px(px(10.)).flex().flex_col().items_center().justify_center().text_center();
        if folder == ALL {
            // dialogEmptyButtonLabel and dialogEmptyButton, without the moving picture
            let new = active_button("empty-new", t("lng_no_conversations_button"))
                .mt(px(12.)) // dialogEmptyButtonSkip
                .on_click(cx.listener(|this, _, window, cx| this.ask_contacts(window, cx)));
            let words = div().font_weight(FontWeight::SEMIBOLD).text_color(c("windowFg"));
            return block.pt(px(40.)).child(words.child(t("lng_no_conversations"))).child(new);
        }
        let (words, link) = match folder {
            ARCHIVE => (t("lng_no_chats"), None),
            _ => (t("lng_no_chats_filter"), Some(t("lng_filters_context_edit"))),
        };
        let link = link.map(|link| {
            div()
                .id("empty-link")
                .mt(px(LINE)) // an empty line between them
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .hover(|s| s.underline())
                .child(link)
                .on_click(cx.listener(move |this, _, window, cx| this.edit_folder(folder, window, cx)))
        });
        block.h(px(160.)).text_color(c("windowSubTextFg")).child(words).children(link)
    }

    /// The made-up chats are on their way, for the scene `--loading`.
    pub fn chats_demo_loading(&mut self) {
        self.chat_list.asking.insert(self.folder);
    }

    /// Rows of grey shapes while the first chats are on their way.
    pub fn chats_skeleton(&self, narrow: bool) -> Option<Div> {
        if !self.chat_list.asking.contains(&self.folder) {
            return None;
        }
        let shade = c("windowBgOver");
        let bar = |top: f32, width: f32| {
            div().absolute().left(px(68.)).top(px(top)).w(px(width)).h(px(10.)).rounded(px(5.)).bg(shade)
        };
        let row = |number: usize| {
            let photo = div().absolute().left(px(10.)).top(px(8.)).size(px(46.)).rounded_full();
            div()
                .relative()
                .flex_none()
                .h(px(62.))
                .child(photo.bg(shade))
                .when(!narrow, |el| {
                    el.child(bar(14., 90. + (number * 37 % 70) as f32))
                        .child(bar(38., 140. + (number * 53 % 90) as f32))
                })
        };
        Some(div().relative().children((0..8).map(row)).child(anim::glare("chats-glare", "dialogsBg")))
    }

    /// The archive as one line at the top of the chats: PaintCollapsedRow.
    pub fn archive_line(&self, unread: usize, narrow: bool, scale: f32) -> Stateful<Div> {
        let row = div()
            .id("archive")
            .relative()
            .flex_none()
            .w_full()
            .h(px(FOLDED))
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(c("dialogsBgOver")))
            .child(anim::ripple_of("ripple", anim::Shape::Rect, "dialogsRippleBg"));
        if narrow {
            let photo = div().size(px(19.)).rounded_full().bg(c("historyPeerArchiveUserpicBg"));
            let sign = icon("menu_archive", c("historyPeerUserpicFg"), scale * 0.6);
            let photo = photo.flex().items_center().justify_center().child(sign.size(px(14.)));
            return row.justify_center().child(photo);
        }
        row.pl(px(18.)) // dialogsTopBarLeftPadding
            .pr(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("dialogsNameFg"))
            .child(div().flex_1().min_w_0().truncate().child(t("lng_archived_name")))
            .when(unread > 0, |el| {
                let count = unread.to_string();
                let (bg, fg) = (c("dialogsUnreadBgMuted"), c("dialogsUnreadFg"));
                el.child(badge(count, bg, fg, 19.).px(px(5.)))
            })
    }

    /// The row of the archive opens it, and the right button its menu.
    pub fn archive_clicks(&self, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        row.on_click(cx.listener(|this, _, _, cx| {
            this.folder = ARCHIVE;
            this.forums.open = None;
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                this.chat_list.archive_menu = Some(event.position);
                cx.notify();
            }),
        )
    }

    /// The menu of the archive: one line or a whole row, and reading it all.
    pub fn archive_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.chat_list.archive_menu?;
        let folded = self.layout.archive_folded;
        let (name, words) = match folded {
            true => ("menu_expand", t("lng_context_archive_expand")),
            false => ("menu_collapse", t("lng_context_archive_collapse")),
        };
        let fold = menu_item("archive-fold", name, words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.chat_list.archive_menu = None;
                this.change_layout(|layout| layout.archive_folded = !folded, cx);
            },
        ));
        let words = t("lng_context_mark_read_all");
        let read = menu_item("archive-read", "menu_read", words, scale)
            .on_click(cx.listener(|this, _, window, cx| {
                this.chat_list.archive_menu = None;
                this.ask_read_all(ARCHIVE, window, cx);
            }));
        let (unread, _) = self.unread_in(ARCHIVE);
        let items = [Some(fold), (unread > 0).then_some(read)].into_iter().flatten().collect();
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.chat_list.archive_menu = None;
            cx.notify();
        });
        Some(popup(at, items, close))
    }

    /// «Mark as read» in the menu of a folder or of the archive. When very
    /// much is unread, the user is asked first: AddChatListAction.
    pub fn ask_read_all(&mut self, folder: i32, window: &mut Window, cx: &mut Context<Self>) {
        let chats = self.chats.iter().filter(|chat| chat.lists.contains_key(&folder));
        let unread: i64 = chats.map(|chat| chat.unread as i64).sum();
        let sure = Sure::ReadAll { folder };
        match unread > MANY_UNREAD {
            true => self.ask(Dialog::Sure(sure), window, cx),
            false => self.do_sure(sure, window, cx),
        }
        // The menu is gone.
        cx.notify();
    }
}

/// connectingRadial: a part of a circle of 20 that turns round and round.
pub fn connecting_ring() -> impl IntoElement {
    let turning = Animation::new(Duration::from_millis(1000)).repeat();
    div().flex_none().size(px(20.)).with_animation("connecting", turning, |el, turn| {
        el.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window: &mut Window, _: &mut App| {
                    let center = bounds.center();
                    // Half of the thickness stays inside.
                    let radius = bounds.size.width / 2. - px(1.);
                    let mut path = PathBuilder::stroke(px(2.));
                    for step in 0..=30 {
                        let angle = (turn + 0.7 * step as f32 / 30.) * std::f32::consts::TAU;
                        let at = point(center.x + radius * angle.sin(), center.y - radius * angle.cos());
                        if step == 0 { path.move_to(at) } else { path.line_to(at) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, c("menuIconFg"));
                    }
                },
            )
            .size_full(),
        )
    })
}
