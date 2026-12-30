//! Photos, videos, stickers and large emoji in messages.

use super::*;
use crate::{
    kit::emoji,
    kit::{icons::icon, particles},
    telegram::model::{
        CustomEmoji, Mark,
        self, Media, MediaKind, Message,
    },
    media::motion::Motions,
    media::playback::{self},
    messages::rich::{self, Kind},
    kit::theme::c,
};
use gpui::{
    Div, FontWeight, Hsla, ObjectFit, Window, canvas, div, img, px,
};
use std::collections::HashMap;

/// The eye before the number of views, where the time has room for it
pub fn eye(time: &str, color: Hsla, scale: f32) -> Option<Div> {
    let eye = icon("history_views", color, scale);
    time.starts_with(model::EYE)
        .then(|| div().absolute().left_0().top_0().h(px(LINE)).flex().items_center().child(eye))
}

/// The time on its own plate, over a picture.
/// The mark after the time of an own message
#[derive(Clone, Copy, PartialEq)]
pub enum Tick {
    Sending,
    Failed,
    Sent,
    Read,
}

impl Tick {
    pub fn draw(self, color: Hsla, scale: f32) -> Div {
        let name = match self {
            Self::Sending => "dialogs_dialogs_sending",
            Self::Sent => "history_sent",
            Self::Read => "history_received",
            Self::Failed => {
                return div()
                    .size(px(13.))
                    .rounded_full()
                    .bg(c("attentionButtonFg"))
                    .text_color(c("windowFgActive"))
                    .text_size(px(10.))
                    .line_height(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_center()
                    .child("!");
            }
        };
        div().child(icon(name, color, scale))
    }
}

pub fn time_plate(time: String, width: f32, sent: Option<Tick>, bg: Hsla, fg: Hsla, scale: f32) -> Div {
    let state = if sent.is_some() { STATE } else { 0. };
    div()
        .absolute()
        .w(px(width + state + 16.))
        .h(px(LINE + 4.))
        .px(px(8.)) // msgDateImgPadding
        .py(px(2.))
        .rounded(px(11.))
        .whitespace_nowrap()
        .bg(bg)
        .text_color(fg)
        .children(eye(&time, fg, scale).map(|eye| eye.left(px(8.)).top(px(2.))))
        .child(time)
        .children(sent.map(|tick| tick.draw(fg, scale).absolute().left(px(width + 17.)).top(px(5.))))
}

/// A picture in a box, with its blurred preview until the file arrives and
/// beside pictures whose proportions differ from the box.
/// `radii` go clockwise from the top left.
pub fn picture(
    message: i64,
    media: &Media,
    context: &RowContext,
    size: (f32, f32),
    radii: [f32; 4],
) -> Div {
    cell(message, media, context, size, radii, false)
}

/// With `crop` the picture fills its place, whatever its shape is.
pub fn cell(
    message: i64,
    media: &Media,
    context: &RowContext,
    (w, h): (f32, f32),
    radii: [f32; 4],
    crop: bool,
) -> Div {
    let RowContext { files, scale, .. } = context;
    let key = (context.chat, message);
    // Photo::draw: the picture lies under its blurred copy and the particles
    // while they fade.
    let veil = if media.veiled { context.selecting.borrow().veil(key) } else { 0. };
    let veiled = veil == 1.;
    let layer = |image: gpui::Img, fit, [tl, tr, br, bl]: [f32; 4]| {
        image
            .absolute()
            .left_0()
            .top_0()
            .size_full()
            .object_fit(fit)
            .rounded_tl(px(tl))
            .rounded_tr(px(tr))
            .rounded_br(px(br))
            .rounded_bl(px(bl))
    };
    let same_shape = (media.width * h / (media.height.max(1.) * w) - 1.).abs() < 0.03;
    let (object_fit, own_radii) =
        if same_shape || crop { (ObjectFit::Cover, radii) } else { (ObjectFit::Contain, [0.; 4]) };
    // Films are drawn in their own shape, large enough to fill the place.
    let drawn = match crop {
        true => {
            let grow = (w / media.width.max(1.)).max(h / media.height.max(1.)) * scale;
            (media.width * grow, media.height * grow)
        }
        false => (w * scale, h * scale),
    };
    let mut playing = context.playing.borrow_mut();
    let player = playing.as_mut().filter(|player| player.plays(context.chat, message));
    let played = player.and_then(|player| {
        if !context.covered {
            player.resize(drawn);
        }
        player.shown.clone()
    });
    drop(playing);
    let frame = played.or_else(|| {
        let file = media.motion?;
        context.motions.show(file, files.get(&file)?, drawn)
    });
    let own = match frame {
        _ if veiled => None,
        Some(frame) => Some(img(frame)),
        None => files.get(&media.file).map(|path| img(path.clone())),
    };
    let [tl, tr, br, bl] = radii;
    let soft = media.preview.as_ref().map(crate::messages::thumb::soft);
    // It disappears after it was looked at.
    let hidden = media.kind == MediaKind::Photo && media.file == 0;
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .when(media.clip.is_some() || hidden || veiled, |el| {
            // A video may have no picture at all.
            el.bg(c("msgDateImgBg")).rounded_tl(px(tl)).rounded_tr(px(tr)).rounded_br(px(br)).rounded_bl(px(bl))
        })
        .children(soft.clone().map(|p| layer(img(p), ObjectFit::Cover, radii)))
        .children(own.map(|own| layer(own, object_fit, own_radii)))
        .when(veil > 0., |el| {
            let mist = canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let corners = gpui::Corners { top_left: px(tl), top_right: px(tr), bottom_right: px(br), bottom_left: px(bl) };
                    particles::cover(&[bounds], bounds.origin, corners, None, window, cx);
                    if !veiled {
                        window.request_animation_frame();
                    }
                },
            );
            let copy = soft.map(|p| layer(img(p), ObjectFit::Cover, radii));
            el.child(div().absolute().inset_0().opacity(veil).children(copy.filter(|_| !veiled)).child(mist.absolute().inset_0()))
        })
        .when(veiled, |el| {
            let (view, selecting) = (context.view.clone(), context.selecting.clone());
            el.child(
                div()
                    .id(("veil", message as u64))
                    .absolute()
                    .inset_0()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        selecting.borrow_mut().reveal(key);
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }),
            )
        })
        .when(media.kind == MediaKind::Photo && !veiled, |el| {
            el.child(
                div()
                    .id(("view", message as u64))
                    .absolute()
                    .inset_0()
                    .cursor_pointer()
                    .when(hidden, |el| {
                        el.flex().items_center().justify_center().child(
                            div()
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(13.))
                                .bg(c("msgDateImgBg"))
                                .text_color(c("msgDateImgFg"))
                                .child("Нажмите, чтобы посмотреть"),
                        )
                    })
                    .on_click(playback::viewing(context, message)),
            )
        })
        .children(media.clip.filter(|_| !veiled).map(|clip| playback::overlay(message, media.kind, clip, context, (w, h))))
}

