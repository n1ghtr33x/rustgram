//! The strip of the player above the chat, with what hangs from it: the
//! speeds, the order, the loudness and the list of tracks.
//! media_player_widget.cpp, media_player_dropdown.cpp,
//! media_player_volume_controller.cpp and media_player_panel.cpp of Telegram Desktop.

use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    kit::shadow,
    kit::theme::c,
    media::playback::{Action, seek_area},
    media::player::Track,
    telegram::model::{self, CardKind, MediaKind, Message},
    telegram::td::convert,
    ui::{LINE, Rustgram},
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, FontWeight, HitboxBehavior, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, Stateful, Window, canvas, deferred, div, fill,
    point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use tdlib_rs::{
    enums::{FoundChatMessages, SearchMessagesFilter},
    functions,
};

/// mediaPlayerHeight
pub const HEIGHT: f32 = 35.;
/// mediaPlayerWideWidth: narrower, the buttons at the right show only under the pointer
const WIDE: f32 = 460.;
/// kSpeedMin, kSpeedMax and kSpedUpDefault of media_common.h
const SLOWEST: f32 = 0.5;
const FASTEST: f32 = 2.5;
const FAST: f32 = 1.7;
/// kMinLengthForChangeablePlaybackSpeed: shorter songs have one speed
const LONG_SONG: i32 = 20 * 60;
/// How long what hangs from the strip stays after the pointer has left (Dropdown::leaveEventHook)
const LEAVE: u64 = 300;
/// How many tracks are asked for on each side of the one that plays
const SIDE: i32 = 50;
/// The speeds of the menu, their icons and what they are called (FillSpeedMenu)
const SPEEDS: [(f32, &str, &str); 6] = [
    (0.5, "player_speed_05", "lng_voice_speed_slow"),
    (1.0, "player_speed_10", "lng_voice_speed_normal"),
    (1.2, "player_speed_12", "lng_voice_speed_medium"),
    (1.5, "player_speed_15", "lng_voice_speed_fast"),
    (1.7, "player_speed_17", "lng_voice_speed_very_fast"),
    (2.0, "player_speed_20", "lng_voice_speed_super_fast"),
];
/// kSpeedStickedValues: the slider stops at these
const STICKY: [f32; 7] = [0.8, 1.0, 1.2, 1.5, 1.7, 2.0, 2.2];

/// RepeatMode
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Repeat {
    None,
    One,
    All,
}

/// OrderMode
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Default,
    Reverse,
    Shuffle,
}

/// What hangs from the strip
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Speed,
    Order,
    Volume,
    List,
}

/// A chat of an account: private chats have the same number in all of them,
/// and the files of one are not those of another.
type Place = (Option<i32>, i64);

/// How the player is set, for every account as in Telegram Desktop, and what
/// is open on its strip. How it is set is kept in `layout.txt`, see `lines`.
struct Bar {
    repeat: Repeat,
    order: Order,
    /// songVolume, and the last one that was heard (rememberedSongVolume)
    volume: f32,
    heard: f32,
    /// The speeds of voice messages and of long songs, and those that the
    /// button comes back to from the usual one (lastNonDefault)
    speed: [f32; 2],
    fast: [f32; 2],
    open: Option<Open>,
    /// Whether the pointer is over the button of what is open, and over that itself
    over: [bool; 2],
    /// Changes whenever the pointer comes or goes
    moves: u64,
    /// What Telegram has found around the track that plays: the chat,
    /// whether it is music, and the messages
    found: Option<(Place, bool, Vec<Message>)>,
    /// Whether it has been asked, by chat and message
    asked: Option<(Place, i64)>,
    /// A random order: where it goes on, the tracks that were played, and
    /// which of them plays
    plays_in: Place,
    played: Vec<i64>,
    at: usize,
    seed: u32,
}

thread_local! {
    static BAR: RefCell<Bar> = const {
        RefCell::new(Bar {
            repeat: Repeat::None,
            order: Order::Default,
            volume: 1.,
            heard: 1.,
            speed: [1.; 2],
            fast: [FAST; 2],
            open: None,
            over: [false; 2],
            moves: 0,
            found: None,
            asked: None,
            plays_in: (None, 0),
            played: Vec::new(),
            at: 0,
            seed: 0x9E37_79B9,
        })
    };
}

/// How loud music and voice messages are, from 0 to 1.
pub fn volume() -> f64 {
    BAR.with_borrow(|bar| bar.volume as f64)
}

/// Brings back the last volume that was heard. False if there is a volume.
pub fn volume_back() -> bool {
    BAR.with_borrow_mut(|bar| {
        let silent = bar.volume <= 0.;
        if silent {
            bar.volume = bar.heard;
        }
        silent
    })
}

/// Deleted messages are no longer tracks.
pub fn forget(place: Place, gone: &[i64]) {
    BAR.with_borrow_mut(|bar| {
        if let Some((_, _, found)) = bar.found.as_mut().filter(|(of, ..)| *of == place) {
            found.retain(|message| !gone.contains(&message.id));
        }
    });
}

pub fn repeat() -> Repeat {
    BAR.with_borrow(|bar| bar.repeat)
}

