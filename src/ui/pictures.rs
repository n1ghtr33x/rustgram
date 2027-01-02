//! Photos, videos, stickers and large emoji in messages.

use crate::kit::lang::t;
use super::*;
use crate::{
    kit::emoji,
    kit::{anim, boxes::Dialog, icons::icon, particles, radial, tooltip::{date_text, tip_at_rest}},
    telegram::model::{
        CustomEmoji, Mark,
        self, Media, MediaKind, Message,
    },
    media::{autoplay, motion::Motions, power},
    media::playback::{self},
    messages::rich::{self, Kind},
    kit::theme::c,
};
use gpui::{
    Div, FontWeight, Hsla, ObjectFit, Window, canvas, div, img, px,
};
use std::collections::HashMap;

/// The numbers of answers and views before the time, each with its sign in
/// the room that it has for it, and the time itself: BottomInfo::paint.
pub fn counts(mut time: &str, color: Hsla, scale: f32) -> (Vec<Div>, &str) {
    let mut counts = Vec::new();
    for (room, name) in [(model::ARROW, "history_replies"), (model::EYE, "history_views")] {
        let Some((count, rest)) = time.strip_prefix(room).and_then(|rest| rest.split_once("  ")) else { continue };
        let sign = div().absolute().left_0().top_0().h(px(LINE)).flex().items_center();
        let sign = sign.child(icon(name, color, scale));
        // historyViewsSpace
        counts.push(div().relative().flex_none().mr(px(8.)).child(format!("{room}{count}")).child(sign));
        time = rest;
    }
    (counts, time)
}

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

/// historyPinWidth, where a pinned message has its pin before the time
pub fn pin_width(message: &Message) -> f32 {
    if message.pinned { 24. } else { 0. }
}

/// The time of a message on its own plate, over a picture. `width` is what
/// its words need.
pub fn time_plate(message: &Message, width: f32, sent: Option<Tick>, bg: Hsla, fg: Hsla, row: &RowContext) -> Div {
    let (state, scale, time) = (if sent.is_some() { STATE } else { 0. }, row.scale, message.stamp());
    let pin = pin_width(message);
    let (counts, clock) = counts(&time, fg, scale);
    let place = |sign: Div, left: f32, top: f32| sign.absolute().left(px(left)).top(px(top));
    div()
        .absolute()
        .w(px(pin + width + state + 16.))
        .h(px(LINE + 4.))
        .pl(px(pin + 8.)) // msgDateImgPadding
        .py(px(2.))
        .rounded(px(11.))
        .whitespace_nowrap()
        .bg(bg)
        .text_color(fg)
        .when(pin > 0., |el| el.child(place(div().child(icon("history_pin", fg, scale)), 8., 2.)))
        .children(crate::messages::effects::mark(message, row).map(|sign| place(div().child(sign), pin + 8., 2.)))
        .child(div().flex().children(counts).child(clock.to_string()))
        .children(sent.map(|tick| place(tick.draw(fg, scale), pin + width + 17., 5.)))
        .child(tip_at_rest(div().id(("date-tip", message.id as u64)), date_text(message)).absolute().inset_0())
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
    cell(message, media, context, size, radii, false, true)
}

/// With `crop` the picture fills its place, whatever its shape is. Without
/// `plays` a film does not play in it by itself.
pub fn cell(
    message: i64,
    media: &Media,
    context: &RowContext,
    (w, h): (f32, f32),
    radii: [f32; 4],
    crop: bool,
    plays: bool,
) -> Div {
    let RowContext { files, scale, .. } = context;
    let key = (context.chat, message);
    // Photo::draw: the picture lies under its blurred copy and the particles
    // while they fade.
    let secret = rich::secret(key, media.file);
    let veil = if media.veiled { context.selecting.borrow().veil(secret) } else { 0. };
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
    let film = || if plays && !veiled { autoplay::frame(message, media, context, drawn) } else { None };
    let frame = played.or_else(film).or_else(|| {
        let file = media.motion?;
        let kind = match media.kind {
            MediaKind::Sticker => power::STICKERS_CHAT,
            // ShouldAutoPlay
            MediaKind::Gif | MediaKind::Circle if !context.moves(message, media.kind, file) => return None,
            MediaKind::Gif | MediaKind::Circle => power::GIFS_CHAT,
            _ => 0,
        };
        context.motions.of(kind).show(file, files.get(&file)?, drawn)
    });
    let own = match frame {
        _ if veiled => None,
        Some(frame) => Some(img(frame)),
        None => files.get(&media.file).map(|path| img(path.clone())),
    };
    let [tl, tr, br, bl] = radii;
    let soft = media.preview.as_ref().map(crate::messages::thumb::soft);
    let round = media.kind == MediaKind::Circle;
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
                    let (places, corners) = match round {
                        true => (crate::media::once::slices(bounds, window.scale_factor()), Default::default()),
                        false => (vec![bounds], corners),
                    };
                    particles::cover(&places, bounds.origin, corners, None, window, cx);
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
                        selecting.borrow_mut().reveal(secret);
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
                                .child(t("own_press_to_view")),
                        )
                    })
                    .on_click(playback::viewing(context, message))
                    // HistoryInner::prepareDrag: a photo is pulled to another chat.
                    .map(|el| crate::chats::carry::pulls(el, std::rc::Rc::new([message].into()), context)),
            )
        })
        .children(media.clip.filter(|_| !veiled).map(|clip| {
            let over = playback::overlay(message, media.kind, clip, context, (w, h));
            crate::chats::carry::pulls(over, std::rc::Rc::new([message].into()), context)
        }))
        .children(Some(media).filter(|media| media.kind == MediaKind::Photo).and_then(|media| transfer(message, media, context)))
}

