//! The open chat: its top bar, the messages and the composer.

use crate::kit::lang::t;
use super::*;
use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::input::{self},
    kit::lang::tn,
    media::record_bar::Face,
    messages::interact::{self},
    app::layout::is_single,
    chats::{swipe::Goal, tabs::Place},
    telegram::model::{
        ALL, ChatKind,
    },
    kit::theme::c,
};
use gpui::{
    AnyElement, App, Context, Div, FontWeight,
    KeyDownEvent, MouseButton, Window, canvas, div, list, px,
};
use std::rc::Rc;

/// One row of the open chat as the list draws it. Above a message that begins
/// another topic there is room for its name when these are told apart:
/// `messages/floating.rs` draws it there.
fn history_row(
    ix: usize,
    rows: &[Row],
    row_cx: &RowContext,
    more: &RowMore,
    (width, barred): (f32, bool),
    window: &mut Window,
) -> AnyElement {
    let row = bare_row(ix, rows, row_cx, more, width, window);
    match barred && crate::chats::tabs::topic_begins(rows, ix).is_some() {
        true => div().w_full().pt(px(crate::messages::floating::ROW)).child(row).into_any_element(),
        false => row,
    }
}

fn bare_row(
    ix: usize,
    rows: &[Row],
    row_cx: &RowContext,
    more: &RowMore,
    width: f32,
    window: &mut Window,
) -> AnyElement {
    let Some(row) = rows.get(ix) else { return div().into_any_element() };
    let message = match row {
        // The dates are drawn over the rows: `messages/floating.rs`.
        Row::Day(_) => return div().w_full().h(px(crate::messages::floating::ROW)).into_any_element(),
        Row::Unread => return crate::messages::unread::line(row_cx.wide).into_any_element(),
        Row::Ad(ad) => return crate::ads::view::row(ad, row_cx),
        Row::Message { message, .. } => message,
    };
    let shown = message_row(row, row_cx, more, window);
    // The picture of the bubble shakes in its place.
    let shaken = more.shaken == Some(message.id);
    let shown = if shaken { div().w_full().opacity(0.).child(shown).into_any_element() } else { shown };
    let shown = match message.offer.filter(|_| message.service.is_none()) {
        Some(offer) => div().child(crate::suggest::plate(message, &offer, row_cx)).child(shown).into_any_element(),
        None => shown,
    };
    if shaken {
        return shown;
    }
    if let Some(start) = row_cx.leaving.get(&message.id) {
        let (shown, pace): (_, anim::Pace) = match more.dusty.get(&message.id) {
            Some(ms) => (div().w_full().opacity(0.).child(shown).into_any_element(), (*ms, anim::half_sine)),
            None => (shown, (anim::USUAL, anim::ease)),
        };
        return anim::shrink(shown, width, *start, pace).into_any_element();
    }
    if let Some(flight) = more.flights.get(&message.id) {
        return crate::messages::sending::fly(flight.clone(), message, shown, row_cx, width).into_any_element();
    }
    match row_cx.fresh.get(&message.id).filter(|start| anim::revealing(**start)) {
        Some(start) => anim::reveal(shown, width, *start).into_any_element(),
        None => shown,
    }
}

/// Lets a row write down where it is drawn.
fn spotted(ix: usize, row: AnyElement, spots: &crate::messages::history::Spots) -> AnyElement {
    let spots = spots.clone();
    let note = canvas(
        move |bounds, _, _| {
            spots.borrow_mut().insert(ix, bounds);
        },
        |_, _, _, _| {},
    );
    div().relative().w_full().child(row).child(note.absolute().inset_0()).into_any_element()
}