/// A sticker or large emoji without a bubble: its time, and the quote beside it
/// when it is an answer.
pub fn unwrapped(
    message: &Message,
    body: Div,
    body_width: f32,
    sent: Option<Tick>,
    room: f32,
    row: &RowContext,
    window: &Window,
) -> Div {
    let time = message.stamp();
    let time_width = measure(&time, 200., FontWeight::NORMAL, window).0;
    let (bg, fg) = (crate::kit::backdrop::service_bg(), c("msgServiceFg"));
    let plate = time_plate(time, time_width, sent, bg, fg, row.scale).bottom_0();
    // Next to an incoming sticker, but over an outgoing one.
    let plate = plate.right(px(if sent.is_some() { 0. } else { -time_width }));
    let plate = plate.children(crate::messages::effects::mark(message, row).map(|el| el.left(px(8.)).top(px(4.))));
    let body = body.child(plate);
    let side = message.reply.as_ref().map(|reply| {
        let width = quote_width(reply, window).min(room - body_width - 6.).max(80.);
        quote(reply, message.id, fg, bg, row).flex_none().w(px(width)).text_color(fg)
    });
    let line = div().flex().items_start().gap(px(6.)); // msgReplyPadding.left
    if sent.is_some() {
        line.children(side).child(body)
    } else {
        line.child(body).children(side)
    }
}

