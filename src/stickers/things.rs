//! What the menu of a sticker or a GIF in the panel can do with it: sending it
//! quietly, at another time or with a caption.

use crate::kit::lang::say;
use crate::{
    kit::{boxes::Dialog, field::field as line, input::TextInput, lang::t, theme::c},
    messages::later::How,
    stories::shelf::Thing,
    telegram::model::{self, Media, fit},
    ui::{Rustgram, menu_item},
};
use gpui::{Context, Div, Entity, ObjectFit, Stateful, Window, div, img, prelude::*, px};

/// The box without its padding, and the most of its height for the GIF
const WIDE: f32 = 320. - 2. * 24.;
const HIGH: f32 = 260.;

impl Rustgram {
    fn send_thing(&mut self, thing: &Thing, how: How, cx: &mut Context<Self>) {
        self.how = how;
        match thing {
            Thing::Gif(gif) => self.send_gif(gif, cx),
            Thing::Sticker(sticker, _) => self.send_sticker(sticker, cx),
        }
        self.how = How::default();
    }

    /// FillSendMenu, and what gifs_list_widget.cpp adds to it
    pub fn thing_send_items(&self, thing: &Thing, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        // An answer to a story goes to its author.
        let story = self.story.as_ref().map(|watching| watching.now().0);
        let chat = match story {
            Some(author) => self.story_answers().then_some(author),
            None => self.selected.filter(|_| self.can_write()),
        };
        let Some(chat) = chat else { return Vec::new() };
        let own = chat == self.me;
        let mut items = Vec::new();
        if !own {
            let quiet = !self.goes_quietly(chat);
            let (name, label) = match quiet {
                true => ("menu_silent", t("lng_send_silent_message")),
                false => ("menu_send", t("lng_shortcuts_just_send")),
            };
            let thing = thing.clone();
            items.push(menu_item("thing-quiet", name, label, scale).on_click(cx.listener(move |this, _, _, cx| {
                this.thing_menu = None;
                this.send_thing(&thing, How { quiet: Some(quiet), ..How::default() }, cx);
            })));
        }
        // The server cannot keep what it cannot read, and an answer to a story
        // goes at once: SendMenu::Type::SilentOnly.
        if story.is_none() && self.chat(chat).is_some_and(|chat| chat.secret.is_none()) {
            let label = t(if own { "lng_reminder_message" } else { "lng_schedule_message" });
            let thing = thing.clone();
            items.push(menu_item("thing-later", "menu_calendar", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.thing_menu = None;
                    let thing = thing.clone();
                    let send = move |this: &mut Self, at, _: &mut Window, cx: &mut Context<Self>| {
                        if this.story.is_none() && this.selected == Some(chat) {
                            // Whatever keeps it back is told in place of this.
                            this.notify_user(say("own_will_be_sent", &[("value", &model::exact(at))]), cx);
                            this.send_thing(&thing, How { at: Some(at), ..How::default() }, cx);
                        }
                    };
                    this.ask_when_then(t("own_when_to_send"), send, window, cx);
                },
            )));
        }
        if let Thing::Gif(gif) = thing {
            let (gif, label) = (gif.clone(), t("lng_send_gif_with_caption"));
            items.push(menu_item("thing-caption", "menu_edit", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.thing_menu = None;
                    let field = this.box_field(t("lng_photo_caption"), "", window, cx);
                    this.ask(Dialog::Gif { gif: gif.clone(), field }, window, cx);
                },
            )));
        }
        items
    }

    /// SendGifWithCaptionBox
    // ponytail: the caption is one line, without the button for emoji and
    // without editing the film; take the box of attached pictures for more.
    pub fn gif_box(&self, gif: &Media, field: &Entity<TextInput>, scale: f32) -> Div {
        let (w, h) = fit(gif.width, gif.height, WIDE, HIGH);
        let frame = gif
            .motion
            .and_then(|file| self.motions.show(file, self.files.get(&file)?, (w * scale, h * scale)))
            .map(img)
            .or_else(|| self.files.get(&gif.file).map(|path| img(path.clone())))
            .or_else(|| gif.preview.clone().map(img));
        let frame = frame.map(|frame| frame.size_full().rounded(px(6.)).object_fit(ObjectFit::Cover));
        div()
            .child(div().mx_auto().w(px(w)).h(px(h)).rounded(px(6.)).bg(c("windowBgOver")).children(frame))
            .child(line(field))
    }
}
