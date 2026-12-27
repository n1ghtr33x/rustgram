//! The microphone button and what replaces the composer while recording.
//!
//! As in Telegram, a click switches between voice and round messages, and
//! holding the button records: releasing sends, moving to the left cancels,
//! moving up lets go of the button without stopping.

use crate::{
    media::attach::outgoing,
    kit::icons::icon,
    telegram::model::{Card, CardKind, Clip, Media, MediaKind, Message, duration},
    media::playback::{CIRCLE, ring},
    media::record::{Kind, LONGEST_CIRCLE, Recorder, Recording},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    Context, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Stateful,
    div, img, prelude::*, px,
};
use std::{rc::Rc, time::Duration};

const HOLD: Duration = Duration::from_millis(250);
/// How far to move to cancel or to lock
const AWAY: f32 = 90.;

/// The recording in progress and the button that controls it.
#[derive(Default)]
pub struct Recordings {
    /// Whether the button records round messages
    circle: bool,
    /// Where the button was pressed, while it is held
    held: Option<Point<Pixels>>,
    /// Changes with every press
    number: u64,
    pub current: Option<Current>,
}

pub struct Current {
    recorder: Recorder,
    chat: i64,
    reply_to: Option<Message>,
    locked: bool,
    /// Stopped; the file is being completed
    done: bool,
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
            cx.background_executor().timer(HOLD).await;
            let _ = this.update(cx, |this, cx| {
                if this.recordings.number == number && this.recordings.held.is_some() {
                    this.begin_recording(cx);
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
        self.begin_recording(cx);
        if let Some(current) = &mut self.recordings.current {
            current.locked = true;
        }
    }

    fn begin_recording(&mut self, cx: &mut Context<Self>) {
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
        self.recordings.current =
            Some(Current { recorder, chat, reply_to, locked: false, done: false });
        let number = self.recordings.number;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.recordings.number == number && this.follow_recorder(cx)
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Takes over what the recorder has made. False when it is over.
    fn follow_recorder(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(current) = &mut self.recordings.current else { return false };
        let (old, result) = current.recorder.poll();
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
        cx.notify();
        let Some(result) = result else { return true };
        let Some(mut current) = self.recordings.current.take() else { return false };
        self.recordings.held = None;
        if let Some(shown) = current.recorder.shown.take() {
            cx.drop_image(shown, None);
        }
        match result {
            Ok(Some(recording)) => {
                self.send_recording(current.chat, recording, current.reply_to, cx);
            }
            Ok(None) => self.notify_user("Удерживайте кнопку, чтобы записать".into(), cx),
            Err(error) => {
                eprintln!("record: {error:#}");
                let text = match error.to_string().as_str() {
                    "no camera" => "Камера не найдена",
                    "no microphone" => "Микрофон не найден",
                    _ => {
                        "Не удалось записать. Проверьте, разрешён ли доступ к микрофону и камере \
                         в параметрах конфиденциальности Windows"
                    }
                };
                self.notify_user(text.into(), cx);
            }
        }
        false
    }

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

    fn finish_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = &mut self.recordings.current {
            current.done = true;
            current.recorder.finish();
            cx.notify();
        }
    }

    /// The mouse moved anywhere in the window.
    pub fn move_record(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(from) = self.recordings.held else { return };
        let Some(current) = &mut self.recordings.current else { return };
        if current.locked || current.done {
            return;
        }
        let dx = (event.position.x - from.x).as_f32();
        let dy = (event.position.y - from.y).as_f32();
        // If the release was missed, the recording must not depend on it.
        if dy < -AWAY || event.pressed_button != Some(MouseButton::Left) {
            current.locked = true;
            cx.notify();
        } else if dx < -AWAY * 1.5 {
            self.cancel_recording(cx);
        }
    }

    /// The button was released anywhere in the window.
    pub fn release_record(&mut self, cx: &mut Context<Self>) {
        if self.recordings.held.take().is_none() {
            return;
        }
        match &self.recordings.current {
            Some(current) if current.locked => {}
            Some(_) => self.finish_recording(cx),
            None => {
                // Too short for holding: a click.
                self.recordings.number += 1;
                self.recordings.circle = !self.recordings.circle;
                let text = if self.recordings.circle {
                    "Удерживайте кнопку, чтобы записать видеосообщение"
                } else {
                    "Удерживайте кнопку, чтобы записать голосовое сообщение"
                };
                self.notify_user(text.into(), cx);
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

    /// The button at the right of an empty composer.
    pub fn record_button(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = if self.recordings.circle { "chat_input_video" } else { "chat_input_record" };
        div()
            .id("record")
            .flex_none()
            .w(px(44.))
            .h(px(46.))
            .mr(px(2.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(name, c("historyComposeIconFg"), scale))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press_record(event.position, cx)
                }),
            )
    }

    /// Replaces the composer while recording.
    pub fn record_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let current = self.recordings.current.as_ref()?;
        let recorder = &current.recorder;
        let name = match (current.locked, recorder.circle) {
            (true, _) => "chat_input_send",
            (false, true) => "chat_input_video",
            (false, false) => "chat_input_record",
        };
        // historyRecordMainBlobMinRadius 23, MaxRadius 37
        let radius = 23. + 14. * recorder.level.clamp(0., 1.);
        let blink = if (recorder.seconds * 2.) as i32 % 2 == 0 { 1. } else { 0.4 };
        let tenths = (recorder.seconds * 10.) as i32;
        let time = format!("{},{}", duration(tenths / 10), tenths % 10);
        let middle = div().flex_1().min_w_0().flex().justify_center();
        let middle = if current.done {
            middle.text_color(c("windowSubTextFg")).child("Отправка...")
        } else if current.locked {
            middle.child(
                div()
                    .id("cancel-record")
                    .px(px(16.))
                    .py(px(6.))
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("historySendIconFg"))
                    .child("ОТМЕНА")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_recording(cx))),
            )
        } else {
            middle
                .text_color(c("windowSubTextFg"))
                .child(div().truncate().child("‹ влево: отмена, вверх: закрепить"))
        };
        Some(
            div()
                .relative()
                .flex_none()
                .h(px(46.))
                .flex()
                .items_center()
                .bg(c("historyComposeAreaBg"))
                .child(
                    div()
                        .flex_none()
                        .ml(px(18.))
                        .mr(px(10.))
                        .size(px(10.))
                        .rounded(px(5.))
                        .bg(c("attentionButtonFg"))
                        .opacity(blink),
                )
                .child(div().flex_none().w(px(60.)).child(time))
                .child(middle)
                .child(
                    div().relative().flex_none().w(px(66.)).h(px(46.)).child(
                        div()
                            .id("record-send")
                            .absolute()
                            .left(px(38. - radius))
                            .top(px(23. - radius))
                            .size(px(radius * 2.))
                            .rounded(px(radius))
                            .bg(c("windowBgActive"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(name, c("windowFgActive"), scale))
                            .when(current.locked, |el| {
                                el.cursor_pointer().on_click(
                                    cx.listener(|this, _, _, cx| this.finish_recording(cx)),
                                )
                            }),
                    ),
                ),
        )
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
