//! Watching videos, listening to voice messages and handling files in the chat.

use crate::{
    kit::emoji,
    kit::icons::icon,
    telegram::model::{self, Card, CardKind, Clip, MediaKind, Message},
    media::player::{Player, Track},
    kit::theme::c,
    ui::{PLAY, RowContext, Rustgram, length_plate, play_circle},
    media::voice,
};
use gpui::{
    App, Bounds, Context, Div, FontWeight, Hsla, MouseButton, MouseMoveEvent, ObjectFit,
    PathBuilder, Pixels, Point, Stateful, canvas, div, fill, img, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

pub const CIRCLE: f32 = 240.; // maxVideoMessageSize
/// Height of a voice message or file inside the bubble.
pub const CARD: f32 = PLAY;
const CARD_TEXT: f32 = 1. + PLAY + 11.; // msgFileLayout: padding, thumbSize, thumbSkip

/// What is being played, shared with the rows of the chat.
pub type Playing = Rc<RefCell<Option<Player>>>;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Play,
    /// Show the file in Explorer. Files from strangers are never run from here.
    Reveal,
    /// Only download; GIFs start on their own.
    Load,
}

impl Rustgram {
    /// A click on a video, voice message or file: downloads it first if needed.
    pub fn press(
        &mut self,
        chat: i64,
        message: i64,
        file: i32,
        action: Action,
        cx: &mut Context<Self>,
    ) {
        if action == Action::Play
            && let Some(player) = self.playing.borrow().as_ref().filter(|p| p.plays(chat, message))
        {
            player.toggle();
            return;
        }
        if let Some(path) = self.files.get(&file).cloned() {
            if !path.exists() {
                self.notify_user("Файл не найден: возможно, его переместили или удалили".into(), cx);
            } else if action == Action::Play {
                self.start_playing(chat, message, file, cx);
            } else if action == Action::Reveal {
                cx.reveal_path(&path);
            }
        } else if self.progress.contains_key(&file) {
            self.cancel_download(file, cx);
        } else {
            self.download_listed(chat, message, file, action == Action::Play, cx);
        }
    }

    /// Plays the film or sound a message or its reply is about from a moment on.
    pub fn play_from(&mut self, (chat, id): (i64, i64), seconds: i32, cx: &mut Context<Self>) {
        let messages = self.chat(chat).map(|chat| &chat.messages);
        let get = |id| messages.into_iter().flatten().find(|m: &&Message| m.id == id);
        let file = |m: &Message| {
            let card = m.card.as_ref().filter(|card| {
                matches!(card.kind, CardKind::Song { .. } | CardKind::Voice { .. })
            });
            let film = m.media.as_ref().filter(|media| media.kind != MediaKind::Gif);
            let film = film.and_then(|media| media.clip).map(|clip| clip.file);
            Some((m.id, film.or(card.map(|card| card.file))?))
        };
        let found = get(id).and_then(|message| {
            let replied = || get(message.reply.as_ref()?.message_id).and_then(file);
            file(message).or_else(replied)
        });
        let Some((message, file)) = found else {
            self.notify_user("Запись для этой отметки не загружена".into(), cx);
            return;
        };
        if let Some(player) = self.playing.borrow().as_ref().filter(|p| p.plays(chat, message)) {
            player.go_to(seconds as f64);
            return;
        }
        self.start_at = Some((message, seconds as f64));
        self.press(chat, message, file, Action::Play, cx);
    }

    fn track(&self, chat: i64, message: i64) -> Track {
        if self.story.as_ref().is_some_and(|story| story.shows(chat, message)) {
            return Track { chat, message, film: true, ..Track::default() };
        }
        let shared = self.profile.iter().flat_map(|profile| &profile.shared);
        // What the viewer has found beyond the loaded part of the chat
        let viewed = self.viewer.iter().flat_map(|viewer| viewer.list.found.iter());
        let found = self.chat(chat).into_iter().flat_map(|chat| &chat.messages).chain(shared);
        let found = found.chain(viewed).find(|m| m.id == message);
        let song = |m: &Message| match m.card.as_ref().map(|card| &card.kind) {
            Some(CardKind::Song { name, .. }) => Some(name.clone()),
            _ => None,
        };
        found.map_or(Track { chat, message, ..Track::default() }, |m| Track {
            chat,
            message,
            title: song(m).unwrap_or_else(|| m.sender.clone()),
            date: m.date,
            song: song(m).is_some(),
            film: m.media.as_ref().is_some_and(|media| media.kind == MediaKind::Video),
        })
    }

