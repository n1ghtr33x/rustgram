//! The panel of a call and everything about its pictures. The call itself is in
//! `calls`.

use crate::{
    kit::anim,
    kit::boxes::Dialog,
    calls::call_video::{self, CAMERAS, OWN, Picture, THEIRS},
    calls::call::{Call, Stage, may_redial},
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point,
    RenderImage, Stateful, Window, div, img, prelude::*, px,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// callWidthMin and callHeightMin
const CARD: (f32, f32) = (380., 520.);
/// photoSize of callBodyLayout
const PHOTO: f32 = 160.;
/// callButton
const BUTTON: (f32, f32) = (68., 79.);
/// callOutgoingDefaultSize and callInnerPadding
const OWN_SIZE: (f32, f32) = (160., 110.);
const SKIP: f32 = 12.;
/// The words in the upper corner stay free.
const HEAD: f32 = 44.;

/// The whole picture in the middle of its parent. In the flow of the layout an
/// image would grow out of a place that is wider than it is.
pub fn whole(image: Arc<RenderImage>) -> gpui::Img {
    img(image).absolute().left_0().top_0().size_full().object_fit(ObjectFit::Contain)
}

/// Where the own picture is: VideoBubble::DragMode::SnapToCorners
#[derive(Default)]
pub struct Spot {
    left: bool,
    top: bool,
    /// Where the mouse has taken it, and where the mouse is now
    held: Option<(Point<Pixels>, Point<Pixels>)>,
}

impl Spot {
    /// The left upper corner of a picture of this size in such a room
    fn place(&self, room: (f32, f32), size: (f32, f32)) -> [f32; 2] {
        let (x, y) = self.held.map_or((0., 0.), |(from, to)| ((to.x - from.x).into(), (to.y - from.y).into()));
        let at = |near: Option<f32>, by: f32, free: f32| (by + near.unwrap_or(free - SKIP)).min(free).max(0.);
        [at(self.left.then_some(SKIP), x, room.0 - size.0), at(self.top.then_some(HEAD), y, room.1 - size.1)]
    }

    /// It goes to the nearest corner.
    fn let_go(&mut self, room: (f32, f32), size: (f32, f32)) {
        let [x, y] = self.place(room, size);
        *self = Self { left: x + size.0 / 2. < room.0 / 2., top: y + size.1 / 2. < room.1 / 2., held: None };
    }
}

/// Pictures by the names of their films
pub type Images = HashMap<String, Arc<RenderImage>>;

/// Pictures on their way from the helper
#[derive(Default)]
pub struct Films {
    waiting: Mutex<Images>,
    /// The own face is shown as in a mirror, the own screen is not.
    mirror: AtomicBool,
}

impl Films {
    /// Whether the program has to be told, because it took the last ones already.
    pub fn put(&self, name: &str, picture: &Picture) -> bool {
        let image = picture.image(name == OWN && self.mirror.load(Ordering::Relaxed));
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let first = waiting.is_empty();
        waiting.insert(name.into(), image);
        first
    }

    pub fn set_mirror(&self, on: bool) {
        self.mirror.store(on, Ordering::Relaxed);
    }

    pub fn take(&self) -> Images {
        std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The circle of callButton
pub fn call_circle(name: &'static str, color: &str, scale: f32) -> Div {
    // White is not seen on what is light by day.
    let fg = if color == "windowBgOver" { "windowBoldFg" } else { "windowFgActive" };
    div()
        .size(px(44.)) // bgSize
        .rounded_full()
        .bg(c(color))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, c(fg), scale))
}

/// callButton: a circle with its middle 34 below the top, and a word under it
pub fn call_button(id: &'static str, circle: impl IntoElement, label: &'static str) -> Stateful<Div> {
    let circle = div().pt(px(4.)).h(px(64.)).flex().items_center().child(circle);
    div()
        .id(id)
        .flex_none()
        .w(px(BUTTON.0))
        .h(px(BUTTON.1))
        .flex()
        .flex_col()
        .items_center()
        .cursor_pointer()
        .child(circle.hover(|s| s.opacity(0.88)))
        // callButtonLabel
        .child(div().text_size(px(11.)).line_height(px(15.)).whitespace_nowrap().child(label))
}

fn is_camera(source: &str) -> bool {
    source.starts_with(CAMERAS)
}

/// What to say when a picture is gone without being asked to
pub fn loss(source: &str) -> &'static str {
    if is_camera(source) {
        t("own_the_camera_did_not")
    } else {
        t("own_screen_sharing_was_interrupted")
    }
}

