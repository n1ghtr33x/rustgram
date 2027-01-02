//! The editor of a film in the box: which part of it is sent, how large it is,
//! with or without its sound, or as a GIF. video_editor.cpp,
//! editor_trim_timeline.cpp and video_quality_slider.cpp of Telegram Desktop.

use super::{BAR, BAR_WIDTH, SKIP, bar, behind, blurred, edge_button};
use crate::{
    app::{hidden, keys},
    kit::{anim, grab, icons::icon, lang::{t, tf}, theme::c, tooltip::tip},
    media::{
        attach::{self, Attachment, Source, outgoing},
        player::{Player, Track},
        recode::{self, Cut},
        record::drawable,
    },
    telegram::model::{duration, file_size, fit},
    ui::{Rustgram, title_height, key_stop, step_focus},
};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Div, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, RenderImage, Stateful, WeakEntity, Window, canvas,
    div, img, prelude::*, px,
};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering}},
    time::{Duration, Instant},
};

/// kMinSelection
const SHORTEST: f64 = 0.1;
/// kMaxGifSize
const LARGEST_GIF: i64 = 10 << 20;
/// videoTimelineLabelHeight, videoTimelineLabelSkip and videoTimelineStripHeight
const LABEL: f32 = 18.;
const STRIP_TOP: f32 = LABEL + 17.;
const STRIP: f32 = 54.;
/// videoTimelineHandleWidth, HandleHitSlop, HandleGripWidth and GripHeight
const HANDLE: f32 = 11.;
const SLOP: f32 = 12.;
const GRIP: (f32, f32) = (2., 16.);
/// videoTimelinePlayheadWidth and Overflow
const HEAD: f32 = 3.;
const OVER: f32 = 5.;
/// How many pictures the strip has at most
const PICTURES: u32 = 12;
/// videoQualitySliderSideSkip and videoQualitySliderHeight
const SIDE: f32 = 18.;
const SLIDER: f32 = 32.;

/// What the mouse holds
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    From,
    Till,
    Head,
    Quality,
}