/// Photo::draw: while a photo comes or goes, the arc of it and the cross that
/// stops it.
fn transfer(message: i64, media: &Media, context: &RowContext) -> Option<Div> {
    let loaded = context.files.contains_key(&media.file);
    // The numbers that the server gives are multiples of this: the message
    // is still being sent.
    let goes = message % (1 << 20) != 0;
    let (progress, file) = (&context.progress, media.file);
    let (done, total) = progress.get(&file).or_else(|| progress.get(&media.full).filter(|_| goes))?;
    let over = done >= total;
    if loaded && !goes && !over {
        return None;
    }
    let share = *done as f32 / (*total).max(1) as f32;
    let (view, chat) = (context.view.clone(), context.chat);
    let button = play_circle("history_file_cancel", context.scale)
        .relative()
        .id(("photo-way", message as u64))
        .cursor_pointer()
        .child(radial::radial("radial", share, c("historyFileThumbRadialFg")).absolute().inset(px(1.5)))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| {
                if loaded {
                    // PhotoCancelClickHandler: what is not sent yet is deleted, if the user is sure.
                    this.dust_look([message]);
                    this.ask(Dialog::Delete { chat, messages: vec![message], revoke: true, choice: false }, window, cx);
                } else {
                    this.press(chat, message, file, playback::Action::Load, cx);
                }
            });
        });
    // radialOpacity: the button fades together with its arc.
    let button = anim::follow(
        ("photo-way-over", message as u64),
        [f32::from(!over)],
        anim::RADIAL_DURATION,
        button,
        |el, [shown]| el.opacity(shown),
    );
    Some(div().absolute().inset_0().flex().items_center().justify_center().child(button))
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
    let time_width = measure(&message.stamp(), 200., FontWeight::NORMAL, window).0;
    let (bg, fg) = (crate::kit::backdrop::service_bg(), c("msgServiceFg"));
    let plate = time_plate(message, time_width, sent, bg, fg, row).bottom_0();
    // Next to an incoming sticker, but over an outgoing one.
    let right = sent.is_some() && !row.wide;
    let beside = time_width + pin_width(message);
    let plate = plate.right(px(if right { 0. } else { -beside }));
    // As under a photo: the time chooses the message and pulls it out of the chat.
    let (view, id) = (row.view.clone(), message.id);
    let plate = plate.id(("stamp-plate", message.id as u64)).on_click(move |_, _, cx| {
        let _ = view.update(cx, |this, cx| this.choose_message(id, false, cx));
    });
    let plate = crate::chats::carry::pulls(plate, std::rc::Rc::new([message.id].into()), row);
    let words = crate::media::speech::round_button(message, right, beside, room - body_width, row);
    let body = body.child(plate).children(words);
    let side = message.reply.as_ref().map(|reply| {
        let width = quote_width(reply, window).min(room - body_width - 6.).max(80.);
        quote(reply, message.id, fg, bg, row).flex_none().w(px(width)).text_color(fg)
    });
    let line = div().flex().items_start().gap(px(6.)); // msgReplyPadding.left
    if right {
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
        Some(emoji::Own { range: range.clone(), file, path, motions: motions.of(power::EMOJI_CHAT) })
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
    /// Whether a GIF or round message plays by itself here.
    pub fn alone(&self, kind: MediaKind, file: i32) -> bool {
        autoplay::alone(self.view.entity_id(), (self.chat, self.kind), kind, file)
    }

    /// Whether it moves, by itself or after a click.
    pub fn moves(&self, message: i64, kind: MediaKind, file: i32) -> bool {
        self.alone(kind, file) || autoplay::begun(self.view.entity_id(), (self.chat, message))
    }

    /// What is drawn for a custom emoji in a text.
    pub fn frame(&self, entity: &rich::Entity) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let Kind::Custom(id) = entity.kind else { return None };
        self.custom_frame(id)
    }

    pub fn custom_frame(&self, id: i64) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let file = self.custom.get(&id)?.media.as_ref()?.motion?;
        self.motions.of(power::EMOJI_CHAT).show(file, self.files.get(&file)?, (18. * self.scale, 18. * self.scale))
    }

    pub fn custom_picture(&self, id: i64, side: f32) -> Option<gpui::Img> {
        custom_picture(id, side, self.scale, &self.custom, &self.files, &self.motions.of(power::EMOJI_CHAT))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stand_apart_from_the_time() {
        let read = |message: Message| {
            let time = message.stamp();
            let (counts, clock) = counts(&time, gpui::black(), 1.);
            (counts.len(), clock == Message::default().stamp())
        };
        assert_eq!(read(Message::default()), (0, true));
        assert_eq!(read(Message { views: 1200, ..Message::default() }), (1, true));
        assert_eq!(read(Message { replies: 3, ..Message::default() }), (1, true));
        assert_eq!(read(Message { replies: 3, views: 1200, ..Message::default() }), (2, true));
    }
}