impl Rustgram {
    /// Shows the newest pictures.
    pub fn take_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        let wanted = [call.theirs, call.showing.is_some()];
        for (name, image) in call.films.take() {
            let i = (name == OWN) as usize;
            // One may still come after the end.
            if wanted[i]
                && let Some(old) = call.shown[i].replace(image)
            {
                cx.drop_image(old, None);
            }
        }
        cx.notify();
    }

    fn drop_picture(&mut self, own: bool, cx: &mut Context<Self>) {
        if let Some(call) = &mut self.call
            && let Some(old) = call.shown[own as usize].take()
        {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    pub fn drop_pictures(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = &mut self.call {
            (call.theirs, call.showing) = (false, None);
        }
        self.drop_picture(false, cx);
        self.drop_picture(true, cx);
    }

    pub fn set_theirs(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        call.theirs = on;
        if !on {
            self.drop_picture(false, cx);
        }
    }

    pub fn camera(&self) -> String {
        format!("{CAMERAS}{}", self.layout.camera.as_deref().unwrap_or_default())
    }

    /// Shows a camera, the screen or a window to the other side, or nothing.
    pub fn show_in_call(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        if matches!(call.stage, Stage::Ended(_)) {
            return;
        }
        call.films.set_mirror(source.as_deref().is_some_and(is_camera));
        call.showing = source;
        if let Some(helper) = &mut call.helper {
            helper.send(call_video::show_message(&call.showing, self.layout.share_sound));
        }
        // The picture of the old source must not stay.
        self.drop_picture(true, cx);
    }

    /// The camera was unplugged, or the window was closed.
    pub fn lose_picture(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.call.as_ref().and_then(|call| call.showing.clone()) else { return };
        self.show_in_call(None, cx);
        self.notify_user(loss(&source).into(), cx);
    }

    fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        let on = self.call.as_ref().and_then(|call| call.showing.as_deref()).is_some_and(is_camera);
        let source = (!on).then(|| self.camera());
        self.show_in_call(source, cx);
    }

    fn toggle_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.call.as_ref().and_then(|call| call.showing.as_deref());
        if showing.is_some_and(|source| !is_camera(source)) {
            self.show_in_call(None, cx);
            return;
        }
        self.offer_screens(window, cx);
    }

    pub fn offer_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Made-up chats have made-up windows.
        self.shareable = if self.td.is_some() {
            call_video::sources()
        } else {
            let name = |id: &str, name: &str| (id.to_string(), name.to_string());
            [
                vec![name("screen:1", "Экран 1, 2560×1440"), name("screen:2", "Экран 2, 1920×1080")],
                vec![name("window:1", "Отчёт за год"), name("window:2", t("lng_export_option_photos"))],
            ]
        };
        self.ask(Dialog::ShowScreen, window, cx);
        self.look_at_screens(cx);
    }

    /// Keeps the small pictures new while there is something to choose.
    fn look_at_screens(&mut self, cx: &mut Context<Self>) {
        let demo = self.td.is_none();
        let sources: Vec<_> = self.shareable.iter().flatten().map(|(source, _)| source.clone()).collect();
        cx.spawn(async move |this, cx| {
            'open: for step in 0.. {
                for (at, source) in sources.iter().enumerate() {
                    let of = source.clone();
                    let made = cx.background_spawn(async move {
                        let picture = match demo {
                            true => Some(Picture::sample((320, 180), step * 2 + at * 9)),
                            false => call_video::still(&of),
                        };
                        picture.map(|picture| picture.image(false))
                    });
                    let made = made.await;
                    let open = this.update(cx, |this, cx| {
                        let open = matches!(this.dialog, Some(Dialog::ShowScreen));
                        if let Some(image) = made.filter(|_| open)
                            && let Some(old) = this.calling.stills.insert(source.clone(), image)
                        {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                        open
                    });
                    if !open.unwrap_or(false) {
                        break 'open;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.calling.stills.drain().for_each(|(_, old)| cx.drop_image(old, None));
            });
        })
        .detach();
    }

    /// What can be shown in a call. Nothing is shown before a click.
    pub fn share_box(&self, cx: &mut Context<Self>) -> Div {
        let part = |head: &'static str, list: &[(String, String)]| {
            let rows: Vec<_> = list
                .iter()
                .map(|(source, name)| {
                    let still = self.calling.stills.get(source).cloned();
                    let source = source.clone();
                    // desktopCaptureSourceSize made smaller, for two in a row
                    div()
                        .id(gpui::SharedString::from(source.clone()))
                        .flex_none()
                        .w(px(134.))
                        .rounded(px(6.)) // desktopCapturePadding
                        .p(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .child(
                            div()
                                .relative()
                                .h(px(76.))
                                .children(still.map(whole)),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .truncate()
                                .text_center()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(name)),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_dialog(window, cx);
                            if this.in_room() {
                                this.share_in_room(Some(source.clone()), cx);
                            } else {
                                this.show_in_call(Some(source.clone()), cx);
                            }
                        }))
                })
                .collect();
            div()
                .pb(px(8.))
                .child(
                    div()
                        .pb(px(2.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(head),
                )
                .child(div().mx(px(-2.)).flex().flex_wrap().gap(px(8.)).children(rows))
        };
        let [screens, windows] = &self.shareable;
        let note = div()
            .pb(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c("windowSubTextFg"))
            .child(if self.in_room() {
                t("own_all_participants_will_see")
            } else {
                t("own_the_other_side_will")
            });
        let label = t("own_share_the_sound_of");
        let sound = crate::settings::window::toggle("share-sound", label, self.layout.share_sound)
            .mx(px(-22.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.layout.share_sound = !this.layout.share_sound;
                this.layout.save();
                cx.notify();
            }));
        let about = crate::settings::window::note(
            t("own_with_a_screen_all"),
        );
        let list = div()
            .id("shareable")
            .mx(px(-24.))
            .px(px(24.))
            .max_h(px(340.))
            .overflow_y_scroll()
            .child(part(t("lng_group_call_screen"), screens))
            .when(!windows.is_empty(), |el| el.child(part(t("lng_mac_menu_window"), windows)));
        div()
            .child(note)
            .child(sound)
            .child(about.px_0())
            .child(crate::kit::scroll::scrolled("shareable-scroll", list, |bar| bar.solid().edges()))
    }

    /// Made-up pictures for a made-up call.
    pub fn pretend_pictures(&mut self, number: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for step in 0.. {
                cx.background_executor().timer(Duration::from_millis(66)).await;
                let going = this.update(cx, |this, cx| {
                    let call = this.call.as_ref().filter(|call| call.number == number);
                    let Some(call) = call.filter(|c| !matches!(c.stage, Stage::Ended(_))) else {
                        return false;
                    };
                    let films = call.films.clone();
                    if call.theirs {
                        films.put(THEIRS, &Picture::sample((640, 360), step));
                    }
                    if call.showing.is_some() {
                        films.put(OWN, &Picture::sample((320, 180), step));
                    }
                    this.take_pictures(cx);
                    true
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn call_buttons(&self, call: &Call, scale: f32, cx: &mut Context<Self>) -> Div {
        let round = |id, name, color, label| call_button(id, call_circle(name, color, scale), label);
        let end = |label, cx: &mut Context<Self>| {
            round("call-end", "calls_call_discard", "callHangupBg", label)
                .on_click(cx.listener(|this, _, _, cx| this.hang_up(cx)))
        };
        let buttons = div().flex_none().h(px(BUTTON.1)).flex().justify_center();
        match call.stage {
            // toggleButton(_cancel, isBusy) and lng_call_redial
            Stage::Ended(ref text) if may_redial(text) => buttons
                .child(
                    round("call-close", "calls_call_cancel", "windowBgOver", t("lng_call_cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.hang_up(cx))),
                )
                .child(
                    round("call-again", "calls_call_answer", "callAnswerBg", t("lng_call_redial"))
                        .on_click(cx.listener(|this, _, _, cx| this.redial(cx))),
                ),
            Stage::Ended(_) => buttons,
            Stage::Ready => buttons
                .child(
                    round("call-close", "calls_call_cancel", "windowBgOver", t("lng_close"))
                        .on_click(cx.listener(|this, _, _, cx| this.hang_up(cx))),
                )
                .child(
                    round("call-video", "calls_call_camera_active", "callAnswerBg", t("lng_group_call_video"))
                        .on_click(cx.listener(|this, _, _, cx| this.dial(true, cx))),
                )
                .child(
                    round("call-start", "calls_call_answer", "callAnswerBg", t("lng_group_call_confcall_add"))
                        .on_click(cx.listener(|this, _, _, cx| this.dial(false, cx))),
                ),
            Stage::Incoming => buttons
                .child(end(t("lng_call_decline"), cx))
                // The camera is never turned on without being asked for.
                .when(call.video, |el| {
                    el.child(
                        round("call-film", "calls_call_camera_active", "callAnswerBg", t("own_with_camera"))
                            .on_click(cx.listener(|this, _, _, cx| this.answer_call(true, cx))),
                    )
                })
                .child(
                    round("call-answer", "calls_call_answer", "callAnswerBg", t("own_answer"))
                        .on_click(cx.listener(|this, _, _, cx| this.answer_call(false, cx))),
                ),
            _ => {
                let camera = call.showing.as_deref().is_some_and(is_camera);
                let screen = call.showing.is_some() && !camera;
                let color = |on| if on { "windowBgActive" } else { "windowBgOver" };
                let (camera_icon, microphone, label) = (
                    if camera { "calls_call_camera_active" } else { "calls_call_camera_muted" },
                    if call.muted { "calls_call_record_muted" } else { "calls_call_record_active" },
                    if call.muted { t("own_turn_on") } else { t("lng_group_call_microphone") },
                );
                buttons
                    .child(
                        round("call-camera", camera_icon, color(camera), t("lng_attach_camera"))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_camera(cx))),
                    )
                    .child(
                        round("call-screen", "calls_group_calls_share", color(screen), t("lng_group_call_screen"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_screen(window, cx)
                            })),
                    )
                    .child(
                        round("call-mute", microphone, color(call.muted), label)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_microphone(cx))),
                    )
                    .when(call.grows, |el| {
                        el.child(
                            round("call-people", "calls_calls_add_people", "windowBgOver", t("lng_call_add_people"))
                                .on_click(cx.listener(|this, _, window, cx| this.ask_more_people(window, cx))),
                        )
                    })
                    .child(end(t("own_end"), cx))
            }
        }
    }

    /// createRemoteAudioMute
    fn call_hushed(&self, call: &Call, scale: f32) -> Option<Div> {
        let name = self.chat_name(call.user);
        let words = tf("lng_call_microphone_off", &[("user", &name)]);
        (call.hushed && call.stage == Stage::Talking).then(|| {
            div()
                .relative()
                .max_w(px(CARD.0 - 24.))
                .pl(px(41.)) // callTooltipPadding
                .pr(px(15.))
                .pt(px(7.))
                .pb(px(8.))
                .mb(px(12.)) // callRemoteAudioMuteSkip
                .rounded_full()
                .bg(c("videoPlayIconBg"))
                .text_color(c("videoPlayIconFg"))
                .text_size(px(12.))
                .line_height(px(16.))
                .child(
                    div()
                        .absolute()
                        .left(px(10.)) // callTooltipMutedIconPosition
                        .top(px(5.))
                        .child(icon("calls_calls_mute_tooltip", c("videoPlayIconFg"), scale)),
                )
                .child(div().truncate().child(emoji::text(&words)))
        })
    }

    fn call_link(&self, color: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let link = |id, label: &'static str| {
            div()
                .id(id)
                .absolute()
                .top(px(10.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .text_color(c(color))
                .child(label)
        };
        link("call-devices", t("own_devices"))
            .left(px(10.))
            .on_click(cx.listener(|this, _, window, cx| this.ask_devices(window, cx)))
    }

    /// Whether the buttons may leave the picture of the other side alone
    pub fn call_hides(&self) -> bool {
        self.call.as_ref().is_some_and(|call| call.shown[0].is_some() && call.stage == Stage::Talking)
    }

    /// It begins `top` below the edge of the window; `awake` is whether the
    /// buttons over a picture are there.
    pub fn call_panel(
        &self,
        top: f32,
        awake: bool,
        scale: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let call = self.call.as_ref().filter(|call| !call.small)?;
        let shape = |image: &Arc<RenderImage>| {
            let size = image.size(0);
            size.width.0 as f32 / size.height.0.max(1) as f32
        };
        let [theirs, own] = &call.shown;
        let (name, photo) = (self.chat_name(call.user), self.chat(call.user));
        let photo = photo.and_then(|chat| chat.photo.clone());
        let filmed = theirs.is_some() || own.is_some();
        let secret = (!call.emojis.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(div().text_size(px(22.)).child(emoji::text(&call.emojis.join(" "))))
                .when(!filmed, |el| {
                    el.child(
                        div()
                            .mt(px(4.))
                            .text_size(px(11.))
                            .text_color(c("windowSubTextFg"))
                            .child(t("own_if_the_other_side")),
                    )
                })
        });
        let title = div()
            .max_w(px(CARD.0 - 24.)) // callInnerPadding
            .truncate()
            .text_size(px(21.)) // callName
            .line_height(px(29.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(emoji::text(&name));
        let status = div()
            .max_w(px(CARD.0 - 24.))
            .text_center()
            .text_size(px(14.)) // callStatus
            .line_height(px(19.))
            .text_color(c(if filmed { "windowFgActive" } else { "windowSubTextFg" }))
            .child(self.call_status(call));
        let buttons = self.call_buttons(call, scale, cx);
        let hushed = self.call_hushed(call, scale);
        if filmed {
            let awake = awake || !self.call_hides();
            let shade = |down| {
                let (from, to) = (gpui::black().opacity(0.6), gpui::black().opacity(0.));
                div().absolute().left_0().right_0().bg(gpui::linear_gradient(
                    if down { 180. } else { 0. },
                    gpui::linear_color_stop(from, 0.),
                    gpui::linear_color_stop(to, 1.),
                ))
            };
            // showControls and hideControls: what is over the picture leaves by the nearest edge.
            let moves = |id, of: Div, way: fn(Div, f32) -> Div| {
                anim::follow(id, [awake as u8 as f32], anim::SLIDE_DURATION, of, move |el, [t]| {
                    way(el, 1. - t).opacity(t)
                })
            };
            let size = window.viewport_size();
            let (width, height) = (f32::from(size.width), f32::from(size.height) - top);
            // In a small window it would lie under the buttons.
            let narrow = awake && width < BUTTON.0 * 5. + (OWN_SIZE.0 + SKIP) * 2.;
            let room = (width, height - if narrow { BUTTON.1 } else { 0. });
            let bubble = own.as_ref().map(|image| {
                let shape = shape(image);
                let wide = OWN_SIZE.0.min(OWN_SIZE.1 * shape);
                let size = (wide, wide / shape);
                let bubble = div()
                    .absolute()
                    .w(px(size.0))
                    .h(px(size.1))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .shadow(crate::kit::shadow::layer())
                    .bg(gpui::black())
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                        if let Some(call) = &mut this.call {
                            call.spot.held = Some((event.position, event.position));
                        }
                    }))
                    .child(whole(image.clone()).rounded(px(8.)));
                // At the mouse it is at once, and to a corner it glides.
                let ms = if call.spot.held.is_some() { 1 } else { anim::QUICK };
                let look = |el: Div, [x, y]: [f32; 2]| el.left(px(x)).top(px(y));
                (size, anim::follow("call-own", call.spot.place(room, size), ms, bubble, look))
            });
            let (size, bubble) = bubble.unzip();
            let held = call.spot.held.is_some();
            let face = theirs.is_none().then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(avatar(call.user, &name, photo.as_ref(), PHOTO))
            });
            let panel = div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .bottom_0()
                .overflow_hidden()
                .bg(gpui::black())
                .when(held, |el| {
                    el.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if let Some((_, to)) = this.call.as_mut().and_then(|call| call.spot.held.as_mut()) {
                            *to = event.position;
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        if let (Some(call), Some(size)) = (&mut this.call, size) {
                            call.spot.let_go(room, size);
                            cx.notify();
                        }
                    }))
                })
                .text_color(c("windowFgActive"))
                .children(theirs.as_ref().map(|image| {
                    div().absolute().inset_0().child(whole(image.clone()))
                }))
                .children(face)
                .child(moves("call-shade", shade(true).h(px(110.)), |el, t| el.top(px(-110. * t))))
                .child(moves("call-shade-low", shade(false).h(px(140.)), |el, t| el.bottom(px(-140. * t))))
                .child(moves(
                    "call-head",
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(title)
                        .child(status)
                        .children(secret.map(|secret| secret.mt(px(8.)))),
                    // Under the bar of the window, if that lies over the picture
                    if top == 0. { |el, t| el.top(px(36. - 110. * t)) } else { |el, t| el.top(px(12. - 110. * t)) },
                ))
                .child(moves(
                    "call-low",
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .children(hushed)
                        .child(buttons),
                    |el, t| el.bottom(px(8. - 140. * t)),
                ))
                .children(bubble)
                .when(awake, |el| el.child(self.call_link("windowFgActive", cx).when(top == 0., |el| el.top(px(34.)))));
            return Some(panel.into_any_element());
        }
        let row = |top: f32| div().absolute().top(px(top)).left_0().right_0().flex().justify_center();
        let body = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(284.)) // callBodyLayout
            .child(row(21.).child(avatar(call.user, &name, photo.as_ref(), PHOTO)))
            .child(row(221.).child(title))
            .child(row(254.).child(status));
        let panel = div()
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .bottom_0()
            .overflow_hidden()
            .bg(c("boxBg"))
            .flex()
            .flex_col()
            .items_center()
            .child(div().flex_1())
            .child(body)
            .child(div().flex_none().pt(px(6.)).h(px(66.)).children(secret))
            .child(div().flex_1())
            .children(hushed)
            .child(buttons.mb(px(8.))) // callBottomControlsHeight
            .child(self.call_link("windowActiveTextFg", cx));
        Some(panel.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn the_own_picture_goes_to_the_nearest_corner() {
        let (room, size) = ((700., 500.), (160., 90.));
        let mut spot = Spot::default();
        assert_eq!(spot.place(room, size), [528., 398.]);
        // Over the edge it cannot go.
        spot.held = Some((point(px(600.), px(450.)), point(px(100.), px(-900.))));
        assert_eq!(spot.place(room, size), [28., 0.]);
        spot.let_go(room, size);
        assert_eq!(spot.place(room, size), [SKIP, HEAD]);
        spot.held = Some((point(px(20.), px(20.)), point(px(60.), px(300.))));
        spot.let_go(room, size);
        assert_eq!(spot.place(room, size), [12., 398.]);
    }
}