/// changeablePlaybackSpeed: voice and round messages, and long songs.
fn has_speed(track: &Track) -> bool {
    !track.song || track.seconds >= LONG_SONG
}

/// The speed of a track that has one to choose.
pub fn speed_of(track: &Track) -> Option<f64> {
    has_speed(track).then(|| BAR.with_borrow(|bar| bar.speed[track.song as usize] as f64))
}

/// The lines of `layout.txt` about the player; what is as usual has none.
pub fn lines() -> String {
    BAR.with_borrow(|bar| {
        let mut lines = String::new();
        if bar.volume != 1. {
            lines += &format!("song_volume = {:.2}\n", bar.volume);
        }
        for (name, i) in [("voice_speed", 0), ("song_speed", 1)] {
            if (bar.speed[i], bar.fast[i]) != (1., FAST) {
                lines += &format!("{name} = {:.1} {:.1}\n", bar.speed[i], bar.fast[i]);
            }
        }
        lines += match bar.repeat {
            Repeat::None => "",
            Repeat::One => "song_repeat = one\n",
            Repeat::All => "song_repeat = all\n",
        };
        lines += match bar.order {
            Order::Default => "",
            Order::Reverse => "song_order = reverse\n",
            Order::Shuffle => "song_order = shuffle\n",
        };
        lines
    })
}

/// Takes over a line of `layout.txt`. False if it is not about the player.
pub fn read(name: &str, value: &str) -> bool {
    BAR.with_borrow_mut(|bar| {
        match name {
            "song_volume" => {
                let volume = value.parse().ok().filter(|volume| (0. ..=1.).contains(volume));
                bar.volume = volume.unwrap_or(bar.volume);
                bar.heard = if bar.volume > 0. { bar.volume } else { bar.heard };
            }
            "voice_speed" | "song_speed" => {
                let speeds = value.split_whitespace().map(|speed| speed.parse().ok());
                let speeds: Option<Vec<f32>> =
                    speeds.map(|speed| speed.filter(|speed| (SLOWEST..=FASTEST).contains(speed))).collect();
                if let Some(&[now, fast]) = speeds.as_deref() {
                    let i = (name == "song_speed") as usize;
                    (bar.speed[i], bar.fast[i]) = (now, fast);
                }
            }
            "song_repeat" => {
                bar.repeat = match value {
                    "one" => Repeat::One,
                    "all" => Repeat::All,
                    _ => Repeat::None,
                }
            }
            "song_order" => {
                bar.order = match value {
                    "reverse" => Order::Reverse,
                    "shuffle" => Order::Shuffle,
                    _ => Order::Default,
                }
            }
            _ => return false,
        }
        true
    })
}

/// What Telegram has found for the list of a chat, if it knows this message.
pub fn found_track(place: Place, message: i64) -> Option<Message> {
    BAR.with_borrow(|bar| {
        let (_, _, found) = bar.found.as_ref().filter(|(of, ..)| *of == place)?;
        found.iter().find(|m| m.id == message).cloned()
    })
}

/// SpeedText: `1.5X`
fn speed_text(speed: f32) -> String {
    let tenths = (speed * 10.).round() as i32;
    if tenths % 10 == 0 { format!("{}X", tenths / 10) } else { format!("{}.{}X", tenths / 10, tenths % 10) }
}

/// SliderValueToSpeed with the adjusting of kSpeedStickedValues: tenths
/// between the ends, and the usual speeds a little wider than the others.
fn speed_at(part: f32) -> f32 {
    let speed = part.clamp(0., 1.) * (FASTEST - SLOWEST) + SLOWEST;
    let stuck = STICKY.iter().find(|sticky| (speed - **sticky).abs() < 0.05);
    (stuck.copied().unwrap_or(speed) * 10.).round() / 10.
}

/// The file that plays for a message of the kind that a track is of.
fn sound(m: &Message, songs: bool) -> Option<(i64, i32)> {
    // What is played only once is played by a click on it.
    if m.vanishes {
        return None;
    }
    let song = m.card.as_ref().filter(|c| matches!(c.kind, CardKind::Song { .. }));
    if songs {
        return song.map(|card| (m.id, card.file));
    }
    let circle = m.media.as_ref().filter(|media| media.kind == MediaKind::Circle);
    let circle = circle.and_then(|media| media.clip).map(|clip| clip.file);
    let voice = m.card.as_ref().filter(|c| matches!(c.kind, CardKind::Voice { .. }));
    Some((m.id, circle.or(voice.map(|card| card.file))?))
}

/// FormatVoiceName: when a voice message was sent
pub(super) fn voice_date(date: i64) -> String {
    let time = model::clock(date);
    match model::day(model::now()) - model::day(date) {
        0 => tf("lng_player_message_today", &[("time", &time)]),
        1 => tf("lng_player_message_yesterday", &[("time", &time)]),
        _ => tf("lng_player_message_date", &[("date", &model::day_label(date)), ("time", &time)]),
    }
}

