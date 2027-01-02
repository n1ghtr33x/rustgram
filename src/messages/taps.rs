//! Small things around calls, large emoji and one's own sticker sets: rating a
//! call, the animation a tap on an emoji plays for both sides, renaming a set.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::input::TextInput,
    groups::manage::Sure,
    telegram::model::Message,
    kit::theme::c,
    ui::{RowContext, Rustgram},
};
use gpui::{AnyElement, Context, Div, Entity, Focusable as _, Window, deferred, div, img, prelude::*, px};
use std::time::Instant;
use tdlib_rs::{
    enums::{CallProblem, InputFile, Sticker},
    functions, types,
};

const SIDE: f32 = 260.;
/// Telegram takes no longer animations.
const LONGEST: u64 = 3;
/// kPremiumMultiplier and kPremiumShift
const GROW: f32 = 1. + 0.245 * 2.;
const SHIFT: f32 = 21. / 240.;

const PROBLEMS: [(&str, CallProblem); 9] = [
    ("own_echo", CallProblem::Echo),
    ("own_background_noise", CallProblem::Noise),
    ("own_the_sound_was_interrupted", CallProblem::Interruptions),
    ("own_the_voice_was_distorted", CallProblem::DistortedSpeech),
    ("own_i_could_not_hear", CallProblem::SilentRemote),
    ("own_the_other_side_could", CallProblem::SilentLocal),
    ("own_the_call_was_dropped", CallProblem::Dropped),
    ("own_the_video_was_distorted", CallProblem::DistortedVideo),
    ("own_the_video_was_blurry", CallProblem::PixelatedVideo),
];

/// What the user thinks of a call that is over
#[derive(Clone, Default)]
pub struct Rating {
    call: i32,
    video: bool,
    pub stars: i32,
    problems: Vec<usize>,
    /// There is none until the box knows its window.
    comment: Option<Entity<TextInput>>,
}

impl Rating {
    /// Good calls have no problems to choose from, and only video has the last two.
    fn choices(&self) -> usize {
        match (self.stars, self.video) {
            (1..=4, true) => PROBLEMS.len(),
            (1..=4, false) => PROBLEMS.len() - 2,
            _ => 0,
        }
    }

    fn told(&self) -> Vec<CallProblem> {
        let count = self.choices();
        self.problems.iter().filter(|at| **at < count).map(|at| PROBLEMS[*at].1.clone()).collect()
    }
}

/// A large emoji that has just been tapped, here or by the other person
#[derive(Clone)]
pub struct Tap {
    chat: i64,
    message: i64,
    file: Option<i32>,
    start: Instant,
}

impl Tap {
    /// The server has given a number to the message.
    pub fn moved(&mut self, chat: i64, from: i64, to: i64) {
        if (self.chat, self.message) == (chat, from) {
            self.message = to;
        }
    }
}

