//! Watching videos, listening to voice messages and handling files in the chat.

use crate::{
    kit::anim::{self, Run},
    kit::icons::icon,
    kit::lang::t,
    kit::radial,
    telegram::model::{self, Card, CardKind, ChatKind, Clip, Media, MediaKind, Message},
    media::autoplay,
    media::blobs::{self, blobs},
    media::download_bar,
    media::options,
    media::player::{Player, Source, Track},
    media::player_bar::{self, Repeat},
    media::round_float,
    media::save,
    media::speech,
    media::stream::Remote,
    kit::theme::c,
    ui::{PLAY, Progress, RowContext, Rustgram, length_plate, play_circle},
    media::voice,
};
use gpui::{
    App, Bounds, Context, Div, EntityId, FontWeight, HitboxBehavior, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, PathBuilder, Pixels, Point, Stateful, Window, canvas, div, fill, img, point, prelude::*,
    px, size,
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
const THUMB: f32 = 72.;
pub const THUMB_TEXT: f32 = -5. + THUMB + 14.; // msgFileThumbLayout
/// What a click on the words below a file with a picture does: to load it, to
/// stop that, to choose a program for it, and to show where it is if it is not
/// for other programs
pub const LINKS: [&str; 4] =
    ["lng_media_download", "lng_media_cancel", "lng_media_open_with", "lng_context_show_in_folder"];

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
    /// A click on a file. A picture that was sent as a file is looked at, not
    /// looked for in its folder.
    pub fn file_press(&mut self, chat: i64, message: i64, file: i32, window: &mut Window, cx: &mut Context<Self>) {
        if !self.view_file(chat, message, window, cx) && !self.theme_file_view(chat, message, window, cx) {
            self.press(chat, message, file, Action::Reveal, cx);
        }
    }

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
            self.held_by_call = None;
            return;
        }
        if let Some(path) = self.files.get(&file).cloned() {
            if !path.exists() {
                self.notify_user(t("own_the_file_was_not").into(), cx);
            } else if action == Action::Play {
                self.start_playing(chat, message, file, cx);
            } else if action == Action::Reveal {
                // What is not found is in the list of what the user has downloaded.
                let may = self.found_message(chat, message).is_none_or(|found| self.may_reveal(chat, found, &path));
                if may { crate::app::files::reveal(&path, cx) } else { self.tell_kept(cx) }
            }
        } else if self.coming(chat, message, file, cx).is_some() {
            self.cancel_download(file, cx);
        } else if action == Action::Play && self.streams(chat, message) {
            self.start_playing(chat, message, file, cx);
        } else if action == Action::Play {
            // What is only played goes into no list and to no folder.
            self.download_and(file, Some((chat, message)), cx);
        } else if action == Action::Load && self.is_file_kept(chat, message) {
            // allowsMediaDownloadControls: a film of a protected chat is only
            // looked at, so it goes to no folder. A file that is clicked does,
            // as in Telegram Desktop.
            self.download(file, cx);
        } else {
            self.download_listed((chat, message), file, None, cx);
        }
    }

    /// The words below a file with a picture. DocumentOpenWithClickHandler:
    /// one that is there has a menu of the programs for it.
    fn file_link(&mut self, (chat, message): (i64, i64), file: i32, at: Point<Pixels>, cx: &mut Context<Self>) {
        match self.files.get(&file).filter(|path| path.exists() && !self.is_file_kept(chat, message)).cloned() {
            Some(path) => self.programs_ask(path, at, cx),
            None => self.press(chat, message, file, Action::Reveal, cx),
        }
    }

    /// The messages of a chat whose files may not be saved
    pub fn media_kept(&self, chat: i64) -> std::collections::HashSet<i64> {
        let Some(chat) = self.chat(chat) else { return Default::default() };
        let kept = |message: &&Message| crate::messages::batch::file_kept(chat.protected, message);
        chat.messages.iter().filter(kept).map(|message| message.id).collect()
    }

    /// `transfer` for the messages of this account
    pub(super) fn coming(&self, chat: i64, message: i64, file: i32, cx: &Context<Self>) -> Option<(i64, i64)> {
        transfer(cx.entity_id(), &self.progress, &self.playing, (chat, message), file)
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
            self.notify_user(t("own_the_recording_for_this").into(), cx);
            return;
        };
        if let Some(player) = self.playing.borrow().as_ref().filter(|p| p.plays(chat, message)) {
            player.go_to(seconds as f64);
            return;
        }
        self.start_at = Some((message, seconds as f64));
        self.press(chat, message, file, Action::Play, cx);
    }

    /// A message of a chat, of its shared media or of what the viewer shows
    pub fn found_message(&self, chat: i64, message: i64) -> Option<&Message> {
        // Channels number their messages alike: only what is of this chat.
        let shared = self.profile.iter().filter(|profile| profile.peer == chat).flat_map(|profile| &profile.shared);
        // What the viewer has found beyond the loaded part of the chat
        let viewed = self.viewer.iter().filter(|viewer| viewer.shows(chat, message)).flat_map(|viewer| viewer.list.found.iter());
        let found = self.message(chat, message).or_else(|| shared.chain(viewed).find(|m| m.id == message));
        // And what an inline bot has found for the open chat
        found.or_else(|| self.answer_message(message).filter(|_| self.selected == Some(chat)))
    }

    fn track(&self, chat: i64, message: i64) -> Track {
        if self.story.as_ref().is_some_and(|story| story.shows(chat, message)) {
            return Track { chat, message, film: true, ..Track::default() };
        }
        let found = self.found_message(chat, message).cloned();
        // And what the player has found for its list
        let found = found.or_else(|| player_bar::found_track((self.client(), chat), message));
        let song = |m: &Message| match m.card.as_ref().map(|card| &card.kind) {
            Some(CardKind::Song { name, .. }) => Some(name.clone()),
            _ => None,
        };
        let seconds = |m: &Message| match m.card.as_ref().map(|card| &card.kind) {
            Some(CardKind::Song { seconds, .. } | CardKind::Voice { seconds, .. }) => *seconds,
            _ => m.media.as_ref().and_then(|media| media.clip).map_or(0, |clip| clip.seconds),
        };
        // FormatVoiceName: one's own voice messages are «You», but not the posts of a channel
        let post = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Channel);
        let sender = |m: &Message| if m.out && !post { t("lng_from_you").into() } else { m.sender.clone() };
        found.map_or(Track { chat, message, ..Track::default() }, |m| Track {
            chat,
            message,
            title: song(&m).unwrap_or_else(|| sender(&m)),
            date: m.date,
            song: song(&m).is_some(),
            film: m.media.as_ref().is_some_and(|media| media.kind == MediaKind::Video),
            seconds: seconds(&m),
            file: 0,
        })
    }

    /// Whether a film may play while it is still coming. The files of secret
    /// chats are locked until all of them is here.
    pub fn streams(&self, chat: i64, message: i64) -> bool {
        self.streams_in(chat) && self.track(chat, message).film
    }

    pub fn streams_in(&self, chat: i64) -> bool {
        self.chat(chat).is_none_or(|chat| chat.secret.is_none())
    }

    /// The parts of a film as they come.
    pub fn remote(&self, file: i32, seconds: i32) -> Remote {
        match self.client() {
            Some(client) => Remote::telegram(client, file, seconds),
            None => Remote::demo(),
        }
    }

    /// Plays a file, or a film that is still coming.
    pub fn start_playing(&mut self, chat: i64, message: i64, file: i32, cx: &mut Context<Self>) {
        let track = Track { file, ..self.track(chat, message) };
        let source = match self.files.get(&file).cloned() {
            Some(path) => Source::File(path),
            None if self.streams(chat, message) => Source::Remote(self.remote(file, track.seconds)),
            None => return,
        };
        self.stop_playing(cx);
        self.once_begins(chat, message);
        self.room_quiet_others(cx);
        // What is around it, for the list and for the track that comes next
        self.player_load(&track, cx);
        let player = Player::start(track, source);
        if player.track.film {
            // Films have their own loudness and speed, set on their panel.
            player.volume(crate::media::viewer_film::volume());
            player.rate(crate::media::viewer_film::speed());
        } else {
            player.volume(player_bar::volume());
            player.mute(self.muted);
            if let Some(speed) = player_bar::speed_of(&player.track) {
                player.rate(speed);
            }
        }
        // A film that played by itself goes on from where it is.
        let silent = autoplay::state(cx.entity_id(), chat, message).map(|state| state.position).filter(|_| player.track.film);
        let asked = self.start_at.take().filter(|(wanted, _)| *wanted == message).map(|(_, seconds)| seconds);
        if let Some(seconds) = asked.or(silent) {
            player.go_to(seconds);
        }
        *self.playing.borrow_mut() = Some(player);
        self.system_media(true, cx);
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
        let (changed, over, old, state, turned, begun) = {
            let mut playing = self.playing.borrow_mut();
            let Some(player) = playing.as_mut() else { return false };
            let picture = |player: &Player| player.shown.as_ref().map(Arc::as_ptr);
            let (before, frame) = (player.state.clone(), picture(player));
            let old = player.poll();
            // What has come to its end stands, for the buttons too.
            player.state.paused |= player.state.ended && !player.track.film;
            let state = player.state.clone();
            let moved = player.let_go()
                || frame != picture(player)
                || before.paused != state.paused
                || before.ended != state.ended
                || before.duration != state.duration
                || before.waits != state.waits
                || before.received != state.received
                || (before.position * 30.) as i64 != (state.position * 30.) as i64;
            let turned = before.paused != state.paused || before.ended != state.ended;
            let begun = player.begins().then_some((player.track.chat, player.track.message));
            (moved, state.ended && !before.ended, old, state, turned, begun)
        };
        // Not before: what could not be played is not opened either.
        if let Some((chat, message)) = begun {
            self.has_opened(chat, message, cx);
        }
        self.system_media(turned, cx);
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
        // What cannot play while it comes may do so once all of it is here.
        let remote = self.playing.borrow().as_ref().filter(|_| state.failed && state.received.is_some()).map(|p| p.track.clone());
        if let Some(Track { chat, message, file, .. }) = remote {
            self.stop_playing(cx);
            self.download_and(file, Some((chat, message)), cx);
            return false;
        }
        if state.failed {
            self.notify_user(t("own_windows_could_not_play").into(), cx);
        }
        // A film that the viewer shows stays at its last picture, to be played again.
        let kept = state.ended && self.playing.borrow().as_ref().is_some_and(|player| {
            let track = &player.track;
            let viewed = self.viewer.as_ref().is_some_and(|v| v.shows(track.chat, track.message));
            track.film && (viewed || self.pip_plays())
        });
        if state.failed || (state.ended && !kept) {
            let track = self.playing.borrow().as_ref().map(|player| player.track.clone());
            if let Some(song) = track.as_ref().filter(|track| track.song && !state.failed) {
                // RepeatMode::One: the same song once more
                let again = over && player_bar::repeat() == Repeat::One;
                if let Some(player) = self.playing.borrow().as_ref().filter(|_| again) {
                    player.again();
                }
                // The strip stays with the last song, to be played again: only
                // voice messages close it (tracksFinished in mainwidget.cpp).
                if again || !over || self.player_step(song, 1, false).is_none() {
                    if changed {
                        cx.notify();
                    }
                    return true;
                }
            }
            self.stop_playing(cx);
            // Voice messages play one after another, and so does music.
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

    /// Plays the neighbour of a track, if it has one; the commands of the
    /// keys for it are «Previous track» and «Next track».
    pub fn play_neighbour(&mut self, track: &Track, step: isize, cx: &mut Context<Self>) {
        if let Some((message, file)) = self.player_step(track, step, true) {
            if message == track.message {
                // The only song of the list comes round again.
                self.stop_playing(cx);
            }
            self.press(track.chat, message, file, Action::Play, cx);
        }
    }

    pub fn toggle_mute_player(&mut self, cx: &mut Context<Self>) {
        // Pulled down to nothing it is as good as muted, and comes back too.
        self.muted = !self.muted && player_bar::volume() > 0.;
        if !self.muted && player_bar::volume_back() {
            self.media_settings_save(cx);
        }
        if let Some(player) = self.playing.borrow().as_ref() {
            if !player.track.film {
                player.volume(player_bar::volume());
            }
            player.mute(self.muted);
        }
        cx.notify();
    }

    /// Stops an ordinary video, but not what is only listened to.
    pub fn stop_film(&mut self, cx: &mut Context<Self>) {
        // The one in the small window goes on, whatever the others show.
        if self.playing.borrow().as_ref().is_some_and(|player| player.track.film) && !self.pip_plays() {
            self.stop_playing(cx);
        }
    }

    pub fn stop_playing(&mut self, cx: &mut Context<Self>) {
        self.play_number += 1;
        self.once_ends(cx);
        self.pip_close(cx);
        let player = self.playing.borrow_mut().take();
        if let Some(player) = player {
            if let Some(frame) = &player.shown {
                cx.drop_image(frame.clone(), None);
            }
            // The next track may begin at once.
            let view = cx.entity().downgrade();
            cx.defer(move |cx| drop(view.update(cx, |this, cx| this.system_media(true, cx))));
            cx.notify();
        }
    }
}

/// Covers an element: pressing on it or dragging along it shows where the
/// player would be, and letting go moves it there (startSeeking and
/// finishSeeking). With `hover` the player is also told where the pointer rests.
pub fn seek_area(id: i64, playing: &Playing, hover: bool) -> Stateful<Div> {
    let playing = playing.clone();
    let area = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            // Whether the mouse went down here and is still held
            let held: Rc<Cell<bool>> = window.with_global_id(("seek-held", id as u64).into(), |id, window| {
                window.with_element_state(id, |state: Option<Rc<Cell<bool>>>, _| {
                    let state = state.unwrap_or_default();
                    (state.clone(), state)
                })
            });
            let part = move |at: Point<Pixels>| ((at.x - bounds.left()) / bounds.size.width.max(px(1.))).clamp(0., 1.);
            window.on_mouse_event({
                let (playing, held, hitbox) = (playing.clone(), held.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        cx.stop_propagation();
                        if let Some(player) = playing.borrow_mut().as_mut() {
                            held.set(true);
                            player.drag(part(event.position), &held);
                        }
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let (playing, held, hitbox) = (playing.clone(), held.clone(), hitbox.clone());
                move |event: &MouseMoveEvent, phase, window, _| {
                    if !phase.capture() {
                        return;
                    }
                    let mut playing = playing.borrow_mut();
                    let Some(player) = playing.as_mut() else { return };
                    if held.get() {
                        // The button may have been released outside the window.
                        if event.pressed_button == Some(MouseButton::Left) {
                            player.drag(part(event.position), &held);
                        } else if let Some(to) = player.seeking.take() {
                            held.set(false);
                            player.seek(to as f64);
                        }
                        window.refresh();
                    } else if hover {
                        let over = hitbox.is_hovered(window).then(|| part(event.position));
                        if std::mem::replace(&mut player.hover, over) != over {
                            window.refresh();
                        }
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                if phase.capture() && event.button == MouseButton::Left && held.replace(false) {
                    if let Some(player) = playing.borrow_mut().as_mut() {
                        player.seeking = None;
                        player.seek(part(event.position) as f64);
                        // The pointer rests where it let go.
                        player.hover = (hover && hitbox.is_hovered(window)).then(|| part(event.position));
                    }
                    window.refresh();
                }
            });
        },
    );
    div().id(("seek", id as u64)).absolute().inset_0().cursor_pointer().child(area.absolute().size_full())
}

pub(super) fn presser(
    context: &RowContext,
    message: i64,
    file: i32,
    action: Action,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static {
    let (view, chat) = (context.view.clone(), context.chat);
    move |_, window, cx| {
        cx.stop_propagation();
        let _ = view.update(cx, |this, cx| match action {
            Action::Reveal => this.file_press(chat, message, file, window, cx),
            _ => this.press(chat, message, file, action, cx),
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
        let _ = view.update(cx, |this, cx| {
            // The small picture of a file does what the rest of its row does.
            match this.message(chat, message).filter(|message| message.media.is_none()).and_then(|message| message.card.as_ref()) {
                Some(card) => this.file_press(chat, message, card.file, window, cx),
                None => this.view_message(chat, message, window, cx),
            }
        });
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
    let (scale, account) = (context.scale, context.view.entity_id());
    let transfer = transfer(account, &context.progress, &context.playing, (context.chat, message), clip.file);
    let playing = context.playing.borrow();
    let player = playing.as_ref().filter(|player| player.plays(context.chat, message));
    let loaded = context.files.contains_key(&clip.file);
    let (circle, film) = (kind == MediaKind::Circle, kind == MediaKind::Video);
    // It plays by itself, without sound.
    let silent = autoplay::state(account, context.chat, message).filter(|_| film && player.is_none());
    // GIFs and round messages move where they are, unless that is turned off.
    let still = !film && !context.moves(message, kind, clip.file);
    // One that vanishes is looked at only in the viewer.
    let secret = kind == MediaKind::Gif && autoplay::vanishes(account, clip.file);
    let status = match (&transfer, player, &silent) {
        (Some((done, total)), ..) if !film => Some(model::transferred(*done, *total)),
        (_, Some(player), _) => {
            let now = model::duration(player.state.position as i32);
            Some(format!("{now} / {}", model::duration(clip.seconds)))
        }
        // What is left of it (updateStatusText)
        (_, None, Some(state)) => Some(model::duration((state.duration - state.position) as i32 + 1)),
        _ if kind == MediaKind::Gif => (!loaded || still).then(|| "GIF".into()),
        _ => Some(model::duration(clip.seconds)),
    };
    let button = match player {
        Some(player) if !player.state.paused => None,
        Some(_) => Some("history_file_play"),
        // The cross goes with the arc, as in Gif::draw.
        None if !film && transfer.is_some() => Some("history_file_cancel"),
        None if silent.is_some() || (loaded && !film && !still) => None,
        None if film || loaded || secret => Some("history_file_play"),
        None => Some("history_file_download"),
    };
    // A part of a film that is not here yet (waitingShown)
    let waits = player.map(|player| &player.state).or(silent.as_ref()).is_some_and(|state| state.waits);
    let view = context.view.clone();
    let action = if kind == MediaKind::Gif { Action::Load } else { Action::Play };
    // A GIF that does not play by itself begins and stops with a click.
    let clicked = kind == MediaKind::Gif && !secret && !context.alone(kind, clip.file);
    div()
        .id(("video", message as u64))
        .absolute()
        .inset_0()
        .children(button.map(|name| {
            let way = transfer.filter(|_| !film);
            let disc = play_circle(name, scale)
                .left(px((w - PLAY) / 2.))
                .top(px((h - PLAY) / 2.))
                .id("play")
                // RadialAnimation: msgFileRadialLine inside the circle
                .children(way.map(|(done, total)| {
                    let share = done as f32 / total.max(1) as f32;
                    // The middle of the line is msgFileRadialLine inside the circle.
                    radial::radial("radial", share, c("historyFileThumbRadialFg")).absolute().inset(px(1.5))
                }))
                .when(film, |el| el.on_click(presser(context, message, clip.file, action)));
            match way {
                // The circle is as solid as its arc when all is there.
                Some((done, total)) => {
                    let seen = f32::from(done < total);
                    anim::follow("way", [seen], anim::RADIAL_DURATION, disc, |el, [seen]| el.opacity(seen)).into_any_element()
                }
                None => disc.into_any_element(),
            }
        }))
        .when(film, |el| {
            // Whether it plays by itself is found out after it has been drawn.
            el.child(canvas(move |_, _, cx| autoplay::wake(&view, cx), |_, _, _, _| {}).absolute().size_0())
        })
        .when(waits, |el| {
            let ring = anim::infinite_radial("waits", PLAY - 6., 3., c("historyFileThumbRadialFg"));
            let disc = div().absolute().left(px((w - PLAY) / 2.)).top(px((h - PLAY) / 2.)).size(px(PLAY));
            el.child(disc.p(px(3.)).rounded(px(PLAY / 2.)).bg(c("msgDateImgBg")).child(ring))
        })
        .children(status.map(|text| match film {
            true => {
                let size = autoplay::size_of(clip.file, context);
                // Gif::downloadInCorner: a protected film is only looked at.
                let saves = !loaded && w >= CORNER && !context.kept.contains(&message);
                let press = saves.then(|| presser(context, message, clip.file, Action::Load));
                film_plate(text, (transfer, size), press, silent.is_some(), scale)
            }
            false => length_plate(text).when(circle, |el| el.left_0().top(px(h - 22.))),
        }))
        .when(circle && player.is_none() && loaded && !still, |el| {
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
        .when(circle && player.is_some(), |el| el.child(round_seek((context.chat, message), &context.playing)))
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
                    .child(seek_area(message, &context.playing, false)),
            )
        })
        // A GIF that plays here already is shown on the whole screen, as a film is.
        .map(|el| {
            let el = el.cursor_pointer();
            match kind {
                _ if clicked => {
                    let (press, key) = (presser(context, message, clip.file, action), (context.chat, message));
                    el.on_click(move |event, window, cx| {
                        autoplay::begin(account, key);
                        match loaded {
                            true => window.refresh(),
                            false => press(event, window, cx),
                        }
                    })
                }
                MediaKind::Gif if !loaded && !secret => el.on_click(presser(context, message, clip.file, action)),
                MediaKind::Video | MediaKind::Gif => el.on_click(viewing(context, message)),
                _ => el.on_click(presser(context, message, clip.file, action)),
            }
        })
}

/// A film narrower than this has no room for the button in its corner.
const CORNER: f32 = 160.;

/// A file of a message that is on its way: how much of it is here, and how
/// much there is. What only a player asks for is not counted.
pub(super) fn transfer(
    account: EntityId,
    progress: &Progress,
    playing: &Playing,
    (chat, message): (i64, i64),
    file: i32,
) -> Option<(i64, i64)> {
    let playing = playing.borrow();
    let heard = playing.as_ref().is_some_and(|player| player.plays(chat, message) && player.link.is_some());
    let played = heard || autoplay::streams(account, chat, message);
    progress.get(&file).filter(|_| !played || download_bar::asked(account, file)).copied()
}

/// PaintVideoCornerStatus: how long a film is, or what is left of it, with
/// the button that downloads it (`press`) and what there is to download, or
/// the sign that it plays without sound.
fn film_plate(
    text: String,
    (transfer, size): (Option<(i64, i64)>, i64),
    press: Option<impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static>,
    silent: bool,
    scale: f32,
) -> Div {
    let Some(press) = press else {
        // historyVideoMuteSize
        return length_plate(text).when(silent, |el| {
            let place = div().absolute().right(px(2.)).top_0().bottom_0().w(px(22.)).flex().items_center();
            el.pr(px(8. + 22.)).child(place.child(icon("volume_mute", c("historyFileThumbIconFg"), scale)))
        });
    };
    let below = match transfer {
        Some((done, total)) => model::transferred(done, total),
        None if size > 0 => model::file_size(size),
        None => t("lng_media_download").into(),
    };
    let name = if transfer.is_some() { "player_playlist_cancel" } else { "player_playlist_download" };
    let line = |top: f32, text: String| div().absolute().left(px(8. + 48.)).top(px(top)).child(text);
    // The longer line makes the plate as wide as it is, the other lies over it.
    let widest = if below.chars().count() > text.chars().count() { &below } else { &text };
    let room = div().pl(px(48.)).opacity(0.).child(widest.clone());
    length_plate(String::new())
        .h(px(44. + 4.)) // historyVideoDownloadSize
        .child(room)
        .child(line(4., text))
        .child(line(26., below))
        .child(
            div()
                .id("save")
                .absolute()
                .left(px(2.))
                .top(px(2.))
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(name, c("historyFileThumbIconFg"), scale))
                .children(transfer.map(|(done, total)| {
                    let share = done as f32 / total.max(1) as f32;
                    radial::radial("radial", share, c("historyFileThumbRadialFg")).absolute().inset(px(1.5))
                }))
                .on_click(press),
        )
}

fn bar(width: f32, color: Hsla) -> Div {
    div().absolute().left_0().top(px(5.)).h(px(4.)).w(px(width)).rounded(px(2.)).bg(color)
}

/// A part of a circle from the top on, drawn `inset` inside the edge of its
/// element; `turn` moves its beginning round.
fn arc(turn: f32, part: f32, line: f32, inset: f32, color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint_arc(window, bounds, turn, part, line, inset, color))
        .absolute()
        .size_full()
}

pub fn paint_arc(window: &mut Window, bounds: Bounds<Pixels>, turn: f32, part: f32, line: f32, inset: f32, color: Hsla) {
    let center = bounds.center();
    let radius = bounds.size.width / 2. - px(line / 2. + inset);
    let mut path = PathBuilder::stroke(px(line));
    let steps = (part * 90.).ceil().max(1.) as usize;
    for step in 0..=steps {
        let angle = (turn + part * step as f32 / steps as f32) * std::f32::consts::TAU;
        let at = point(center.x + radius * angle.sin(), center.y - radius * angle.cos());
        if step == 0 { path.move_to(at) } else { path.line_to(at) }
    }
    if part >= 1. {
        // Otherwise a hair is seen where it ends.
        path.close();
    }
    if part > 0.
        && let Ok(path) = path.build()
    {
        window.paint_path(path, color);
    }
}

/// How the line along the edge of a round message that plays looks
struct RoundSeek {
    /// How far it has come inside to be dragged, and how far its mark is grabbed
    shown: Run,
    grab: Run,
    held: bool,
}

/// history_view_video_message_seek.cpp: the played part of a round message
/// along its edge. Under the pointer the line comes inside, gets thicker and
/// has a mark, and pressing near the edge drags the playing round with it.
fn round_seek((chat, id): (i64, i64), playing: &Playing) -> impl IntoElement {
    let playing = playing.clone();
    canvas(
        move |bounds, window, _| {
            round_float::in_sight((chat, id), bounds, window);
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            let state = window.with_global_id(("round-seek", id as u64).into(), |id, window| {
                window.with_element_state(id, |state: Option<Rc<RefCell<RoundSeek>>>, _| {
                    let state = state.unwrap_or_else(|| {
                        Rc::new(RefCell::new(RoundSeek { shown: Run::at(0.), grab: Run::at(0.), held: false }))
                    });
                    (state.clone(), state)
                })
            });
            let (center, radius) = (bounds.center(), bounds.size.width.as_f32() / 2.);
            let far = move |at: Point<Pixels>| {
                let (dx, dy) = ((at.x - center.x).as_f32(), (at.y - center.y).as_f32());
                (dx * dx + dy * dy).sqrt()
            };
            // updateRoundSeeking: the part of the circle from the top, with the clock
            let part = move |at: Point<Pixels>| {
                let (dx, dy) = ((at.x - center.x).as_f32(), (at.y - center.y).as_f32());
                (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.)
            };
            let now = std::time::Instant::now();
            let (amount, grabbed, moving) = {
                let mut seek = state.borrow_mut();
                let over = seek.held || (hitbox.is_hovered(window) && far(window.mouse_position()) <= radius);
                // kShowDuration with easeOutBack, kHideDuration, kGrabDuration
                let (shown, coming) = seek.shown.step(if over { 1. } else { 0. }, if over { 220 } else { 150 }, now);
                let held = seek.held;
                let (grabbed, grabbing) = seek.grab.step(if held { 1. } else { 0. }, 150, now);
                (if over { anim::ease_out_back(shown) } else { shown }, grabbed, coming || grabbing)
            };
            if moving {
                window.request_animation_frame();
            }
            let progress = playing.borrow().as_ref().map_or(0., Player::progress);
            let solid = amount.clamp(0., 1.);
            // radialLine and historyVideoMessageSeekLine; one and a half lines
            // inside the edge, or historyVideoMessageSeekInset
            let line = 3. + (5. - 3.) * solid;
            let ring = radius - (4.5 + (18. - 4.5) * amount);
            let color = c("historyFileThumbIconFg");
            let at = |turn: f32| {
                let angle = turn * std::f32::consts::TAU;
                point(center.x + px(ring * angle.sin()), center.y - px(ring * angle.cos()))
            };
            let mut arc = |share: f32, color: Hsla| {
                let mut path = PathBuilder::stroke(px(line));
                let steps = (share * 120.).ceil().max(1.) as usize;
                (0..=steps).for_each(|step| {
                    let to = at(share * step as f32 / steps as f32);
                    if step == 0 { path.move_to(to) } else { path.line_to(to) }
                });
                if share > 0.
                    && let Ok(path) = path.build()
                {
                    window.paint_path(path, color);
                }
            };
            // kTrackOpacity, historyVideoMessageProgressOpacity
            arc(1., color.opacity(0.2 * solid));
            arc(progress, color.opacity(0.72));
            if solid > 0. {
                // historyVideoMessageSeekDotSizeMin, DotSize and DotSizeGrabbed
                let dot = 6. + (16. - 6.) * amount + (22. - 16.) * grabbed;
                let middle = at(progress);
                let mark = Bounds::new(point(middle.x - px(dot / 2.), middle.y - px(dot / 2.)), size(px(dot), px(dot)));
                window.paint_quad(fill(mark, color.opacity(solid)).corner_radii(px(dot / 2.)));
            }
            window.on_mouse_event({
                let (playing, state, hitbox) = (playing.clone(), state.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    // grabPoint: within historyVideoMessageSeekGrabBand of the edge
                    let near = (radius - 40.)..=radius;
                    let grabs = hitbox.is_hovered(window) && near.contains(&far(event.position));
                    if phase.bubble() && event.button == MouseButton::Left && grabs && amount > 0. {
                        cx.stop_propagation();
                        if let Some(player) = playing.borrow_mut().as_mut() {
                            state.borrow_mut().held = true;
                            player.drag(part(event.position), &state);
                        }
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let (playing, state) = (playing.clone(), state.clone());
                move |event: &MouseMoveEvent, phase, window, _| {
                    if !phase.capture() || !state.borrow().held {
                        return;
                    }
                    let mut playing = playing.borrow_mut();
                    let Some(player) = playing.as_mut() else { return };
                    // The button may have been released outside the window.
                    if event.pressed_button == Some(MouseButton::Left) {
                        player.drag(part(event.position), &state);
                    } else if let Some(to) = player.seeking.take() {
                        state.borrow_mut().held = false;
                        player.seek(to as f64);
                    }
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                // Another button does not end it.
                if phase.capture() && event.button == MouseButton::Left && std::mem::take(&mut state.borrow_mut().held) {
                    if let Some(player) = playing.borrow_mut().as_mut() {
                        player.seeking = None;
                        player.seek(part(event.position) as f64);
                    }
                    window.refresh();
                }
            });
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

/// How much of a round message has been listened to before it is sent: a
/// tenth of a circle at the bottom, from the left to the right.
pub fn preview_ring(progress: f32) -> Div {
    let color = c("historyFileThumbIconFg");
    let line = |part: f32, color| arc(0.55 - 0.1 * part, 0.1 * part, 3., 3., color);
    div().absolute().inset_0().child(line(1., color.opacity(0.2))).child(line(progress, color))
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
        CardKind::Document { name, thumb } => {
            let text = if thumb.is_some() { THUMB_TEXT } else { CARD_TEXT };
            (text + name.chars().count() as f32 * 7.5 - min).clamp(0., 160.)
        }
        CardKind::Song { name, .. } => {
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
    (out, chosen): (bool, bool),
    large: [bool; 2],
    width: f32,
    context: &RowContext,
) -> Stateful<Div> {
    if let CardKind::Document { name, thumb: Some(thumb) } = &card.kind {
        return thumbed_row(message, card, (name, thumb), (out, chosen), large, width, context);
    }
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
            let whole = if *seconds > 0 { *seconds } else { player.state.duration as i32 };
            // The moment under the pointer while it drags or rests on the shape
            let now = match player.seeking.or(player.hover) {
                Some(part) => (part * whole as f32).round() as i32,
                None => player.state.position as i32,
            };
            format!("{} / {}", model::duration(now), model::duration(whole))
        }
        (CardKind::Song { seconds: 0, .. }, ..) => model::file_size(card.size),
        (CardKind::Song { seconds, .. }, ..) => {
            format!("{}, {}", model::duration(*seconds), model::file_size(card.size))
        }
        (CardKind::Voice { seconds, .. }, _, None) => model::duration(*seconds),
        _ => model::file_size(card.size),
    };
    let action = if sounds { Action::Play } else { Action::Reveal };
    let words = speech::button(message, out, context);
    let room = width - CARD_TEXT - speech::button_room(message, context.chat);
    let line = || div().absolute().left(px(CARD_TEXT)).w(px(room));
    let row = div()
        .id(("card", message.id as u64))
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(CARD))
        .cursor_pointer()
        .when(!sounds && !loaded && !message.vanishes, |el| {
            let (view, chat, file, size) = (context.view.clone(), context.chat, card.file, card.size);
            let seen = canvas(move |_, _, cx| options::seen(&view, chat, file, size, cx), |_, _, _, _| {});
            el.child(seen.absolute().size_0())
        })
        .on_click(presser(context, message.id, card.file, action))
        .children(words.map(|button| div().absolute().right_0().top_0().child(button)))
        .children(player.and_then(|player| {
            // paintPlaybackBlobs: the shapes behind the button of a voice
            // message that is played follow how loud it is where it plays.
            let CardKind::Voice { shape, .. } = &card.kind else { return None };
            let at = (player.progress() * shape.len() as f32) as usize;
            let near = shape.iter().skip(at.saturating_sub(1)).take(3).copied().max().unwrap_or(0);
            let loudest = shape.iter().copied().max().unwrap_or(0).max(1);
            let look = blobs::Look {
                level: 0.45 + 0.55 * (near as f32 / loudest as f32).sqrt(), // kVoiceBlobIdleLevel
                color: pick("msgFileInBg", "msgFileOutBg"),
                outer: 1.,
                main: None,
                moving: !player.state.paused,
            };
            Some(blobs(("voice-blobs", message.id as u64), &blobs::VOICE, look).absolute().left(px(1.)).size(px(PLAY)))
        }))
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
                // RadialAnimation: the middle of the line is msgFileRadialLine inside the circle
                .children(transfer.map(|(done, total)| {
                    let share = *done as f32 / (*total).max(1) as f32;
                    let color = pick("historyFileInRadialFg", "historyFileOutRadialFg");
                    radial::radial(("card-radial", message.id as u64), share, color).absolute().inset(px(1.5))
                }))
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
                )))
                // TTLRectFromInner: it is heard only once.
                .when(message.vanishes && matches!(card.kind, CardKind::Voice { .. }), |el| {
                    let sign = icon("chat_mini_media_once", pick("historyFileInIconFg", "historyFileOutIconFg"), scale);
                    let badge = div().absolute().right_0().bottom_0().size(px(17.)).rounded_full().border_1();
                    let badge = badge.border_color(pick("msgInBg", "msgOutBg")).bg(pick("msgFileInBg", "msgFileOutBg"));
                    el.child(badge.flex().items_center().justify_center().child(sign))
                }),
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
        CardKind::Document { name, .. } | CardKind::Song { name, .. } => row.child(
            line().top(px(4.)).truncate().font_weight(FontWeight::SEMIBOLD).child(name.clone()),
        ),
        CardKind::Call { .. } | CardKind::Place { .. } | CardKind::Contact { .. } => row,
        CardKind::Voice { shape, heard, .. } => {
            let colors = (
                pick("msgWaveformInActive", "msgWaveformOutActive"),
                pick("msgWaveformInInactive", "msgWaveformOutInactive"),
            );
            // What has not been listened to yet is bright all along.
            let progress = player.map_or(if !out && !heard { 1. } else { 0. }, Player::progress);
            let hover = player.and_then(|player| player.hover.filter(|_| player.seeking.is_none()));
            row.child(
                line()
                    .top_0()
                    .h(px(22.))
                    .child(waveform(shape.clone(), room + 1., progress, hover, colors))
                    .when(player.is_some(), |el| el.child(seek_area(message.id, &context.playing, true))),
            )
        }
    }
}

/// Document::draw with HistoryDocumentThumbed: a file that has a picture shows
/// it, and below the name and the size what a click does. `large` tells whether
/// the corners on the left, above and below, are those of the bubble.
fn thumbed_row(
    message: &Message,
    card: &Card,
    (name, thumb): (&str, &Media),
    (out, chosen): (bool, bool),
    large: [bool; 2],
    width: f32,
    context: &RowContext,
) -> Stateful<Div> {
    let id = message.id;
    let loaded = context.files.contains_key(&card.file);
    let transfer = context.progress.get(&card.file).filter(|_| !loaded);
    let status = transfer.map_or_else(|| model::file_size(card.size), |(done, total)| model::transferred(*done, *total));
    let [top, bottom] = large.map(|large| if large { 12. } else { 4. }); // msgFileThumbRadiusLarge, Small
    let radii = [top, 4., 4., bottom];
    let press = || presser(context, id, card.file, Action::Reveal);
    let sign = match transfer {
        Some(_) => "history_file_cancel",
        None => "history_file_download",
    };
    let circle = (!loaded).then(|| {
        div()
            .absolute()
            .left(px((THUMB - PLAY) / 2.))
            .top(px((THUMB - PLAY) / 2.))
            .size(px(PLAY))
            .rounded_full()
            .bg(c("msgDateImgBg"))
            .flex()
            .items_center()
            .justify_center()
            .children(transfer.map(|(done, total)| {
                let share = *done as f32 / (*total).max(1) as f32;
                radial::radial(("card-radial", id as u64), share, c("historyFileThumbRadialFg")).absolute().inset(px(1.5))
            }))
            .child(icon(sign, c("historyFileThumbIconFg"), context.scale))
    });
    let line = |top: f32| div().absolute().left(px(THUMB_TEXT)).w(px(width - THUMB_TEXT)).top(px(top)).truncate();
    let kept = context.kept.contains(&id);
    let link = LINKS[if loaded { 2 + kept as usize } else { transfer.is_some() as usize }];
    // A picture of a protected chat that was only looked at is in no folder.
    let here = context.files.get(&card.file);
    let linked = here.is_none_or(|path| save::may_reveal(kept, message, path));
    let link_fg = c(match (out, chosen) {
        (true, false) => "msgFileThumbLinkOutFg",
        (true, true) => "msgFileThumbLinkOutFgSelected",
        (false, false) => "msgFileThumbLinkInFg",
        (false, true) => "msgFileThumbLinkInFgSelected",
    });
    let (view, chat, file, size) = (context.view.clone(), context.chat, card.file, card.size);
    let reveal = view.clone();
    div()
        .id(("card", id as u64))
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(THUMB - 4.)) // the padding of the bubble is larger by two on each side
        .cursor_pointer()
        .when(!loaded && !message.vanishes, |el| {
            let seen = canvas(move |_, _, cx| options::seen(&view, chat, file, size, cx), |_, _, _, _| {});
            el.child(seen.absolute().size_0())
        })
        .on_click(press())
        .child(
            crate::ui::cell(id, thumb, context, (THUMB, THUMB), radii, true, false)
                .absolute()
                .left(px(-5.))
                .top(px(-2.))
                .when(chosen, |el| el.child(crate::ui::veil(radii)))
                .children(circle),
        )
        .child(line(3.).font_weight(FontWeight::SEMIBOLD).child(name.to_string()))
        .child(line(23.).text_color(c(if out { "mediaOutFg" } else { "mediaInFg" })).child(status))
        .child(
            line(47.).flex().children(linked.then(|| {
                div()
                    .id("card-link")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(link_fg)
                    .hover(|el| el.underline())
                    .child(t(link).to_uppercase())
                    // The words do what they say, also for a picture, which a click on the rest shows.
                    .on_click(move |event, _, cx| {
                        cx.stop_propagation();
                        let at = event.position();
                        let _ = reveal.update(cx, |this, cx| this.file_link((chat, id), file, at, cx));
                    })
            })),
        )
}

/// PaintWaveform of history_view_document.cpp: the bar that the playing has
/// reached is in both colours, and what lies between there and the pointer
/// is a little brighter.
fn waveform(
    shape: Vec<u8>,
    width: f32,
    progress: f32,
    hover: Option<f32>,
    (active, inactive): (Hsla, Hsla),
) -> impl IntoElement {
    // msgWaveformBar 2, msgWaveformSkip 1, msgWaveformMin 3, msgWaveformMax 17
    let bars = voice::bars(&shape, width);
    let played = (width * progress).round();
    let hover = hover.map(|part| (width * part).round()).map(|to| (played.min(to), played.max(to)));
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
                if let Some((from, to)) = hover {
                    part(from.max(left), to.min(left + 2.), active.opacity(0.3));
                }
            }
        },
    )
    .absolute()
    .size_full()
}