    pub fn start_playing(&mut self, chat: i64, message: i64, file: i32, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(&file).cloned() else { return };
        self.stop_playing(cx);
        self.mark_opened(chat, message, cx);
        let player = Player::start(self.track(chat, message), path);
        if player.track.film {
            // Films have their own loudness and speed, set on their panel.
            player.volume(crate::media::viewer_film::volume());
            player.rate(crate::media::viewer_film::speed());
        } else {
            player.mute(self.muted);
        }
        if let Some((_, seconds)) = self.start_at.take().filter(|(wanted, _)| *wanted == message) {
            player.go_to(seconds);
        }
        if !player.track.film && !player.track.song {
            player.rate(self.rate);
        }
        *self.playing.borrow_mut() = Some(player);
        let number = self.play_number;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.play_number == number && this.follow_player(cx)
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Draws what the player has made since the last time. False when it is over.
    fn follow_player(&mut self, cx: &mut Context<Self>) -> bool {
        let (changed, old, state) = {
            let mut playing = self.playing.borrow_mut();
            let Some(player) = playing.as_mut() else { return false };
            let picture = |player: &Player| player.shown.as_ref().map(Arc::as_ptr);
            let (before, frame) = (player.state.clone(), picture(player));
            let old = player.poll();
            let state = player.state.clone();
            let moved = frame != picture(player)
                || before.paused != state.paused
                || before.ended != state.ended
                || before.duration != state.duration
                || (before.position * 30.) as i64 != (state.position * 30.) as i64;
            (moved, old, state)
        };
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
        if state.failed {
            self.notify_user("Windows не смог воспроизвести этот файл".into(), cx);
        }
        // A film that the viewer shows stays at its last picture, to be played again.
        let kept = state.ended && self.playing.borrow().as_ref().is_some_and(|player| {
            let track = &player.track;
            track.film && self.viewer.as_ref().is_some_and(|v| v.shows(track.chat, track.message))
        });
        if state.failed || (state.ended && !kept) {
            let track = self.playing.borrow().as_ref().map(|player| player.track.clone());
            self.stop_playing(cx);
            // Voice messages play one after another.
            if let Some(track) = track.filter(|track| state.ended && !track.film) {
                self.play_neighbour(&track, 1, cx);
            }
            return false;
        }
        if changed {
            cx.notify();
        }
        true
    }

    /// The voice or round message `step` places further in the same chat.
    fn neighbour(&self, track: &Track, step: isize) -> Option<(i64, i32)> {
        let sound = |m: &Message| {
            let song = m.card.as_ref().filter(|c| matches!(c.kind, CardKind::Song { .. }));
            if track.song {
                return song.map(|card| (m.id, card.file));
            }
            let circle = m.media.as_ref().filter(|media| media.kind == MediaKind::Circle);
            let circle = circle.and_then(|media| media.clip).map(|clip| clip.file);
            let voice = m.card.as_ref().filter(|c| matches!(c.kind, CardKind::Voice { .. }));
            Some((m.id, circle.or(voice.map(|card| card.file))?))
        };
        let loaded = &self.chat(track.chat)?.messages;
        // Music may also be played from the profile, where it goes the other way round.
        let listed = self.profile.as_ref().map(|profile| &profile.shared);
        let here = |m: &Message| m.id == track.message;
        let all: Vec<_> = match listed.filter(|_| !loaded.iter().any(here)) {
            Some(shared) => shared.iter().rev().filter_map(sound).collect(),
            None => loaded.iter().filter_map(sound).collect(),
        };
        let at = all.iter().position(|(id, _)| *id == track.message)?;
        all.get(at.checked_add_signed(step)?).copied()
    }

    /// Plays the neighbour of a track, if it has one; the commands of the
    /// keys for it are «Previous track» and «Next track».
    pub fn play_neighbour(&mut self, track: &Track, step: isize, cx: &mut Context<Self>) {
        if let Some((message, file)) = self.neighbour(track, step) {
            self.press(track.chat, message, file, Action::Play, cx);
        }
    }

    pub fn toggle_mute_player(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        if let Some(player) = self.playing.borrow().as_ref() {
            player.mute(self.muted);
        }
        cx.notify();
    }

    fn next_rate(&mut self, cx: &mut Context<Self>) {
        self.rate = if self.rate < 1.2 { 1.5 } else if self.rate < 1.8 { 2. } else { 1. };
        if let Some(player) = self.playing.borrow().as_ref() {
            player.rate(self.rate);
        }
        cx.notify();
    }

    /// Stops an ordinary video, but not what is only listened to.
    pub fn stop_film(&mut self, cx: &mut Context<Self>) {
        if self.playing.borrow().as_ref().is_some_and(|player| player.track.film) {
            self.stop_playing(cx);
        }
    }

    /// The strip above the chat while a voice or round message plays.
    pub fn player_bar(&self, width: f32, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let playing = self.playing.borrow();
        let player = playing.as_ref().filter(|player| !player.track.film)?;
        let track = player.track.clone();
        let button = |id: &'static str, name: &'static str, step: isize| {
            let there = step == 0 || self.neighbour(&track, step).is_some();
            let color = if there { c("mediaPlayerActiveFg") } else { c("menuIconFg").opacity(0.5) };
            let track = track.clone();
            div()
                .id(id)
                .flex_none()
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .when(there, |el| el.cursor_pointer())
                .child(icon(name, color, scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if step != 0 {
                        this.play_neighbour(&track, step, cx);
                    } else if let Some(player) = this.playing.borrow().as_ref() {
                        player.toggle();
                    }
                }))
        };
        let play = if player.state.paused { "player_player_play" } else { "player_player_pause" };
        let volume = if self.muted { "player_player_mini_off" } else { "player_player_mini_full" };
        let rate_fg = if self.rate > 1. { c("mediaPlayerActiveFg") } else { c("menuIconFg") };
        let rate = if self.rate == 1.5 { "1,5X" } else if self.rate > 1.5 { "2X" } else { "1X" };
        let (chat, message) = (track.chat, track.message);
        Some(
            div()
                .relative()
                .flex_none()
                .h(px(35.)) // mediaPlayerHeight
                .flex()
                .items_center()
                .pl(px(9.)) // mediaPlayerPlayLeft
                .bg(c("mediaPlayerBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(button("player-back", "player_player_backward", -1))
                .child(button("player-play", play, 0))
                .child(button("player-next", "player_player_forward", 1))
                .child(
                    div()
                        .id("player-name")
                        .flex_1()
                        .min_w_0()
                        .ml(px(8.))
                        .flex()
                        .gap(px(4.))
                        .cursor_pointer()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(&track.title)),
                        )
                        .when(!track.song, |el| {
                            el.child(div().flex_none().child(model::date_time(track.date)))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_message(chat, message, window, cx)
                        })),
                )
                .child(
                    div()
                        .id("player-volume")
                        .flex_none()
                        .p(px(3.))
                        .cursor_pointer()
                        .child(icon(volume, c("mediaPlayerActiveFg"), scale))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute_player(cx))),
                )
                .children((!track.song).then(|| {
                    div()
                        .id("player-rate")
                        .flex_none()
                        .w(px(34.))
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rate_fg)
                        .child(rate)
                        .on_click(cx.listener(|this, _, _, cx| this.next_rate(cx)))
                }))
                .child(
                    div()
                        .id("player-close")
                        .flex_none()
                        .p(px(6.))
                        .cursor_pointer()
                        .child(icon("player_panel_close", c("menuIconFg"), scale))
                        .on_click(cx.listener(|this, _, _, cx| this.stop_playing(cx))),
                )
                .child(
                    div().absolute().left_0().bottom(px(-3.)).w(px(width)).h(px(7.))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(2.))
                                .h(px(2.))
                                .w(px(width * player.progress()))
                                .bg(c("mediaPlayerActiveFg")),
                        )
                        .child(seek_area(0, &self.playing)),
                ),
        )
    }

    pub fn stop_playing(&mut self, cx: &mut Context<Self>) {
        self.play_number += 1;
        let player = self.playing.borrow_mut().take();
        if let Some(player) = player {
            if let Some(frame) = &player.shown {
                cx.drop_image(frame.clone(), None);
            }
            cx.notify();
        }
    }
}

