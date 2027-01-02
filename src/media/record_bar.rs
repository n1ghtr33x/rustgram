//! The microphone button and what stands in the place of the composer while
//! recording: history_view_voice_record_bar.cpp, history_view_voice_record_button.cpp
//! and send_button.cpp of Telegram Desktop.
//!
//! A click switches between voice and round messages, and holding the button
//! records. Releasing it sends, releasing it outside the bar cancels, and
//! moving up closes the lock, which lets go of the button without stopping.
//! A closed lock lets the recording wait, to be listened to, to be cut and to
//! go on.

use crate::{
    kit::anim::{self, Run, UNIVERSAL_DURATION},
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    media::attach::outgoing,
    media::blobs::{self, blobs},
    kit::boxes::Dialog,
    media::playback::{Playing, preview_ring, ring, seek_area},
    media::player::{Player, Track},
    media::player_bar,
    media::record::{self, Kind, LONGEST_CIRCLE, Recorder, Recording},
    media::record_lock::{self, lock},
    media::record_trim::{self, strip},
    media::voice,
    messages::quotes::Replied,
    telegram::requests::thread_of,
    messages::later::How,
    telegram::model::{Card, CardKind, ChatKind, Clip, Media, MediaKind, Message, duration},
    ui::{Rustgram, Thread},
};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, Div, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, RenderImage, Stateful, Window, canvas, div, img,
    point, prelude::*, px,
};
use std::{
    cell::Cell,
    f32::consts::TAU,
    rc::Rc,
    sync::Arc,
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
/// _side of round_video_recorder.cpp, and kMinScale: how small it comes
const PREVIEW: f32 = 300.;
const COMES: f32 = 0.7;
/// How long the word about «Play once» stays after a click (kTimeout)
const TOLD: Duration = Duration::from_millis(3000);
/// How often the others are told that something is recorded: they forget it
/// after a little more
const TELL: Duration = Duration::from_secs(5);
/// A shorter press is a click (checkTipRequired): the bar comes after
/// universalDuration, and kMinSamples have to fit in after that. Something is
/// captured once the bar has come and until it has gone again.
const CLICK: Duration = Duration::from_millis(UNIVERSAL_DURATION + (record::SHORTEST * 1000.) as u64);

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
    /// When the button was pressed last
    pressed: Option<Instant>,
    /// The bar had the keys, which go back to the field with it
    had_keys: Cell<bool>,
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
            pressed: None,
            had_keys: Cell::new(false),
        }
    }
}

pub struct Current {
    recorder: Recorder,
    /// Where it is sent, wherever the user is by then
    chat: i64,
    thread: Option<Thread>,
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
    /// Without a sound or at another time, as the menu of the button says
    how: How,
    /// It can be listened to only once (TTLButton): whether it is so, how far
    /// the button shows it, and when it was clicked
    once: bool,
    once_shown: Cell<Run>,
    once_told: Option<Instant>,
    /// When the others were told last that something is recorded
    told: Instant,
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
    /// How long it is, more exactly than the recording says
    seconds: f32,
    /// What plays it, while it is listened to
    player: Playing,
    /// What shows a round message over and over without a sound until then
    silent: Option<Playing>,
    /// Small pictures of it, as they are drawn
    pictures: Vec<Arc<RenderImage>>,
    /// The part of it that is kept, and the handle that is held: the first
    /// one or the last
    trim: (f32, f32),
    held: Option<bool>,
    /// Whether the length fits into the button that plays (_controlWidthAnimation)
    label: Cell<Run>,
}

impl Heard {
    fn new(recording: Recording, seconds: f32) -> Self {
        let (silent, pictures) = match &recording.kind {
            Kind::Voice { .. } => (None, Vec::new()),
            Kind::Circle { thumbs, .. } => {
                let player = Player::start(Track::default(), recording.path.clone());
                player.mute(true);
                (Some(player), thumbs.iter().map(record::drawable).collect())
            }
        };
        let silent = silent.map(|player| Rc::new(std::cell::RefCell::new(Some(player))));
        let label = Cell::new(Run::at(1.));
        Self { recording, seconds, player: Playing::default(), silent, pictures, trim: (0., 1.), held: None, label }
    }

    /// The part that is kept, unless that is everything
    fn cut(&self) -> Option<record::Cut> {
        (self.trim != (0., 1.)).then_some(self.trim)
    }

    /// Nothing is heard or shown any more, and the file is let go of.
    fn stop(&self, cx: &mut App) {
        for playing in std::iter::once(&self.player).chain(&self.silent) {
            let player = playing.borrow_mut().take();
            if let Some(frame) = player.and_then(|mut player| player.shown.take()) {
                cx.drop_image(frame, None);
            }
        }
    }