impl Rustgram {
    pub fn ask_rating(&mut self, call: i32, video: bool, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::Rate(Rating { call, video, ..Rating::default() }));
            cx.notify();
        }
    }

    fn rating(&mut self) -> Option<&mut Rating> {
        match &mut self.dialog {
            Some(Dialog::Rate(rating)) => Some(rating),
            _ => None,
        }
    }

    pub fn send_rating(&mut self, rating: Rating, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let (problems, stars) = (rating.told(), rating.stars);
        // RateCallBox::send: only of a bad call something is said.
        let comment = rating.comment.filter(|_| stars < 5).map(|field| field.read(cx).text().trim().to_string());
        let request =
            functions::send_call_rating(rating.call, stars, comment.unwrap_or_default(), problems, client);
        self.attempt(t("own_could_not_send_the"), cx, request);
    }

    pub fn rating_box(&self, rating: &Rating, scale: f32, cx: &mut Context<Self>) -> Div {
        let stars = (1..=5).map(|star| {
            let color = if star <= rating.stars { "windowActiveTextFg" } else { "windowSubTextFg" };
            div()
                .id(("rate-star", star as usize))
                .p(px(4.))
                .cursor_pointer()
                .child(icon("menu_star", c(color), scale))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let known = this.rating().is_none_or(|rating| rating.comment.is_some());
                    let field = (!known).then(|| this.box_field(t("lng_call_rate_comment"), "", window, cx));
                    // What is typed is not for the chat under the box.
                    if let Some(field) = &field {
                        window.focus(&field.focus_handle(cx), cx);
                    }
                    if let Some(rating) = this.rating() {
                        rating.stars = star;
                        rating.comment = field.or(rating.comment.take());
                    }
                    cx.notify();
                }))
        });
        let problems = PROBLEMS.iter().take(rating.choices()).enumerate().map(|(at, (label, _))| {
            let on = rating.problems.contains(&at);
            let id = ("rate-problem", at);
            div().id(id).child(
                crate::kit::boxes::checkbox("rate-check", t(label).to_string(), on, scale).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(rating) = this.rating() {
                            match rating.problems.iter().position(|other| *other == at) {
                                Some(place) => drop(rating.problems.remove(place)),
                                None => rating.problems.push(at),
                            }
                        }
                        cx.notify();
                    }),
                ),
            )
        });
        let comment = rating.comment.as_ref().filter(|_| (1..5).contains(&rating.stars)).map(crate::kit::field::field);
        // A small window has no room for all the problems. The margins of the
        // lines are counted only inside of one more box.
        let more = div().id("rate-more").px(px(24.)).max_h(px(220.)).overflow_y_scroll();
        let more = more.child(div().flex().flex_col().children(problems));
        div()
            .child(t("own_how_was_the_quality"))
            .child(div().flex().justify_center().gap(px(10.)).py(px(12.)).children(stars))
            .children(comment)
            .child(div().mx(px(-24.)).child(crate::kit::scroll::scrolled("rate-scroll", more, |bar| bar.solid().edges())))
    }

    /// A click on a message that is one large emoji.
    pub fn tap_emoji(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(own) = self.message(chat, message).and_then(|m| m.lively.as_ref()) {
            self.motions.restart(own.motion.unwrap_or(own.file));
        }
        cx.notify();
        let Some(client) = self.client() else {
            return self.show_tap(chat, message, None, cx);
        };
        cx.spawn(async move |this, cx| {
            // Most emoji have no such animation; that is an error too.
            let answer = functions::click_animated_emoji_message(chat, message, client).await;
            if let Ok(Sticker::Sticker(sticker)) = answer {
                let _ = this.update(cx, |this, cx| {
                    this.show_tap(chat, message, Some(sticker.sticker), cx)
                });
            }
        })
        .detach();
    }

    pub fn show_tap(
        &mut self,
        chat: i64,
        message: i64,
        file: Option<types::File>,
        cx: &mut Context<Self>,
    ) {
        if self.selected != Some(chat) || crate::kit::anim::span(1000).is_zero() {
            return;
        }
        if let Some(file) = &file {
            self.motions.restart(file.id);
            self.fetch(file, cx);
        }
        let file = file.map(|file| file.id);
        self.effects.tap = Some(Tap { chat, message, file, start: Instant::now() });
        cx.notify();
    }

    /// The animation of a Premium sticker goes over it. False if there is none,
    /// or if it plays already.
    pub fn sticker_effect(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) -> bool {
        let sticker = self.message(chat, message).filter(|m| m.media.is_some());
        let Some(file) = sticker.and_then(|m| m.lively.as_ref()).map(|own| own.file) else { return false };
        let plays = |tap: &Tap| (tap.chat, tap.message) == (chat, message) && tap.start.elapsed().as_secs() < LONGEST;
        if self.selected != Some(chat)
            || crate::media::power::saves(crate::media::power::CHAT_EFFECTS)
            || self.effects.tap.as_ref().is_some_and(plays)
        {
            return false;
        }
        self.motions.restart(file);
        self.want_files(&[file], cx);
        self.effects.tap = Some(Tap { chat, message, file: Some(file), start: Instant::now() });
        cx.notify();
        true
    }

    pub fn drop_calls(&mut self, revoke: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let request = functions::delete_all_call_messages(revoke, client);
        self.attempt(t("own_could_not_clear_the"), cx, request);
    }

    pub fn ask_set_name(
        &mut self,
        name: String,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sets.menu = None;
        let field = self.box_field(t("lng_sticker_pack_name"), &title, window, cx);
        self.ask(Dialog::SetName { name, field }, window, cx);
    }

    pub fn rename_set(&mut self, name: String, title: String, cx: &mut Context<Self>) {
        let title: String = title.chars().take(64).collect();
        let Some(client) = self.client() else {
            self.sets.rename_demo(&name, title);
            return cx.notify();
        };
        self.change_own_set(functions::set_sticker_set_title(name, title, client), cx);
    }

    pub fn drop_sticker(&mut self, file: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let file = InputFile::Id(types::InputFileId { id: file });
        self.change_own_set(functions::remove_sticker_from_set(file, client), cx);
    }

    /// Changes a set, then shows the lists as they are now.
    pub fn change_own_set(
        &mut self,
        request: impl Future<Output = Result<(), types::Error>> + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let done = request.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
                this.reload_stickers(cx);
                this.refresh_sets(cx);
            });
        })
        .detach();
    }

    pub fn ask_drop_sticker(&mut self, file: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Sure(Sure::DropSticker { file }), window, cx);
    }
}

