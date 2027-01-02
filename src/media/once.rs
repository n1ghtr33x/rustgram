//! A voice or round message that is played only once: it plays in a layer of
//! its own over the window, which tells about that and closes with the end of
//! the message (chat_helpers/ttl_media_layer_widget.cpp).

use crate::{
    kit::{anim, emoji, icons::icon, lang::{t, tf}, radial, theme::c},
    media::playback::{Action, CIRCLE, presser, transfer},
    telegram::model::{CardKind, ChatKind, Media, MediaKind, Message, duration},
    ui::{RowContext, RowMore, Rustgram, Tick, bubble, length_plate, measure, picture},
};
use gpui::{
    AnyElement, Bounds, Context, Div, FillOptions, FillRule, FontWeight, Image, ImageFormat, KeyDownEvent, PathBuilder,
    PathStyle, Pixels, Window, canvas, div, img, point, prelude::*, px, size,
};
use std::{sync::Arc, time::Duration};

/// What the layer shows. The message itself may be gone already.
pub struct Once {
    pub chat: i64,
    pub message: Message,
    /// Its time is over and it fades.
    leaves: bool,
}

/// Whether a message plays in the layer
fn plays_once(message: &Message) -> bool {
    let voice = message.card.as_ref().is_some_and(|card| matches!(card.kind, CardKind::Voice { .. }));
    let circle = message.media.as_ref().is_some_and(|media| media.kind == MediaKind::Circle);
    message.vanishes && (voice || circle)
}

impl Rustgram {
    /// A message begins to play: opens the layer if it plays only once.
    pub(super) fn once_begins(&mut self, chat: i64, message: i64) {
        let found = self.found_message(chat, message).filter(|message| plays_once(message));
        if let Some(message) = found.cloned() {
            self.once = Some(Once { chat, message, leaves: false });
        }
    }

    /// Nothing plays any more: the layer goes.
    pub(super) fn once_ends(&mut self, cx: &mut Context<Self>) {
        let Some(once) = self.once.as_mut().filter(|once| !once.leaves) else { return };
        once.leaves = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(anim::QUICK) + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                if this.once.as_ref().is_some_and(|once| once.leaves) {
                    this.once = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Escape closes the layer, and no other key gets past it.
    pub(super) fn once_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let shown = self.once.as_ref().is_some_and(|once| !once.leaves);
        if shown && event.keystroke.key == "escape" {
            self.stop_playing(cx);
        }
        shown
    }

    /// Whether the window is kept out of screenshots for the layer: a round
    /// message is not for them (setupPresenter). The viewer, which is drawn
    /// with every frame, asks it and decides for the whole window.
    // ponytail: the whole window is kept out of them, in Telegram only the message.
    pub(super) fn once_hides(&self) -> bool {
        self.once.as_ref().is_some_and(|once| once.message.media.is_some())
    }

    pub fn once_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let once = self.once.as_ref()?;
        let (message, leaves) = (&once.message, once.leaves);
        let round = message.media.is_some();
        let view = window.viewport_size();
        let width = view.width.as_f32();
        let chat = self.chat(once.chat)?;
        let context = self.plain_context(chat, width, window.scale_factor(), cx);
        let post = chat.kind == ChatKind::Channel;
        let sent = (message.out && !post).then_some(Tick::Sent);
        let element = if let Some(media) = &message.media {
            let side = CIRCLE.min(width - 32.);
            picture(message.id, media, &context, (side, side), [side / 2.; 4])
        } else {
            let more = RowMore::default();
            bubble(message, &[], true, true, sent, (width - 32.).min(430.), 0., None, &more, &context, window).0
        };
        let key = match (round, message.out) {
            (false, false) => "lng_ttl_voice_tooltip_in",
            (false, true) => "lng_ttl_voice_tooltip_out",
            (true, false) => "lng_ttl_round_tooltip_in",
            (true, true) => "lng_ttl_round_tooltip_out",
        };
        let close = div()
            .id("once-close")
            .absolute()
            .bottom(px(14.)) // ttlMediaButtonBottomSkip
            .h(px(31.))
            .px(px(16.))
            .rounded_full()
            .bg(c("shadowFg"))
            .text_color(c("activeButtonFg"))
            .font_weight(FontWeight::SEMIBOLD)
            .flex()
            .items_center()
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Rounded(15.5), "shadowFg"))
            .child(t(if message.out { "lng_close" } else { "lng_ttl_voice_close_in" }))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.stop_playing(cx)
            }));
        let tip = once_tip(key, &short_name(&chat.title), window).relative().child(tip_arrow());
        let layer = div()
            .id("once")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c("layerBg"))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| this.stop_playing(cx)))
            .child(tip.mb(px(13. + 6.)))
            .child(div().relative().child(element).child(
                // Its time chooses nothing here and its name opens nothing: a click only stops it and goes on.
                div().id("once-body").absolute().inset_0().occlude().cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(player) = this.playing.borrow().as_ref() {
                        player.toggle();
                    }
                })),
            ))
            // As much below as the words take above, so that the message is in the middle
            .child(div().h(px(19. + 12. + 18.)))
            .child(close);
        let id = if leaves { "once-out" } else { "once-in" };
        Some(anim::show(id, anim::QUICK, layer, move |el, t| el.opacity(if leaves { 1. - t } else { t })).into_any_element())
    }
}

