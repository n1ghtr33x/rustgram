//! The words of a voice message or a round video, which stand under it.
//! Telegram recognizes them; without Premium it does so a few times a week.

use crate::{
    kit::{icons::icon, lang::{say, t}, theme::c},
    messages::rich::{self, Entity, Kind},
    telegram::model::{self, Card, CardKind, MediaKind, Message, Way},
    ui::{RowContext, Rustgram, fit_time},
};
use gpui::{Context, Div, EntityId, Hsla, PathBuilder, Stateful, Window, canvas, div, point, prelude::*, px};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{self, MessageContent, SpeechRecognitionResult as Heard},
    functions,
};

/// How often to look whether the words are there, and how many times while
/// Telegram does not say that they are on their way
const PAUSE: Duration = Duration::from_millis(700);
const TRIES: usize = 60;
/// historyTranscribeSize, historyTranscribeRadius and historyTranscribeSkip
const BUTTON: (f32, f32) = (28., 22.);
const RADIUS: f32 = 4.;
const SKIP: f32 = 10.;
/// historyFastShareSize and historyFastShareLeft
const ROUND: f32 = 31.;
const ROUND_LEFT: f32 = 13.;

/// What is known of the words of a message
#[derive(Clone, Default)]
struct Said {
    /// They stand under the message, or will when they come.
    shown: bool,
    /// Since when they are on their way
    waits: Option<Instant>,
    /// The words, or why there are none
    found: Option<Result<String, String>>,
    /// They are not all.
    part: bool,
}

impl Said {
    /// Takes in what is told; `more` is on its way. What is there of the words
    /// stays when the rest does not come.
    fn take(&mut self, found: Option<Result<String, String>>, more: bool) {
        self.waits = self.waits.filter(|_| more);
        if self.part && !matches!(found, Some(Ok(_))) {
            return;
        }
        self.part = more && found.is_some();
        self.found = found;
    }
}

thread_local! {
    /// By the account, the chat and the message
    static SAID: RefCell<HashMap<(EntityId, i64, i64), Said>> = RefCell::default();
}

fn said(account: EntityId, chat: i64, message: i64) -> Said {
    SAID.with_borrow(|said| said.get(&(account, chat, message)).cloned().unwrap_or_default())
}

/// What Telegram has heard, if it has begun. The words may come in parts: then
/// the last value tells that there will be more.
fn heard(content: &MessageContent) -> Option<(Option<Result<String, String>>, bool)> {
    let found = match content {
        MessageContent::MessageVoiceNote(m) => m.voice_note.speech_recognition_result.as_ref(),
        MessageContent::MessageVideoNote(m) => m.video_note.speech_recognition_result.as_ref(),
        _ => None,
    };
    Some(match found? {
        Heard::Text(found) if found.text.trim().is_empty() => (Some(Err(t("lng_dictation_no_words").into())), false),
        Heard::Text(found) => (Some(Ok(found.text.clone())), false),
        Heard::Error(found) => (Some(Err(explain(&found.error.message))), false),
        Heard::Pending(found) if found.partial_text.trim().is_empty() => (None, true),
        Heard::Pending(found) => (Some(Ok(format!("{}...", found.partial_text))), true),
    })
}

fn explain(error: &str) -> String {
    match error {
        "MSG_VOICE_TOO_LONG" => t("lng_audio_transcribe_long").into(),
        _ if error.contains("PREMIUM") => t("own_the_free_transcriptions_are").into(),
        _ => say("own_could_not_transcribe", &[("error", &error)]),
    }
}

/// Whether the words of a message can be asked for: not of what is heard only
/// once, not in a secret chat and not before the message is sent.
fn can_tell(message: &Message, chat: i64) -> bool {
    let spoken = match (&message.card, &message.media) {
        (Some(card), _) => matches!(card.kind, CardKind::Voice { .. }),
        (None, Some(media)) => media.kind == MediaKind::Circle,
        _ => false,
    };
    let secret = chat.abs_diff(crate::telegram::td::SECRETS) <= i32::MAX as u64 + 1;
    spoken && !secret && !message.vanishes && message.way == Way::Sent && message.id > 0 && message.date <= model::now() + 60
}

/// The room that the button takes beside the shape of a voice message
pub fn button_room(message: &Message, chat: i64) -> f32 {
    if can_tell(message, chat) { BUTTON.0 + SKIP } else { 0. }
}