/// A large emoji that can be tapped, with the animation over it.
pub fn tappable(message: &Message, body: Div, context: &RowContext) -> Div {
    let (chat, id, view) = (context.chat, message.id, context.view.clone());
    if context.chosen.is_some() {
        return body;
    }
    let shown = context.effects.tap.as_ref().filter(|tap| (tap.chat, tap.message) == (chat, id));
    let shown = shown.and_then(|tap| draw(tap, message, context));
    let press = div().id(("emoji-tap", id as u64)).cursor_pointer().child(body).on_click(
        move |event, _, cx| {
            if event.click_count() == 1 {
                let _ = view.update(cx, |this, cx| this.tap_emoji(chat, id, cx));
            }
        },
    );
    div().relative().child(press).children(shown)
}

/// The animation of a Premium sticker, over the sticker of this size
// ponytail: tdesktop mirrors both on the left side of the chat; a picture can
// not be mirrored here.
pub fn premium_effect(message: &Message, (w, h): (f32, f32), context: &RowContext) -> Option<AnyElement> {
    let tap = context.effects.tap.as_ref().filter(|tap| (tap.chat, tap.message) == (context.chat, message.id))?;
    let (file, size) = (tap.file?, (w * GROW, h * GROW));
    let frame = context.motions.once(file, context.files.get(&file)?, (size.0 * context.scale, size.1 * context.scale))?;
    let place = div()
        .absolute()
        .top(px((h - size.1) / 2.))
        .map(|el| if message.out && !context.wide { el.right(px(-w * SHIFT)) } else { el.left(px(-w * SHIFT)) })
        .w(px(size.0))
        .h(px(size.1))
        .child(img(frame).size_full());
    Some(deferred(place).into_any_element())
}

fn draw(tap: &Tap, message: &Message, context: &RowContext) -> Option<AnyElement> {
    let Some(file) = tap.file else {
        // Only copies of the emoji in the demonstration
        let index = *emoji::isolated(&message.text)?.first()?;
        let sprite = emoji::sprite(index, 40., context.scale);
        let copies = crate::messages::reactions::fountain(tap.start, sprite, 72., 2.6)?;
        return Some(div().absolute().top_0().left_0().size(px(72.)).child(copies).into_any_element());
    };
    let side = SIDE * context.scale;
    let frame = context.motions.once(file, context.files.get(&file)?, (side, side))?;
    let place = div()
        .absolute()
        .top(px(-90.))
        .map(|el| if message.out && !context.wide { el.right(px(-20.)) } else { el.left(px(-20.)) })
        .size(px(SIDE))
        .child(img(frame).size_full());
    Some(deferred(place).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_calls_have_no_problems() {
        let mut rating = Rating { stars: 5, problems: vec![0, 7], ..Rating::default() };
        assert!(rating.told().is_empty());
        rating.stars = 3;
        assert_eq!(rating.told(), [CallProblem::Echo]);
        rating.video = true;
        assert_eq!(rating.told().len(), 2);
    }
}