impl Rustgram {
    pub fn history(&self, whole: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let answered = self.answered_part();
        let (top_tabs, bottom_tabs) = (self.topic_tabs(Place::Top, scale, cx), self.topic_tabs(Place::Bottom, scale, cx));
        let left_tabs = self.topic_tabs(Place::Left, scale, cx);
        let width = if left_tabs.is_some() { whole - crate::chats::tabs::DOWN - 1. } else { whole };
        let barred = self.topics_barred();
        let beside = self.panel_wanted() && self.columns(window).1 >= BESIDE;
        let base = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(c("historyScrollBarBg").opacity(0.))
            .border_l_1()
            .border_color(c("shadowFg"))
            .on_drag_move(cx.listener(|this, event, _, cx| this.files_held(false, event, cx)))
            .on_drag_move(cx.listener(|this, event, window, cx| this.messages_leave(event, window, cx)));
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else {
            // The wallpaper of all chats is behind it, as in a chat.
            return base.items_center().justify_center().children(self.wall_layer(0, &self.layout)).child(
                service(t("lng_willbe_history")).bg(crate::kit::backdrop::service_at(&self.room_wall())),
            );
        };
        if self.log_shown().is_some() {
            let context = self.plain_context(chat.id, width, scale, cx);
            return self.journal_view(base, context, window, cx);
        }
        let (id, kind, muted) = (chat.id, chat.kind, chat.muted);
        let says = self.bot_field_hint().or_else(|| self.star_field_hint(id)).or_else(|| self.topic_field_hint());
        let says = says.unwrap_or_else(|| t("own_write_a_message").into());
        self.composer.update(cx, |field, _| field.say(says));
        let (title, status) = match &self.thread {
            // setCustomTitle: it stands alone.
            Some(thread) if self.pins_open() => {
                (tn("lng_pinned_messages_title", thread.count as i64, &[]), String::new())
            }
            Some(thread) if thread.topic.is_some() => (
                self.open_topic_info().map(|topic| topic.name.clone()).unwrap_or_default(),
                chat.title.clone(),
            ),
            Some(thread) if thread.saved => {
                (self.open_part().unwrap_or_default(), chat.title.clone())
            }
            Some(thread) if thread.direct => {
                (self.open_talk().unwrap_or_default(), chat.title.clone())
            }
            None => (
                chat.title.clone(),
                crate::people::strangers::with_online(&chat.status, chat.present),
            ),
            Some(thread) => (
                match thread.count {
                    0 => t("lng_comments_header_none").to_string(),
                    n => interact::comments_label(n),
                },
                self.chat(thread.channel).map(|chat| chat.title.clone()).unwrap_or_default(),
            ),
        };
        let topic = self.thread.as_ref().and_then(|thread| thread.topic);
        let inside = self.thread.is_some() && topic.is_none();
        let secret = chat.secret.clone();
        let status = match secret.as_ref().and_then(crate::chats::secret::Secret::status) {
            Some(status) => status.to_string(),
            None => status,
        };
        let user = chat.peer;
        let doing = self.typing_in(id).filter(|_| self.thread.is_none());
        let busy = doing.is_some();
        let status = doing.map_or(status, |doing| doing.trim_end_matches("...").to_string());
        // A button in place of the composer
        let clear_pins = self.pins_open().then(|| self.pins_foot());
        if clear_pins.is_some() && self.pin_count(id) == 0 {
            // The last of them is not pinned any more.
            cx.defer_in(window, |this, window, cx| {
                if this.pins_open() {
                    this.go_back(window, cx)
                }
            });
        }
        let foot: Option<(&str, fn(&mut Self, i64, &mut Context<Self>))> = if let Some(label) = &clear_pins {
            Some((label, |_, _, _| {}))
        } else if self.may_join() {
            let label = if kind == ChatKind::Channel { t("own_join_2") } else { t("own_join_group") };
            Some((label, |this, id, cx| this.join(id, cx)))
        } else if self.topic_closed() {
            Some((t("own_topic_closed"), |_, _, _| {}))
        } else if self.talk_missing() {
            Some((t("own_choose_whom_to_reply"), |_, _, _| {}))
        } else if self.part_closed() {
            let source = self.part_source().is_some();
            Some((if source { t("own_open_chat") } else { t("own_the_author_is_hidden") }, |_, _, _| {}))
        } else if let Some(secret) = secret.as_ref().filter(|secret| secret.status().is_some()) {
            let label = match secret.state {
                crate::chats::secret::State::Closed => t("own_the_secret_chat_is_over"),
                _ => t("own_waiting_for_the_other_side"),
            };
            Some((label, |_, _, _| {}))
        } else if self.may_start() {
            Some((t("own_start_2"), |this, _, cx| this.start_bot(cx)))
        } else if kind == ChatKind::Channel && !chat.power.post {
            let label = if muted { t("own_unmute") } else { t("own_mute") };
            Some((label, |this, id, cx| {
                let muted = this.chat(id).is_some_and(|chat| chat.muted);
                this.set_muted(id, !muted, cx)
            }))
        } else {
            None
        };
        let talk = kind == ChatKind::Channel && chat.joined && self.linked_to(id).is_some();
        let is_bot = self.people.get(&chat.peer).is_some_and(|person| person.bot)
            || chat.app.is_some();
        let me = self.me;
        // showKeyboardHideButton: whether the buttons of a bot are there, and
        // whether they can be hidden.
        let keys = self.bot_keyboard().filter(|keys| !keys.rows.is_empty());
        let keys = keys.map(|keys| (!keys.hidden, kind != ChatKind::Private || !keys.lasting));
        let in_group = kind == ChatKind::Group;
        let silent = crate::chats::greet::is_empty(chat) && self.thread.is_none();
        let waits = chat.keyboard.is_some();
        let has_commands = !chat.commands.is_empty() || in_group && !waits && self.group_commands(id);
        let bot_app = chat.app.as_ref().map(|(text, _)| text.clone());
        let status_fg = if chat.online || busy { c("windowActiveTextFg") } else { c("windowSubTextFg") };
        let rows = self.rows.clone();
        let chosen = self.chosen_drawn();
        // SelectionModeResult::progress: the marks of the messages come and
        // go in universalDuration.
        let shown = &self.bar.shown;
        let wide = width >= bubble::ADAPTIVE_WIDE && !self.layout.no_wide;
        shown.wide.set(wide);
        let mut run = shown.choosing.get().unwrap_or(anim::Run::at(0.));
        let (choosing, moving) =
            run.step(f32::from(chosen.is_some()), anim::UNIVERSAL_DURATION, std::time::Instant::now());
        shown.choosing.set(Some(run));
        if moving {
            window.request_animation_frame();
        }
        crate::messages::reactions::note_window(cx.entity_id(), window);
        let written = !self.composer.read(cx).text().is_empty();
        let more = Rc::new(RowMore {
            marks: if kind == ChatKind::Group { self.name_marks(id, cx) } else { Default::default() },
            counts: shown.counts.clone(),
            flights: self.flights_now(written),
            dusty: self.dust_gone(window),
            shaken: self.shaken(window),
            pair: self.reaction_pair(chat),
            faces: self.reacted_faces(cx),
            raffles: self.raffle_words(cx),
            part: shown.part.clone(),
            places: shown.places.clone(),
            choosing,
            bodies: shown.bodies.clone(),
            topics: self.rows_topics(),
        });
        let row_cx = Rc::new(RowContext {
            chat: id,
            covered: self.viewer_covers() || self.story.is_some(),
            kind,
            width,
            wide,
            scale,
            files: self.files.clone(),
            progress: self.progress.clone(),
            motions: self.motions.clone(),
            fresh: self.fresh.clone(),
            leaving: self.leaving.iter().map(|(message, start)| (message.id, *start)).collect(),
            burst: self.burst.clone(),
            effects: self.effects.clone(),
            flash: self.flash,
            playing: self.playing.clone(),
            view: cx.weak_entity(),
            waiting: self.waiting.clone(),
            picks: self.picks.clone(),
            custom: self.custom.clone(),
            maps: self.maps.clone(),
            strangers: self.strangers_shown(),
            bubble: self.own_bubble(id),
            selecting: self.selecting.clone(),
            marked: self.finder.marked(),
            chosen,
            kept: self.media_kept(id),
        });
        // Before the list lays out its rows: they write their places down
        // anew, and the chat goes on its way to a message. The rows on that
        // way are measured here and not above, where they would not have the
        // font of the window yet.
        let guide = {
            let (view, rows, row_cx, more) = (cx.weak_entity(), rows.clone(), row_cx.clone(), more.clone());
            let prepare = move |bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut App| {
                let across = gpui::AvailableSpace::Definite(bounds.size.width);
                let room = gpui::size(across, gpui::AvailableSpace::MinContent);
                let quoted = view.read_with(cx, |this, _| this.flight_to_part()).ok().flatten();
                let part = quoted.and_then(|ix| {
                    let mut row = history_row(ix, &rows, &row_cx, &more, (width, barred), window);
                    if row.layout_as_root(room, window, cx).height <= bounds.size.height {
                        return None;
                    }
                    more.places.borrow_mut().clear();
                    // Only to learn where the lines of the part are: what
                    // else the row does there is taken back.
                    let _ = window.transact(|window| {
                        row.prepaint_at(bounds.origin, window, cx);
                        Err::<(), ()>(())
                    });
                    let places = more.places.borrow();
                    let line = gpui::px(crate::messages::rich::line_height());
                    // FindHighlightYRange: with a line to spare on both sides
                    let (begin, end) = (places.first()?.top() - line, places.last()?.bottom() + line);
                    Some(((begin - bounds.top()).as_f32(), (end - bounds.top()).as_f32()))
                });
                let _ = view.update(cx, |this, cx| {
                    this.bar.shown.spots.borrow_mut().clear();
                    this.bar.shown.bodies.borrow_mut().clear();
                    this.bar.shown.parts.borrow_mut().clear();
                    let moved = this.flight_step(bounds.size.height.as_f32(), part, &mut |ix| {
                        let mut row = history_row(ix, &rows, &row_cx, &more, (width, barred), window);
                        row.layout_as_root(room, window, cx).height.as_f32()
                    });
                    if moved {
                        if this.bar.shown.flight.get().is_none() {
                            // What has come into view at the end of the way
                            this.read_soon(cx);
                        }
                        this.dates_scrolled(cx);
                        window.request_animation_frame();
                    } else {
                        this.dates_drawn();
                    }
                });
            };
            canvas(prepare, |_, _, _, _| {}).absolute().inset_0()
        };
        // Only when the rows are laid out is it known how far the end is.
        let away = self.is_away();
        let settle = {
            let view = cx.weak_entity();
            let look = move |_, window: &mut Window, cx: &mut App| {
                if view.read_with(cx, |this, _| this.is_away()).is_ok_and(|now| now != away) {
                    window.request_animation_frame();
                }
            };
            canvas(look, |_, _, _, _| {}).absolute().inset_0()
        };
        let single = is_single(window);
        let editing = self.editing.is_some();
        let has_text = editing || written || self.passing_waits() || self.suggest.before().is_some();
        let button = |name, w: f32| {
            div()
                .relative()
                .flex_none()
                .w(px(w))
                .h(px(46.)) // historyAttach
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple_of(name, anim::Shape::Circle(20.), "windowBgOver"))
                .child(icon(name, c("historyComposeIconFg"), scale))
        };
        let top_button = |name| {
            div()
                .relative()
                .flex_none()
                .w(px(40.)) // topBarSearch
                .h_full()
                .cursor_pointer()
                .child(anim::ripple_of(name, anim::Shape::Circle(19.), "windowBgOver"))
                .child(icon(name, c("menuIconFg"), scale).absolute().left(px(4.)).top(px(11.)))
        };
        let picking = !self.chosen.ids.is_empty();
        let chosen_bar = self.chosen_bar(scale, cx);
        let usual = match self.finder_bar(scale, cx) {
            Some(bar) => div().size_full().child(anim::show("bar-in", anim::QUICK, bar, |el, t| el.opacity(t))),
            None => div()
                .size_full()
                .flex()
                // updateInfoButtonVisibility: the photo stands in every window but the main one.
                .when(self.windows.kind.is_some() && !single && !inside, |el| {
                    let photo = avatar(id, &chat.title, chat.photo.as_ref(), 42.).id("chat-photo");
                    let photo = photo.ml(px(17. + 2.)).mt(px(6.)).cursor_pointer(); // topBarInfoButtonInnerPosition
                    el.child(photo.on_click(cx.listener(move |this, _, _, cx| this.toggle_profile(id, cx))))
                })
                .when(single || inside && !self.room_at_home(), |el| {
                    let unread = self
                        .chats
                        .iter()
                        .filter(|c| c.id != id && c.is_unread() && c.lists.contains_key(&ALL))
                        .count();
                    let photo = avatar(id, &chat.title, chat.photo.as_ref(), 42.);
                    el.child(
                        div()
                            .id("back")
                            .relative()
                            .flex_none()
                            .w(px(52.)) // historyTopBarBack
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(icon("info_back", c("menuIconFg"), scale))
                            .when(unread > 0 && !inside, |el| {
                                el.child(
                                    badge(
                                        unread.to_string(),
                                        c("dialogsUnreadBg"),
                                        c("dialogsUnreadFg"),
                                        19.,
                                    )
                                    .px(px(5.))
                                    .absolute()
                                    .left(px(24.))
                                    .top(px(6.)),
                                )
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
                            ),
                    )
                    .when(!inside, |el| el.child(
                        photo
                            .id("chat-photo")
                            .mt(px(6.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_profile(id, cx))),
                    ))
                })
                .child(
                    div()
                        .id("chat-title")
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_profile(id, cx)))
                        .child(
                            div()
                                .absolute()
                                .left(px(if single || inside || self.windows.kind.is_some() { 8. } else { 17. })) // topBarArrowPadding.right
                                .right(px(3.))
                                .top(px(if status.is_empty() { (TOP_BAR - LINE) / 2. } else { 8. }))
                                .h(px(LINE))
                                .flex()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("dialogsNameFg"))
                                .when(secret.is_some(), |el| {
                                    el.child(lock(c("windowActiveTextFg"), scale))
                                })
                                .child(div().min_w_0().truncate().child(emoji::text(&title)))
                                .when(self.thread.is_none(), |el| {
                                    el.children(self.badge(user, false, scale))
                                }),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(if single || inside || self.windows.kind.is_some() { 8. } else { 17. }))
                                .right(px(3.))
                                .top(px(28.))
                                .h(px(LINE))
                                .flex()
                                .text_color(status_fg)
                                // SendActionPainter::paint: the drawing stands before the words.
                                .when(busy, |el| el.child(anim::doing(crate::chats::rows::doing_kind(&status), status_fg)))
                                .child(div().min_w_0().truncate().child(emoji::text(&status))),
                        ),
                )
                .when(clear_pins.is_none(), |el| {
                    el.child(top_button("top_bar_search").id("find").on_click(
                        cx.listener(|this, _, window, cx| this.open_finder(window, cx)),
                    ))
                })
                .when(kind == ChatKind::Private && clear_pins.is_none(), |el| {
                    el.when(!is_bot && id != me, |el| {
                        el.child(top_button("top_bar_call").ml(px(-1.)).id("call").on_click(
                            cx.listener(move |this, _, _, cx| this.open_call(user, cx)),
                        ))
                    })
                })
                .when(kind != ChatKind::Private && self.has_room_button(id), |el| {
                    el.child(top_button("top_bar_group_call").ml(px(-1.)).id("group-call").on_click(
                        cx.listener(move |this, _, window, cx| this.press_room_button(id, window, cx)),
                    ))
                })
                .when(!single, |el| {
                    el.child(top_button("top_bar_profile").id("show-profile").on_click(
                        cx.listener(move |this, _, window, cx| this.press_third(id, window, cx)),
                    ))
                })
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .ml(px(-5.)) // topBarSkip
                        .w(px(44.))
                        .h_full()
                        .cursor_pointer()
                        // topBarMenuToggle: rippleAreaPosition (0, 7), rippleAreaSize 40
                        .child(div().absolute().left_0().top_0().w(px(40.)).h_full().child(
                            anim::ripple_of("chat-menu-ripple", anim::Shape::Circle(20.), "windowBgOver"),
                        ))
                        .child(
                            icon("title_menu_dots", c("menuIconFg"), scale)
                                .absolute()
                                .left(px(16.))
                                .top(px(17.)),
                        )
                        .id("chat-menu")
                        // The comments are not a chat of their own.
                        .when(inside, |el| el.invisible())
                        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            if let Some(topic) = topic {
                                this.forums.menu = Some((id, topic, event.position()));
                                cx.notify();
                            } else if this.thread.is_none() {
                                this.open_chat_menu(id, event.position(), cx);
                            }
                        })),
                ),
        };
        // TopBarWidget::toggleSelectedControls: the buttons for the chosen
        // messages come down from above and the bar leaves below them, in
        // slideWrapDuration along anim::easeOutCirc.
        let slide = div().absolute().inset_0();
        let ms = anim::SLIDE_WRAP_DURATION;
        let slide = anim::follow(("chosen-bar", id as u64), [f32::from(picking)], ms, slide, move |el, [t]| {
            // The curve begins where the slide begins.
            let down = if picking { anim::ease_out_circ(t) } else { 1. - anim::ease_out_circ(1. - t) };
            let layer = |top: f32| div().absolute().left_0().right_0().top(px(top)).h_full();
            el.child(layer(TOP_BAR * down).child(usual))
                .children(chosen_bar.filter(|_| down > 0.).map(|bar| layer(TOP_BAR * (down - 1.)).child(bar)))
        });
        let top = div()
            .flex_none()
            .h(px(TOP_BAR))
            .relative()
            .overflow_hidden()
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .child(slide);
        // What lies over the rows of the chat keeps the drags of the mouse.
        let (inline, hints) = (self.render_inline(scale, cx), self.render_hints(window, cx));
        let (found, preview) = (self.found_list(cx), self.record_preview(scale));
        let covered =
            self.panel.open || inline.is_some() || hints.is_some() || found.is_some() || preview.is_some();
        // PinnedWidget has nothing between its top bar and the messages.
        let pins = self.pins_open();
        let (ad_height, ad_bar) = self.ad_bar(width, scale, window, cx);
        // What stands beside the tabs at the left
        let middle = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .children(self.finder_filters(scale, cx))
        .children(self.tag_row(scale, cx))
        .child(anim::fold(
            ("pins-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.pinned_bar(scale, cx),
        ))
        .child(anim::fold(("ad-in", id as u64), ad_height, c("historyPinnedBg"), ad_bar.filter(|_| !pins)))
        .child(anim::fold(
            ("room-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.room_bar(id, cx).filter(|_| !pins),
        ))
        .child(anim::fold(
            ("asks-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.asks_bar(scale, cx).filter(|_| !pins),
        ))
        .child(anim::fold(
            ("stranger-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.stranger_bar(scale, cx).filter(|_| !pins),
        ))
        .child(anim::fold(
            ("business-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.business_bar(id, cx).filter(|_| !pins),
        ))
        .child(anim::fold(
            ("translate-in", id as u64),
            crate::messages::translate_chat::HEIGHT,
            c("historyComposeButtonBg"),
            self.translate_bar(scale, cx).filter(|_| !pins),
        ))
        .child(anim::fold(
            ("payer-in", id as u64),
            crate::messages::pinned::HEIGHT,
            c("topBarBg"),
            self.star_fee_bar(cx).filter(|_| !pins),
        ))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .pb(px(8.))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    if std::mem::take(&mut this.panel.open) {
                        cx.notify();
                    }
                }))
                .on_mouse_move(cx.listener(|this, _, _, cx| this.dates_keep(cx)))
                .overflow_hidden()
                .children(self.wall_layer(id, &self.layout))
                .child(
                div().relative().size_full().child(guide).child({
                    let (spots, swiped) = (self.bar.shown.spots.clone(), self.swiped_message());
                    list(self.list.clone(), move |ix, window, _| {
                        let row = history_row(ix, &rows, &row_cx, &more, (width, barred), window);
                        let own = |id: i64| matches!(rows.get(ix), Some(Row::Message { message, .. }) if message.id == id);
                        let row = match swiped.filter(|(id, _)| own(*id)) {
                            Some((_, by)) => div().relative().left(px(-by)).child(row).into_any_element(),
                            None => row,
                        };
                        spotted(ix, row, &spots)
                    })
                    .size_full()
                })
                .child(settle)
                .child(self.bar.shown.sending.presses())
                .child(self.dust_layer(cx))
                .child(self.shake_layer(cx))
                .child(self.fireworks_layer(cx))
                .child(self.chosen_sweeper(covered, cx))
                .children(self.faces_layer(cx))
                .child(self.side_layer(cx))
                .child(self.corner_layer(cx))
                .child(self.dates_layer(cx))
                .children(barred.then(|| self.topics_layer(scale, cx)))
                .children(self.swipe_sign(wide, scale).map(|sign| sign.absolute().inset_0()))
                .children((!covered).then(|| {
                    // The message under the fingers is found by the swipe.
                    let ways = [Some(Goal::Reply { row: 0, message: 0 }), Some(Goal::Leave)];
                    self.swipe_ways("chat", ways, 0., cx)
                })),
                )
                .child(crate::kit::scroll::list_bar(&self.list).history().auto().moved(cx.listener(|this, _, _, cx| {
                    this.on_scroll(this.list.logical_scroll_top().item_ix, cx)
                })))
                .children(self.render_greeting(scale, cx))
                .children(self.render_empty_topic())
                .children(silent.then(|| self.render_bot_about(id, width, scale, cx)).flatten())
                .children(self.corner_menu(scale, cx))
                .children(self.tag_menu(scale, cx))
                .children(self.corner_buttons(away, scale, cx).filter(|_| !self.panel.open && !self.record_covers()))
                .children(inline)
                .children(hints)
                // Over the hints, as TabbedPanel is raised above them.
                .when((self.panel.open || self.panel_seen.is_some()) && self.can_write(), |el| {
                    // emojiPanHeightRatio, emojiPanMinHeight, emojiPanMaxHeight
                    let room = window.viewport_size().height.as_f32() - title_height() - TOP_BAR - 46. - 35.;
                    let room = room - if self.has_pins() { crate::messages::pinned::HEIGHT } else { 0. };
                    let height = (room * 0.75).clamp(278., 640.).min(room - 4.);
                    el.child(anim::with_seen(self.panel_seen, || self.render_panel(height, scale, window, cx)))
                })
                .children(found.map(|found| {
                    anim::show("found-in", anim::QUICK, found, |el, t| el.opacity(t))
                }))
                .children(preview),
        );
        base.child(top)
        .children(top_tabs)
        .child(div().flex_1().min_h_0().flex().children(left_tabs).child(middle))
        .children(bottom_tabs)
        .child(anim::fold(
            ("reply-in", self.glide.number),
            49., // historyReplyHeight
            c("historyReplyBg"),
            self.editing
                .as_ref()
                .or(answered.as_ref())
                .or(self.reply_to.as_ref())
                .or(self.passing_away())
                .map(|message| {
                    let media = crate::messages::thumb::of(message);
                    let picture = media.and_then(|(media, hidden)| {
                        crate::messages::thumb::square(media, hidden, &self.files, 32.)
                    });
                    // _photoEditMedia: the photo in the bar opens in the editor.
                    let photo = editing && message.may_swap() && message.media.as_ref().is_some_and(|media| media.clip.is_none());
                    let picture = picture.map(|picture| match photo {
                        true => div().size(px(32.)).child(
                            picture.id("edit-photo").cursor_pointer().on_click(
                                cx.listener(|this, _, window, cx| this.attach_edited(window, cx)),
                            ),
                        ),
                        false => picture,
                    });
                    reply_bar(message, self.own_emoji(Some(message)), picture, editing, scale, cx)
                        .into_any_element()
                })
                .or_else(|| self.passing_bar(scale, cx)),
        ))
        .child(anim::fold(("suggest-waits-in", self.glide.number), 49., c("historyReplyBg"), self.suggest_waits(scale, cx)))
        .child(anim::fold(("suggest-in", self.glide.number), 49., c("historyReplyBg"), self.suggest_bar(scale, cx)))
        .child(anim::fold(
            ("link-bar", self.glide.number),
            crate::messages::link_bar::HEIGHT,
            c("historyReplyBg"),
            self.render_link_bar(scale, cx),
        ))
        .child(self.record_over(
            div()
                .flex_none()
                .flex()
                .items_end()
                .min_h(px(46.))
                .bg(c("historyComposeAreaBg"))
                .when_some(foot, |el, (label, action)| {
                    el.items_center().justify_center().child(
                        div()
                            .id("foot")
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                match this.part_source() {
                                    Some(chat) => {
                                        this.section_forward();
                                        this.open_peer(chat, window, cx)
                                    }
                                    None if this.talk_missing() => this.ask_talks(id, window, cx),
                                    None if this.pins_open() => this.pins_clear(id, window, cx),
                                    None => action(this, id, cx),
                                }
                            }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowActiveTextFg"))
                            .child(label.to_string()),
                    )
                    .when(talk && clear_pins.is_none(), |el| {
                        el.justify_around().child(
                            div()
                                .id("foot-talk")
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_linked(id, window, cx)
                                }))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("windowActiveTextFg"))
                                .child(t("own_discuss")),
                        )
                    })
                })
                .when(foot.is_none(), |el| {
                    el.children(self.speaker_button(id, cx))
                        .child(
                            button("chat_input_attach", 44.)
                                .id("attach")
                                .on_hover(cx.listener(|this, over, _, cx| this.attach_under(false, *over, cx)))
                                .on_click(cx.listener(|this, _, window, cx| this.pick_photos(window, cx))),
                        )
                        .child(
                            div()
                                .id("composer-field")
                                .flex_1()
                                .min_w_0()
                                .my(px(14.))
                                .max_h(px(224.)) // historyComposeFieldMaxHeight
                                // A taller text is scrolled, and the field keeps its cursor in sight.
                                .overflow_y_scroll()
                                .track_scroll(self.composer.read(cx).scroll())
                                .text_color(c("historyComposeAreaFg"))
                                // The suggestions get these keys before the field.
                                .capture_action(cx.listener(|this, _: &input::Up, _, cx| {
                                    if this.move_hint(-1, cx) {
                                        cx.stop_propagation();
                                    }
                                }))
                                .capture_action(cx.listener(|this, _: &input::Down, _, cx| {
                                    if this.move_hint(1, cx) {
                                        cx.stop_propagation();
                                    }
                                }))
                                .capture_action(cx.listener(|this, _: &input::Left, _, cx| {
                                    if this.move_hint_beside(-1, cx) {
                                        cx.stop_propagation();
                                    }
                                }))
                                .capture_action(cx.listener(|this, _: &input::Right, _, cx| {
                                    if this.move_hint_beside(1, cx) {
                                        cx.stop_propagation();
                                    }
                                }))
                                .capture_action(cx.listener(|this, _: &input::Submit, _, cx| {
                                    if this.take_hint(false, cx) {
                                        cx.stop_propagation();
                                    }
                                }))
                                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                                    let done = match event.keystroke.key.as_str() {
                                        "tab" => this.take_hint(true, cx),
                                        "escape" => this.passing_escape(cx),
                                        _ => false,
                                    };
                                    if done {
                                        cx.stop_propagation();
                                    }
                                }))
                                .when(written && !editing, |el| el.child(self.bar.shown.sending.field()))
                                .child(self.composer.clone()),
                        )
                        .children(bot_app.filter(|_| !has_text).map(|text| {
                            div()
                                .id("bot-app")
                                .flex_none()
                                .max_w(px(120.))
                                .h(px(28.))
                                .mb(px(9.))
                                .mr(px(6.))
                                .px(px(12.))
                                .rounded(px(14.))
                                .bg(c("windowBgActive"))
                                .text_color(c("windowFgActive"))
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .child(div().min_w_0().truncate().child(emoji::text(&text)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_bot_app(id, window, cx)
                                }))
                        }))
                        .children(self.bell_button(scale, cx))
                        .children(self.suggest_button(scale, cx))
                        .children(self.later_button(scale, cx))
                        .children(self.gift_button(scale, cx))
                        .when(has_commands && !has_text, |el| {
                            el.child(
                                button("chat_input_bot_command", 40.).id("commands").on_click(
                                    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                        if in_group {
                                            return this.start_bot_command(window, cx);
                                        }
                                        this.commands_open = Some(event.position());
                                        cx.notify();
                                    }),
                                ),
                            )
                        })
                        .when_some(keys.filter(|(shown, hides)| *hides && (*shown || !has_text)), |el, (shown, _)| {
                            let name =
                                if shown { "chat_input_bot_keyboard_hide" } else { "chat_input_bot_keyboard" };
                            let button = button(name, 40.).id("keyboard-button");
                            el.child(button.on_click(cx.listener(|this, _, _, cx| this.toggle_bot_keyboard(cx))))
                        })
                        // `_tabbedSelectorToggle` gives its place to the keyboard.
                        .children(keys.is_none_or(|(shown, _)| !shown).then(||
                            // The circle is drawn by code in Telegram too: 20px, 1.5px line
                            button("chat_input_smile_face", 44.).relative().child(
                                div()
                                    .absolute()
                                    .left(px(12.))
                                    .top(px(13.))
                                    .size(px(20.))
                                    .rounded_full()
                                    .border(px(1.5))
                                    // historyAttachEmojiActive
                                    .border_color(c(if beside { "windowBgActive" } else { "historyComposeIconFg" })),
                            )
                            .id("emoji-panel")
                            .on_hover(cx.listener(|this, over, window, cx| this.panel_under(false, *over, window, cx)))
                            .on_click(cx.listener(|this, _, window, cx| this.press_panel(window, cx))),
                        ))
                        // send_button.cpp: the button is another one at once, its sign takes universalDuration
                        .child(div().relative().flex_none().child(if has_text {
                            div()
                                .id("send")
                                .relative()
                                .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                                .flex_none()
                                .w(px(44.))
                                .h(px(46.))
                                .mr(px(2.)) // historySendRight
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .child(match self.slow_left(id).filter(|_| !editing) {
                                    Some(left) => div()
                                        .text_color(c("windowSubTextFg"))
                                        .child(left)
                                        .into_any_element(),
                                    None => {
                                        let face = if editing { Face::Save } else { Face::Send };
                                        self.field_face(face, scale, window).into_any_element()
                                    }
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.send(cx)))
                                .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                    this.open_send_menu(event.position, cx)
                                }))
                                .into_any_element()
                        } else {
                            self.record_button(scale, window, cx).into_any_element()
                        }))
                }),
            scale,
            window,
            cx,
        ))
        .children(self.reply_keyboard(whole, window, cx).filter(|_| foot.is_none()).map(|keys| {
            anim::show(("keys-in", id as u64), anim::USUAL, keys, |el, t| el.max_h(px(224. * t)))
        }))
        .children(self.passing_menu(scale, cx))
        .children(self.pins_menu(scale, cx))
        .children(self.business_bar_menu(scale, cx))
        .children(self.translate_menu(scale, cx))
        .children(self.link_menu(scale, cx))
        .children(self.attach_menu(scale, window, cx))
        .child(self.dropping_layer(Some(window), scale, cx))
        .children(self.offered_hint(cx))
    }
}
