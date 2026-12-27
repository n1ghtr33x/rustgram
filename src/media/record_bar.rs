//! The microphone button and what stands in the place of the composer while
//! recording: history_view_voice_record_bar.cpp, history_view_voice_record_button.cpp
//! and send_button.cpp of Telegram Desktop.
//!
//! A click switches between voice and round messages, and holding the button
//! records. Releasing it sends, releasing it outside the bar cancels, and
//! moving up closes the lock, which lets go of the button without stopping.
//! A closed lock lets a voice message wait, to be listened to and to go on.

use crate::{
    kit::anim::{self, Run, UNIVERSAL_DURATION},
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    media::attach::outgoing,
    media::blobs::{self, blobs},
    media::playback::{CIRCLE, Playing, ring, seek_area},
    media::player::{Player, Track},
    media::record::{Kind, LONGEST_CIRCLE, Recorder, Recording},
    media::record_lock::{self, lock},
    media::voice,
    telegram::model::{Card, CardKind, Clip, Media, MediaKind, Message, duration},
    ui::Rustgram,
};
use gpui::{
    AnyElement, Bounds, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Stateful, Window, canvas, div, fill, img, point, prelude::*, px, size,
};
use std::{
    cell::Cell,
    f32::consts::TAU,
    rc::Rc,
    time::{Duration, Instant},
};

/// historySendSize: the button at the right of the field, and the bar is as tall
const SEND: (f32, f32) = (44., 46.);
/// historySendRight
const SEND_RIGHT: f32 = 2.;
/// historyRecordMainBlobMinRadius and MaxRadius: the circle around the button
const MAIN: (f32, f32) = (23., 37.);
/// historyRecordLockShowDuration
const LOCK_SHOW: u64 = 150;
/// kAnimationThreshold: how far the lock swings by itself, to show the way
const SWING: f32 = 0.35;
/// historyRecordWaveformBgMargins: left, top, right, bottom
const HEARD: [f32; 4] = [5., 8., 5., 9.];

/// What the button at the right of the field shows (SendButton::Type)
#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Voice,
    Round,
    Send,
    Save,
}

impl Face {
    /// Its icon, the colour of it and its side
    fn look(self) -> (&'static str, &'static str, f32) {
        match self {
            Face::Voice => ("chat_input_record", "historyComposeIconFg", 40.),
            Face::Round => ("chat_input_video", "historyComposeIconFg", 40.),
            Face::Send => ("chat_input_send", "historySendIconFg", 24.),
            Face::Save => ("chat_input_save", "historySendIconFg", 24.),
        }
    }
}

/// Where a number is on its way to `to`, asked while drawing, and whether it
/// still moves.
fn glide(run: &Cell<Run>, to: f32, ms: u64) -> (f32, bool) {
    let mut now = run.get();
    let shown = now.step(to, ms, Instant::now());
    run.set(now);
    shown
}

