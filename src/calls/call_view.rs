//! The panel of a call and everything about its pictures. The call itself is in
//! `calls`.

use crate::{
    kit::boxes::Dialog,
    calls::call_video::{self, CAMERAS, Picture},
    calls::call::{Call, Stage},
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, ObjectFit,
    RenderImage, Stateful, Window, div, img, prelude::*, px,
};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// titleHeight
const TITLE: f32 = 24.;

/// callWidthMin and callHeightMin
const CARD: (f32, f32) = (380., 520.);
/// photoSize of callBodyLayout
const PHOTO: f32 = 160.;
/// callButton
const BUTTON: (f32, f32) = (68., 79.);

type Images = [Option<Arc<RenderImage>>; 2];

/// Pictures on their way from the helper: theirs and the own one
#[derive(Default)]
pub struct Films {
    waiting: Mutex<Images>,
    /// The own face is shown as in a mirror, the own screen is not.
    mirror: AtomicBool,
}

impl Films {
    /// Whether the program has to be told, because it took the last one already.
    pub fn put(&self, own: bool, picture: &Picture) -> bool {
        let image = picture.image(own && self.mirror.load(Ordering::Relaxed));
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting[own as usize].replace(image).is_none()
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
        "Камера не включилась. Возможно, её занимает другая программа"
    } else {
        "Показ экрана прервался"
    }
}

