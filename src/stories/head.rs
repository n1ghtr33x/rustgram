//! The header of a story: who published it, when, for whom and whose it was
//! first, with the buttons of its film. media_stories_header.cpp

use crate::{
    kit::{
        emoji,
        icons::icon,
        lang::t,
        theme::c,
        tooltip::tip,
    },
    media::viewer_film,
    stories::{
        about::when,
        beside::Place,
        story::Layer,
    },
    ui::{Rustgram, avatar},
};
use gpui::{
    Bounds, Context, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ScrollEvent, Stateful,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{cell::Cell, rc::Rc};

/// storiesVolumeSize and storiesVolumeBottom
const VOLUME: (f32, f32) = (75., 20.);
/// How much a step of the wheel changes the volume
const STEP: f32 = 0.05;

/// The bars above the header: how many stories there are and which one is
/// shown, `progress` of it. storiesSliderMargin, storiesSliderSkip and
/// storiesSliderWidth
fn bars(count: usize, at: usize, progress: f32, top: f32) -> Div {
    // A long album is shown in parts, or the bars would vanish.
    let first = at / 60 * 60;
    let count = count.min(first + 60) - first;
    let gap = if count > 40 { 1. } else { 4. };
    div().absolute().left(px(8.)).right(px(8.)).top(px(top)).flex().gap(px(gap)).children((first..first + count).map(|i| {
        let part = match i.cmp(&at) {
            std::cmp::Ordering::Less => 1.,
            std::cmp::Ordering::Equal => progress.clamp(0., 1.),
            std::cmp::Ordering::Greater => 0.,
        };
        let color = c("mediaviewControlFg");
        let done = div().h_full().w(gpui::relative(part)).rounded(px(1.)).bg(color);
        div().flex_1().h(px(2.)).rounded(px(1.)).bg(color.opacity(0.35)).child(done)
    }))
}

/// A button of the header: storiesPlayButton
fn button(id: &'static str, name: &'static str, light: f32, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.8 * light)
        .hover(move |s| s.opacity(light))
        .child(icon(name, c("mediaviewControlFg"), scale))
}