/// A line with a mark that is pressed or dragged to a part of its length, or
/// of its height from below (MediaSlider). `change` hears every new part,
/// and whether the mouse has let go.
fn slider(
    id: &'static str,
    value: f32,
    upright: bool,
    colors: (Hsla, Hsla),
    change: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let change = Rc::new(change);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            // Whether it is held, and where
            let state: Rc<Cell<Option<f32>>> = window.with_global_id(id.into(), |id, window| {
                window.with_element_state(id, |state: Option<Rc<Cell<Option<f32>>>>, _| {
                    let state = state.unwrap_or_default();
                    (state.clone(), state)
                })
            });
            // The mark of seekSize stays inside the line.
            let (line, mark) = (6f32, 6f32);
            let (start, room) = match upright {
                true => (bounds.bottom() - px(mark / 2.), -(bounds.size.height.as_f32() - mark)),
                false => (bounds.left() + px(mark / 2.), bounds.size.width.as_f32() - mark),
            };
            let part = move |at: gpui::Point<Pixels>| {
                let along = if upright { at.y } else { at.x };
                ((along - start).as_f32() / room).clamp(0., 1.)
            };
            let shown = state.get().unwrap_or(value).clamp(0., 1.);
            let middle = bounds.center();
            let piece = |from: f32, to: f32| {
                let (from, to) = (start + px(room * from), start + px(room * to));
                let (low, high) = (from.min(to) - px(line / 2.), from.max(to) + px(line / 2.));
                match upright {
                    true => Bounds::new(point(middle.x - px(line / 2.), low), size(px(line), high - low)),
                    false => Bounds::new(point(low, middle.y - px(line / 2.)), size(high - low, px(line))),
                }
            };
            window.paint_quad(fill(piece(0., 1.), colors.1).corner_radii(px(line / 2.)));
            window.paint_quad(fill(piece(0., shown), colors.0).corner_radii(px(line / 2.)));
            window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
            window.on_mouse_event({
                let (state, change) = (state.clone(), change.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        cx.stop_propagation();
                        state.set(Some(part(event.position)));
                        change(part(event.position), false, window, cx);
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let (state, change) = (state.clone(), change.clone());
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && state.get().is_some() {
                        // The button may have been released outside the window.
                        let held = event.pressed_button == Some(MouseButton::Left);
                        let value = if held { part(event.position) } else { state.get().unwrap_or(0.) };
                        state.set(held.then_some(value));
                        change(value, !held, window, cx);
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && state.take().is_some() {
                    change(part(event.position), true, window, cx);
                    window.refresh();
                }
            });
        },
    )
    .size_full()
}

impl Rustgram {
    /// The messages that go with a track, oldest first: what is loaded of
    /// its chat, what the open profile shows and what Telegram has found
    /// around it. Each with the file that plays.
    fn player_tracks(&self, track: &Track) -> Vec<(i64, i32)> {
        let loaded = self.chat(track.chat).into_iter().flat_map(|chat| &chat.messages);
        let shared = self.profile.iter().filter(|profile| profile.peer == track.chat).flat_map(|p| &p.shared);
        let mut all: Vec<(i64, i32)> = loaded.chain(shared).filter_map(|m| sound(m, track.song)).collect();
        let place = (self.client(), track.chat);
        BAR.with_borrow(|bar| {
            if let Some((_, _, found)) = bar.found.as_ref().filter(|(of, songs, _)| (*of, *songs) == (place, track.song)) {
                all.extend(found.iter().filter_map(|m| sound(m, track.song)));
            }
        });
        all.sort_unstable();
        all.dedup_by_key(|(message, _)| *message);
        all
    }

    /// The message that goes with a track, wherever it is known.
    fn player_message(&self, chat: i64, message: i64) -> Option<Message> {
        let loaded = self.chat(chat).into_iter().flat_map(|chat| &chat.messages);
        let shared = self.profile.iter().filter(|profile| profile.peer == chat).flat_map(|profile| &profile.shared);
        loaded.chain(shared).find(|m| m.id == message).cloned().or_else(|| found_track((self.client(), chat), message))
    }

    /// The track `step` places further than a track, as the order and the
    /// repeating say; they are for music only. `moving` takes note of the
    /// way through a random order.
    pub(super) fn player_step(&self, track: &Track, step: isize, moving: bool) -> Option<(i64, i32)> {
        let all = self.player_tracks(track);
        let at = all.iter().position(|(id, _)| *id == track.message)?;
        let (order, repeat) = match track.song {
            true => BAR.with_borrow(|bar| (bar.order, bar.repeat)),
            false => (Order::Default, Repeat::None),
        };
        if order == Order::Shuffle {
            let place = (self.client(), track.chat);
            return BAR.with_borrow_mut(|bar| {
                if std::mem::replace(&mut bar.plays_in, place) != place {
                    (bar.played, bar.at) = (Vec::new(), 0);
                }
                if bar.played.get(bar.at) != Some(&track.message) {
                    bar.played.push(track.message);
                    bar.at = bar.played.len() - 1;
                }
                let file = |id: i64| all.iter().find(|(known, _)| *known == id).copied();
                let to = if step < 0 { bar.at.checked_sub(1) } else { Some(bar.at + 1) };
                if let Some(id) = to.and_then(|to| bar.played.get(to).copied()) {
                    bar.at = if moving { to.unwrap_or(0) } else { bar.at };
                    return file(id);
                }
                if step < 0 {
                    return None;
                }
                let mut left: Vec<&(i64, i32)> = all.iter().filter(|(id, _)| !bar.played.contains(id)).collect();
                if left.is_empty() && repeat == Repeat::All {
                    // Everything has been played: round again.
                    left = all.iter().filter(|(id, _)| *id != track.message).collect();
                    if moving {
                        (bar.played, bar.at) = (vec![track.message], 0);
                    }
                }
                // ponytail: a generator of our own, the order only has to look random
                bar.seed = bar.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                left.get((bar.seed >> 16) as usize % left.len().max(1)).map(|next| **next)
            });
        }
        let step = if order == Order::Reverse { -step } else { step };
        let to = at as isize + step;
        let to = if repeat == Repeat::All { to.rem_euclid(all.len() as isize) } else { to };
        // With one song in the list, repeating the list repeats it.
        all.get(usize::try_from(to).ok()?).copied()
    }