/// The film that is being written
struct Work {
    /// Up to a thousand
    done: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

pub struct Cutter {
    owner: WeakEntity<Rustgram>,
    focus: FocusHandle,
    /// Which of the files of the box it is
    which: u64,
    source: PathBuf,
    /// The film as it lies on the disk, in seconds and in bytes
    size: (u32, u32),
    length: f64,
    bytes: i64,
    still: Option<PathBuf>,
    before: Cut,
    cut: Cut,
    player: Player,
    /// The user wants it to play.
    plays: bool,
    /// Where it was sent last: until then its state tells of the place before.
    sent: Instant,
    /// A moment that is shown while it is dragged
    head: f64,
    pictures: Vec<Arc<RenderImage>>,
    back: Option<Arc<RenderImage>>,
    hold: Option<Grip>,
    /// The strip and the slider in the window
    places: [Rc<Cell<Bounds<Pixels>>>; 2],
    /// How wide the strip with its handles is
    width: f32,
    work: Option<Work>,
}

impl Drop for Cutter {
    fn drop(&mut self) {
        if let Some(work) = &self.work {
            work.stop.store(true, Ordering::Relaxed);
        }
    }
}

/// applyGrab: where a part begins and ends after one of its ends was dragged
fn dragged((from, till): (f64, f64), length: f64, grip: Grip, to: f64) -> (f64, f64) {
    let least = SHORTEST.min(length);
    match grip {
        Grip::From => (to.clamp(0., (till - least).max(0.)), till),
        Grip::Till => (from, to.clamp((from + least).min(length), length)),
        _ => (from, till),
    }
}

/// grabAt: an end that is near enough, or the place that plays
fn grabbed(x: f32, from: f32, till: f32) -> Grip {
    let (left, right) = (from - HANDLE / 2., till + HANDLE / 2.);
    match ((x - left).abs(), (x - right).abs()) {
        (left, right) if left <= right && left <= SLOP => Grip::From,
        (_, right) if right <= SLOP => Grip::Till,
        _ => Grip::Head,
    }
}

/// Stamp: a moment with a tenth of a second
fn stamp(seconds: f64) -> String {
    let tenths = (seconds.max(0.) * 10.) as i64;
    format!("{}.{}", duration((tenths / 10) as i32), tenths % 10)
}

impl Rustgram {
    /// Opens the editor for a film of the box.
    pub(super) fn editor_open_film(&mut self, photo: &Attachment, window: &mut Window, cx: &mut Context<Self>) {
        let (source, cut) = match &photo.cut {
            Some(cut) => (**cut).clone(),
            None => (photo.original.clone(), Cut::default()),
        };
        let (which, still) = (photo.number, photo.still.as_ref().map(|still| still.path.clone()));
        let seen = hidden::handle(window).and_then(grab::grab);
        // Two films do not sound at once.
        self.stop_playing(cx);
        let owner = cx.weak_entity();
        let cutter = cx.new(|cx| {
            let track = Track { film: true, ..Track::default() };
            Cutter {
                owner,
                focus: cx.focus_handle(),
                which,
                size: (photo.width, photo.height),
                length: photo.film.as_ref().map_or(0., |film| film.seconds as f64),
                bytes: std::fs::metadata(&source).map_or(0, |meta| meta.len() as i64),
                still,
                before: cut,
                cut,
                player: Player::start(track, source.clone()),
                plays: true,
                sent: Instant::now(),
                head: cut.from,
                pictures: Vec::new(),
                back: None,
                hold: None,
                places: Default::default(),
                width: BAR_WIDTH,
                work: None,
                source,
            }
        });
        cutter.update(cx, |cutter, cx| {
            cutter.load(seen, cx);
            cutter.player.go_to(cut.from);
            cutter.player.mute(cut.mute || cut.gif);
        });
        window.focus(&cutter.focus_handle(cx), cx);
        self.editor.open = Some(super::Open::Film(cutter));
        cx.notify();
    }
}

impl Focusable for Cutter {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Cutter {
    /// The window behind, what the film is, and the pictures of its strip
    fn load(&mut self, seen: Option<image::RgbaImage>, cx: &mut Context<Self>) {
        let back = cx.background_executor().spawn(async move { blurred(seen) });
        let source = self.source.clone();
        let read = cx.background_executor().spawn(async move {
            let film = crate::media::video::Film::open(&source)?;
            let (size, length) = (film.size(), film.length.as_secs_f64());
            drop(film);
            // As many as it takes to fill the strip with whole ones
            let wide = STRIP * size.0 as f32 / size.1.max(1) as f32;
            let count = ((BAR_WIDTH / wide.max(1.)).ceil() as u32).clamp(1, PICTURES);
            let pictures = recode::strip(&source, count, STRIP as u32 * 2).unwrap_or_else(|error| {
                eprintln!("film editor: no strip: {error:#}");
                Vec::new()
            });
            anyhow::Ok((size, length, pictures.iter().map(drawable).collect::<Vec<_>>()))
        });
        cx.spawn(async move |this, cx| {
            let back = back.await;
            let _ = this.update(cx, |this, cx| {
                this.back = back;
                cx.notify();
            });
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                match read {
                    Ok((size, length, pictures)) => (this.size, this.length, this.pictures) = (size, length, pictures),
                    Err(error) => eprintln!("film editor: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn go(&mut self, to: f64) {
        (self.head, self.sent) = (to, Instant::now());
        self.player.go_to(to);
    }

    /// Takes over what the player has, and keeps it inside the part.
    fn follow(&mut self, window: &mut Window) {
        if let Some(old) = self.player.poll() {
            let _ = window.drop_image(old);
        }
        // The place that it was sent to is known a moment later.
        if self.hold.is_some() || self.sent.elapsed() < Duration::from_millis(300) {
            return;
        }
        let (from, till) = self.cut.part(self.length);
        let state = &self.player.state;
        self.head = state.position.clamp(from, till);
        if state.ended {
            self.player.again();
            self.go(from);
        } else if self.length > 0. && state.position >= till && till < self.length {
            self.go(from);
        }
    }

    fn toggle(&mut self) {
        self.plays = !self.plays;
        self.player.toggle();
    }

    /// The button went down on the strip or on the slider.
    fn press(&mut self, event: &MouseDownEvent, slider: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.work.is_some() || self.length <= 0. {
            return;
        }
        let x = (event.position.x - self.places[slider as usize].get().left()).as_f32();
        let (from, till) = self.cut.part(self.length);
        let at = |moment: f64| (moment / self.length) as f32 * (self.width - HANDLE * 2.);
        let grip = if slider { Grip::Quality } else { grabbed(x, at(from), at(till)) };
        self.hold = Some(grip);
        if grip != Grip::Quality && self.plays {
            self.player.toggle();
        }
        self.drag(event.position.x, cx);
    }

    fn drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(grip) = self.hold else { return };
        cx.notify();
        if grip == Grip::Quality {
            let levels = recode::levels(self.size);
            let x = (x - self.places[1].get().left()).as_f32() - SIDE;
            let at = (x / (self.width - SIDE * 2.) * (levels.len() - 1) as f32).round().max(0.) as usize;
            self.cut.quality = levels[at.min(levels.len() - 1)];
            return;
        }
        let to = ((x - self.places[0].get().left()).as_f32() / (self.width - HANDLE * 2.)) as f64 * self.length;
        let (from, till) = dragged(self.cut.part(self.length), self.length, grip, to);
        let whole = till >= self.length;
        (self.cut.from, self.cut.till) = (from, if whole { 0. } else { till });
        // What is seen is the end that moves.
        self.go(match grip {
            Grip::From => from,
            Grip::Till => till,
            _ => to.clamp(from, till),
        });
    }

    fn drop_grip(&mut self, cx: &mut Context<Self>) {
        let Some(grip) = self.hold.take() else { return };
        if grip != Grip::Quality {
            if grip == Grip::Till {
                self.go(self.cut.from);
            }
            if self.plays {
                self.player.toggle();
            }
        }
        cx.notify();
    }

    fn silence(&mut self, change: impl FnOnce(&mut Cut), cx: &mut Context<Self>) {
        if self.work.is_none() {
            change(&mut self.cut);
            self.player.mute(self.cut.mute || self.cut.gif);
            cx.notify();
        }
    }

    fn leave(&mut self, tell: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        super::leave(self.owner.clone(), tell, window, cx);
    }

    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The first time it stops the work, and the editor stays.
        match self.work.take() {
            Some(work) => {
                work.stop.store(true, Ordering::Relaxed);
                cx.notify();
            }
            None => self.leave(None, window, cx),
        }
    }

    /// Writes the film anew and gives it to the box.
    // ponytail: Telegram does this while the message is being sent; here the
    // editor waits for it. Move it to the sending if long films get in the way.
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        if self.cut == self.before {
            return self.leave(None, window, cx);
        }
        let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        self.work = Some(Work { done: done.clone(), stop: stop.clone() });
        if self.plays {
            self.toggle();
        }
        cx.notify();
        let (source, cut, halt) = (self.source.clone(), self.cut, stop.clone());
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        let name = source.file_stem().map_or("video".into(), |name| name.to_string_lossy().into_owned());
        let made = outgoing().join(format!("{name}-{time}.mp4"));
        let to = made.clone();
        let work = cx.background_executor().spawn(async move {
            let dir = outgoing();
            if cut == Cut::default() {
                return attach::prepare(&Source::File(source), &dir);
            }
            std::fs::create_dir_all(&dir)?;
            recode::recode(&source, &to, cut, &done, &halt)?;
            let ready = attach::prepare(&Source::File(to), &dir)?;
            Ok(Attachment { cut: Some(Arc::new((source, cut))), ..ready })
        });
        let (owner, which) = (self.owner.clone(), self.which);
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            // It may have been stopped when all of it was written already, and
            // then nobody else knows of the file.
            let stopped = stop.load(Ordering::Relaxed);
            if stopped || ready.is_err() {
                let _ = std::fs::remove_file(&made);
            }
            if stopped {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.work = None;
                match ready {
                    Ok(ready) => {
                        let _ = owner.update(cx, |app, _| {
                            if let Some(photo) = app.photos.iter_mut().find(|photo| photo.number == which) {
                                *photo = Attachment { number: which, cover: photo.cover.take(), ..ready };
                            }
                        });
                        this.leave(None, window, cx);
                    }
                    Err(error) => {
                        eprintln!("film editor: {error:#}");
                        let _ = owner.update(cx, |app, cx| app.notify_user(t("own_film_not_made").into(), cx));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing below the editor hears a key.
        cx.stop_propagation();
        match keys::place(&event.keystroke, cx).as_deref() {
            Some("escape") => self.cancel(window, cx),
            Some("space") if self.work.is_none() => self.toggle(),
            Some("tab") => _ = step_focus(true, &self.focus.clone(), window, cx),
            Some("shift-tab") => _ = step_focus(false, &self.focus.clone(), window, cx),
            Some("enter") if self.focus.is_focused(window) && !event.is_held => self.done(window, cx),
            _ => return,
        }
        cx.notify();
    }

    /// TrimTimeline: the times, the strip and what is kept of it
    fn timeline(&self, cx: &mut Context<Self>) -> Div {
        let (from, till) = self.cut.part(self.length);
        let wide = self.width - HANDLE * 2.;
        let at = |moment: f64| if self.length > 0. { (moment / self.length) as f32 * wide } else { 0. };
        let (left, right) = (at(from), if self.length > 0. { at(till) } else { wide });
        let times = match from == 0. && till == self.length {
            true => stamp(self.length),
            false => format!("{} \u{2013} {}", stamp(from), stamp(till)),
        };
        let changed = self.cut != Cut::default();
        let bytes = file_size(self.cut.estimate(self.size, self.length, self.bytes));
        let bytes = if changed { format!("~{bytes}") } else { bytes };
        let label = |text: String| div().absolute().top_0().h(px(LABEL)).flex().items_center().child(text);
        // The words stand over the middle of the part, as far as there is room.
        let room = 130.;
        let middle = HANDLE + (left + right) / 2. - room / 2.;
        let words = label(times).w(px(room)).justify_center().left(px(middle.clamp(0., self.width - room - 90.)));
        let fg = || c("mediaviewControlFg");
        let shade = |x: f32, w: f32| div().absolute().top_0().h_full().left(px(x)).w(px(w)).bg(c("mediaviewCaptionBg"));
        let each = wide / self.pictures.len().max(1) as f32;
        let place = self.places[0].clone();
        let place = canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().size_full();
        let strip = div().absolute().left(px(HANDLE)).top(px(STRIP_TOP)).w(px(wide)).h(px(STRIP));
        let strip = strip.child(place).child(
            div()
                .size_full()
                .relative()
                .overflow_hidden()
                .rounded(px(6.)) // videoTimelineRadius
                .bg(c("mediaviewPipPlaybackInactive"))
                .flex()
                .children(self.pictures.iter().map(|picture| {
                    img(picture.clone()).flex_none().w(px(each)).h_full().object_fit(ObjectFit::Cover)
                }))
                .child(shade(0., left))
                .child(shade(right, wide - right)),
        );
        let grip = || {
            let grip = div().w(px(GRIP.0)).h(px(GRIP.1)).rounded(px(GRIP.0 / 2.)).bg(c("mediaviewCaptionBg"));
            let handle = div().absolute().top_0().h_full().w(px(HANDLE)).bg(fg()).cursor(CursorStyle::ResizeLeftRight);
            handle.flex().items_center().justify_center().child(grip)
        };
        let edge = || div().absolute().left(px(left)).w(px((right - left).max(0.))).h(px(GRIP.0)).bg(fg());
        let head = at(self.head).min(right - HEAD).max(left);
        let head = div()
            .absolute()
            .left(px(head - 1.)) // videoTimelinePlayheadOutline
            .top(px(-OVER - 1.))
            .w(px(HEAD + 2.))
            .h(px(STRIP + OVER * 2. + 2.))
            .p(px(1.))
            .rounded_full()
            .bg(c("mediaviewCaptionBg"))
            .child(div().size_full().rounded_full().bg(fg()));
        let strip = strip
            .child(grip().left(px(left - HANDLE)).rounded_l(px(6.)))
            .child(grip().left(px(right)).rounded_r(px(6.)))
            .child(edge().top_0())
            .child(edge().bottom_0())
            .child(head);
        div()
            .relative()
            .w(px(self.width))
            .h(px(STRIP_TOP + STRIP + OVER + 1.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("mediaviewCaptionFg"))
            .child(words)
            .child(label(bytes).right_0())
            .child(strip)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.press(event, false, cx)))
    }

    /// VideoQualitySlider: the sizes with a line between them
    fn qualities(&self, cx: &mut Context<Self>) -> Option<Div> {
        let levels = recode::levels(self.size);
        let chosen = levels.iter().position(|level| *level == self.cut.quality).unwrap_or(levels.len() - 1);
        let step = (self.width - SIDE * 2.) / (levels.len() - 1).max(1) as f32;
        let place = self.places[1].clone();
        let place = canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().size_full();
        let dots = levels.iter().enumerate().map(|(number, level)| {
            let (x, on) = (SIDE + step * number as f32, number == chosen);
            // videoQualitySliderDotActiveSize and DotSize
            let side = if on { 11. } else { 7. };
            let dot = div().absolute().left(px(x - side / 2.)).top(px((11. - side) / 2.)).size(px(side));
            let dot = dot.rounded_full().bg(c("mediaviewControlFg").opacity(if on { 1. } else { 0.6 }));
            let line = div().absolute().left(px(x + 7.5)).top(px(4.5)).w(px(step - 15.)).h(px(2.)).rounded_full();
            let line = (number + 1 < levels.len()).then(|| line.bg(c("mediaviewPipPlaybackInactive")));
            let name = if *level == 0 { t("own_quality_as_it_is").to_string() } else { format!("{level}p") };
            // The outer names stay over the ends of the bar.
            let place = div().absolute().top(px(16.)).w(px(90.)).flex();
            let place = match number {
                0 => place.left_0(),
                _ if number + 1 == levels.len() => place.right_0().justify_end(),
                _ => place.left(px(x - 45.)).justify_center(),
            };
            let name = place.text_color(c(if on { "mediaviewControlFg" } else { "mediaviewCaptionFg" })).child(name);
            div().child(dot).children(line).child(name)
        });
        let slider = div()
            .relative()
            .mt(px(6.)) // videoEditorQualitySkip
            .w(px(self.width))
            .h(px(SLIDER))
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .child(place)
            .children(dots)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.press(event, true, cx)));
        (levels.len() > 1).then_some(slider)
    }

    fn buttons(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let small = self.bytes <= LARGEST_GIF;
        let sign = |id: &'static str, name: &'static str, on: bool| {
            let color = c(if on { "lightButtonFg" } else { "mediaviewPipControlsFg" });
            let button = div().id(id).relative().flex_none().size(px(BAR)).rounded_full().cursor_pointer();
            let button = button.flex().items_center().justify_center();
            let button = button.child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "shadowFg"));
            key_stop(button.child(icon(name, color, scale)), "shadowFg")
        };
        let gif = sign("film-gif", "photo_editor_gif", self.cut.gif);
        let words = match small {
            true => t("own_send_as_a_gif").to_string(),
            false => tf("lng_video_editor_gif_too_large", &[("size", &format!("10 {}", t("lng_size_megabytes")))]),
        };
        let gif = tip(gif.when(!small, |el| el.opacity(0.35)), words);
        let gif = gif.when(small, |el| {
            el.on_click(cx.listener(|this, _, _, cx| this.silence(|cut| cut.gif = !cut.gif, cx)))
        });
        // A GIF is silent anyway.
        let silent = self.cut.mute || self.cut.gif;
        let sound = if silent { "player_player_volume_off" } else { "player_player_volume_on" };
        let sound = tip(sign("film-sound", sound, false), t(if silent { "own_put_the_sound_back" } else { "own_take_the_sound_away" }));
        let sound = sound.when(self.cut.gif, |el| el.opacity(0.35)).on_click(cx.listener(|this, _, _, cx| {
            if !this.cut.gif {
                this.silence(|cut| cut.mute = !cut.mute, cx)
            }
        }));
        let cancel = edge_button("film-cancel", t("lng_cancel"), "mediaviewCaptionFg")
            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)));
        let done = edge_button("film-done", t("lng_box_done"), "mediaviewTextLinkFg")
            .when(self.work.is_some(), |el| el.opacity(0.35))
            .on_click(cx.listener(|this, _, window, cx| this.done(window, cx)));
        bar(cancel, vec![sound.into_any_element(), gif.into_any_element()], (t("lng_box_done"), done), window)
    }

    /// The film itself, with a sign over it while it stands
    fn stage(&mut self, room: (f32, f32), scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (w, h) = fit(self.size.0.max(1) as f32, self.size.1.max(1) as f32, room.0, room.1);
        self.player.resize((w * scale, h * scale));
        let picture: Option<AnyElement> = match (&self.player.shown, &self.still) {
            (Some(shown), _) => Some(img(shown.clone()).size_full().into_any_element()),
            (None, Some(still)) => Some(img(still.clone()).size_full().into_any_element()),
            _ => None,
        };
        let over = || div().absolute().inset_0().flex().items_center().justify_center();
        // videoEditorPlayBadgeSize
        let badge = || div().h(px(68.)).min_w(px(68.)).rounded_full().bg(c("mediaviewCaptionBg")).flex().items_center().justify_center();
        let sign = match &self.work {
            Some(work) => {
                let part = work.done.load(Ordering::Relaxed) / 10;
                let words = tf("own_the_film_is_made", &[("percent", &part.to_string())]);
                Some(over().child(badge().px(px(24.)).text_color(c("mediaviewControlFg")).child(words)))
            }
            None if !self.plays => {
                Some(over().child(badge().child(icon("player_player_play", c("mediaviewControlFg"), scale))))
            }
            None => None,
        };
        let film = div().id("film").relative().flex_none().w(px(w)).h(px(h)).children(picture).children(sign);
        film.on_click(cx.listener(|this, _, _, cx| {
            if this.work.is_none() {
                this.toggle();
                cx.notify();
            }
        }))
    }
}

