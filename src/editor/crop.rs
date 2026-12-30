//! The first look of the editor: the crop, its ratio, and the photo turned
//! and mirrored. editor_crop.cpp of Telegram Desktop.

use super::{
    Editor, Hold, Menu, bounds,
    frame::{Drag, Edge, Pt, Rect, View, with_ratio},
    row,
};
use crate::kit::{anim, icons::icon, lang::t, theme::c};
use gpui::{Context, CursorStyle, Div, Stateful, Window, fill, prelude::*};
use std::time::Instant;

/// The entries of the menu of ratios. The first is the ratio of the photo,
/// and the last leaves the crop free.
const RATIOS: [(&str, f32); 7] =
    [("Original", 0.), ("Square", 1.), ("3:2", 3. / 2.), ("16:9", 16. / 9.), ("3:4", 3. / 4.), ("9:16", 9. / 16.), ("Free", 0.)];
pub const FREE: usize = RATIOS.len() - 1;

impl Editor {
    fn locked(&self) -> bool {
        self.ratio != FREE
    }

    pub(super) fn crop_press(&mut self, at: Pt, held: bool) {
        let Some(view) = self.view else { return };
        let crop = view.map_rect(self.crop);
        let Some(edge) = Edge::at(crop, at, self.locked()) else { return };
        let drag = Drag::new(edge, crop, at, view.map_rect(self.whole()), self.place, self.locked(), held);
        self.hold = Some(Hold::Crop(drag));
    }

    pub(super) fn crop_to(&mut self, seen: Rect) {
        if let Some(view) = self.view {
            self.crop = view.back_rect(seen);
        }
    }

    pub(super) fn crop_cursor(&self, at: Pt) -> CursorStyle {
        let edge = self.view.and_then(|view| Edge::at(view.map_rect(self.crop), at, self.locked()));
        match edge {
            None => CursorStyle::Arrow,
            // ponytail: GPUI has no cursor with four arrows.
            Some(edge) if edge.is_all() => CursorStyle::OpenHand,
            Some(edge) if edge.left != edge.right && edge.top != edge.bottom => match edge.left == edge.top {
                true => CursorStyle::ResizeUpLeftDownRight,
                false => CursorStyle::ResizeUpRightDownLeft,
            },
            Some(edge) if edge.left || edge.right => CursorStyle::ResizeLeftRight,
            Some(_) => CursorStyle::ResizeUpDown,
        }
    }

    /// Crop::paintEvent: the shade over what is cut off, the frame with its
    /// corners, and the grid while the crop changes
    pub(super) fn crop_over(&mut self, view: View, window: &mut Window) -> impl FnOnce(&mut Window) + use<> {
        let photo = view.map_rect(self.whole());
        let crop = view.map_rect(self.crop);
        let now = Instant::now();
        if self.hold.is_some() {
            self.grid = anim::Run::at(1.);
        }
        let (grid, moves) = self.grid.step(f32::from(self.hold.is_some()), 100, now);
        if moves {
            window.request_animation_frame();
        }
        move |window| {
            let shade = c("photoCropFadeBg");
            let inner = photo.common(crop);
            let below = photo.bottom() - inner.bottom();
            for part in [
                Rect::new(photo.x, photo.y, photo.w, inner.y - photo.y),
                Rect::new(photo.x, inner.bottom(), photo.w, below),
                Rect::new(photo.x, inner.y, inner.x - photo.x, inner.h),
                Rect::new(inner.right(), inner.y, photo.right() - inner.right(), inner.h),
            ] {
                window.paint_quad(fill(bounds(part), shade));
            }
            let color = c("photoCropPointFg");
            for line in frame(crop) {
                window.paint_quad(fill(bounds(line), color));
            }
            if grid > 0. {
                for third in [1. / 3., 2. / 3.] {
                    let (x, y) = (crop.x + crop.w * third, crop.y + crop.h * third);
                    for line in [Rect::new(x - 0.5, crop.y, 1., crop.h), Rect::new(crop.x, y - 0.5, crop.w, 1.)] {
                        window.paint_quad(fill(bounds(line), color.opacity(grid)));
                    }
                }
            }
            let solid = gpui::Hsla { a: 1., ..color };
            let (wide, high) = ((crop.w / 2.).min(20.), (crop.h / 2.).min(20.));
            for (x, to_x) in [(crop.x, wide), (crop.right(), -wide)] {
                for (y, to_y) in [(crop.y, high), (crop.bottom(), -high)] {
                    for end in [(x + to_x, y), (x, y + to_y)] {
                        // Two points around the line on every side
                        window.paint_quad(fill(bounds(Rect::between((x, y), end).grown(2.)), solid));
                    }
                }
            }
        }
    }

    pub(super) fn ratio_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let rows = RATIOS.iter().enumerate().map(|(at, (name, _))| {
            let label = match at {
                0 => t("lng_photo_editor_crop_original"),
                1 => t("lng_photo_editor_crop_square"),
                FREE => t("lng_photo_editor_crop_free"),
                _ => name,
            };
            let check = (at == self.ratio).then(|| icon("player_player_check", c("mediaPlayerActiveFg"), scale));
            row(name, label, check).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.set_ratio(at);
                cx.notify();
            }))
        });
        rows.collect()
    }

    fn set_ratio(&mut self, at: usize) {
        if at == self.ratio {
            return;
        }
        self.ratio = at;
        let ratio = if at == 0 { self.size.0 / self.size.1 } else { RATIOS[at].1 };
        if let Some(view) = self.view.filter(|_| at != FREE) {
            let seen = with_ratio(view.map_rect(self.crop), view.map_rect(self.whole()), ratio);
            self.crop = view.back_rect(seen);
        }
    }

    /// The bar of the first look
    pub(super) fn crop_bar(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let flip = self.icon_button("editor-flip", "photo_editor_flip", self.turn.flip, scale);
        let flip = flip.on_click(cx.listener(|this, _, _, cx| {
            this.turn.flip = !this.turn.flip;
            cx.notify();
        }));
        let rotate = self.icon_button("editor-rotate", "photo_editor_rotate", false, scale);
        let rotate = rotate.on_click(cx.listener(|this, _, _, cx| {
            this.turn.quarters = (this.turn.quarters + 1) % 4;
            cx.notify();
        }));
        let paint = self.icon_button("editor-paint", "photo_editor_paint", false, scale);
        let paint = paint.on_click(cx.listener(|this, _, _, cx| this.switch(true, cx)));
        let ratio = self.icon_button("editor-ratio", "photo_editor_ratio", self.locked(), scale);
        let ratio = ratio
            .on_click(cx.listener(|this, _, _, cx| this.open_menu(Menu::Ratio, "editor-ratio", cx)));
        let middle = [flip, rotate, paint, ratio].map(|button| button.into_any_element());
        self.bar(self.cancel_button(cx), middle.into(), self.done_button(cx), window)
    }
}

/// The four lines of a frame two points thick, around an edge
fn frame(rect: Rect) -> [Rect; 4] {
    let (outer, inner) = (rect.grown(1.), rect.grown(-1.));
    [
        Rect::new(outer.x, outer.y, outer.w, 2.),
        Rect::new(outer.x, inner.bottom(), outer.w, 2.),
        Rect::new(outer.x, inner.y, 2., inner.h),
        Rect::new(inner.right(), inner.y, 2., inner.h),
    ]
}