    /// Asks Telegram for the tracks around the one that plays, once for each.
    pub(super) fn player_load(&mut self, track: &Track, cx: &mut Context<Self>) {
        // The made-up chats are loaded whole.
        let Some(client) = self.client() else { return };
        let (chat, message, songs) = (track.chat, track.message, track.song);
        let place = (Some(client), chat);
        let known = BAR.with_borrow_mut(|bar| bar.asked.replace((place, message)) == Some((place, message)));
        if known || track.film {
            return;
        }
        let filter = match songs {
            true => SearchMessagesFilter::Audio,
            false => SearchMessagesFilter::VoiceAndVideoNote,
        };
        cx.spawn(async move |this, cx| {
            let found =
                functions::search_chat_messages(chat, None, String::new(), None, message, -SIDE, 2 * SIDE + 1, Some(filter), client)
                    .await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(FoundChatMessages::FoundChatMessages(found)) => {
                    let messages = found.messages.iter().map(|m| convert(m, &this.chats, &this.people)).collect();
                    BAR.with_borrow_mut(|bar| bar.found = Some((place, songs, messages)));
                    cx.notify();
                }
                Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
            });
        })
        .detach();
    }

    fn player_set_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        let playing = self.playing.borrow();
        let Some(player) = playing.as_ref().filter(|player| has_speed(&player.track)) else { return };
        let song = player.track.song;
        BAR.with_borrow_mut(|bar| {
            if (speed - 1.).abs() > 0.01 {
                bar.fast[song as usize] = speed;
            }
            bar.speed[song as usize] = speed;
        });
        player.rate(speed as f64);
        self.media_settings_save(cx);
        cx.notify();
    }

    /// The speed of what plays, if it has one to choose.
    fn player_speed(&self) -> Option<f32> {
        let playing = self.playing.borrow();
        speed_of(&playing.as_ref()?.track).map(|speed| speed as f32)
    }

    /// `done` tells that it stays so: the way of the mark down to nothing is
    /// not remembered.
    fn player_set_volume(&mut self, volume: f32, done: bool, cx: &mut Context<Self>) {
        BAR.with_borrow_mut(|bar| {
            bar.volume = volume.clamp(0., 1.);
            if done && bar.volume > 0. {
                bar.heard = bar.volume;
            }
        });
        // A loudness that is set is to be heard.
        self.muted = volume <= 0.;
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| !player.track.film) {
            player.volume(volume as f64);
            player.mute(self.muted);
        }
        cx.notify();
    }

    /// The pointer came to the button of something that hangs from the
    /// strip, or to that itself, or left: it opens at once and closes a
    /// little after the pointer has left both.
    fn player_over(&mut self, what: Open, itself: bool, over: bool, cx: &mut Context<Self>) {
        let moves = BAR.with_borrow_mut(|bar| {
            if over && bar.open != Some(what) {
                (bar.open, bar.over) = (Some(what), [false; 2]);
            }
            if bar.open == Some(what) {
                bar.over[itself as usize] = over;
            }
            bar.moves += 1;
            bar.moves
        });
        cx.notify();
        if over {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(LEAVE)).await;
            let _ = this.update(cx, |_, cx| {
                BAR.with_borrow_mut(|bar| {
                    if bar.moves == moves && bar.over == [false; 2] {
                        bar.open = None;
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Something that hangs from the strip, its right edge `right` from that
    /// of the strip (WithDropdownController::updateDropdownGeometry).
    fn player_hung(&self, what: Open, right: f32, body: Div, cx: &mut Context<Self>) -> AnyElement {
        let body = body
            .id(("player-hung", what as usize))
            .occlude()
            .rounded(px(3.))
            .bg(c("menuBg"))
            .shadow(shadow::menu())
            .text_color(c("windowFg"))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.player_over(what, true, *over, cx)));
        let shown = anim::show(("player-hung-in", what as usize), anim::QUICK, body, |el, t| el.opacity(t));
        deferred(div().absolute().right(px(right)).top(px(HEIGHT - 6.)).child(shown)).with_priority(1).into_any_element()
    }

    /// FillSpeedMenu: the slider and the speeds with names.
    fn player_speeds(&self, now: f32, right: f32, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let colors = (c("mediaPlayerActiveFg"), c("windowBgOver"));
        let slide = slider("player-speed", (now - SLOWEST) / (FASTEST - SLOWEST), false, colors, move |part, done, _, cx| {
            // It is taken when the slider is let go.
            if done {
                let _ = view.update(cx, |this, cx| this.player_set_speed(speed_at(part), cx));
            }
        });
        let tall = 7. + LINE + 9.; // itemPadding of mediaPlayerSpeedMenuInner
        let slider_row = div()
            .relative()
            .h(px(8. + LINE + 8.)) // sliderPadding
            .child(
                // sliderStyle, in the middle of what sliderPadding leaves at the left
                div()
                    .absolute()
                    .left_0()
                    .top(px(7.))
                    .w(px(50.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{now:.1}x")),
            )
            .child(div().absolute().left(px(50.)).right(px(12.)).top(px(8.)).bottom(px(8.)).child(slide));
        let separator = div().my(px(4.)).h(px(6.)).bg(c("menuSeparatorFg"));
        let speeds = SPEEDS.into_iter().map(|(speed, name, key)| {
            let chosen = (speed - now).abs() < 0.01;
            let color = if chosen { c("mediaPlayerActiveFg") } else { c("menuIconFg") };
            div()
                .id(name)
                .relative()
                .h(px(tall))
                .pl(px(54.))
                .pr(px(54.))
                .pt(px(7.))
                .whitespace_nowrap()
                .child(anim::ripple("ripple", None))
                .child(icon(name, color, scale).absolute().left(px(15.)).top(px(5.)))
                .child(t(key))
                .when(chosen, |el| {
                    // activeCheckSkip
                    let check = icon("player_player_check", color, scale).absolute().right(px(8.)).top(px(5.));
                    el.text_color(color).child(check)
                })
                .when(!chosen, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                        move |this, _, _, cx| this.player_set_speed(speed, cx),
                    ))
                })
        });
        // The slider needs sliderPadding and sliderWidth.
        let body = div().min_w(px(50. + 122. + 12.)).py(px(5.)).child(slider_row).child(separator).children(speeds);
        self.player_hung(Open::Speed, right, body, cx)
    }

    /// OrderController::fillMenu: the two orders; the chosen one is given up by a click.
    fn player_orders(&self, right: f32, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let now = BAR.with_borrow(|bar| bar.order);
        let entry = |order: Order, name: &'static str, key: &'static str| {
            let chosen = now == order;
            let color = c(if chosen { "windowActiveTextFg" } else { "windowFg" });
            div()
                .id(name)
                .relative()
                .pl(px(49.)) // itemPadding of mediaPlayerOrderMenu
                .pr(px(17.))
                .pt(px(9.))
                .pb(px(11.))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(color)
                .hover(|s| s.bg(c("windowBgOver")))
                .child(anim::ripple("ripple", None))
                .child(icon(name, color, scale).absolute().left(px(13.)).top(px(8.)))
                .child(t(key))
                .on_click(cx.listener(move |this, _, _, cx| {
                    BAR.with_borrow_mut(|bar| {
                        bar.order = if chosen { Order::Default } else { order };
                        bar.played.clear();
                    });
                    this.media_settings_save(cx);
                    cx.notify();
                }))
        };
        let body = div()
            .py(px(5.))
            .child(entry(Order::Reverse, "player_player_order", "lng_audio_player_reverse"))
            .child(entry(Order::Shuffle, "player_player_shuffle", "lng_audio_player_shuffle"));
        self.player_hung(Open::Order, right, body, cx)
    }

    /// The loudness, upright under its button (mediaPlayerVolumeSize).
    fn player_loudness(&self, right: f32, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let value = if self.muted { 0. } else { volume() as f32 };
        let colors = (c("mediaPlayerActiveFg"), c("mediaPlayerInactiveFg"));
        let slide = slider("player-volume-slider", value, true, colors, move |part, done, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.player_set_volume(part, done, cx);
                if done {
                    this.media_settings_save(cx);
                }
            });
        });
        let body = div().w(px(27.)).h(px(100.)).py(px(8.)).child(slide);
        self.player_hung(Open::Volume, right, body, cx)
    }

    /// media_player_panel.cpp: the tracks around the one that plays, the
    /// rows as overviewFileLayout has them for music.
    fn player_list(&self, track: &Track, left: f32, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let playing = self.playing.borrow();
        let paused = playing.as_ref().is_none_or(|player| player.state.paused);
        let rows = self.player_tracks(track).into_iter().filter_map(|(id, file)| {
            let message = self.player_message(track.chat, id)?;
            let (name, seconds) = match message.card.as_ref().map(|card| &card.kind) {
                Some(CardKind::Song { name, seconds, .. }) => (name.clone(), *seconds),
                _ => (message.sender.clone(), 0),
            };
            // «Performer – Title»: the title above, the performer and the length below
            let (performer, title) = name.split_once(" – ").map_or((String::new(), name.clone()), |(p, t)| (p.into(), t.into()));
            let length = model::duration(seconds);
            let about = if performer.is_empty() { length } else { format!("{length}, {performer}") };
            let current = id == track.message;
            let sign = match (current && !paused, self.files.contains_key(&file)) {
                (true, _) => "history_file_pause",
                (false, true) => "history_file_play",
                (false, false) => "history_file_download",
            };
            let chat = track.chat;
            let line = || div().absolute().left(px(17. + 36. + 12.)).right(px(10.)).h(px(LINE)).truncate();
            Some(
                div()
                    .id(("player-track", id as u64))
                    .relative()
                    .h(px(7. + 36. + 6.)) // songPadding and songThumbSize
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(
                        div()
                            .absolute()
                            .left(px(17.))
                            .top(px(7.))
                            .size(px(36.))
                            .rounded_full()
                            .bg(c("mediaPlayerActiveFg"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(sign, c("historyFileInIconFg"), scale).w(px(20.)).h(px(20.))),
                    )
                    .child(
                        line()
                            .top(px(7.)) // songNameTop
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(current, |el| el.text_color(c("windowActiveTextFg")))
                            .child(emoji::text(&title)),
                    )
                    .child(line().top(px(25.)).text_color(c("windowSubTextFg")).child(about)) // songStatusTop
                    .on_click(cx.listener(move |this, _, _, cx| this.press(chat, id, file, Action::Play, cx))),
            )
        });
        let rows: Vec<Stateful<Div>> = rows.collect();
        // mediaPlayerPanelWidth, mediaPlayerListHeightMax
        let body = div()
            .id("player-list")
            .occlude()
            .w(px(344.))
            .max_h(px(280.))
            .overflow_y_scroll()
            .py(px(8.))
            .rounded(px(3.))
            .bg(c("windowBg"))
            .shadow(shadow::menu())
            .text_color(c("windowFg"))
            .children(rows)
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.player_over(Open::List, true, *over, cx)));
        let body = div().child(crate::kit::scroll::scrolled("player-list-scroll", body, |bar| bar));
        let shown = anim::show("player-list-in", anim::QUICK, body, |el, t| el.opacity(t));
        // Panel::bestPositionFor: its pictures stand under the name
        deferred(div().absolute().left(px((left - 17. - 18.).max(0.))).top(px(HEIGHT)).child(shown))
            .with_priority(1)
            .into_any_element()
    }

    /// The strip above the chat while music, a voice message or a round one plays.
    pub fn player_bar(&self, width: f32, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let playing = self.playing.borrow();
        let player = playing.as_ref().filter(|player| !player.track.film);
        // What hangs from a button goes with it: the pointer does not leave
        // what is no longer drawn.
        BAR.with_borrow_mut(|bar| {
            let there = |open: &Open| match open {
                Open::Volume => player.is_some(),
                Open::Order | Open::List => player.is_some_and(|player| player.track.song),
                Open::Speed => player.is_some_and(|player| has_speed(&player.track)),
            };
            if !bar.open.as_ref().is_none_or(there) {
                (bar.open, bar.over) = (None, [false; 2]);
            }
        });
        let player = player?;
        let track = player.track.clone();
        let (open, order, repeating) = BAR.with_borrow(|bar| (bar.open, bar.order, bar.repeat));
        let steps = [self.player_step(&track, -1, false).is_some(), self.player_step(&track, 1, false).is_some()];
        // IconButton of the strip: 30 tall, its icon 5 or 6 from the top
        let button = |id: &'static str, name: &'static str, wide: f32, at: (f32, f32), color: Hsla| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .w(px(wide))
                .h(px(30.))
                .cursor_pointer()
                .child(anim::ripple_of("ripple", anim::Shape::Circle(12.), "lightButtonBgOver"))
                .child(icon(name, color, scale).absolute().left(px(at.0)).top(px(at.1)))
        };
        let active = c("mediaPlayerActiveFg");
        let step = |id: &'static str, name: &'static str, step: isize| {
            let there = steps[(step > 0) as usize];
            let track = track.clone();
            // mediaPlayerNextDisabledIcon
            button(id, name, 24., (0., 5.), if there { active } else { c("mediaPlayerInactiveFg") })
                .when(!there, |el| el.cursor_default())
                .on_click(cx.listener(move |this, _, _, cx| this.play_neighbour(&track, step, cx)))
        };
        let play = if player.state.paused { "player_player_play" } else { "player_player_pause" };
        let play = button("player-play", play, 24., (0., 5.), active).on_click(cx.listener(|this, _, _, cx| {
            if let Some(player) = this.playing.borrow().as_ref() {
                player.toggle();
            }
            // resumeOnCallEnd
            this.held_by_call = None;
            cx.notify();
        }));
        // FormatSongNameFor and FormatVoiceName: the performer, or who sent it, is bold
        let (bold, rest) = match track.song {
            true => track.title.split_once(" – ").map_or((String::new(), track.title.clone()), |(performer, title)| {
                (performer.to_string(), format!(" – {title}"))
            }),
            false => (track.title.clone(), format!(" {}", voice_date(track.date))),
        };
        // updateTimeText: where it is, or how long it is while it stands
        let position = match player.seeking {
            Some(part) => part as f64 * player.state.duration,
            None if player.state.position > 0. || !player.state.paused => player.state.position,
            None if player.state.duration > 0. => player.state.duration,
            None => track.seconds as f64,
        };
        let (chat, message) = (track.chat, track.message);
        let speed = self.player_speed();
        // updateVolumeToggleIcon
        let loud = if self.muted { 0. } else { volume() };
        let volume_sign = if loud <= 0. {
            "player_player_mini_off"
        } else if loud < 0.66 {
            "player_player_mini_half"
        } else {
            "player_player_mini_full"
        };
        let off_fg = c("menuIconFg");
        // What stands at the right of the time, from the left: updateControlsGeometry
        let widths = [34., if track.song { 60. } else { 0. }, if speed.is_some() { 30. } else { 0. }];
        let close_wide = 39.;
        let name_left = 9. + if steps[0] || steps[1] { 24. + 1. + 24. + 1. + 24. } else { 24. } + 8.;
        let narrow = width < WIDE;
        let hover = |what: Open| {
            cx.listener(move |this, over: &bool, _, cx| this.player_over(what, false, *over, cx))
        };
        let right = div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(30.))
            .bg(c("mediaPlayerBg"))
            // updateControlsWrapVisibility: a narrow strip shows them under the pointer
            .when(narrow, |el| {
                // What hangs from them keeps them there (markOver).
                let el = el.absolute().right(px(close_wide)).top_0();
                if open.is_some() { el } else { el.invisible().group_hover("player", |s| s.visible()) }
            })
            .child(
                // mediaPlayerTime
                div().flex_none().pl(px(8.)).pr(px(8.)).text_color(c("windowSubTextFg")).child(model::duration(position as i32)),
            )
            .child(
                button("player-volume", volume_sign, 34., (5., 6.), active)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute_player(cx)))
                    .on_hover(hover(Open::Volume))
                    // setMoveByWheel of the slider
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                        let turned = event.delta.pixel_delta(px(20.)).y.as_f32();
                        let now = if this.muted { 0. } else { volume() as f32 };
                        if turned != 0. {
                            this.player_set_volume(now + turned.signum() * 0.1, true, cx);
                            this.media_settings_save(cx);
                        }
                    })),
            )
            .when(track.song, |el| {
                let (name, color) = match order {
                    Order::Default => ("player_player_order", off_fg),
                    Order::Reverse => ("player_player_order", active),
                    Order::Shuffle => ("player_player_shuffle", active),
                };
                let order = button("player-order", name, 30., (2., 6.), color)
                    .on_hover(hover(Open::Order))
                    .on_click(cx.listener(|this, _, _, cx| this.player_over(Open::Order, false, true, cx)));
                let (name, color) = match repeating {
                    Repeat::None => ("player_player_repeat", off_fg),
                    Repeat::One => ("player_player_repeat_single", active),
                    Repeat::All => ("player_player_repeat", active),
                };
                let repeat = button("player-repeat", name, 30., (2., 5.), color).on_click(cx.listener(|this, _, _, cx| {
                    BAR.with_borrow_mut(|bar| {
                        bar.repeat = match bar.repeat {
                            Repeat::None => Repeat::One,
                            Repeat::One => Repeat::All,
                            Repeat::All => Repeat::None,
                        }
                    });
                    this.media_settings_save(cx);
                    cx.notify();
                }));
                el.child(order).child(repeat)
            })
            .children(speed.map(|speed| {
                // SpeedButton: its frame with the speed inside, bright when it is not the usual one
                let usual = (speed - 1.).abs() < 0.01;
                let color = if usual { c("menuIconFg") } else { active };
                let song = track.song;
                div()
                    .id("player-rate")
                    .relative()
                    .flex_none()
                    .size(px(30.))
                    .cursor_pointer()
                    .child(anim::ripple_of("ripple", anim::Shape::Rounded(4.), "windowBgOver"))
                    .child(icon("player_player_speed", color, scale).absolute().left(px(3.)).top(px(6.)))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(6.))
                            .h(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(speed_text(speed)),
                    )
                    .on_hover(hover(Open::Speed))
                    // toggleDefault: the usual speed, or the one that was chosen last
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let fast = BAR.with_borrow(|bar| bar.fast[song as usize]);
                        this.player_set_speed(if usual { fast } else { 1. }, cx);
                    }))
            }));
        let seen = track.song;
        Some(
            div()
                .group("player")
                .relative()
                .flex_none()
                .h(px(HEIGHT))
                .flex()
                .pl(px(9.)) // mediaPlayerPlayLeft
                .bg(c("mediaPlayerBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .when(steps[0] || steps[1], |el| {
                    // mediaPlayerPlaySkip between them
                    el.child(step("player-back", "player_player_backward", -1).mr(px(1.)))
                })
                .child(play)
                .when(steps[0] || steps[1], |el| el.child(step("player-next", "player_player_forward", 1).ml(px(1.))))
                .child(
                    div()
                        .id("player-name")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .ml(px(8.)) // mediaPlayerPadding
                        .flex()
                        .items_center()
                        // A voice message is gone to; the name of a song shows the list.
                        .when(!track.song, |el| {
                            el.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                                this.show_message(chat, message, window, cx)
                            }))
                        })
                        .when(track.song, |el| el.on_hover(hover(Open::List)))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .overflow_hidden()
                                .child(div().flex_none().max_w_full().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&bold)))
                                .child(div().min_w_0().truncate().child(emoji::text(&rest))),
                        ),
                )
                .child(right)
                .child(
                    // mediaPlayerClose
                    button("player-close", "player_panel_close", close_wide, (4., 6.), c("menuIconFg"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop_playing(cx))),
                )
                .when(seen, |el| {
                    // mediaPlayerPlayback: a line of 2 in a strip of 6 at the bottom, for music only
                    el.child(
                        div()
                            .absolute()
                            .left_0()
                            .bottom(px(-1.))
                            .w(px(width))
                            .h(px(6.))
                            .child(div().absolute().left_0().bottom_0().h(px(2.)).w(px(width)).bg(c("mediaPlayerInactiveFg")))
                            .child(
                                div().absolute().left_0().bottom_0().h(px(2.)).w(px(width * player.progress())).bg(active),
                            )
                            .child(seek_area(0, &self.playing, false)),
                    )
                })
                .when(open == Some(Open::Speed), |el| {
                    el.children(speed.map(|speed| self.player_speeds(speed, close_wide + 2., scale, cx)))
                })
                .when(open == Some(Open::Order) && track.song, |el| {
                    el.child(self.player_orders(close_wide + widths[2] + 30. + 2., scale, cx))
                })
                .when(open == Some(Open::Volume), |el| {
                    // In the middle under its button
                    let right = close_wide + widths[2] + widths[1] + (34. - 27.) / 2.;
                    el.child(self.player_loudness(right, cx))
                })
                .when(open == Some(Open::List) && track.song, |el| el.child(self.player_list(&track, name_left, scale, cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_of_speeds_stops_at_the_usual_ones() {
        assert_eq!((speed_at(0.), speed_at(1.)), (0.5, 2.5));
        assert_eq!(speed_at(0.25), 1.);
        // A little beside a usual speed is that speed.
        assert_eq!(speed_at(0.27), 1.);
        assert_eq!(speed_at(0.30), 1.1);
        assert_eq!((speed_text(1.), speed_text(1.5), speed_text(0.5)), ("1X".into(), "1.5X".into(), "0.5X".into()));
    }

    #[test]
    fn tracks_are_told_by_their_kind() {
        let song = Message {
            id: 5,
            card: Some(model::Card { file: 8, size: 1, kind: CardKind::Song { name: "A – B".into(), seconds: 7, cover: None } }),
            ..Message::default()
        };
        let voice = Message {
            id: 6,
            card: Some(model::Card { file: 9, size: 1, kind: CardKind::Voice { seconds: 3, shape: Vec::new(), heard: true } }),
            ..Message::default()
        };
        assert_eq!((sound(&song, true), sound(&song, false)), (Some((5, 8)), None));
        assert_eq!((sound(&voice, false), sound(&voice, true)), (Some((6, 9)), None));
        // Long songs and all voice messages have a speed to choose.
        let track = |song, seconds| Track { song, seconds, ..Track::default() };
        assert!(read("voice_speed", "2.0 2.0"));
        assert_eq!(speed_of(&track(true, 100)), None);
        assert_eq!(speed_of(&track(true, LONG_SONG)), Some(1.));
        assert_eq!(speed_of(&track(false, 3)), Some(2.));
    }

    /// Two accounts talk to the same person: the chat has one number.
    #[test]
    fn what_was_found_for_one_account_is_not_for_another() {
        let found = vec![Message { id: 6, ..Message::default() }];
        BAR.with_borrow_mut(|bar| bar.found = Some(((Some(1), 70), false, found)));
        assert!(found_track((Some(1), 70), 6).is_some());
        assert!(found_track((Some(2), 70), 6).is_none() && found_track((Some(1), 71), 6).is_none());
    }

    #[test]
    fn what_is_deleted_is_no_track() {
        let found = [6, 7].map(|id| Message { id, ..Message::default() }).to_vec();
        BAR.with_borrow_mut(|bar| bar.found = Some(((Some(1), 70), true, found)));
        forget((Some(1), 71), &[6]);
        assert!(found_track((Some(1), 70), 6).is_some());
        forget((Some(1), 70), &[6]);
        assert!(found_track((Some(1), 70), 6).is_none() && found_track((Some(1), 70), 7).is_some());
    }

    #[test]
    fn the_last_volume_that_was_heard_comes_back() {
        assert!(read("song_volume", "0.4") && !volume_back());
        assert!(read("song_volume", "0") && volume_back());
        assert_eq!(volume() as f32, 0.4);
        read("song_volume", "1");
    }

    #[test]
    fn how_the_player_is_set_is_kept() {
        assert_eq!(lines(), "");
        let written = "song_volume = 0.35\nvoice_speed = 1.0 1.5\nsong_speed = 2.0 2.0\nsong_repeat = all\nsong_order = shuffle\n";
        let read_all = |text: &str| {
            text.lines().filter_map(|line| line.split_once(" = ")).for_each(|(name, value)| assert!(read(name, value)))
        };
        read_all(written);
        assert_eq!(lines(), written);
        // What cannot be is left as it was, and other lines are not its own.
        read_all("song_volume = 7\nvoice_speed = 9 1.5\nsong_speed = fast");
        assert_eq!(lines(), written);
        assert!(!read("text_size", "13"));
        read_all("song_volume = 1\nvoice_speed = 1.0 1.7\nsong_speed = 1.0 1.7\nsong_repeat = none\nsong_order = default");
        assert_eq!(lines(), "");
    }
}