impl Rustgram {
    /// Shows the newest pictures.
    pub fn take_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        let wanted = [call.theirs, call.showing.is_some()];
        for (i, image) in call.films.take().into_iter().enumerate() {
            // One may still come after the end.
            if let Some(image) = image.filter(|_| wanted[i])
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
                vec![name("window:1", "Отчёт за год"), name("window:2", "Фотографии")],
            ]
        };
        self.ask(Dialog::ShowScreen, window, cx);
    }

    /// What can be shown in a call. Nothing is shown before a click.
    pub fn share_box(&self, cx: &mut Context<Self>) -> Div {
        let part = |head: &'static str, list: &[(String, String)]| {
            let rows: Vec<_> = list
                .iter()
                .map(|(source, name)| {
                    let source = source.clone();
                    div()
                        .id(gpui::SharedString::from(source.clone()))
                        .flex_none()
                        .h(px(34.))
                        .mx(px(-10.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .child(div().min_w_0().truncate().child(emoji::text(name)))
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
                .children(rows)
        };
        let [screens, windows] = &self.shareable;
        let note = div()
            .pb(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c("windowSubTextFg"))
            .child(if self.in_room() {
                "Все участники увидят всё, что будет на выбранном экране или в окне."
            } else {
                "Собеседник увидит всё, что будет на выбранном экране или в окне."
            });
        let label = "Передавать звук компьютера";
        let sound = crate::settings::window::toggle("share-sound", label, self.layout.share_sound)
            .mx(px(-22.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.layout.share_sound = !this.layout.share_sound;
                this.layout.save();
                cx.notify();
            }));
        let about = crate::settings::window::note(
            "С экраном слышны все программы, кроме самого звонка, с окном только его программа.",
        );
        div().child(note).child(sound).child(about.px_0()).child(
            div()
                .id("shareable")
                .max_h(px(340.))
                .overflow_y_scroll()
                .child(part("Экран", screens))
                .when(!windows.is_empty(), |el| el.child(part("Окно", windows))),
        )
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
                        films.put(false, &Picture::sample((640, 360), step));
                    }
                    if call.showing.is_some() {
                        films.put(true, &Picture::sample((320, 180), step));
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
            Stage::Ended(_) => buttons,
            Stage::Ready => buttons
                .child(
                    round("call-close", "calls_call_cancel", "windowBgOver", "Закрыть")
                        .on_click(cx.listener(|this, _, _, cx| this.hang_up(cx))),
                )
                .child(
                    round("call-video", "calls_call_camera_active", "callAnswerBg", "Видео")
                        .on_click(cx.listener(|this, _, _, cx| this.dial(true, cx))),
                )
                .child(
                    round("call-start", "calls_call_answer", "callAnswerBg", "Позвонить")
                        .on_click(cx.listener(|this, _, _, cx| this.dial(false, cx))),
                ),
            Stage::Incoming => buttons
                .child(end("Отклонить", cx))
                // The camera is never turned on without being asked for.
                .when(call.video, |el| {
                    el.child(
                        round("call-film", "calls_call_camera_active", "callAnswerBg", "С камерой")
                            .on_click(cx.listener(|this, _, _, cx| this.answer_call(true, cx))),
                    )
                })
                .child(
                    round("call-answer", "calls_call_answer", "callAnswerBg", "Ответить")
                        .on_click(cx.listener(|this, _, _, cx| this.answer_call(false, cx))),
                ),
            _ => {
                let camera = call.showing.as_deref().is_some_and(is_camera);
                let screen = call.showing.is_some() && !camera;
                let color = |on| if on { "windowBgActive" } else { "windowBgOver" };
                let (camera_icon, microphone, label) = (
                    if camera { "calls_call_camera_active" } else { "calls_call_camera_muted" },
                    if call.muted { "calls_call_record_muted" } else { "calls_call_record_active" },
                    if call.muted { "Включить" } else { "Микрофон" },
                );
                buttons
                    .child(
                        round("call-camera", camera_icon, color(camera), "Камера")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_camera(cx))),
                    )
                    .child(
                        round("call-screen", "calls_group_calls_share", color(screen), "Экран")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_screen(window, cx)
                            })),
                    )
                    .child(
                        round("call-mute", microphone, color(call.muted), label)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_microphone(cx))),
                    )
                    .child(end("Завершить", cx))
            }
        }
    }

    fn call_links(&self, call: &Call, color: &str, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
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
        let mut links = vec![
            link("call-devices", "Устройства")
                .left(px(10.))
                .on_click(cx.listener(|this, _, window, cx| this.ask_devices(window, cx))),
        ];
        if !matches!(call.stage, Stage::Ready | Stage::Incoming | Stage::Ended(_)) {
            links.push(link("call-shrink", "Свернуть").right(px(10.)).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(call) = &mut this.call {
                        call.small = true;
                    }
                    cx.notify();
                },
            )));
        }
        links
    }

    pub fn call_panel(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call = self.call.as_ref()?;
        let picture = |image: &Arc<RenderImage>, fit| img(image.clone()).size_full().object_fit(fit);
        let shape = |image: &Arc<RenderImage>| {
            let size = image.size(0);
            size.width.0 as f32 / size.height.0.max(1) as f32
        };
        // A small picture, as wide or as high as `side`
        let corner = |image: &Arc<RenderImage>, side: f32| {
            let shape = shape(image);
            div()
                .absolute()
                .w(px(if shape > 1. { side } else { side * shape }))
                .h(px(if shape > 1. { side / shape } else { side }))
                .rounded(px(8.))
                .overflow_hidden()
                .shadow(crate::kit::shadow::layer())
                .bg(gpui::black())
                .child(picture(image, ObjectFit::Contain).rounded(px(8.)))
        };
        let [theirs, own] = &call.shown;
        if call.small {
            let small = corner(theirs.as_ref()?, 240.).id("call-small").right(px(16.)).bottom(px(70.));
            let open = cx.listener(|this, _, _, cx| {
                if let Some(call) = &mut this.call {
                    call.small = false;
                }
                cx.notify();
            });
            return Some(small.occlude().cursor_pointer().on_click(open).into_any_element());
        }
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
                            .child("Если у собеседника те же эмодзи, звонок защищён"),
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
        if filmed {
            let shade = |down| {
                let (from, to) = (gpui::black().opacity(0.6), gpui::black().opacity(0.));
                div().absolute().left_0().right_0().bg(gpui::linear_gradient(
                    if down { 180. } else { 0. },
                    gpui::linear_color_stop(from, 0.),
                    gpui::linear_color_stop(to, 1.),
                ))
            };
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
                .top(px(TITLE))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .overflow_hidden()
                .bg(gpui::black())
                .text_color(c("windowFgActive"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(theirs.as_ref().map(|image| {
                    div().absolute().inset_0().child(picture(image, ObjectFit::Contain))
                }))
                .children(face)
                .child(shade(true).top_0().h(px(110.)))
                .child(shade(false).bottom_0().h(px(140.)))
                .child(
                    div()
                        .absolute()
                        .top(px(12.))
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(title)
                        .child(status)
                        .children(secret.map(|secret| secret.mt(px(8.)))),
                )
                .children(own.as_ref().map(|image| corner(image, 200.).right(px(16.)).bottom(px(120.))))
                .child(div().absolute().left_0().right_0().bottom(px(8.)).child(buttons))
                .children(self.call_links(call, "windowFgActive", cx));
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
        let card = div()
            .relative()
            .w(px(CARD.0))
            .h(px(CARD.1))
            .max_h_full()
            .overflow_hidden()
            .rounded(px(12.))
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::layer())
            .flex()
            .flex_col()
            .items_center()
            .child(div().flex_1())
            .child(body)
            .child(div().flex_none().pt(px(6.)).h(px(66.)).children(secret))
            .child(div().flex_1())
            .child(buttons.mb(px(8.))) // callBottomControlsHeight
            .children(self.call_links(call, "windowActiveTextFg", cx));
        let shade = div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(c("layerBg"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card);
        let shade = anim::show_as(("call-in", call.number), anim::QUICK, anim::linear, shade, |el, t| el.opacity(t));
        Some(shade.into_any_element())
    }
}