/// A round message that plays only once, where it stands in its chat: nothing
/// of it is seen there, and the fire over it plays it (CreateTtlPaintCallback).
pub fn covered(message: &Message, media: &Media, side: f32, context: &RowContext) -> Div {
    // historyFileInPause at every side; then the icon, and a quarter for the fire
    let (disc, badge) = ((side - 2. * 3. * 32.).max(44.), 24.);
    let corner = disc - badge * 0.75;
    let under = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut path = PathBuilder::fill();
            path.style = PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero });
            for (at, wide) in [(0., disc), (corner, badge)] {
                let half = px(wide / 2.);
                let left = bounds.origin + point(px(at), px(at) + half);
                let right = left + point(px(wide), px(0.));
                path.move_to(left);
                path.arc_to(point(half, half), px(0.), false, true, right);
                path.arc_to(point(half, half), px(0.), false, true, left);
                path.close();
            }
            if let Ok(path) = path.build() {
                // shadowFg three times over itself
                let color = c("shadowFg");
                window.paint_path(path, color.alpha(1. - (1. - color.a).powi(3)));
            }
        },
    );
    let fire = Image::from_bytes(ImageFormat::Svg, include_bytes!("../../assets/ttl/video_message_icon.svg").to_vec());
    let sign = icon("chat_audio_once", c("historyFileThumbIconFg"), context.scale);
    let (file, seconds) = media.clip.map_or((0, 0), |clip| (clip.file, clip.seconds));
    let way = transfer(context.view.entity_id(), &context.progress, &context.playing, (context.chat, message.id), file);
    let place = (side - disc) / 2.;
    let over = div()
        .id(("fire", message.id as u64))
        .absolute()
        .inset_0()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(place))
                .top(px(place))
                .size(px(disc))
                .child(under.absolute().inset_0())
                .child(img(Arc::new(fire)).absolute().left(px(disc / 4.)).top(px(disc / 4.)).size(px(disc / 2.)))
                .child(sign.absolute().left(px(corner)).top(px(corner)))
                .children(way.map(|(done, total)| {
                    let share = done as f32 / total.max(1) as f32;
                    radial::radial("radial", share, c("historyFileThumbRadialFg")).absolute().inset(px(1.5))
                })),
        )
        .child(length_plate(duration(seconds)).left_0().top(px(side - 22.)))
        .on_click(presser(context, message.id, file, Action::Play));
    // Under the particles of a spoiler, as in Gif::draw
    let hidden = Media { veiled: true, ..media.clone() };
    picture(message.id, &hidden, context, (side, side), [side / 2.; 4]).child(over)
}

/// A round place as slices of two pixels of the screen: a piece of the pattern
/// of particles cannot be rounder than half of itself.
pub fn slices(round: Bounds<Pixels>, scale: f32) -> Vec<Bounds<Pixels>> {
    let (radius, high) = (round.size.width.as_f32() / 2., 2. / scale);
    let top = (round.top().as_f32() * scale).round() / scale;
    let slice = |row: usize| {
        let from = (row as f32 + 0.5) * high - radius;
        let half = (radius * radius - from * from).max(0.).sqrt();
        let left = round.left() + px(radius - half);
        Bounds::new(point(left, px(top + row as f32 * high)), size(px(2. * half), px(high)))
    };
    (0..(2. * radius / high) as usize).map(slice).collect()
}

/// PeerData::shortName: the first word of a name
pub(super) fn short_name(title: &str) -> String {
    title.split(' ').next().unwrap_or_default().to_string()
}

/// What tells that something is seen or heard only once; `name` is who it was
/// sent to (MakeTtlTooltipContent, defaultImportantTooltip).
pub(super) fn once_tip(key: &str, name: &str, window: &Window) -> Div {
    let text = tf(key, &[("user", name)]);
    let plain = text.replace("**", "");
    // dialogsStoriesTooltipMaxWidth
    let width = measure(&plain, 200., FontWeight::NORMAL, window).0.ceil() + 2.;
    div()
        .flex_none()
        .px(px(10.))
        .pt(px(3.))
        .pb(px(5.))
        .rounded(px(11.))
        .bg(c("importantTooltipBg"))
        .text_color(c("importantTooltipFg"))
        .child(div().w(px(width)).child(emoji::rich(&text)))
}

/// The arrow below such words that points at what they are about
fn tip_arrow() -> Div {
    let color = c("importantTooltipBg");
    let arrow = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut path = PathBuilder::fill();
            path.move_to(bounds.origin);
            path.line_to(bounds.top_right());
            path.line_to(point(bounds.center().x, bounds.bottom()));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    );
    let place = div().absolute().left_0().right_0().bottom(px(-5.)).flex().justify_center();
    place.child(arrow.flex_none().w(px(10.)).h(px(5.)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::{Card, demo_media};

    #[test]
    fn slices_make_a_circle() {
        let round = Bounds::new(point(px(10.3), px(20.)), size(px(240.), px(240.)));
        let slices = slices(round, 1.25);
        let area: f32 = slices.iter().map(|slice| slice.size.width.as_f32() * slice.size.height.as_f32()).sum();
        assert!((area / (std::f32::consts::PI * 120. * 120.) - 1.).abs() < 0.01, "{area}");
        assert!(slices.iter().all(|slice| slice.left() >= round.left() && slice.right() <= round.right() + px(0.01)));
    }

    #[test]
    fn only_vanishing_sounds_have_the_layer() {
        let kind = CardKind::Voice { seconds: 3, shape: Vec::new(), heard: false };
        let voice = Message { card: Some(Card { file: 8, size: 1, kind }), ..Message::default() };
        assert!(!plays_once(&voice));
        assert!(plays_once(&Message { vanishes: true, ..voice }));
        let with = |kind| Message { media: Some(demo_media(kind)), vanishes: true, ..Message::default() };
        assert!(plays_once(&with(MediaKind::Circle)));
        // The viewer shows these.
        assert!(!plays_once(&with(MediaKind::Photo)) && !plays_once(&with(MediaKind::Video)));
        assert_eq!(short_name("Лена Соколова"), "Лена");
    }
}