/// Up to three emoji on their own, with room for the time below.
/// The custom emoji of a line whose pictures are here already.
pub fn owns(
    marks: &[Mark],
    custom: &HashMap<i64, CustomEmoji>,
    files: &Files,
    motions: &Motions,
) -> Vec<emoji::Own> {
    let own = |(range, id): &Mark| {
        let file = custom.get(id)?.media.as_ref()?.motion?;
        let path = files.get(&file)?.clone();
        Some(emoji::Own { range: range.clone(), file, path, motions: motions.clone() })
    };
    marks.iter().filter_map(own).collect()
}

impl Rustgram {
    /// What is played in the preview of a message.
    pub fn own_emoji(&self, message: Option<&Message>) -> Vec<emoji::Own> {
        self.own_marks(&message.map(Message::marks).unwrap_or_default())
    }

    pub fn own_marks(&self, marks: &[Mark]) -> Vec<emoji::Own> {
        owns(marks, &self.custom, &self.files, &self.motions)
    }
}

/// The picture of a custom emoji, if it is here already.
pub fn custom_picture(
    id: i64,
    side: f32,
    scale: f32,
    custom: &HashMap<i64, CustomEmoji>,
    files: &Files,
    motions: &Motions,
) -> Option<gpui::Img> {
    let media = custom.get(&id)?.media.as_ref()?;
    let image = match media.motion {
        Some(file) => img(motions.show(file, files.get(&file)?, (side * scale, side * scale))?),
        None => img(files.get(&media.file)?.clone()),
    };
    Some(image.flex_none().size(px(side)).object_fit(ObjectFit::Contain))
}

impl RowContext {
    /// What is drawn for a custom emoji in a text.
    pub fn frame(&self, entity: &rich::Entity) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let Kind::Custom(id) = entity.kind else { return None };
        self.custom_frame(id)
    }

    pub fn custom_frame(&self, id: i64) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let file = self.custom.get(&id)?.media.as_ref()?.motion?;
        self.motions.show(file, self.files.get(&file)?, (18. * self.scale, 18. * self.scale))
    }

    pub fn custom_picture(&self, id: i64, side: f32) -> Option<gpui::Img> {
        custom_picture(id, side, self.scale, &self.custom, &self.files, &self.motions)
    }
}

/// A single emoji that moves: maxAnimatedEmojiSize.
pub fn lively_emoji(message: &Message, media: &Media, context: &RowContext) -> Option<(Div, f32)> {
    const SIDE: f32 = 112.;
    if !context.files.contains_key(&media.motion.unwrap_or(media.file)) {
        return None;
    }
    let body = div()
        .relative()
        .flex_none()
        .w(px(SIDE))
        .h(px(SIDE + LINE + 6.))
        .child(picture(message.id, media, context, (SIDE, SIDE), [0.; 4]));
    Some((body, SIDE))
}

pub fn large_emoji(emoji: &[u16], out: bool, scale: f32) -> (Div, f32) {
    // largeEmojiSize 36, largeEmojiSkip 4. A single one is animated and larger in
    // Telegram; 72 is as large as the pictures go.
    let side = if emoji.len() == 1 { 72. } else { 36. };
    let row = emoji.len() as f32 * (side + 4.) - 4.;
    let width = row.max(if out { 78. } else { 48. });
    let body = div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(side + LINE + 6.))
        .flex()
        .gap(px(4.))
        .when(out, |el| el.justify_end())
        .children(emoji.iter().map(|index| emoji::picture(*index, side, scale)));
    (body, width)
}
