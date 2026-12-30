//! The viewer in a window of its own, which one button of its title makes of
//! the viewer over the whole screen, and another one makes that again:
//! toggleFullScreen of media_view_overlay_widget.cpp.

use crate::{
    app::{
        hidden,
        keys::{Key, Keys},
        layout::numbers,
        rooms::hide_away,
    },
    kit::{input::Copy, lang::t, theme::font::FONT},
    ui::{LINE, Rustgram},
};
use gpui::{
    AnyWindowHandle, Context, Focusable, KeyDownEvent, KeyUpEvent, Render, TitlebarOptions, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};

/// mediaviewDefaultLeft, Top, Width and Height
const USUAL: [f32; 4] = [160., 120., 800., 600.];
/// mediaviewMinWidth and mediaviewMinHeight
const LEAST: (f32, f32) = (480., 360.);

/// The viewer that has left its window
pub struct Apart {
    /// Where it was opened, and where everything goes that it leads to
    from: AnyWindowHandle,
    pub(super) window: Option<WindowHandle<ViewerWindow>>,
}

pub struct ViewerWindow {
    view: WeakEntity<Rustgram>,
    from: AnyWindowHandle,
}

impl Render for ViewerWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        // As in the window of a call: what the timers of the view do is meant
        // for the window that has drawn it last.
        let from = self.from;
        cx.defer(move |cx| {
            let _ = from.update(cx, |_, window, _| window.refresh());
        });
        let viewer = self.view.update(cx, |this, cx| this.render_viewer(window, cx)).ok().flatten();
        div()
            .size_full()
            .relative()
            .font_family(FONT)
            .text_size(px(13.))
            .line_height(px(LINE))
            .capture_any_mouse_down(|_, window, cx| Keys::turn_to(window, cx))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.view.update(cx, |this, cx| this.viewer_key(event, window, cx)).unwrap_or(false) {
                    cx.stop_propagation();
                }
            }))
            .on_key_up(|_: &KeyUpEvent, _, cx| Keys::released(cx))
            .on_action(cx.listener(|this, key: &Key, window, cx| {
                if !this.view.update(cx, |this, cx| this.run(&key.0, window, cx)).unwrap_or(false) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                let _ = this.view.update(cx, |this, cx| this.copy_shot(cx));
            }))
            .children(viewer)
    }
}

impl ViewerWindow {
    /// savePosition
    fn stands(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.view.update(cx, |this, cx| match window.window_bounds() {
            // System maximize means full screen here.
            WindowBounds::Maximized(_) => this.viewer_turn_over(window, cx),
            WindowBounds::Fullscreen(_) => {}
            WindowBounds::Windowed(bounds) => {
                let place = numbers(&bounds).map(f32::round);
                if place[2] >= LEAST.0 && place[3] >= LEAST.1 {
                    this.layout.viewer = Some(place);
                }
            }
        });
    }
}

impl Rustgram {
    /// Whether the viewer lies over the chats
    pub fn viewer_covers(&self) -> bool {
        self.viewer.is_some() && self.windows.viewer.is_none()
    }

    /// Whether this window has the viewer
    pub fn viewer_is_here(&self, window: &Window) -> bool {
        let own = window.window_handle().window_id();
        self.viewer.is_some()
            && self.windows.viewer.as_ref().is_none_or(|apart| apart.window.is_some_and(|open| open.window_id() == own))
    }

    /// Does something in the window that the viewer was opened in.
    pub(super) fn viewer_home(
        &mut self,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = self.windows.viewer.as_ref().map(|apart| apart.from);
        let Some(from) = from.filter(|from| *from != window.window_handle()) else {
            return act(self, window, cx);
        };
        let view = cx.entity();
        cx.defer(move |cx| {
            let _ = from.update(cx, |_, window, cx| view.update(cx, |this, cx| act(this, window, cx)));
        });
    }

    /// Something is shown among the chats: the viewer over them goes, one
    /// beside them stays.
    pub(super) fn viewer_make_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer_covers() {
            self.close_viewer(window, cx);
        } else if !hidden::on() {
            window.activate_window();
        }
    }

    /// The button of the title: over the whole screen, or in a window.
    pub(super) fn viewer_turn_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_home(
            |this, window, cx| {
                this.layout.viewer_apart = !this.layout.viewer_apart;
                this.layout.save();
                this.viewer_stand(window, cx);
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// showAndActivate: puts the viewer where it was the last time.
    pub(super) fn viewer_stand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let apart = self.layout.viewer_apart;
        self.viewer_restore(apart, window);
        if !apart {
            let back = self.windows.viewer.is_some();
            self.viewer_window_close(cx);
            window.focus(&self.viewer_focus, cx);
            if back && !hidden::on() {
                window.activate_window();
            }
        } else if let Some(there) = &self.windows.viewer {
            if let Some(open) = there.window.filter(|_| !hidden::on()) {
                cx.defer(move |cx| {
                    let _ = open.update(cx, |_, window, _| window.activate_window());
                });
            }
        } else {
            window.focus(&self.composer.focus_handle(cx), cx);
            self.viewer_window(window, cx);
        }
    }

    fn viewer_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = window.window_handle();
        self.windows.viewer = Some(Apart { from, window: None });
        let place = self.layout.viewer.unwrap_or(USUAL);
        let mut options = WindowOptions {
            window_min_size: Some(size(px(LEAST.0), px(LEAST.1))),
            titlebar: Some(TitlebarOptions {
                title: Some(t("lng_mediaview_title").into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Transparent,
            focus: !hidden::on(),
            show: !hidden::on(),
            ..Default::default()
        };
        self.layout.beside(place).place(&mut options, cx);
        let (view, focus) = (cx.entity(), self.viewer_focus.clone());
        let opening = cx.open_window(options, move |window, cx| {
            window.focus(&focus, cx);
            let weak = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |this, cx| this.close_viewer(window, cx)).is_err()
            });
            cx.new(|cx| {
                cx.observe(&view, |_, _, cx| cx.notify()).detach();
                cx.observe_release_in(&view, window, |_, _, window, _| window.remove_window()).detach();
                cx.observe_window_bounds(window, |this: &mut ViewerWindow, window, cx| this.stands(window, cx)).detach();
                ViewerWindow { view: view.downgrade(), from }
            })
        });
        cx.spawn(async move |this, cx| {
            let open = match opening.await {
                Ok(open) => open,
                Err(error) => {
                    eprintln!("window of the viewer: {error:#}");
                    // Then it stays where it was.
                    let _ = this.update(cx, |this, cx| {
                        (this.windows.viewer, this.layout.viewer_apart) = (None, false);
                        cx.notify();
                    });
                    return;
                }
            };
            let wanted = this.update(cx, |this, cx| {
                let apart = this.windows.viewer.as_mut().filter(|apart| apart.window.is_none());
                cx.notify();
                apart.map(|apart| apart.window = Some(open)).is_some()
            });
            if wanted.unwrap_or(false) {
                hide_away(open, (place[2], place[3]), cx);
            } else {
                // It was closed before it could open.
                let _ = open.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    pub fn viewer_window_close(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.windows.viewer.take().and_then(|apart| apart.window) else { return };
        self.layout.save();
        // It may be the one whose click is being handled.
        cx.defer(move |cx| {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        });
    }
}
