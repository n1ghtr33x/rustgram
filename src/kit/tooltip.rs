//! The tip that comes up when the pointer rests on something: tooltip.cpp and
//! defaultTooltip of Telegram Desktop.

use crate::{
    kit::theme::c,
    telegram::model,
    ui::{FONT, LINE},
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseMoveEvent, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Style, Window, canvas, div, point, prelude::*, px,
};
use std::time::Duration;

/// InstallTooltip: the tip of an element. It comes a second after the pointer
/// has come, without any motion, and goes when the pointer moves on.
pub fn tip<E: StatefulInteractiveElement>(element: E, text: impl Into<SharedString>) -> E {
    let text = text.into();
    element
        .tooltip(move |_, cx| cx.new(|_| Tip { text: text.clone(), at: None, gone: false }).into())
        .tooltip_show_delay(Duration::from_millis(1000))
}

/// DateTooltipText: the day and the time of a message to the second.
pub fn date_text(date: i64) -> String {
    let seconds = (date + model::utc_offset()).rem_euclid(60);
    format!("{}:{seconds:02}", model::exact(date))
}

struct Tip {
    text: SharedString,
    /// Where the pointer was when the tip came
    at: Option<Point<Pixels>>,
    gone: bool,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.gone {
            return div().into_any_element();
        }
        let at = *self.at.get_or_insert(window.mouse_position());
        // defaultTooltip
        let plate = div()
            .max_w(px(800.)) // widthMax
            .px(px(5.)) // textPadding
            .py(px(2.))
            .rounded(px(3.)) // roundRadiusSmall
            .border_1()
            .border_color(c("tooltipBorderFg"))
            .bg(c("tooltipBg"))
            .font_family(FONT)
            .text_size(px(13.))
            .line_height(px(LINE))
            .text_color(c("tooltipFg"))
            .line_clamp(12) // linesMax
            .child(self.text.clone());
        let this = cx.weak_entity();
        // Tooltip::eventFilter: it is gone once the pointer has moved by more
        // than what starts a drag.
        let watch = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    let moved = event.position - at;
                    if moved.x.abs() + moved.y.abs() > px(10.) {
                        let _ = this.update(cx, |tip, cx| {
                            tip.gone = true;
                            cx.notify();
                        });
                    }
                });
            },
        );
        div().child(watch.absolute().size_0()).child(Placed { plate: plate.into_any_element(), at }).into_any_element()
    }
}

/// Puts the plate where Tooltip::popup puts it. It takes no room itself, so
/// that GPUI, which draws a tip at the pointer, moves nothing.
struct Placed {
    plate: AnyElement,
    at: Point<Pixels>,
}

impl Element for Placed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (window.request_layout(Style::default(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let whole = gpui::size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let size = self.plate.layout_as_root(whole, window, cx);
        let (room, at) = (window.viewport_size(), self.at);
        // defaultTooltip: shift and skip
        let (shift, skip) = (px(20.), px(10.));
        let mut left = if size.width < shift * 2. { at.x - size.width / 2. } else { at.x - shift };
        let mut top = at.y + shift;
        if room.width - skip < left + size.width && left + size.width > at.x {
            left = (room.width - skip - size.width).max(at.x - size.width);
        }
        if skip > left && left < at.x {
            left = at.x.min(skip);
        }
        if room.height - skip < top + size.height {
            top = at.y - size.height - skip;
        }
        self.plate.prepaint_at(point(left, top), window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.plate.paint(window, cx);
    }
}