/// The recording in progress and the button that controls it.
pub struct Recordings {
    /// Whether the button records round messages
    circle: bool,
    /// Where the button was pressed, while it is held
    held: Option<Point<Pixels>>,
    /// Changes with every press
    number: u64,
    pub current: Option<Current>,
    /// What the button at the right of the field shows and what it showed
    /// before, and how far the one has taken the place of the other
    face: Cell<(Face, Face)>,
    turn: Cell<Run>,
    /// Where the bar of the recording was drawn last
    place: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for Recordings {
    fn default() -> Self {
        Self {
            circle: false,
            held: None,
            number: 0,
            current: None,
            face: Cell::new((Face::Voice, Face::Voice)),
            turn: Cell::new(Run::at(1.)),
            place: Rc::default(),
        }
    }
}

pub struct Current {
    recorder: Recorder,
    chat: i64,
    reply_to: Option<Message>,
    /// Stopped; the file is being completed
    done: bool,
    /// When it began, for the red dot
    start: Instant,
    /// How much of the bar is seen (showAnimation)
    seen: Cell<Run>,
    /// It was asked to go: whether what was recorded is sent once nothing is seen
    leaving: Option<bool>,
    /// Whether the pointer is in the bar or on the button (inField), and how
    /// far the colours have followed (activeAnimation)
    inside: bool,
    active: Cell<Run>,
    lock: Lock,
    /// What was recorded so far, while the recording waits (ListenWrap), and
    /// whether it is still wanted; showListenAnimation follows
    heard: Option<Heard>,
    listens: bool,
    listening: Cell<Run>,
    /// The big button turns from the microphone into «Send» (stateChangedAnimation)
    flip: Cell<Run>,
    /// The bar has the keys while it is there: Enter and the space bar are
    /// its own. Whether it has asked for them yet.
    focus: FocusHandle,
    focused: Cell<bool>,
}

struct Lock {
    /// showLockAnimation
    shown: Cell<Run>,
    /// How far the pointer has pulled it up (cursorProgress), whether the
    /// pointer holds it, and the slow swing that shows the way (frameCounter)
    pulled: f32,
    caught: bool,
    swing: f32,
    /// How far it is closed and how far it is to be: a pull that begins far
    /// up closes it in universalDuration (lockEnderAnimation)
    closed: Cell<Run>,
    to: f32,
    /// lockToStopAnimation
    stop: Cell<Run>,
}

impl Lock {
    fn new(closed: f32) -> Self {
        Self {
            shown: Cell::new(Run::at(0.)),
            pulled: 0.,
            caught: false,
            swing: 0.,
            closed: Cell::new(Run::at(closed)),
            to: closed,
            stop: Cell::new(Run::at(0.)),
        }
    }

    fn closed(&self) -> (f32, bool) {
        glide(&self.closed, self.to, UNIVERSAL_DURATION)
    }

    /// isLocked: closed for good, the button need not be held any more
    fn locked(&self) -> bool {
        self.closed().0 >= 1.
    }

    fn close(&mut self) {
        (self.closed, self.to) = (Cell::new(Run::at(1.)), 1.);
    }

    /// The animation of startRecording and requestPaintProgress, `frames`
    /// frames later: the pointer holds the lock once it has pulled it over
    /// the threshold, and until then the lock swings up to there and back.
    fn pass(&mut self, frames: f32) {
        let (closed, closing) = self.closed();
        if closed >= 1. || closing {
            return;
        }
        if self.pulled > SWING {
            self.caught = true;
        }
        if self.caught && self.pulled < 0.01 {
            (self.caught, self.swing) = (false, 0.);
        }
        let want = if self.caught {
            self.pulled
        } else {
            let share = (1. - (self.swing % TAU).cos()) / 2.;
            self.swing += 0.01 * frames;
            self.pulled + (SWING - self.pulled) * share
        };
        if closed != 0. || want <= 0.3 {
            self.closed = Cell::new(Run::at(want));
        }
        self.to = want;
    }
}

struct Heard {
    recording: Recording,
    /// What plays it, while it is listened to
    player: Playing,
}

impl Current {
    fn new(recorder: Recorder, chat: i64, reply_to: Option<Message>, locked: bool, focus: FocusHandle) -> Self {
        Self {
            focus,
            focused: Cell::new(false),
            recorder,
            chat,
            reply_to,
            done: false,
            start: Instant::now(),
            seen: Cell::new(Run::at(0.)),
            leaving: None,
            inside: true,
            active: Cell::new(Run::at(1.)),
            lock: Lock::new(if locked { 1. } else { 0. }),
            heard: None,
            listens: false,
            listening: Cell::new(Run::at(0.)),
            flip: Cell::new(Run::at(0.)),
        }
    }

    /// How far what was recorded has taken the place of the recording
    fn listening(&self) -> f32 {
        let wanted = self.listens && self.heard.is_some();
        let ms = if wanted { UNIVERSAL_DURATION } else { 2 * UNIVERSAL_DURATION };
        glide(&self.listening, if wanted { 1. } else { 0. }, ms).0
    }
}

impl Rustgram {
    fn press_record(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.recordings.current.is_some() || !self.can_write() {
            return;
        }
        self.recordings.held = Some(at);
        self.recordings.number += 1;
        let number = self.recordings.number;
        cx.spawn(async move |this, cx| {
            // _startTimer.callOnce(st::universalDuration)
            cx.background_executor().timer(Duration::from_millis(UNIVERSAL_DURATION)).await;
            let _ = this.update(cx, |this, cx| {
                if this.recordings.number == number && this.recordings.held.is_some() {
                    this.begin_recording(false, cx);
                }
            });
        })
        .detach();
    }