/// A round message whose words are shown looks like a voice message
/// (Document::_transcribedRound).
pub fn told_round(message: &Message, context: &RowContext) -> Option<Message> {
    let media = message.media.as_ref().filter(|media| media.kind == MediaKind::Circle)?;
    let clip = media.clip.filter(|_| can_tell(message, context.chat))?;
    let said = said(context.view.entity_id(), context.chat, message.id);
    let told = said.shown && said.found.is_some();
    let kind = CardKind::Voice { seconds: clip.seconds, shape: vec![0; 100], heard: true };
    told.then(|| Message { media: None, card: Some(Card { file: clip.file, size: 0, kind }), ..message.clone() })
}

/// The button of a voice message
pub fn button(message: &Message, out: bool, context: &RowContext) -> Option<Stateful<Div>> {
    can_tell(message, context.chat).then_some(())?;
    let said = said(context.view.entity_id(), context.chat, message.id);
    let fg = c(if out { "msgFileOutBg" } else { "msgFileInBg" });
    let name = if said.shown && said.found.is_some() { "chat_voice_to_text_collapse" } else { "chat_voice_to_text" };
    // kOutNonChosenOpacity, kInNonChosenOpacity
    let bg = fg.opacity(if out { 0.18 } else { 0.12 });
    let line = c(if out { "msgWaveformOutActive" } else { "msgWaveformInActive" });
    let button = button_of(message, context).w(px(BUTTON.0)).h(px(BUTTON.1)).rounded(px(RADIUS)).bg(bg);
    Some(button.children(said.waits.filter(|_| said.shown).map(|since| running(since, BUTTON, RADIUS, line))).child(icon(name, fg, context.scale)))
}

/// The button beside a round message. `beside` is how much the time takes
/// there, and `room` how much is left for both.
pub fn round_button(message: &Message, right: bool, beside: f32, room: f32, context: &RowContext) -> Option<Stateful<Div>> {
    let circle = message.media.as_ref().is_some_and(|media| media.kind == MediaKind::Circle);
    (circle && can_tell(message, context.chat)).then_some(())?;
    let said = said(context.view.entity_id(), context.chat, message.id);
    let fg = c("msgServiceFg");
    let button = button_of(message, context)
        .absolute()
        .size(px(ROUND))
        .rounded_full()
        .bg(crate::kit::backdrop::service_bg())
        .children(said.waits.filter(|_| said.shown).map(|since| running(since, (ROUND, ROUND), ROUND / 2., fg)))
        .child(icon("chat_voice_to_text", fg, context.scale));
    // Gif::draw: beside the time, or above it where the chat is too narrow
    Some(match (right, room >= beside + ROUND_LEFT + ROUND) {
        (true, _) => button.left(px(-ROUND - 4.)).bottom(px(4.)),
        (false, true) => button.right(px(-beside - ROUND_LEFT - ROUND)).bottom(px(5.)),
        (false, false) => button.right(px(-ROUND - 4.)).bottom(px(26.)),
    })
}

fn button_of(message: &Message, context: &RowContext) -> Stateful<Div> {
    let (view, chat, id) = (context.view.clone(), context.chat, message.id);
    div()
        .id(("speech", id as u64))
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.speech_toggle(chat, id, cx));
        })
}

/// InfiniteRadialAnimation::computeState with historyTranscribeRadialAnimation:
/// where the line begins and how long it is, as shares of the way round.
fn running_at(ms: f32) -> (f32, f32) {
    // arcMin, arcMax, linearPeriod, sinePeriod, sineDuration
    let (least, most, turn, period, change) = (0.0625, 0.35, 700., 2400., 700.);
    // sineShift less sineDuration
    let rest = 400.;
    let (cycles, relative) = ((ms / period).floor(), ms.rem_euclid(period));
    let sine = |part: f32| (1. - (part * std::f32::consts::PI).cos()) / 2.;
    let length = match relative {
        ms if ms <= rest => least,
        ms if ms <= rest + change => least + (most - least) * sine((ms - rest) / change),
        ms if ms <= period - change => most,
        ms => most - (most - least) * sine((ms - (period - change)) / change),
    };
    (((ms / turn).fract() + cycles * (most - least)).fract(), length)
}

