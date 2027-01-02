//! The window of a call of two people or of a video chat: calls_window.cpp,
//! and of calls_panel.cpp and calls_group_panel.cpp where it stands and what
//! its cross does, when it fills the whole screen and when its buttons hide.
//! What is in it is drawn by `call_view` and `group_view`.

use crate::{
    app::{accounts::Shell, hidden, layout::numbers, rooms::hide_away},
    calls::call::Stage,
    kit::{
        icons::icon,
        lang::t,
        theme::{c, font::FONT},
    },
    ui::{LINE, Rustgram, TITLE, title_bar},
};
use gpui::{
    AnyWindowHandle, Context, Entity, KeyDownEvent, MouseMoveEvent, Render, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos},
};

/// callWidth and callHeight, callWidthMin and callHeightMin: a video chat
/// opens as small as a call may be (groupCallWidth and groupCallHeight).
const USUAL: (f32, f32) = (720., 540.);
const LEAST: (f32, f32) = (380., 520.);
/// groupCallWidthRtmp and groupCallHeightRtmp
const STREAM: (f32, f32) = (720., 580.);
/// kHideControlsTimeout after the last move of the mouse in a large window,
/// and kHideControlsQuickTimeout after the mouse has left a usual one
const REST: Duration = Duration::from_secs(5);
const LEFT: Duration = Duration::from_secs(2);

pub struct CallWindow {
    view: WeakEntity<Rustgram>,
    main: AnyWindowHandle,
    title: String,
    /// Whether it stands over all other windows
    pinned: bool,
    /// Whether it fills the screen or is maximized
    large: bool,
    /// A hidden window only looks as if it filled the screen.
    full: bool,
    /// Whether the buttons over a film are there, and when they hide
    buttons: bool,
    rests: Option<Instant>,
}

impl Render for CallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        // It closes with an account that is gone.
        let Some(view) = self.view.upgrade() else { return div().id("call-window") };
        let title = view.read(cx).call_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        // GPUI takes the window that has drawn a view last for that of the
        // view, and what the timers of this one do is meant for the main one.
        let main = self.main;
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, _| window.refresh());
        });
        let scale = window.scale_factor();
        // A window as large as the screen would hide all the others for good.
        let full = self.is_full(window);
        let large = window.is_maximized() || full;
        if large && self.pinned {
            self.pin(false, window);
        }
        if large != std::mem::replace(&mut self.large, large) {
            self.wake(large.then_some(REST), cx);
        }
        let name = if self.pinned { "calls_navbar_pin_filled" } else { "calls_navbar_pin" };
        let color = c(if self.pinned { "titleButtonFgActiveOver" } else { "titleButtonFgActive" });
        let pin = div()
            .id("call-pin")
            .absolute()
            .top_0()
            .right(px(3. * 36.)) // beside the three buttons of the window
            .w(px(36.))
            .h(px(TITLE))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .hover(|s| s.bg(c("titleButtonBgActiveOver")))
            .child(icon(name, color, scale))
            .on_click(cx.listener(|this, _, window, cx| {
                this.pin(!this.pinned, window);
                let words = if this.pinned { "lng_call_window_pinned_on_top" } else { "lng_call_window_unpinned_on_top" };
                let _ = this.view.update(cx, |view, cx| {
                    // The button keeps the press from what is under it.
                    view.windows.asks |= view.dialog.is_none();
                    view.notify_user(t(words).into(), cx)
                });
            }));
        // Its middle button gives the whole screen: maximizeRequests
        let name = if large { "title_button_restore" } else { "title_button_maximize" };
        let grow = div()
            .id("call-full")
            .absolute()
            .top_0()
            .right(px(36.))
            .size_full()
            .w(px(36.))
            .occlude()
            .bg(c("titleBgActive"))
            .child(div().size_full().hover(|s| s.bg(c("titleButtonBgActiveOver"))).child(icon(name, c("titleButtonFgActive"), scale)))
            .on_click(cx.listener(|this, _, window, cx| this.fill(window, cx)));
        let bar = title_bar(window, scale).relative().children((!large).then_some(pin)).child(grow);
        let moved = cx.listener(|this: &mut Self, _: &MouseMoveEvent, _, cx| {
            let rests = this.large.then_some(REST);
            this.wake(rests, cx);
        });
        let left = cx.listener(|this: &mut Self, inside: &bool, _, cx| {
            if !inside && !this.large {
                this.wake(Some(LEFT), cx);
            }
        });
        let back = cx.listener(|this: &mut Self, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" && this.is_full(window) {
                this.fill(window, cx);
                cx.stop_propagation();
            }
        });
        let buttons = self.buttons;
        view.update(cx, |this, cx| {
            let filmed = this.call.as_ref().is_some_and(|call| call.shown.iter().any(Option::is_some));
            // The picture has the whole screen, and the bar lies over it.
            let over = full && filmed;
            let bar = bar.when(over, |el| el.absolute().when(!buttons && this.call_hides(), |el| el.invisible()));
            let top = if over { 0. } else { TITLE };
            let panel = this.call_panel(top, buttons, scale, window, cx).or_else(|| this.room_panel(scale, window, cx));
            let menu = this.room_menu(scale, cx);
            let asks = this.call_asks();
            let boxes = if asks { this.render_boxes(scale, Instant::now(), window, cx) } else { None };
            let notice = if asks { this.render_notice() } else { None };
            if notice.is_some() {
                this.windows.told = this.notice_number();
            }
            div()
                .id("call-window")
                .track_focus(&this.root_focus)
                .size_full()
                .relative()
                .on_mouse_move(moved)
                .on_hover(left)
                .font_family(FONT)
                .text_size(px(13.))
                .line_height(px(LINE))
                .text_color(c("windowFg"))
                .bg(c("boxBg"))
                // What is asked after a click here is asked here.
                .capture_any_mouse_down(cx.listener(|this, _, _, _| this.windows.asks |= this.dialog.is_none()))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let taken = match event.keystroke.key.as_str() {
                        "space" => this.room_talk(window, cx),
                        "escape" => {
                            let menu = this.close_room_menus();
                            let asks = !menu && this.windows.asks && this.dialog.is_some();
                            if asks {
                                this.close_dialog(window, cx);
                            }
                            menu || asks
                        }
                        _ => false,
                    };
                    if taken {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .on_key_down(back)
                .children(panel)
                .child(bar)
                .children(menu)
                .children(boxes)
                .children(notice)
        })
    }
}