    fn close(self, cx: &mut App) {
        self.stop(cx);
        self.pictures.into_iter().for_each(|picture| cx.drop_image(picture, None));
    }

    /// What is seen of the players, to know when it has changed
    fn looks(&self) -> [(usize, u32, bool, bool); 2] {
        let look = |playing: &Playing, silent: bool| {
            playing.borrow().as_ref().map_or((0, 0, true, false), |player| {
                let picture = player.shown.as_ref().map_or(0, |shown| Arc::as_ptr(shown) as usize);
                // Nothing tells how far the silent one has got but its picture.
                let progress = if silent { 0 } else { player.progress().to_bits() };
                (picture, progress, player.state.paused, true)
            })
        };
        [look(&self.player, false), self.silent.as_ref().map_or((0, 0, true, false), |silent| look(silent, true))]
    }

    /// Goes on with what plays, inside the part that is kept.
    fn follow(&self, cx: &mut App) {
        let (from, till) = self.trim;
        let mut over = false;
        for (playing, silent) in std::iter::once((&self.player, false)).chain(self.silent.iter().map(|p| (p, true))) {
            let mut playing = playing.borrow_mut();
            let Some(player) = playing.as_mut() else { continue };
            if let Some(old) = player.poll() {
                cx.drop_image(old, None);
            }
            let state = &player.state;
            let (first, last) = (from as f64 * state.duration, till as f64 * state.duration);
            let past = state.ended || (till < 1. && state.duration > 0. && state.position >= last);
            match (past, silent) {
                (true, true) if self.held.is_none() => {
                    player.again();
                    player.go_to(first);
                }
                (true, false) => over = true,
                _ if player.seeking.is_none() && self.held.is_none() && state.position < first - 0.2 => {
                    player.go_to(first)
                }
                _ => {}
            }
            over |= state.failed && !silent;
        }
        if over {
            let player = self.player.borrow_mut().take();
            if let Some(frame) = player.and_then(|mut player| player.shown.take()) {
                cx.drop_image(frame, None);
            }
        }
    }
}

/// What is done once a recording has been given up for it
type Then = Rc<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;

/// The question whether a recording is given up: showDiscardBox
#[derive(Clone)]
pub struct Discard {
    /// The recording that it is about
    number: u64,
    pub words: &'static str,
    /// What the button says that does it
    pub act: &'static str,
    then: Option<Then>,
}

impl Discard {
    /// The same question about something that is not a recording
    pub fn plain(
        words: &'static str,
        act: &'static str,
        then: impl Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>) + 'static,
    ) -> Self {
        Self { number: u64::MAX, words, act, then: Some(Rc::new(then)) }
    }
}

/// The words of the button that gives a recording up
const DISCARD: &str = "lng_record_lock_discard";