/// The place on the edge of a rounded rectangle after a share of the way
/// round it, from its left upper corner on.
fn on_edge((w, h): (f32, f32), radius: f32, share: f32) -> (f32, f32) {
    let quarter = std::f32::consts::FRAC_PI_2 * radius;
    let (wide, tall) = (w - 2. * radius, h - 2. * radius);
    let mut left = share.rem_euclid(1.) * 2. * (wide + tall + 2. * quarter);
    // The sides, each with the corner after it
    let sides = [
        ((radius, 0.), (1., 0.), wide, (w - radius, radius)),
        ((w, radius), (0., 1.), tall, (w - radius, h - radius)),
        ((w - radius, h), (-1., 0.), wide, (radius, h - radius)),
        ((0., h - radius), (0., -1.), tall, (radius, radius)),
    ];
    for (at, ((x, y), (dx, dy), long, center)) in sides.into_iter().enumerate() {
        if left <= long {
            return (x + dx * left, y + dy * left);
        }
        left -= long;
        if left <= quarter {
            let angle = (at as f32 - 1.) * std::f32::consts::FRAC_PI_2 + left / radius;
            return (center.0 + radius * angle.cos(), center.1 + radius * angle.sin());
        }
        left -= quarter;
    }
    (radius, 0.)
}

/// The line that runs round a button while the words are on their way
fn running(since: Instant, size: (f32, f32), radius: f32, color: Hsla) -> Div {
    let line = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (from, length) = running_at(since.elapsed().as_secs_f32() * 1000.);
            let steps = (length * 80.).ceil().max(1.) as usize;
            let mut path = PathBuilder::stroke(px(2.));
            for step in 0..=steps {
                let (x, y) = on_edge(size, radius, from + length * step as f32 / steps as f32);
                let at = bounds.origin + point(px(x), px(y));
                if step == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
            window.request_animation_frame();
        },
    );
    div().absolute().inset_0().child(line.size_full())
}

/// The words under a message, if they are to be seen. They leave room for
/// the time in their last line if it stands there and takes `info`.
pub fn words(
    message: &Message,
    look: rich::Look,
    (width, info): (f32, Option<f32>),
    context: &RowContext,
    window: &Window,
) -> Option<Div> {
    let said = said(context.view.entity_id(), context.chat, message.id);
    let found = said.found.filter(|_| said.shown && can_tell(message, context.chat))?;
    let entities = match &found {
        Ok(_) => Vec::new(),
        Err(text) => vec![Entity { range: 0..text.len(), kind: Kind::Italic }],
    };
    let (Ok(text) | Err(text)) = found;
    let key = words_key(context.chat, message.id);
    let room = rich::measure(key, &text, &entities, width, &context.selecting, window);
    let below = info.map_or(0., |info| fit_time(room.widest, room.last, 0, info, width).1);
    let drawn = rich::draw(
        key, &text, &entities, Vec::new(), Vec::new(), None, &room.long, look, context.scale, &context.selecting, &context.view,
    );
    let height = room.lines as f32 * rich::line_height() + below;
    Some(div().mt(px(8.)).h(px(height)).mr(px(-1.)).child(drawn))
}

/// What the selection knows these words by: no message has such a number.
fn words_key(chat: i64, message: i64) -> (i64, i64) {
    (chat, -message)
}

impl Rustgram {
    /// The same from the menu of the message
    pub fn recognize(&mut self, message: i64, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.selected {
            self.speech_toggle(chat, message, cx);
        }
    }

    /// What is selected of the words under a message, if it may be copied
    pub fn speech_picked(&self) -> Option<String> {
        let state = self.selecting.borrow();
        let key = state.key();
        let message = -key.1;
        if message <= 0 || self.is_file_kept(key.0, message) {
            return None;
        }
        SAID.with_borrow(|said| {
            let own = said.iter().find(|((_, chat, id), said)| (*chat, *id) == (key.0, message) && said.shown);
            state.picked(key, own?.1.found.as_ref()?.as_ref().ok()?)
        })
    }