impl Shell {
    /// Opens the window for a call that is there and large, and closes it when
    /// that is over: whatever has changed the call, the view has told so.
    pub fn call_window(&mut self, view: &Entity<Rustgram>, window: &mut Window, cx: &mut Context<Self>) {
        let this = view.read(cx);
        let wanted = self.lock.is_none() && this.is_call_large();
        match (wanted, this.windows.call) {
            (true, None) => {}
            (false, Some(Some(open))) => {
                view.update(cx, |this, cx| {
                    (this.windows.call, this.windows.asks) = (None, false);
                    this.layout.save();
                    cx.notify();
                });
                let _ = open.update(cx, |_, window, _| window.remove_window());
                return;
            }
            _ => return,
        }
        // While it goes on it comes back where it was; a new one starts anew.
        let known = this.group.as_ref().map_or(this.layout.call, |group| {
            this.windows.stood.filter(|(room, _)| *room == group.room).map(|(_, place)| place)
        });
        let group = this.group.as_ref();
        let (w, h) = match group {
            Some(group) if this.rooms.get(&group.room).is_some_and(|info| info.stream) => STREAM,
            Some(_) => LEAST,
            None => USUAL,
        };
        let middle = window.bounds().center();
        let (x, y) = (middle.x.as_f32() - w / 2., middle.y.as_f32() - h / 2.);
        let place = known.unwrap_or([x, y, w, h]);
        let mut options = WindowOptions {
            window_min_size: Some(size(px(LEAST.0), px(LEAST.1))),
            titlebar: Some(TitlebarOptions {
                title: Some(this.call_title().into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: !hidden::on(),
            show: !hidden::on(),
            ..Default::default()
        };
        this.layout.beside(place).place(&mut options, cx);
        let main = window.window_handle();
        let own = view.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let weak = own.downgrade();
            window.on_window_should_close(cx, move |_, cx| weak.update(cx, |this, cx| this.call_cross(cx)).is_err());
            cx.new(|cx| {
                cx.observe(&own, |_, _, cx| cx.notify()).detach();
                cx.observe_release_in(&own, window, |_, _, window, _| window.remove_window()).detach();
                cx.observe_window_bounds(window, |this: &mut CallWindow, window, cx| this.stands(window, cx)).detach();
                // Another window is in front now.
                cx.observe_window_activation(window, |this: &mut CallWindow, window, cx| {
                    if !window.is_window_active() {
                        let _ = this.view.update(cx, |view, _| view.windows.asks &= view.dialog.is_some());
                    }
                })
                .detach();
                CallWindow {
                    view: own.downgrade(),
                    main,
                    title: String::new(),
                    pinned: false,
                    large: false,
                    full: false,
                    buttons: true,
                    rests: None,
                }
            })
        });
        view.update(cx, |this, _| this.windows.call = Some(None));
        let view = view.downgrade();
        cx.spawn_in(window, async move |shell, cx| {
            let open = opened.await;
            let known = match &open {
                Ok(open) => Some(*open),
                Err(error) => {
                    eprintln!("window of a call: {error:#}");
                    None
                }
            };
            let _ = shell.update_in(cx, |shell, window, cx| {
                let Some(view) = view.upgrade() else { return };
                view.update(cx, |this, _| {
                    this.windows.call = known.map(Some);
                    if known.is_none() {
                        // The strip in the main window is still there.
                        this.call_shrink();
                    }
                });
                // It may be over already.
                shell.call_window(&view, window, cx);
            });
            if let Ok(open) = open {
                hide_away(open, (place[2], place[3]), cx);
            }
        })
        .detach();
    }
}

impl CallWindow {
    fn is_full(&self, window: &Window) -> bool {
        window.is_fullscreen() || self.full
    }