impl Current {
    fn new(recorder: Recorder, (chat, thread): (i64, Option<Thread>), locked: bool, focus: FocusHandle) -> Self {
        Self {
            thread,
            focus,
            focused: Cell::new(false),
            recorder,
            chat,
            how: How::default(),
            once: false,
            once_shown: Cell::new(Run::at(0.)),
            once_told: None,
            told: Instant::now(),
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

    /// Whether it waits to be listened to and everything has come to rest:
    /// then nothing is drawn anew until something changes.
    fn rests(&self) -> bool {
        let lock = &self.lock;
        let runs = [&self.seen, &self.listening, &self.flip, &self.once_shown, &lock.shown, &lock.closed, &lock.stop];
        let Some(heard) = self.heard.as_ref().filter(|_| self.listens && self.leaving.is_none()) else { return false };
        self.listening.get().rests_at(1.) && !runs.iter().any(|run| run.get().moves()) && !heard.label.get().moves()
    }

    /// The part that is kept when it ends now. What has been cut once is not
    /// cut again, though it is still seen while the recording goes on.
    fn cut(&self) -> Option<record::Cut> {
        self.heard.as_ref().filter(|_| self.listens).and_then(Heard::cut)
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
        (self.recordings.held, self.recordings.pressed) = (Some(at), Some(Instant::now()));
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
        self.show_recording(chat, Some(circle), cx);
        self.recordings.current = Some(Current::new(recorder, (chat, self.thread.clone()), locked, cx.focus_handle()));
        self.watch_recording(cx);
    }

    fn watch_recording(&mut self, cx: &mut Context<Self>) {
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
        // Something went wrong, and what was made before waits.
        if let Some(error) = current.recorder.trouble.take()
            && current.leaving != Some(false)
        {
            (self.recordings.held, current.leaving) = (None, None);
            current.lock.close();
            let chat = current.chat;
            self.show_recording(chat, None, cx);
            self.recording_failed(&error, cx);
        }
        let Some(current) = &mut self.recordings.current else { return false };
        let mut changed = !current.rests();
        // What was recorded has been written, to be listened to.
        if current.heard.is_none() && current.recorder.paused()
            && let Some(recording) = current.recorder.heard.clone()
        {
            (current.heard, current.listens) = (Some(Heard::new(recording, current.recorder.seconds)), true);
            changed = true;
        }
        if !current.listens && current.listening() <= 0. && let Some(heard) = current.heard.take() {
            heard.close(cx);
        }
        if let Some(heard) = &current.heard {
            let before = heard.looks();
            heard.follow(cx);
            changed |= heard.looks() != before;
        }
        // The word about «Play once» has been there long enough.
        if current.once_told.take_if(|at| at.elapsed() >= TOLD).is_some() {
            changed = true;
        }
        // The lock is only pulled while the button is held and something is heard.
        if held && current.recorder.seconds > 0. && !glide(&current.lock.shown, 1., LOCK_SHOW).1 {
            current.lock.pass(passed.as_secs_f32() * 60.);
        }
        if current.told.elapsed() > TELL && !current.recorder.paused() && current.leaving.is_none() {
            current.told = Instant::now();
            let (chat, circle) = (current.chat, current.recorder.circle);
            self.show_recording(chat, Some(circle), cx);
        }
        if changed {
            cx.notify();
        }
        // Without a button that is held or was locked nobody decides any more.
        if let Some(result) = result {
            self.recordings.held = None;
            if let Some(current) = self.recordings.current.take() {
                self.drop_recording(current, cx);
            }
            match result {
                Ok(Some(recording)) => recording.remove(),
                Ok(None) => {}
                Err(error) => self.recording_failed(&error, cx),
            }
            return false;
        }
        let Some(current) = &self.recordings.current else { return false };
        // recordUpdated: the longest there may be is listened to if the lock
        // is closed, and otherwise it goes as if the button was released.
        if current.recorder.full && !current.lock.locked() && current.leaving.is_none() {
            let inside = current.inside;
            self.recordings.held = None;
            self.leave_recording(inside, cx);
            return true;
        }
        match current.leaving {
            Some(send) if glide(&current.seen, 0., UNIVERSAL_DURATION).0 <= 0. => {
                if send { self.finish_recording(cx) } else { self.cancel_recording(cx) }
                false
            }
            _ => true,
        }
    }

    fn recording_failed(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        eprintln!("record: {error:#}");
        let text = match error.to_string().as_str() {
            "no camera" => t("lng_record_video_problem"),
            _ => t("lng_record_audio_problem"),
        };
        self.notify_user(text.into(), cx);
    }

    /// The pictures of a recording go, and the others hear that it is over.
    fn drop_recording(&mut self, mut current: Current, cx: &mut Context<Self>) -> Current {
        if let Some(heard) = current.heard.take() {
            heard.close(cx);
        }
        if let Some(shown) = current.recorder.shown.take() {
            cx.drop_image(shown, None);
        }
        self.show_recording(current.chat, None, cx);
        cx.notify();
        current
    }

    /// The bar has gone, and what was recorded is sent as soon as its file
    /// is complete, wherever the user is by then.
    fn finish_recording(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.recordings.current.take() else { return };
        self.recordings.held = None;
        self.recordings.number += 1;
        let (cut, chat) = (current.cut(), current.chat);
        let mut current = self.drop_recording(current, cx);
        current.recorder.finish(cut);
        let (reply_to, topic) = (self.take_reply(), self.topic(chat));
        let replied = match self.td {
            Some(_) => self.replied(chat, reply_to.as_ref().map(|message| message.id)),
            None => reply_to.as_ref().map(|message| Replied::Here(message.id, None)),
        };
        // Another offer may stand over the field before the file is ready.
        let offer = self.suggest_take(chat, cx);
        let place = (chat, thread_of(&topic));
        cx.spawn(async move |this, cx| {
            let result = loop {
                if let (_, Some(result)) = current.recorder.poll() {
                    break result;
                }
                if let Some(error) = current.recorder.trouble.take() {
                    let _ = this.update(cx, |this, cx| {
                        this.suggest_unsent(place, replied, offer, cx);
                        this.recording_back(current, &error, cx)
                    });
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(16)).await;
            };
            let _ = this.update(cx, |this, cx| {
                let recording = match result {
                    Ok(Some(recording)) => recording,
                    // Nothing goes, so what it was to answer is chosen still.
                    Ok(None) => return this.suggest_unsent(place, replied, offer, cx),
                    Err(error) => {
                        this.suggest_unsent(place, replied, offer, cx);
                        return this.recording_failed(&error, cx);
                    }
                };
                let Current { how, once, thread, .. } = current;
                let before = std::mem::replace(&mut this.how, how);
                if this.td.is_some() {
                    this.post_recording(chat, recording, topic, (replied, offer), once, cx);
                } else {
                    // It belongs where it was recorded.
                    let shown = std::mem::replace(&mut this.thread, thread);
                    let now = this.suggest.take(chat);
                    this.suggest.put(chat, offer);
                    this.add_demo_recording(chat, recording, reply_to, cx);
                    this.suggest.put(chat, now);
                    this.thread = shown;
                    this.rebuild();
                }
                this.how = before;
            });
        })
        .detach();
    }

    /// It could not be finished as it was asked to be. What there is waits
    /// again, if its chat is still open.
    fn recording_back(
        &mut self,
        old: Current,
        error: &anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        self.recording_failed(error, cx);
        let root = |thread: &Option<Thread>| thread.as_ref().map(|thread| (thread.chat, thread.root));
        let here = self.selected == Some(old.chat) && root(&self.thread) == root(&old.thread);
        if !here || self.recordings.current.is_some() {
            return;
        }
        self.recordings.number += 1;
        let (how, once) = (old.how, old.once);
        let back = Current::new(old.recorder, (old.chat, old.thread), true, old.focus);
        self.recordings.current = Some(Current { how, once, ..back });
        self.watch_recording(cx);
    }

    /// Ends the recording at once. Nothing is sent, unless it was to be sent
    /// already and only the bar has not gone yet: that goes to its own chat,
    /// so this comes before another one is opened.
    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if self.recordings.current.as_ref().is_some_and(|current| current.leaving == Some(true)) {
            return self.finish_recording(cx);
        }
        self.recordings.held = None;
        self.recordings.number += 1;
        // Dropping the recorder stops it and deletes the file.
        if let Some(current) = self.recordings.current.take() {
            self.drop_recording(current, cx);
        }
    }

    /// stop and hideAnimated: the bar goes away, and then what was recorded
    /// is sent or thrown away.
    fn leave_recording(&mut self, send: bool, cx: &mut Context<Self>) {
        if let Some(current) = self.recordings.current.as_mut().filter(|c| c.leaving.is_none()) {
            current.leaving = Some(send);
            if let Some(heard) = &current.heard {
                *heard.player.borrow_mut() = None;
            }
            cx.notify();
        }
    }

    /// Sends what waits to be listened to in some way, as the menu of its
    /// button says. False if nothing does.
    pub fn send_recorded(&mut self, how: How, cx: &mut Context<Self>) -> bool {
        let Some(current) = self.recordings.current.as_mut().filter(|c| c.listens && c.leaving.is_none()) else {
            return false;
        };
        current.how = how;
        self.leave_recording(true, cx);
        true
    }

    /// preventsClose and showDiscardBox: whatever leads away from something
    /// that is recorded asks first, and goes on with `then`. False if there
    /// is nothing to ask about. A button that is still held asks nothing:
    /// releasing it would send what the question is about.
    pub fn record_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        // The frame with the question in it takes the way to what is opened next.
        let way = self.sections.next;
        let then = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.sections.next = way;
            then(this, window, cx);
        };
        self.ask_discard(Some(Rc::new(then)), window, cx)
    }

    fn ask_discard(&mut self, then: Option<Then>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let holds = self.recordings.held.is_some();
        let Some(current) = self.recordings.current.as_ref().filter(|c| c.leaving.is_none() && !holds) else {
            // ChatWidget::preventsClose: a topic that waits for its first message
            let topic = self.thread.as_ref().and_then(|thread| thread.topic);
            let waits = topic == Some(crate::chats::forum::DRAFT) && self.forums.draft.is_some();
            let (Some(then), true) = (then, waits) else { return false };
            let then: Then = Rc::new(move |this, window, cx| {
                this.forums.draft = None;
                then(this, window, cx)
            });
            let number = self.recordings.number;
            let asked = Discard { number, words: "lng_forum_discard_sure", act: DISCARD, then: Some(then) };
            self.ask(Dialog::Discard(asked), window, cx);
            return true;
        };
        let words = match (current.heard.is_some(), current.recorder.circle) {
            (false, false) => "lng_record_lock_cancel_sure",
            (false, true) => "lng_record_lock_cancel_sure_round",
            (true, false) => "lng_record_listen_cancel_sure",
            (true, true) => "lng_record_listen_cancel_sure_round",
        };
        let number = self.recordings.number;
        self.ask(Dialog::Discard(Discard { number, words, act: DISCARD, then }), window, cx);
        true
    }

    /// Esc while something is recorded: HistoryWidget::escape
    pub fn record_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reply_to.is_some() && self.composer.read(cx).text().is_empty() && self.recordings.held.is_none() {
            self.reply_to = None;
            cx.notify();
        } else if !self.ask_discard(None, window, cx) {
            self.leave_recording(false, cx);
        }
    }

    /// The question was answered: the recording is given up.
    pub fn discard_recording(&mut self, asked: Discard, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.recordings.number == asked.number;
        match asked.then {
            Some(then) => {
                if same {
                    self.cancel_recording(cx);
                }
                then(self, window, cx);
            }
            None if same => self.leave_recording(false, cx),
            None => {}
        }
    }

    /// Whether the lock of a recording stands above the field, where the
    /// buttons that scroll the chat are otherwise (isLockPresent).
    pub fn record_covers(&self) -> bool {
        self.recordings.current.as_ref().is_some_and(|current| current.leaving.is_none())
    }

    /// The closed lock was clicked: the recording waits and can be listened
    /// to, or goes on.
    fn pause_recording(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.recordings.current.as_mut().filter(|c| c.leaving.is_none() && !c.recorder.full) else {
            return;
        };
        let chat = current.chat;
        if let Some(heard) = &current.heard
            && current.listens
        {
            heard.stop(cx);
            current.listens = false;
            current.recorder.resume(heard.cut());
            (current.told, current.start) = (Instant::now(), Instant::now());
            let circle = current.recorder.circle;
            self.show_recording(chat, Some(circle), cx);
        } else if current.heard.is_none() && !current.recorder.paused() {
            current.recorder.pause();
            self.show_recording(chat, None, cx);
        }
        cx.notify();
    }

    /// Plays what was recorded, or lets it wait.
    fn play_recorded(&mut self, cx: &mut Context<Self>) {
        let waits = self.recordings.current.as_ref().filter(|current| current.listens && current.leaving.is_none());
        let Some(heard) = waits.and_then(|current| current.heard.as_ref()) else { return };
        let mut playing = heard.player.borrow_mut();
        match playing.as_ref() {
            Some(player) => player.toggle(),
            None => {
                let player = Player::start(Track::default(), heard.recording.path.clone());
                player.volume(player_bar::volume());
                if heard.trim.0 > 0. {
                    player.go_to((heard.trim.0 * heard.seconds) as f64);
                }
                *playing = Some(player);
            }
        }
        cx.notify();
    }

    /// A handle of what was recorded is taken, dragged to a part of the
    /// whole or let go.
    pub fn trim_recorded(&mut self, end: bool, to: Option<f32>, done: bool, cx: &mut Context<Self>) {
        let room = self.recordings.place.get().size.width.as_f32() - 2. * SEND.0 - HEARD[0] - HEARD[2];
        let current = self.recordings.current.as_mut().filter(|current| current.listens && current.leaving.is_none());
        let Some(heard) = current.and_then(|current| current.heard.as_mut()) else { return };
        // stopPlayingPreviewOnTrim
        *heard.player.borrow_mut() = None;
        if let Some(to) = to {
            let least = record_trim::least(heard.seconds, record::SHORTEST, room - 2. * record_trim::HANDLE);
            heard.trim = record_trim::drag(heard.trim, end, to, least);
        }
        heard.held = (!done).then_some(end);
        // updateTrimPreviewFrame: a round message shows the picture at the handle
        if let Some(player) = heard.silent.as_ref().and_then(|silent| silent.borrow_mut().take()) {
            let at = if end && !done { heard.trim.1 } else { heard.trim.0 };
            player.go_to(((at * heard.seconds) as f64 - 0.1).max(0.));
            if let Some(silent) = &heard.silent {
                *silent.borrow_mut() = Some(player);
            }
        }
        cx.notify();
    }

    /// TTLButton: whether what is recorded can be listened to only once.
    fn record_once(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = &mut self.recordings.current {
            current.once = !current.once;
            current.once_told = current.once.then(Instant::now);
            if !self.layout.once_known {
                self.layout.once_known = true;
                self.layout.save();
            }
            cx.notify();
        }
    }

    /// setTTLFilter: only a person can be sent something for one time. The
    /// server cannot keep what it cannot read, so secret chats have their own.
    fn record_may_vanish(&self, chat: i64) -> bool {
        let person = self.people.get(&chat).is_some_and(|person| !person.bot);
        let chat = self.chat(chat).filter(|chat| chat.kind == ChatKind::Private && chat.secret.is_none());
        person && chat.is_some_and(|chat| chat.id != self.me)
    }
    /// Enter and the space bar while something is recorded, as the filters
    /// of the keys in history_view_voice_record_bar.cpp take them: what waits
    /// is played by the space bar and sent by Enter, and what the closed lock
    /// holds is sent by the keys that send a message.
    fn record_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(current) = &self.recordings.current else { return false };
        let keys = event.keystroke.modifiers;
        let ctrl = keys.control || keys.platform;
        // InputField::ShouldSubmit
        let submits = match self.layout.ctrl_enter {
            true => ctrl,
            false => ctrl == keys.shift,
        };
        match event.keystroke.key.as_str() {
            "space" if current.listens && !event.is_held => self.play_recorded(cx),
            "space" => return current.listens,
            "enter" if event.is_held => {}
            "enter" if current.listens || (current.lock.locked() && submits) => self.leave_recording(true, cx),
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
        if current.lock.locked() || current.leaving.is_some() {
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
        let held = self.recordings.pressed.take().map_or(Duration::MAX, |pressed| pressed.elapsed());
        match &self.recordings.current {
            Some(current) if current.lock.locked() => {}
            Some(current) if held > CLICK => self.leave_recording(current.inside, cx),
            // Too short for holding: a click.
            _ => {
                self.cancel_recording(cx);
                self.recordings.circle = !self.recordings.circle;
                let text = if self.recordings.circle { "lng_record_video_tip" } else { "lng_record_voice_tip" };
                self.notify_user(t(text).into(), cx);
            }
        }
    }

    /// Without an account what was recorded only appears in the window.
    fn add_demo_recording(
        &mut self,
        chat: i64,
        recording: Recording,
        reply_to: Option<Message>,
        cx: &mut Context<Self>,
    ) {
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
                    label: t("lng_in_dlg_video_message").into(),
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
        // Nothing else has the keys: neither a box nor another field.
        let composer = self.composer.focus_handle(cx);
        let free = window.focused(cx).is_none_or(|focus| focus == self.root_focus || focus == composer);
        let Some(current) = &self.recordings.current else {
            if self.recordings.had_keys.replace(false) && free && self.dialog.is_none() {
                window.focus(&composer, cx);
            }
            return field.into_any_element();
        };
        // They come back to the bar when a question about it has been closed.
        if !current.focused.replace(true) || (free && self.dialog.is_none()) {
            self.recordings.had_keys.set(true);
            window.focus(&current.focus, cx);
        }
        let (seen, _) = glide(&current.seen, if current.leaving.is_some() { 0. } else { 1. }, UNIVERSAL_DURATION);
        let under = if seen >= 1. { div().flex_none().h(px(SEND.1)) } else { field };
        let bar = self.record_bar(current, seen, scale, window, cx);
        // The dot, the shapes around the button and the lock all move, until
        // what was recorded waits.
        if !current.rests() {
            window.request_animation_frame();
        }
        div().relative().flex_none().child(under).child(bar).into_any_element()
    }

    fn record_bar(&self, current: &Current, seen: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let recorder = &current.recorder;
        let goes = current.leaving.is_none();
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
        let (lock_shown, _) = glide(&current.lock.shown, if goes && !recorder.full { 1. } else { 0. }, LOCK_SHOW);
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
            .when(locked && goes && !current.listens, |el| {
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
            .when(stop >= 1. && goes && !recorder.full, |el| {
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
                if this.record_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .bg(c("historyComposeAreaBg").opacity(seen))
            .text_size(px(13.)) // historyRecordFont
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .when(solid > 0., |el| el.child(recording))
            .children(current.heard.as_ref().filter(|_| listen > 0.).map(|heard| {
                self.record_heard(heard, listen, current.listens, wide, goes, scale, window, cx)
            }))
            .children(self.record_vanish(current, stop, lock_shown, scale, window, cx))
            .when(lock_shown > 0., |el| el.child(lock))
            .when(show > 0., |el| el.child(button))
    }

    /// TTLButton: above the lock that has become a pause, whether what is
    /// recorded can be listened to only once. It goes down when the lock goes.
    fn record_vanish(
        &self,
        current: &Current,
        stop: f32,
        lock_shown: f32,
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if stop <= 0. || !self.record_may_vanish(current.chat) {
            return None;
        }
        let goes = current.leaving.is_none();
        let (shown, _) = glide(&current.once_shown, if goes { 1. } else { 0. }, LOCK_SHOW);
        let (side, inner) = (record_lock::SIZE.0, record_lock::SIZE.0 - 8.);
        let above = if current.recorder.full { side * lock_shown } else { side };
        let fg = c("windowFgActive");
        let sign = match current.once {
            true => div()
                .size(px(22.))
                .rounded_full()
                .bg(c("historySendIconFg"))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child("1")
                .into_any_element(),
            false => icon("chat_audio_once", c("windowSubTextFg"), scale).into_any_element(),
        };
        let button = div()
            .id("record-once")
            .absolute()
            .left(px(4.))
            .top(px(4.))
            .size(px(inner))
            .rounded_full()
            .bg(c("historyToDownBg"))
            .shadow(crate::kit::shadow::button())
            .flex()
            .items_center()
            .justify_center()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(18.), "historyToDownBgRipple"))
            .child(sign)
            .when(goes, |el| el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.record_once(cx))));
        // The word about it: until the first click what it is for, and then
        // for a while what it has done
        let told = current.once_told.is_some();
        let words = match (told, self.layout.once_known, current.recorder.circle) {
            (true, _, true) => Some("lng_record_once_active_video"),
            (true, _, false) => Some("lng_record_once_active_tooltip"),
            (false, false, _) => Some("lng_record_once_first_tooltip"),
            _ => None,
        };
        let words = words.filter(|_| goes && stop >= 1.).map(|words| {
            let (bg, fg) = (c("importantTooltipBg"), c("importantTooltipFg"));
            // No wider than the chat beside the button
            let most = (self.recordings.place.get().size.width.as_f32() - side - 40.).clamp(80., 280.);
            let (wide, _, _) = crate::ui::measure(&t(words).replace("**", ""), most, FontWeight::SEMIBOLD, window);
            let words = crate::kit::emoji::rich(t(words));
            let arrow = canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let mut path = PathBuilder::fill();
                    path.move_to(bounds.origin);
                    path.line_to(point(bounds.right(), bounds.center().y));
                    path.line_to(bounds.bottom_left());
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, bg);
                    }
                },
            );
            div()
                .absolute()
                .right(px(side + 2.))
                .top_0()
                .h_full()
                .flex()
                .items_center()
                .child(
                    // defaultImportantTooltip
                    div()
                        .flex_none()
                        .w(px(wide.ceil() + 21.))
                        .rounded(px(11.))
                        .bg(bg)
                        .text_color(fg)
                        .px(px(10.))
                        .pt(px(3.))
                        .pb(px(5.))
                        .child(words),
                )
                .child(arrow.flex_none().w(px(5.)).h(px(10.)))
        });
        // It comes in from beyond the right edge as the lock becomes a pause.
        let come = stop.min(shown);
        Some(
            div()
                .absolute()
                .right(px(-side + (side + record_lock::PLACE.0) * come))
                .top(px(-record_lock::PLACE.1 - side - above))
                .size(px(side))
                .children(words)
                .child(button),
        )
    }

    /// ListenWrap: what was recorded, with its shape, handles that cut it, a
    /// button that plays it, one that deletes it and the one that sends it.
    /// `shown` is how far it has come, or is still there while the recording
    /// goes on again.
    #[allow(clippy::too_many_arguments)]
    fn record_heard(
        &self,
        heard: &Heard,
        shown: f32,
        comes: bool,
        wide: f32,
        goes: bool,
        scale: f32,
        window: &mut Window,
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
        let room = (wide - left - right - 2. * record_trim::HANDLE).max(0.);
        let ready = goes && comes && shown >= 1.;

        let playing = heard.player.borrow();
        let player = playing.as_ref();
        let (from, till) = heard.trim;
        let progress = player.map_or(from, Player::progress).clamp(from, till);
        let paused = player.is_none_or(|player| player.state.paused);
        let bars = match &heard.recording.kind {
            Kind::Voice { shape } => voice::wide_bars(shape, room),
            Kind::Circle { .. } => Vec::new(),
        };
        let look = record_trim::Look {
            bars,
            pictures: heard.pictures.clone(),
            trim: heard.trim,
            progress,
            held: heard.held,
        };

        // historyRecordCenterControl: in the middle of what is kept, with the
        // length of that or with the place of the handle that is dragged
        let seconds = match heard.held {
            Some(false) => from * heard.seconds,
            Some(true) => till * heard.seconds,
            None => (till - from) * heard.seconds,
        };
        let length = duration(seconds.round() as i32);
        let length_wide = crate::ui::measure(&length, 4000., FontWeight::NORMAL, window).0.ceil() + 1.;
        let kept = room * (till - from);
        let fits = kept >= 18. + 2. * 4. + 2. + length_wide + 2. * 5.;
        let (label, _) = glide(&heard.label, if fits { 1. } else { 0. }, 150);
        let label = anim::ease_out_circ(label);
        let fg = c("windowFgActive");
        let control = div()
            .id("play-recorded")
            .flex_none()
            .h(px(18.))
            .px(px(4.))
            .rounded(px(9.))
            .bg(c("historySendIconFg"))
            .flex()
            .items_center()
            .text_color(fg)
            .child(
                div().flex_none().size(px(18.)).flex().items_center().justify_center().child(
                    icon(if paused { "player_player_play" } else { "player_player_pause" }, fg, scale)
                        .w(px(24. * 0.6))
                        .h(px(24. * 0.6)),
                ),
            )
            .when(label > 0., |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(px((2. + length_wide) * label))
                        .pl(px(2. * label))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .opacity(label)
                        .child(length),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(ready, |el| el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.play_recorded(cx))));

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
            .when(ready, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.leave_recording(true, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| this.open_send_menu(event.position, cx)),
                    )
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
                    .when(ready, |el| {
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
                    .rounded(px(record_trim::ROUND))
                    .bg(c("historySendIconFg").opacity(record_trim::OUTSIDE))
                    .when(player.is_some() && heard.held.is_none(), |el| {
                        let inner = div().absolute().top_0().h_full().left(px(record_trim::HANDLE)).right(px(record_trim::HANDLE));
                        el.child(inner.child(seek_area(0, &heard.player, false)))
                    })
                    // The handles lie over the place where the playing is moved.
                    .child(strip(look, ready, cx.weak_entity()).absolute().size_full())
                    .child(
                        div()
                            .absolute()
                            .left(px(record_trim::HANDLE + room * (from + till) / 2. - 100.))
                            .w(px(200.))
                            .top_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(control),
                    ),
            )
            .child(send)
    }

    /// The round message over the chat: what the camera sees, and later what
    /// was recorded, over and over without a sound until it is played
    /// (round_video_recorder.cpp).
    pub fn record_preview(&self, scale: f32) -> Option<Div> {
        let current = self.recordings.current.as_ref().filter(|current| current.recorder.circle)?;
        let (seen, _) = glide(&current.seen, if current.leaving.is_some() { 0. } else { 1. }, UNIVERSAL_DURATION);
        let side = PREVIEW * (COMES + (1. - COMES) * seen);
        let heard = current.heard.as_ref().filter(|_| current.listens);
        let sounds = heard.is_some_and(|heard| heard.player.borrow().is_some());
        let picture = |playing: &Playing| {
            let mut playing = playing.borrow_mut();
            let player = playing.as_mut()?;
            player.resize((PREVIEW * scale, PREVIEW * scale));
            player.shown.clone()
        };
        let frame = heard.and_then(|heard| {
            // Until the sounding one has its first picture, the other stays.
            picture(&heard.player).or_else(|| heard.silent.as_ref().and_then(picture))
        });
        let frame = frame.or_else(|| current.recorder.shown.clone());
        let progress = heard.and_then(|heard| {
            let (from, till) = heard.trim;
            let progress = heard.player.borrow().as_ref().map(Player::progress)?;
            Some(((progress - from) / (till - from).max(0.001)).clamp(0., 1.))
        });
        Some(
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(side))
                    .opacity(seen * seen)
                    .rounded(px(side / 2.))
                    .bg(c("windowBg"))
                    // _extent: a shadow of 24 all around
                    .shadow(vec![BoxShadow {
                        color: gpui::black().opacity(0.5),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(24.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .children(frame.map(|frame| img(frame).size_full().rounded(px(side / 2.))))
                    .when(heard.is_none(), |el| {
                        let part = (current.recorder.seconds / LONGEST_CIRCLE).min(1.);
                        el.child(div().absolute().inset_0().child(ring(part)))
                    })
                    .children(progress.map(preview_ring))
                    .when(heard.is_some() && !sounds, |el| {
                        // historyVideoMessageMuteSize
                        el.child(
                            div()
                                .absolute()
                                .left(px((side - 25.) / 2.))
                                .top(px(8.))
                                .size(px(25.))
                                .rounded_full()
                                .bg(c("msgDateImgBg"))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon("volume_mute", c("historyFileThumbIconFg"), scale)),
                        )
                    }),
            ),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// checkTipRequired: 120 ms until the bar comes and 200 ms of sound
    #[test]
    fn a_click_is_shorter_than_what_can_be_sent() {
        assert_eq!(CLICK, Duration::from_millis(320));
    }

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