    /// Shows the words of a message or hides them (Transcribes::toggle).
    pub fn speech_toggle(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        cx.notify();
        let key = (cx.entity_id(), chat, message);
        let asks = SAID.with_borrow_mut(|said| {
            let own = said.entry(key).or_default();
            own.shown = !own.shown;
            // An old mistake is tried again, and so is what has stopped half-way.
            let asks = own.shown && own.waits.is_none() && (own.part || !matches!(own.found, Some(Ok(_))));
            if asks {
                own.waits = Some(Instant::now());
                own.found.take_if(|found| found.is_err());
            }
            asks
        });
        if !asks {
            return;
        }
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let tell = |found: Option<Result<String, String>>, more: bool, cx: &mut gpui::AsyncApp| {
                let _ = this.update(cx, |this, cx| {
                    let over = matches!(&found, Some(Err(text)) if text == t("own_the_free_transcriptions_are"));
                    SAID.with_borrow_mut(|said| {
                        let own = said.entry(key).or_default();
                        own.shown &= !over;
                        own.take(found.clone().filter(|_| !over), more);
                    });
                    if let Some(Err(text)) = found.filter(|_| over) {
                        this.notify_user(text, cx);
                    }
                    cx.notify();
                });
            };
            let Some(client) = client else {
                cx.background_executor().timer(PAUSE * 3).await;
                return tell(Some(Ok(t("own_the_words_of_the").into())), false, cx);
            };
            let look = async || match functions::get_message(chat, message, client).await {
                Ok(enums::Message::Message(found)) => heard(&found.content),
                Err(error) => Some((Some(Err(explain(&error.message))), false)),
            };
            // It may have been recognized before.
            if let Some((Some(Ok(text)), false)) = look().await {
                return tell(Some(Ok(text)), false, cx);
            }
            if let Err(error) = functions::recognize_speech(chat, message, client).await {
                eprintln!("TDLib: {} {}", error.code, error.message);
                return tell(Some(Err(explain(&error.message))), false, cx);
            }
            // A long message takes its time: TDLib itself gives up when nothing comes.
            let mut left = TRIES;
            while left > 0 {
                cx.background_executor().timer(PAUSE).await;
                match look().await {
                    Some((None, true)) => {}
                    Some((found, more)) => {
                        tell(found, more, cx);
                        if !more {
                            return;
                        }
                    }
                    None => left -= 1,
                }
            }
            tell(Some(Err(t("own_telegram_does_not_answer").into())), false, cx);
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::types;

    #[test]
    fn words_are_taken_from_the_message() {
        let voice = |found| {
            let mut m = types::MessageVoiceNote::default();
            m.voice_note.speech_recognition_result = found;
            heard(&MessageContent::MessageVoiceNote(m))
        };
        let text = |text: &str| {
            Some(Heard::Text(types::SpeechRecognitionResultText { text: text.into() }))
        };
        assert_eq!(voice(None), None);
        assert_eq!(voice(text("Буду в семь")), Some((Some(Ok("Буду в семь".into())), false)));
        assert!(voice(text(" ")).is_some_and(|(found, _)| found.is_some_and(|found| found.is_err())));
        // What has come so far is shown, and more is waited for.
        let part = |text: &str| Some(Heard::Pending(types::SpeechRecognitionResultPending { partial_text: text.into() }));
        assert_eq!(voice(part("Буду")), Some((Some(Ok("Буду...".into())), true)));
        // It is on its way, though there is nothing to show yet.
        assert_eq!(voice(part("")), Some((None, true)));
    }

    #[test]
    fn a_part_of_the_words_stays_when_the_rest_does_not_come() {
        let (words, mistake) = (|text: &str| Some(Ok(text.to_string())), || Some(Err("no answer".to_string())));
        let mut said = Said { waits: Some(Instant::now()), ..Said::default() };
        said.take(words("Буду..."), true);
        assert!(said.part && said.waits.is_some());
        said.take(mistake(), false);
        assert!(said.found == words("Буду...") && said.part && said.waits.is_none());
        said.take(words("Буду в семь"), false);
        assert!(said.found == words("Буду в семь") && !said.part);
        // Without any words the reason is told.
        let mut said = Said::default();
        said.take(mistake(), false);
        assert!(said.found == mistake() && !said.part);
    }

    #[test]
    fn only_what_is_sent_and_stays_can_be_told() {
        let kind = CardKind::Voice { seconds: 3, shape: Vec::new(), heard: false };
        let voice = Message { id: 5, card: Some(Card { file: 8, size: 1, kind }), ..Message::default() };
        assert!(can_tell(&voice, 3));
        assert!(!can_tell(&Message { vanishes: true, ..voice.clone() }, 3));
        assert!(!can_tell(&Message { way: Way::Sending, ..voice.clone() }, 3));
        assert!(!can_tell(&Message { card: None, ..voice.clone() }, 3));
        assert!(!can_tell(&voice, crate::telegram::td::SECRETS + 7));
    }

    #[test]
    fn a_line_runs_along_the_edge() {
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(on_edge((28., 22.), 4., 0.), (4., 0.)));
        // Half the way round is the opposite corner.
        assert!(near(on_edge((28., 22.), 4., 0.5), (24., 22.)));
        for step in 0..100 {
            let (from, length) = running_at(step as f32 * 61.);
            assert!((0. ..1.).contains(&from) && (0.06..=0.351).contains(&length));
            let (x, y) = on_edge((28., 22.), 4., step as f32 / 100.);
            assert!((-0.01..28.01).contains(&x) && (-0.01..22.01).contains(&y));
        }
    }
}