/// Covers an element: pressing or dragging on it moves the player there.
pub fn seek_area(id: i64, playing: &Playing) -> Stateful<Div> {
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let seek = {
        let (bounds, playing) = (bounds.clone(), playing.clone());
        move |at: Point<Pixels>| {
            let bounds = bounds.get();
            if bounds.size.width > px(0.)
                && let Some(player) = playing.borrow().as_ref()
            {
                player.seek(((at.x - bounds.left()) / bounds.size.width) as f64);
            }
        }
    };
    let drag = seek.clone();
    div()
        .id(("seek", id as u64))
        .absolute()
        .inset_0()
        .cursor_pointer()
        .child(
            canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {}).absolute().size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            cx.stop_propagation();
            seek(event.position);
        })
        .on_mouse_move(move |event: &MouseMoveEvent, _, _| {
            if event.pressed_button == Some(MouseButton::Left) {
                drag(event.position);
            }
        })
}

fn presser(
    context: &RowContext,
    message: i64,
    file: i32,
    action: Action,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static {
    let (view, chat) = (context.view.clone(), context.chat);
    move |_, window, cx| {
        cx.stop_propagation();
        let _ = view.update(cx, |this, cx| {
            // A picture that was sent as a file is looked at, not looked for in its folder.
            if action != Action::Reveal || !this.view_file(chat, message, window, cx) {
                this.press(chat, message, file, action, cx);
            }
        });
    }
}

/// Shows a photo or video on the whole screen.
pub fn viewing(
    context: &RowContext,
    message: i64,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static {
    let (view, chat) = (context.view.clone(), context.chat);
    move |_, window, cx| {
        cx.stop_propagation();
        let _ = view.update(cx, |this, cx| this.view_message(chat, message, window, cx));
    }
}

/// Everything over the picture of a video, GIF or round message.
pub fn overlay(
    message: i64,
    kind: MediaKind,
    clip: Clip,
    context: &RowContext,
    (w, h): (f32, f32),
) -> Stateful<Div> {
    let scale = context.scale;
    let playing = context.playing.borrow();
    let player = playing.as_ref().filter(|player| player.plays(context.chat, message));
    let loaded = context.files.contains_key(&clip.file);
    let transfer = context.progress.get(&clip.file);
    let status = match (transfer, player) {
        (Some((done, total)), _) => Some(model::transferred(*done, *total)),
        (None, Some(player)) => {
            let now = model::duration(player.state.position as i32);
            Some(format!("{now} / {}", model::duration(clip.seconds)))
        }
        (None, None) if kind == MediaKind::Gif => (!loaded).then(|| "GIF".into()),
        (None, None) => Some(model::duration(clip.seconds)),
    };
    let button = match player {
        Some(player) if !player.state.paused => None,
        Some(_) => Some("history_file_play"),
        None if loaded && kind != MediaKind::Video => None,
        None if !loaded && transfer.is_some() => Some("history_file_cancel"),
        None if kind == MediaKind::Video => Some("history_file_play"),
        None => Some("history_file_download"),
    };
    let (circle, film) = (kind == MediaKind::Circle, kind == MediaKind::Video);
    let action = if kind == MediaKind::Gif { Action::Load } else { Action::Play };
    div()
        .id(("video", message as u64))
        .absolute()
        .inset_0()
        .children(button.map(|name| {
            play_circle(name, scale)
                .left(px((w - PLAY) / 2.))
                .top(px((h - PLAY) / 2.))
                .id("play")
                // RadialAnimation: msgFileRadialLine inside the circle
                .children(transfer.map(|(done, total)| {
                    let share = *done as f32 / (*total).max(1) as f32;
                    crate::kit::radial::radial("radial", share, c("historyFileThumbRadialFg")).absolute().inset(px(3.))
                }))
                .when(film, |el| el.on_click(presser(context, message, clip.file, action)))
        }))
        .children(status.map(|text| {
            length_plate(text).when(circle, |el| el.left_0().top(px(h - 22.)))
        }))
        .when(circle && player.is_none() && loaded, |el| {
            // historyVideoMessageMuteSize 25
            el.child(
                div()
                    .absolute()
                    .left(px((w - 25.) / 2.))
                    .top(px(8.))
                    .size(px(25.))
                    .rounded(px(12.5))
                    .bg(c("msgDateImgBg"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("volume_mute", c("historyFileThumbIconFg"), scale)),
            )
        })
        .when_some(player.filter(|_| circle), |el, player| el.child(ring(player.progress())))
        .when_some(player.filter(|_| !circle), |el, player| {
            // The picture itself opens the viewer, so pausing has its own button.
            let width = w - 50.;
            el.child(
                div()
                    .id("pause")
                    .absolute()
                    .left(px(8.))
                    .bottom(px(25.))
                    .cursor_pointer()
                    .child(icon(
                        if player.state.paused { "player_player_play" } else { "player_player_pause" },
                        c("historyFileThumbIconFg"),
                        scale,
                    ))
                    .on_click(presser(context, message, clip.file, action)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(40.))
                    .bottom(px(30.)) // above the time
                    .w(px(width))
                    .h(px(14.))
                    .child(bar(width, c("historyFileThumbIconFg").opacity(0.4)))
                    .child(bar(width * player.progress(), c("historyFileThumbIconFg")))
                    .child(seek_area(message, &context.playing)),
            )
        })
        // A GIF that plays here already is shown on the whole screen, as a film is.
        .when(film || (kind == MediaKind::Gif && loaded), |el| {
            el.cursor_pointer().on_click(viewing(context, message))
        })
        .when(!film && !(kind == MediaKind::Gif && loaded), |el| {
            el.cursor_pointer().on_click(presser(context, message, clip.file, action))
        })
}

fn bar(width: f32, color: Hsla) -> Div {
    div().absolute().left_0().top(px(5.)).h(px(4.)).w(px(width)).rounded(px(2.)).bg(color)
}

/// A part of a circle from the top on, drawn `inset` inside the edge of its
/// element; `turn` moves its beginning round.
fn arc(turn: f32, part: f32, line: f32, inset: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width / 2. - px(line / 2. + inset);
            let mut path = PathBuilder::stroke(px(line));
            let steps = (part * 90.).ceil().max(1.) as usize;
            for step in 0..=steps {
                let angle = (turn + part * step as f32 / steps as f32) * std::f32::consts::TAU;
                let at = point(center.x + radius * angle.sin(), center.y - radius * angle.cos());
                if step == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            if part > 0.
                && let Ok(path) = path.build()
            {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .size_full()
}

/// The played part of a round message, drawn along its edge.
pub fn ring(progress: f32) -> impl IntoElement {
    // historyVideoMessageProgressOpacity
    arc(0., progress, 3., 3., c("historyFileThumbIconFg").opacity(0.72))
}

/// How much of a file has come, as a line that goes round inside its button
/// once in radialPeriod. The one who draws it asks for the next picture.
pub fn radial(part: f32) -> impl IntoElement {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let turn = (now.as_millis() % 3000) as f32 / 3000.;
    // radialLine, inside a margin of its own width
    arc(turn, part.clamp(0.05, 1.), 3., 1.5, c("radialFg"))
}

/// The time that is left to a picture that disappears, as a part of a
/// circle that ends at the top (PaintTtlCountdown).
pub fn countdown(part: f32) -> impl IntoElement {
    // ttlMediaBadgeLine, twice its width inside the edge
    arc(1. - part, part, 2., 3., c("radialFg"))
}

/// The width a voice message or file wants inside the bubble.
pub fn card_width(card: &Card, max: f32) -> f32 {
    let min = 268f32 - 22.; // msgFileMinWidth
    let more = match &card.kind {
        // Longer recordings are wider.
        CardKind::Voice { seconds, .. } => (*seconds as f32 / 60.).min(1.) * 100.,
        CardKind::Document { name } | CardKind::Song { name, .. } => {
            (CARD_TEXT + name.chars().count() as f32 * 7.5 - min).clamp(0., 160.)
        }
        CardKind::Call { .. } => return crate::calls::call::NOTE.min(max),
        CardKind::Place { .. } | CardKind::Contact { .. } => {
            return crate::messages::places::width(&card.kind).unwrap_or(min).min(max);
        }
    };
    (min + more).min(max)
}

/// A voice message or file inside the bubble.
pub fn card_row(
    message: &Message,
    card: &Card,
    out: bool,
    width: f32,
    context: &RowContext,
) -> Stateful<Div> {
    let scale = context.scale;
    let playing = context.playing.borrow();
    let player = playing.as_ref().filter(|player| player.plays(context.chat, message.id));
    let loaded = context.files.contains_key(&card.file);
    let transfer = context.progress.get(&card.file);
    let pick = |incoming: &'static str, outgoing: &'static str| c(if out { outgoing } else { incoming });
    if let Some(row) = crate::calls::call::note_row(message, &card.kind, out, context) {
        return row.w(px(width));
    }
    if let Some(row) = crate::messages::places::row(message, &card.kind, out, context) {
        return row.w(px(width));
    }
    let sounds = !matches!(card.kind, CardKind::Document { .. });
    let cover = match &card.kind {
        CardKind::Song { cover: Some(cover), .. } => context.files.get(cover).cloned(),
        _ => None,
    };
    let name = match player {
        _ if !loaded && transfer.is_some() => "history_file_cancel",
        Some(player) if !player.state.paused => "history_file_pause",
        _ if sounds => "history_file_play",
        _ if loaded => "history_file_document",
        _ => "history_file_download",
    };
    let status = match (&card.kind, transfer, player) {
        (_, Some((done, total)), _) => model::transferred(*done, *total),
        (CardKind::Voice { seconds, .. } | CardKind::Song { seconds, .. }, _, Some(player)) => {
            let now = model::duration(player.state.position as i32);
            let whole = if *seconds > 0 { *seconds } else { player.state.duration as i32 };
            format!("{now} / {}", model::duration(whole))
        }
        (CardKind::Song { seconds: 0, .. }, ..) => model::file_size(card.size),
        (CardKind::Song { seconds, .. }, ..) => {
            format!("{}, {}", model::duration(*seconds), model::file_size(card.size))
        }
        (CardKind::Voice { seconds, .. }, _, None) => model::duration(*seconds),
        _ => model::file_size(card.size),
    };
    let action = if sounds { Action::Play } else { Action::Reveal };
    let room = width - CARD_TEXT;
    let line = || div().absolute().left(px(CARD_TEXT)).w(px(room));
    let row = div()
        .id(("card", message.id as u64))
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(CARD))
        .cursor_pointer()
        .on_click(presser(context, message.id, card.file, action))
        .child(
            div()
                .absolute()
                .left(px(1.)) // msgFileLayout.padding minus the bubble's own
                .size(px(PLAY))
                .rounded(px(PLAY / 2.))
                .bg(pick("msgFileInBg", "msgFileOutBg"))
                .flex()
                .items_center()
                .justify_center()
                .when_some(cover, |el, path| {
                    let round = px(PLAY / 2.);
                    let picture = img(path).size_full().rounded(round).object_fit(ObjectFit::Cover);
                    // Darker, so that the button can be seen on any picture
                    let shade = div().absolute().inset_0().rounded(round).bg(c("msgDateImgBg"));
                    el.child(div().absolute().inset_0().child(picture)).child(shade)
                })
                .child(div().relative().child(icon(
                    name,
                    pick("historyFileInIconFg", "historyFileOutIconFg"),
                    scale,
                ))),
        )
        .child(
            line()
                .top(px(26.)) // statusTop
                .flex()
                .items_center()
                .gap(px(5.)) // mediaUnreadSkip
                .text_color(pick("mediaInFg", "mediaOutFg"))
                .child(status)
                .when(matches!(card.kind, CardKind::Voice { heard: false, .. }), |el| {
                    // mediaUnreadSize
                    el.child(
                        div().size(px(7.)).rounded(px(3.5)).bg(pick("msgFileInBg", "msgFileOutBg")),
                    )
                }),
        );
    match &card.kind {
        CardKind::Document { name } | CardKind::Song { name, .. } => row.child(
            line().top(px(4.)).truncate().font_weight(FontWeight::SEMIBOLD).child(name.clone()),
        ),
        CardKind::Call { .. } | CardKind::Place { .. } | CardKind::Contact { .. } => row,
        CardKind::Voice { shape, .. } => {
            let colors = (
                pick("msgWaveformInActive", "msgWaveformOutActive"),
                pick("msgWaveformInInactive", "msgWaveformOutInactive"),
            );
            let progress = player.map_or(0., Player::progress);
            row.child(
                line()
                    .top_0()
                    .h(px(22.))
                    .child(waveform(shape.clone(), room + 1., progress, colors))
                    .when(player.is_some(), |el| el.child(seek_area(message.id, &context.playing))),
            )
        }
    }
}

/// PaintWaveform of history_view_document.cpp: the bar that the playing has
/// reached is in both colours.
fn waveform(
    shape: Vec<u8>,
    width: f32,
    progress: f32,
    (active, inactive): (Hsla, Hsla),
) -> impl IntoElement {
    // msgWaveformBar 2, msgWaveformSkip 1, msgWaveformMin 3, msgWaveformMax 17
    let bars = voice::bars(&shape, width);
    let played = (width * progress).round();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (i, bar) in bars.iter().enumerate() {
                let left = i as f32 * 3.;
                let mut part = |from: f32, to: f32, color: Hsla| {
                    if to > from {
                        let at = bounds.origin + point(px(from), px(1. + (17. - bar) / 2.));
                        window.paint_quad(fill(Bounds::new(at, size(px(to - from), px(3. + bar))), color));
                    }
                };
                let edge = played.clamp(left, left + 2.);
                part(left, edge, active);
                part(edge, left + 2., inactive);
            }
        },
    )
    .absolute()
    .size_full()
}