    /// Records without the button being held, a voice message or a round
    /// one: startRecordingAndLock. The button stays what it was made here.
    pub fn record_and_lock(&mut self, circle: bool, cx: &mut Context<Self>) {
        if self.recordings.current.is_some() || !self.can_write() {
            return;
        }
        // A press that still waits to become a hold is no hold any more.
        (self.recordings.held, self.recordings.circle) = (None, circle);
        self.recordings.number += 1;
        self.begin_recording(true, cx);
    }

    fn begin_recording(&mut self, locked: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        self.stop_playing(cx);
        self.panel.open = false;
        let circle = self.recordings.circle;
        // The made-up chats never touch the microphone or the camera.
        let recorder = if self.td.is_some() {
            Recorder::start(circle, outgoing())
        } else {
            Recorder::pretend(circle, outgoing())
        };
        self.show_recording(chat, circle, cx);
        let reply_to = self.reply_to.take();
        self.recordings.current = Some(Current::new(recorder, chat, reply_to, locked, cx.focus_handle()));
        let number = self.recordings.number;
        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let passed = std::mem::replace(&mut last, Instant::now()).elapsed();
                let goes_on = this.update(cx, |this, cx| {
                    this.recordings.number == number && this.follow_recorder(passed, cx)
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Takes over what the recorder has made in the time that has passed.
    /// False when it is over.
    fn follow_recorder(&mut self, passed: Duration, cx: &mut Context<Self>) -> bool {
        let held = self.recordings.held.is_some();
        let Some(current) = &mut self.recordings.current else { return false };
        let (old, result) = current.recorder.poll();
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
        // What was recorded has been written, to be listened to.
        if current.heard.is_none() && current.recorder.paused()
            && let Some(recording) = current.recorder.heard.clone()
        {
            (current.heard, current.listens) = (Some(Heard { recording, player: Playing::default() }), true);
        }
        if !current.listens && current.listening() <= 0. {
            current.heard = None;
        }
        if let Some(heard) = &current.heard {
            let mut playing = heard.player.borrow_mut();
            let over = playing.as_mut().is_some_and(|player| {
                player.poll();
                player.state.ended || player.state.failed
            });
            if over {
                *playing = None;
            }
        }
        // The lock is only pulled while the button is held and something is heard.
        if held && current.recorder.seconds > 0. && !glide(&current.lock.shown, 1., LOCK_SHOW).1 {
            current.lock.pass(passed.as_secs_f32() * 60.);
        }
        if let Some(send) = current.leaving.filter(|_| !current.done)
            && glide(&current.seen, 0., UNIVERSAL_DURATION).0 <= 0.
        {
            if !send {
                self.cancel_recording(cx);
                return false;
            }
            current.done = true;
            current.recorder.finish();
        }
        cx.notify();
        let Some(result) = result else { return true };
        let Some(mut current) = self.recordings.current.take() else { return false };
        self.recordings.held = None;
        if let Some(shown) = current.recorder.shown.take() {
            cx.drop_image(shown, None);
        }
        match result {
            Ok(Some(recording)) if current.leaving != Some(false) => {
                self.send_recording(current.chat, recording, current.reply_to, cx);
            }
            Ok(Some(recording)) => {
                let _ = std::fs::remove_file(recording.path);
            }
            Ok(None) => self.notify_user(t("lng_record_hold_tip").into(), cx),
            Err(error) => {
                eprintln!("record: {error:#}");
                let text = match error.to_string().as_str() {
                    "no camera" => t("lng_record_video_problem"),
                    _ => t("lng_record_audio_problem"),
                };
                self.notify_user(text.into(), cx);
            }
        }
        false
    }

    /// Ends the recording at once, without sending anything.
    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        self.recordings.held = None;
        self.recordings.number += 1;
        // Dropping the recorder stops it and deletes the file.
        if let Some(mut current) = self.recordings.current.take() {
            if let Some(shown) = current.recorder.shown.take() {
                cx.drop_image(shown, None);
            }
            self.reply_to = current.reply_to.take().or(self.reply_to.take());
            cx.notify();
        }
    }

    /// stop and hideAnimated: the bar goes away, and then what was recorded
    /// is sent or thrown away.
    fn leave_recording(&mut self, send: bool, cx: &mut Context<Self>) {
        if let Some(current) = self.recordings.current.as_mut().filter(|c| c.leaving.is_none() && !c.done) {
            current.leaving = Some(send);
            if let Some(heard) = &current.heard {
                *heard.player.borrow_mut() = None;
            }
            cx.notify();
        }
    }

    /// The closed lock was clicked: the recording waits and can be listened
    /// to, or goes on.
    fn pause_recording(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.recordings.current.as_mut().filter(|c| c.leaving.is_none() && !c.done) else {
            return;
        };
        if current.heard.is_some() && current.listens {
            if let Some(heard) = &current.heard {
                *heard.player.borrow_mut() = None;
            }
            current.listens = false;
            current.recorder.resume();
        } else if current.heard.is_none() {
            current.recorder.pause();
        }
        cx.notify();
    }

    /// Plays what was recorded, or lets it wait.
    fn play_recorded(&mut self, cx: &mut Context<Self>) {
        let Some(heard) = self.recordings.current.as_ref().and_then(|current| current.heard.as_ref()) else {
            return;
        };
        let mut playing = heard.player.borrow_mut();
        match playing.as_ref() {
            Some(player) => player.toggle(),
            None => *playing = Some(Player::start(Track::default(), heard.recording.path.clone())),
        }
        cx.notify();
    }

    /// Enter and the space bar while something is recorded, as the filters
    /// of the keys in history_view_voice_record_bar.cpp take them: Enter
    /// sends what the closed lock holds, the space bar plays what waits.
    fn record_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(current) = &self.recordings.current else { return false };
        match key {
            "space" if current.heard.is_some() => self.play_recorded(cx),
            "enter" if current.lock.locked() => self.leave_recording(true, cx),
            _ => return false,
        }
        true
    }

    /// The mouse moved anywhere in the window.
    pub fn move_record(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.recordings.held.is_none() {
            return;
        }
        let bar = self.recordings.place.get();
        let Some(current) = &mut self.recordings.current else { return };
        if current.lock.locked() || current.done || current.leaving.is_some() {
            return;
        }
        // If the release was missed, the recording must not depend on it.
        if event.pressed_button != Some(MouseButton::Left) {
            current.lock.close();
            self.recordings.held = None;
            return cx.notify();
        }
        // inCircle of the button, whose middle is that of the button of the field
        let middle = point(bar.right() - px(SEND_RIGHT + SEND.0 / 2.), bar.top() + px(SEND.1 / 2.));
        let (dx, dy) = ((event.position.x - middle.x).as_f32().abs(), (event.position.y - middle.y).as_f32().abs());
        let on_button = dx <= MAIN.1 && dy <= MAIN.1 && dx * dx + dy * dy <= MAIN.1 * MAIN.1;
        current.inside = bar.contains(&event.position) || on_button;
        // calcLockProgress: a pull back down does not open it again
        let pull = ((bar.top() - event.position.y).as_f32() / record_lock::SIZE.1).clamp(0., 1.);
        if pull > 0. && current.recorder.seconds > 0. {
            current.lock.pulled = pull;
        }
        cx.notify();
    }

    /// The button was released anywhere in the window.
    pub fn release_record(&mut self, cx: &mut Context<Self>) {
        if self.recordings.held.take().is_none() {
            return;
        }
        match &self.recordings.current {
            Some(current) if current.lock.locked() => {}
            Some(current) => self.leave_recording(current.inside, cx),
            None => {
                // Too short for holding: a click.
                self.recordings.number += 1;
                self.recordings.circle = !self.recordings.circle;
                let text = if self.recordings.circle { "lng_record_video_tip" } else { "lng_record_voice_tip" };
                self.notify_user(t(text).into(), cx);
            }
        }
    }

    fn send_recording(
        &mut self,
        chat: i64,
        recording: Recording,
        reply_to: Option<Message>,
        cx: &mut Context<Self>,
    ) {
        if self.td.is_some() {
            self.post_recording(chat, recording, reply_to.map(|m| m.id), cx);
            return;
        }
        let file = 1000 + self.files.len() as i32;
        let size = std::fs::metadata(&recording.path).map_or(0, |meta| meta.len() as i64);
        Rc::make_mut(&mut self.files).insert(file, recording.path);
        let seconds = recording.seconds;
        let (media, card) = match recording.kind {
            Kind::Voice { shape } => {
                (None, Some(Card { file, size, kind: CardKind::Voice { seconds, shape, heard: true } }))
            }
            Kind::Circle { .. } => {
                let media = Media {
                    kind: MediaKind::Circle,
                    label: "Видеосообщение".into(),
                    file: 0,
                    full: 0,
                    thumb: 0,
                    motion: Some(file),
                    clip: Some(Clip { file, seconds }),
                    width: 400.,
                    height: 400.,
                    preview: None,
                    veiled: false,
                };
                (Some(media), None)
            }
        };
        self.add_demo_message(chat, String::new(), media, card, reply_to);
        cx.notify();
    }

    /// The sign of the button at the right of the field. send_button.cpp:
    /// the old one shrinks to a fifth and fades while the new one grows, in
    /// universalDuration.
    pub fn field_face(&self, face: Face, scale: f32, window: &mut Window) -> Div {
        let (shown, _) = self.recordings.face.get();
        if shown != face {
            self.recordings.face.set((face, shown));
            self.recordings.turn.set(Run::at(0.));
        }
        let (now, before) = self.recordings.face.get();
        let (turn, moving) = glide(&self.recordings.turn, 1., UNIVERSAL_DURATION);
        if moving {
            window.request_animation_frame();
        }
        let sign = |face: Face, part: f32, solid: f32| {
            let (name, color, side) = face.look();
            let sign = icon(name, c(color), scale).w(px(side * part)).h(px(side * part));
            div().absolute().inset_0().flex().items_center().justify_center().opacity(solid).child(sign)
        };
        div()
            .absolute()
            .inset_0()
            .when(turn < 1., |el| el.child(sign(before, 1. - 0.8 * turn, 1. - turn)))
            .child(sign(now, 0.2 + 0.8 * turn, turn))
    }

    /// The button at the right of an empty composer.
    pub fn record_button(&self, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let face = if self.recordings.circle { Face::Round } else { Face::Voice };
        div()
            .id("record")
            .relative()
            .flex_none()
            .w(px(SEND.0))
            .h(px(SEND.1))
            .mr(px(SEND_RIGHT))
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
            .child(self.field_face(face, scale, window))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press_record(event.position, cx)
                }),
            )
    }

    /// The composer, with the bar of the recording over it while something
    /// is recorded. The bar comes and goes in universalDuration; in between
    /// the composer is not there at all.
    pub fn record_over(&self, field: Div, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(current) = &self.recordings.current else { return field.into_any_element() };
        // The dot, the shapes around the button and the lock all move.
        window.request_animation_frame();
        if !current.focused.replace(true) {
            window.focus(&current.focus, cx);
        }
        let (seen, _) = glide(&current.seen, if current.leaving.is_some() { 0. } else { 1. }, UNIVERSAL_DURATION);
        let under = if seen >= 1. { div().flex_none().h(px(SEND.1)) } else { field };
        let bar = self.record_bar(current, seen, scale, window, cx);
        div().relative().flex_none().child(under).child(bar).into_any_element()
    }

    fn record_bar(&self, current: &Current, seen: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let recorder = &current.recorder;
        let goes = current.leaving.is_none() && !current.done;
        let locked = current.lock.locked();
        let active = match locked {
            true => 1.,
            false => glide(&current.active, if current.inside { 1. } else { 0. }, UNIVERSAL_DURATION).0,
        };
        let listen = current.listening();
        // showListenAnimationRatio: what was recorded comes slowly at first
        let covered = if current.listens { listen * listen } else { listen };
        let solid = seen.min(1. - covered);
        let (closed, _) = current.lock.closed();
        let (stop, _) = glide(&current.lock.stop, if locked { 1. } else { 0. }, UNIVERSAL_DURATION);
        let (lock_shown, _) = glide(&current.lock.shown, if goes { 1. } else { 0. }, LOCK_SHOW);
        let (flip, _) = glide(&current.flip, if locked { 1. } else { 0. }, 2 * UNIVERSAL_DURATION);
        let place = self.recordings.place.clone();
        let wide = place.get().size.width.as_f32();

        // drawRedCircle: it fades away and comes back, a sine of 400 ms
        let blink = match anim::STILL.load(std::sync::atomic::Ordering::Relaxed) {
            true => 0.,
            false => (current.start.elapsed().as_secs_f32() / 0.4).sin().abs(),
        };
        let dot = (5. * seen).floor();
        let tenths = (recorder.seconds * 10.) as i32;
        let time = format!("{},{}", duration(tenths / 10), tenths % 10);
        let time_wide = crate::ui::measure("100:00,0", 4000., FontWeight::NORMAL, window).0.ceil();
        // drawMessage: it takes the colour of the button while the pointer is outside
        let hint = anim::mix(c("historySendIconFg"), c("windowSubTextFg"), active);
        let recording = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .opacity(solid)
            .child(
                div()
                    .absolute()
                    .left(px(23. - dot))
                    .top(px(23. - dot))
                    .size(px(2. * dot))
                    .rounded_full()
                    .bg(c("attentionButtonFg"))
                    .opacity(1. - blink),
            )
            // historyRecordSignalRadius, historyRecordDurationSkip
            .child(div().flex_none().ml(px(18. + 10. + 12.)).w(px(time_wide)).text_color(c("historyComposeAreaFg")).child(time))
            .child(
                // historyRecordTextLeft and Right
                div().flex_1().min_w_0().ml(px(15.)).mr(px(25. + SEND.0)).flex().justify_center().child(
                    div()
                        .max_w(px(210.)) // historyRecordTextWidthForWrap
                        .text_center()
                        .text_color(hint)
                        .opacity(1. - stop)
                        .child(t("lng_record_cancel")),
                ),
            )
            .when(locked && stop > 0., |el| {
                // CancelButton, historyRecordCancelButtonWidth wide in the middle of the bar
                el.child(
                    div().absolute().inset_0().flex().justify_center().child(
                        div()
                            .id("cancel-record")
                            .relative()
                            .w(px(100.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .opacity(stop)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("historySendIconFg"))
                            .child(anim::ripple_of("ripple", anim::Shape::Circle(50.), "lightButtonBgRipple"))
                            .child(t("lng_selected_clear"))
                            .on_click(cx.listener(|this, _, _, cx| this.leave_recording(false, cx))),
                    ),
                )
            });

        // VoiceRecordButton: the circle grows with the bar and goes while
        // what was recorded is listened to; it is red while a release cancels.
        let show = seen * (1. - listen);
        let color = anim::mix(c("attentionButtonFg"), c("windowBgActive"), active);
        let look = blobs::Look { level: recorder.level, color, outer: show, main: Some(MAIN), moving: goes };
        let turned = (1. + (TAU * flip).cos()) / 2.;
        let (name, side, shift) = match (flip >= 0.5, recorder.circle) {
            // historyRecordSendIconPosition
            (true, _) => ("chat_input_send", 24., 2.),
            (false, true) => ("chat_input_video", 40., 0.),
            (false, false) => ("chat_input_record", 40., 0.),
        };
        let sign = icon(name, c("windowFgActive"), scale).w(px(side * turned)).h(px(side * turned));
        let button = div()
            .absolute()
            .right(px(SEND_RIGHT + SEND.0 / 2. - 50.))
            .top(px(SEND.1 / 2. - 50.))
            .size(px(100.))
            .child(blobs("record-blobs", &blobs::RECORD, look).absolute().size_full())
            .child(
                div().absolute().inset_0().pl(px(2. * shift)).flex().items_center().justify_center().opacity(show).child(sign),
            )
            .when(locked && goes && current.heard.is_none(), |el| {
                el.child(
                    div()
                        .id("record-send")
                        .absolute()
                        .left(px(50. - MAIN.1))
                        .top(px(50. - MAIN.1))
                        .size(px(2. * MAIN.1))
                        .rounded_full()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.leave_recording(true, cx))),
                )
            });

        let look = record_lock::Look { closed, stop, input: listen, circle: recorder.circle };
        let (plate_top, _) = record_lock::plate(look);
        let lock = div()
            .absolute()
            // It comes in from beyond the right edge.
            .right(px(-record_lock::SIZE.0 + (record_lock::SIZE.0 + record_lock::PLACE.0) * lock_shown))
            .top(px(-record_lock::PLACE.1 - record_lock::SIZE.1))
            .child(lock(look, scale))
            // Round messages cannot wait, see `Recorder::pause`.
            .when(stop >= 1. && goes && !recorder.circle, |el| {
                el.child(
                    div()
                        .id("record-lock")
                        .absolute()
                        .left(px(4.))
                        .top(px(plate_top + 4.))
                        .size(px(40.))
                        .rounded_full()
                        .cursor_pointer()
                        .child(anim::ripple_of("ripple", anim::Shape::Circle(18.), "historyToDownBgRipple"))
                        .on_click(cx.listener(|this, _, _, cx| this.pause_recording(cx))),
                )
            });

        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(SEND.1))
            .when(seen > 0., |el| el.occlude())
            .track_focus(&current.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.record_key(&event.keystroke.key, cx) {
                    cx.stop_propagation();
                }
            }))
            .bg(c("historyComposeAreaBg").opacity(seen))
            .text_size(px(13.)) // historyRecordFont
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .when(solid > 0., |el| el.child(recording))
            .children(current.heard.as_ref().filter(|_| listen > 0.).map(|heard| {
                self.record_heard(heard, listen, current.listens, wide, goes, scale, cx)
            }))
            .when(lock_shown > 0., |el| el.child(lock))
            .when(show > 0., |el| el.child(button))
    }

    /// ListenWrap: what was recorded, with its shape, a button that plays
    /// it, one that deletes it and the one that sends it. `shown` is how far
    /// it has come, or is still there while the recording goes on again.
    #[allow(clippy::too_many_arguments)]
    fn record_heard(
        &self,
        heard: &Heard,
        shown: f32,
        comes: bool,
        wide: f32,
        goes: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mix = |from: f32, to: f32, t: f32| from + (to - from) * t;
        // It grows out of the button towards the one that deletes; going, it
        // only narrows a little and fades.
        let grown = if comes { shown } else { 1. };
        let narrowed = if comes { 0. } else { mix(50., 0., shown) }; // kHideWaveformBgOffset
        let tall = SEND.1 - HEARD[1] - HEARD[3];
        let left = HEARD[0] + mix((wide - 10. - tall).max(SEND.0), SEND.0, grown) - narrowed;
        let right = HEARD[2] + mix(10., SEND.0, grown) + narrowed;
        let playing = heard.player.borrow();
        let player = playing.as_ref();
        let progress = player.map_or(0., Player::progress);
        let paused = player.is_none_or(|player| player.state.paused);
        let Kind::Voice { shape } = &heard.recording.kind else { return div() };
        let bars = voice::wide_bars(shape, (wide - left - right - 2. * (7. + 10.)).max(0.));
        let fg = c("windowFgActive");
        let wave = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let played = (bounds.size.width.as_f32() * progress).round();
                for (i, bar) in bars.iter().enumerate() {
                    // historyRecordWaveformBar and msgWaveformSkip, between msgWaveformMin and Max
                    let (x, height) = (i as f32 * 4., 3. + bar);
                    let mut part = |from: f32, to: f32, color: gpui::Hsla| {
                        if to > from {
                            let at = bounds.origin + point(px(from), px((17. - height) / 2.));
                            window.paint_quad(fill(Bounds::new(at, size(px(to - from), px(height))), color));
                        }
                    };
                    let edge = played.clamp(x, x + 3.);
                    part(x, edge, fg);
                    part(edge, x + 3., fg.opacity(0.7)); // historyRecordWaveformInactiveAlpha
                }
            },
        );
        let send = div()
            .id("send-recorded")
            .absolute()
            .right(px(SEND_RIGHT))
            .top_0()
            .w(px(SEND.0))
            .h(px(SEND.1))
            .flex()
            .items_center()
            .justify_center()
            .opacity(shown)
            .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
            .child(icon("chat_input_send", c("historySendIconFg"), scale).w(px(24. * (0.2 + 0.8 * shown))).h(px(24. * (0.2 + 0.8 * shown))))
            .when(goes && comes, |el| {
                el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.leave_recording(true, cx)))
            });
        div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .child(
                // historyRecordDelete
                div()
                    .id("delete-recorded")
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(SEND.0))
                    .h(px(SEND.1))
                    .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                    .child(icon("recorded_delete", c("historyComposeIconFg"), scale).absolute().left(px(10.)).top(px(11.)))
                    .when(goes && comes && shown >= 1., |el| {
                        el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.leave_recording(false, cx)))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .right(px(right))
                    .top(px(HEARD[1]))
                    .h(px(tall))
                    .rounded(px(7.)) // historyRecordWaveformBgRadius
                    .bg(c("historySendIconFg").opacity(0.6)) // historyRecordWaveformOutsideAlpha
                    .overflow_hidden()
                    .child(
                        // Inside the corners and historyRecordTrimHandleWidth
                        div()
                            .absolute()
                            .left(px(7. + 10.))
                            .right(px(7. + 10.))
                            .top(px((tall - 17.) / 2.))
                            .h(px(17.))
                            .child(wave.absolute().size_full())
                            .when(player.is_some(), |el| el.child(seek_area(0, &heard.player, false))),
                    )
                    .child(
                        div().absolute().inset_0().flex().items_center().justify_center().child(
                            // The play button and the length: historyRecordCenterControl
                            div()
                                .id("play-recorded")
                                .flex_none()
                                .h(px(18.))
                                .px(px(4.))
                                .rounded(px(9.))
                                .bg(c("historySendIconFg"))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_color(fg)
                                .child(
                                    div().size(px(18.)).flex().items_center().justify_center().child(
                                        icon(if paused { "player_player_play" } else { "player_player_pause" }, fg, scale)
                                            .w(px(24. * 0.6))
                                            .h(px(24. * 0.6)),
                                    ),
                                )
                                .child(div().ml(px(2.)).whitespace_nowrap().child(duration(heard.recording.seconds)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, _, cx| this.play_recorded(cx))),
                        ),
                    ),
            )
            .child(send)
    }

    /// What the camera sees, over the chat.
    pub fn record_preview(&self) -> Option<Div> {
        let recorder = &self.recordings.current.as_ref().filter(|r| r.recorder.circle)?.recorder;
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(c("layerBg"))
                .child(
                    div()
                        .relative()
                        .size(px(CIRCLE))
                        .rounded(px(CIRCLE / 2.))
                        .bg(c("windowBg"))
                        .children(
                            recorder
                                .shown
                                .clone()
                                .map(|frame| img(frame).size_full().rounded(px(CIRCLE / 2.))),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .size_full()
                                .child(ring((recorder.seconds / LONGEST_CIRCLE).min(1.))),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_swings_until_the_pointer_takes_it_and_closes_at_the_top() {
        let mut lock = Lock::new(0.);
        assert!(!lock.locked());
        // Left alone it opens a little towards the threshold and comes back.
        (0..314).for_each(|_| lock.pass(1.));
        let (half, _) = lock.closed();
        assert!((half - SWING).abs() < 0.01, "{half}");
        (0..314).for_each(|_| lock.pass(1.));
        assert!(lock.closed().0 < 0.01);
        // Pulled over the threshold it follows the pointer, also back down.
        lock.pulled = 0.6;
        lock.pass(1.);
        assert!(lock.caught && lock.closed().0 == 0.6);
        lock.pulled = 0.2;
        lock.pass(1.);
        assert_eq!(lock.closed().0, 0.2);
        // At the top it is closed for good.
        lock.pulled = 1.;
        lock.pass(1.);
        assert!(lock.locked());
        lock.pulled = 0.2;
        lock.pass(1.);
        assert!(lock.locked());
    }
}