impl Rustgram {
    /// `progress` is how much of the story has been shown.
    pub fn story_head(&self, place: &Place, progress: f32, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let watching = self.story.as_ref()?;
        let outside = place.outside;
        let (chat, _) = watching.now();
        let own = chat == self.me;
        let me = self.people.get(&chat).filter(|_| own);
        let title = me.map_or_else(|| self.chat_name(chat), |me| me.name.clone());
        let photo = match me {
            Some(me) => self.files.get(&me.photo).cloned(),
            None => self.chat(chat).and_then(|chat| chat.photo.clone()),
        };
        let story = watching.story();
        let about = self.story_about();
        let film = story.and_then(|story| story.media.as_ref()).is_some_and(|media| media.clip.is_some());
        let silent = about.is_some_and(|about| about.silent);

        let badge = about.and_then(|about| about.badge).map(|badge| {
            let (name, [from, to]) = badge.badge();
            let words = badge.words((!own).then_some(&title));
            // storiesBadgePadding around the icon, storiesBadgeShift out of the photo
            let ground = linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
            let round = div()
                .id("story-badge")
                .absolute()
                .left(px(36. + 5. - 18.))
                .top(px(36. + 4. - 18.))
                .size(px(18.))
                .p(px(1.))
                .rounded(px(9.))
                .bg(ground)
                .child(icon(name, c("historyPeerUserpicFg"), scale))
                .on_hover(cx.listener(|this, on: &bool, _, cx| this.story_tip_over(*on, cx)));
            tip(round, words)
        });
        // RepostNameValue or FromNameValue, before the date
        let source = about.and_then(|about| about.source.clone()).map(|source| {
            let name = source.peer.map(|peer| self.chat_name(peer)).filter(|name| !name.is_empty()).unwrap_or(source.name);
            let photo = source.peer.map(|peer| {
                avatar(peer, &name, self.chat(peer).and_then(|chat| chat.photo.as_ref()), 14.).mr(px(3.))
            });
            div()
                .id("story-source")
                .min_w_0()
                .flex()
                .items_center()
                .when(source.repost, |el| el.child(icon("mediaview_mini_repost", c("mediaviewControlFg"), scale).flex_none().mr(px(2.))))
                .children(photo)
                .child(div().min_w_0().truncate().child(emoji::text(&name)))
                .when_some(source.peer, |el, peer| {
                    el.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_story(window, cx);
                        this.open_peer(peer, window, cx);
                    }))
                })
        });
        let date = story.map(|story| {
            let words = when(story.date, about.is_some_and(|about| about.edited));
            if source.is_some() { format!(" • {words}") } else { words }
        });
        let owner = div()
            .id("story-owner")
            .absolute()
            .left(px(12.))
            .top(px(if outside { 2. } else { 17. }))
            .right(px(if film { 98. } else { 58. }))
            .flex()
            .gap(px(14.))
            .cursor_pointer()
            .child(div().relative().flex_none().child(avatar(chat, &title, photo.as_ref(), 36.)).children(badge))
            .child(
                div()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&title)))
                    .child(
                        div()
                            .flex()
                            .whitespace_nowrap()
                            .opacity(0.7)
                            .children(source)
                            .children(date.map(|date| div().flex_none().child(date))),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_story(window, cx);
                this.open_peer(chat, window, cx);
            }));
        let pause = if watching.paused { "player_player_play" } else { "player_player_pause" };
        let top = if outside { 0. } else { 15. };
        let loud = !self.muted && viewer_film::volume() > 0.;
        let sound = film.then(|| {
            let name = if loud && !silent { "player_player_volume_on" } else { "player_player_volume_off" };
            // The volume comes under the button while the mouse is there.
            let button = button("story-sound", name, if silent { 0.5 } else { 1. }, scale);
            let button = if silent { tip(button, t("lng_stories_about_silent")) } else { button };
            div()
                .absolute()
                .right(px(4.))
                .top(px(top))
                .child(button.on_click(cx.listener(move |this, _, _, cx| {
                    if !silent {
                        this.toggle_mute_player(cx);
                    }
                })))
                .children((watching.layer == Layer::Volume && !silent).then(|| self.story_volume(cx)))
                .id("story-loud")
                .on_hover(cx.listener(move |this, on: &bool, _, cx| match silent {
                    true => this.story_tip_over(*on, cx),
                    false => this.story_loud_over(*on, cx),
                }))
        });
        Some(
            div()
                .absolute()
                .left(px(place.left))
                .top(px(if outside { place.top - 59. } else { place.top }))
                .w(px(place.w))
                .h(px(59.))
                .child(bars(watching.all[watching.who].ids.len(), watching.at, progress, if outside { 47. } else { 7. }))
                .child(owner)
                .child(
                    button("story-pause", pause, 1., scale)
                        .absolute()
                        .right(px(if film { 48. } else { 4. }))
                        .top(px(top))
                        .on_click(cx.listener(|this, _, _, cx| this.pause_story(cx))),
                )
                .children(sound),
        )
    }

    /// The story stands while the mouse asks something about it.
    fn story_tip_over(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(watching) = &mut self.story {
            watching.tip = on;
            cx.notify();
        }
    }

    fn story_loud_over(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        match (on, &watching.layer) {
            (true, Layer::None) => watching.layer = Layer::Volume,
            (false, Layer::Volume) => watching.layer = Layer::None,
            _ => return,
        }
        cx.notify();
    }

    /// The volume under its button: storiesVolumeSlider, 3 wide
    fn story_volume(&self, cx: &mut Context<Self>) -> Div {
        let value = if self.muted { 0. } else { viewer_film::volume() as f32 };
        let line = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (place, press, drag) = (line.clone(), line.clone(), line);
        // Up is loud.
        let part = |line: &Cell<Bounds<Pixels>>, y: Pixels| {
            let line = line.get();
            ((line.bottom() - y) / line.size.height.max(px(1.))).clamp(0., 1.)
        };
        let (on, off) = (c("mediaviewPlaybackActiveOver"), c("mediaviewPlaybackActive"));
        let slider = canvas(
            move |bounds: Bounds<Pixels>, _, _| place.set(bounds.inset(px(6.))),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let line = bounds.inset(px(6.));
                let at = line.bottom() - line.size.height * value;
                let x = bounds.center().x;
                let part = |from: Pixels, to: Pixels| Bounds::from_corners(point(x - px(1.5), from), point(x + px(1.5), to));
                window.paint_quad(fill(part(line.top(), at), off).corner_radii(px(1.5)));
                window.paint_quad(fill(part(at, line.bottom()), on).corner_radii(px(1.5)));
                window.paint_quad(fill(Bounds::centered_at(point(x, at), size(px(12.), px(12.))), on).corner_radii(px(6.)));
            },
        );
        div()
            .absolute()
            .top(px(40.))
            .left(px(5.))
            .w(px(30.))
            .h(px(VOLUME.0 + 2. * 6. + VOLUME.1 - 8.))
            .rounded(px(6.))
            .bg(c("mediaviewSaveMsgBg"))
            .occlude()
            .cursor_pointer()
            .child(slider.size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.story_loud(part(&press, event.position.y), cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.story_loud(part(&drag, event.position.y), cx);
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let up = event.delta.pixel_delta(px(20.)).y > px(0.);
                let value = if this.muted { 0. } else { viewer_film::volume() as f32 };
                this.story_loud((value + if up { STEP } else { -STEP }).clamp(0., 1.), cx);
            }))
    }

    /// Sets how loud films are.
    fn story_loud(&mut self, volume: f32, cx: &mut Context<Self>) {
        if self.muted {
            self.toggle_mute_player(cx);
        }
        self.viewer_volume(volume, true, cx);
        cx.notify();
    }
}