impl Render for Cutter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(window);
        // The player and the encoder are only asked.
        window.request_animation_frame();
        let (scale, whole) = (window.scale_factor(), window.viewport_size());
        // videoEditorContentSkip
        self.width = BAR_WIDTH.min(whole.width.as_f32() - 40.);
        let qualities = self.qualities(cx);
        // videoEditorTimelineTop, videoEditorBarSkip
        let below = 10. + STRIP_TOP + STRIP + OVER + 1. + qualities.as_ref().map_or(0., |_| 6. + SLIDER) + 12. + BAR + SKIP;
        let room = (whole.width.as_f32() - 40., whole.height.as_f32() - title_height() - 40. - below);
        let stage = self.stage((room.0.max(1.), room.1.max(1.)), scale, cx);
        let (timeline, buttons) = (self.timeline(cx), self.buttons(scale, window, cx));
        div()
            .id("film-editor")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .occlude()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| match event.pressed_button {
                Some(MouseButton::Left) => this.drag(event.position.x, cx),
                // The button came up somewhere else.
                _ => this.drop_grip(cx),
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.drop_grip(cx)))
            .child(behind(self.back.clone(), whole))
            .child(
                div()
                    .absolute()
                    .top(px(20.))
                    .left(px(20.))
                    .right(px(20.))
                    .h(px(room.1.max(1.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(stage),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(SKIP + BAR + 12.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(timeline)
                    .children(qualities),
            )
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_of_a_part_are_dragged() {
        let part = (2., 8.);
        assert_eq!(dragged(part, 10., Grip::From, 5.), (5., 8.));
        // Something is always left, and nothing goes past the film.
        assert_eq!(dragged(part, 10., Grip::From, 9.), (7.9, 8.));
        assert_eq!(dragged(part, 10., Grip::From, -3.), (0., 8.));
        assert_eq!(dragged(part, 10., Grip::Till, 1.), (2., 2.1));
        assert_eq!(dragged(part, 10., Grip::Till, 50.), (2., 10.));
        assert_eq!(dragged(part, 10., Grip::Head, 5.), part);
        assert_eq!((grabbed(93., 100., 300.), grabbed(306., 100., 300.)), (Grip::From, Grip::Till));
        assert_eq!((grabbed(200., 100., 300.), grabbed(20., 100., 300.)), (Grip::Head, Grip::Head));
        // Of two ends that touch the nearer one is taken.
        assert_eq!((grabbed(98., 100., 102.), grabbed(106., 100., 102.)), (Grip::From, Grip::Till));
        assert_eq!((stamp(65.27), stamp(3.)), ("1:05.2".into(), "0:03.0".into()));
    }
}