    /// toggleFullScreen: the whole screen, or back from there
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_maximized() {
            window.zoom_window();
        } else {
            self.full = hidden::on() && !self.full;
            hidden::toggle_fullscreen(window);
        }
        cx.notify();
    }

    /// The buttons over a film are there again, and hide after a while.
    fn wake(&mut self, rests: Option<Duration>, cx: &mut Context<Self>) {
        let waits = self.rests.is_some();
        self.rests = rests.map(|rests| Instant::now() + rests);
        if !std::mem::replace(&mut self.buttons, true) {
            cx.notify();
        }
        if waits || self.rests.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            while let Ok(Some(rests)) = this.read_with(cx, |this, _| this.rests) {
                let left = rests.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let _ = this.update(cx, |this, cx| {
                        (this.buttons, this.rests) = (false, None);
                        cx.notify();
                    });
                    break;
                }
                cx.background_executor().timer(left).await;
            }
        })
        .detach();
    }

    fn pin(&mut self, on: bool, window: &Window) {
        self.pinned = on;
        let Some(handle) = hidden::handle(window) else { return };
        let over = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: only the order of our own window is changed.
        let _ = unsafe { SetWindowPos(HWND(handle as *mut _), Some(over), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// savePanelGeometry: the place of a video chat is not kept for the next one.
    fn stands(&self, window: &Window, cx: &mut Context<Self>) {
        let WindowBounds::Windowed(bounds) = window.window_bounds() else { return };
        let place = numbers(&bounds).map(f32::round);
        let _ = self.view.update(cx, |this, _| {
            if place[2] < LEAST.0 || place[3] < LEAST.1 {
                return;
            }
            match &this.group {
                Some(group) => this.windows.stood = Some((group.room, place)),
                None => this.layout.call = Some(place),
            }
        });
    }
}

impl Rustgram {
    /// The whole screen for the call, or back from there
    pub fn call_fill(&self, cx: &mut Context<Self>) {
        if let Some(open) = self.windows.call.flatten() {
            cx.defer(move |cx| {
                let _ = open.update(cx, |this, window, cx| this.fill(window, cx));
            });
        }
    }

    /// Whether a call is shown in its window and not only in the strip
    fn is_call_large(&self) -> bool {
        self.call.as_ref().is_some_and(|call| !call.small) || self.group.as_ref().is_some_and(|group| !group.small)
    }

    /// Whether what is asked and told now belongs to the window of the call
    pub fn call_asks(&self) -> bool {
        self.windows.asks && self.windows.call.is_some()
    }

    fn call_title(&self) -> String {
        match (&self.call, &self.group) {
            (Some(call), _) => self.chat_name(call.user),
            (None, Some(group)) => self.room_name(group),
            (None, None) => "Rustgram".into(),
        }
    }

    /// Only the strip in the main window is left.
    fn call_shrink(&mut self) {
        if let Some(call) = &mut self.call {
            call.small = true;
        }
        if let Some(group) = &mut self.group {
            group.small = true;
        }
    }

    /// The strip leads back to the window.
    pub fn call_large(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = &mut self.call {
            call.small = false;
        }
        if let Some(group) = &mut self.group {
            group.small = false;
        }
        if let Some(Some(open)) = self.windows.call.filter(|_| !hidden::on()) {
            cx.defer(move |cx| {
                let _ = open.update(cx, |_, window, _| window.activate_window());
            });
        }
        cx.notify();
    }

    /// handleClose: a call that has not begun ends with its window, and any
    /// other goes on without it.
    fn call_cross(&mut self, cx: &mut Context<Self>) -> bool {
        match self.call.as_ref().map(|call| &call.stage) {
            Some(Stage::Ready | Stage::Asking | Stage::Incoming | Stage::Ended(_)) => self.hang_up(cx),
            // A planned one is not joined yet.
            None if self.group.as_ref().is_some_and(|group| group.waits) => self.leave_room(None, cx),
            _ => self.call_shrink(),
        }
        cx.notify();
        false
    }
}
