//! The keys of the editor behind the button with a keyboard, or the key "?".
//! editor_keys_legend.cpp and ui/controls/keys_legend.cpp of Telegram Desktop.

use super::{Editor, things::divider};
use crate::{
    kit::{
        lang::{t, tf},
        scroll,
        theme::c,
    },
    ui::measure,
};
use gpui::{Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px};

/// photoEditorKeysCapMinWidth, photoEditorKeysCapMaxWidth, its padding and
/// the gap between two of them
const LEAST: f32 = 22.;
const MOST: f32 = 120.;
const PADDING: f32 = 6.;
const GAP: f32 = 4.;

type Row = (Vec<SharedString>, &'static str);

fn sections(paints: bool, story: bool) -> Vec<(&'static str, Vec<Row>)> {
    let with = |modifier: &str, gesture: &'static str| -> Vec<SharedString> {
        vec![tf("lng_photo_editor_keys_gesture", &[("modifier", modifier), ("gesture", t(gesture))]).into()]
    };
    let keys = |names: &[&'static str]| -> Vec<SharedString> { names.iter().map(|name| SharedString::from(*name)).collect() };
    let last = ("", vec![(keys(&["?"]), t("lng_photo_editor_keys_legend"))]);
    if !paints {
        let mut crop = vec![
            (keys(&["Ctrl"]), t("lng_photo_editor_keys_crop_room")),
            (with("Ctrl", "lng_photo_editor_keys_gesture_drag_edge"), t("lng_photo_editor_keys_crop_expand")),
        ];
        if story {
            crop.push((keys(&[t("lng_photo_editor_keys_wheel")]), t("lng_photo_editor_keys_enhance")));
        }
        return vec![(t("lng_photo_editor_keys_crop"), crop), last];
    }
    let canvas = vec![
        (with("Ctrl", "lng_photo_editor_keys_gesture_wheel"), t("lng_photo_editor_keys_canvas_zoom")),
        (keys(&[t("lng_photo_editor_keys_middle_drag")]), t("lng_photo_editor_keys_canvas_pan")),
        (keys(&["Ctrl", "V"]), t("own_editor_keys_paste")),
        (keys(&["Ctrl", "Z"]), t("lng_photo_editor_keys_canvas_undo")),
        (keys(&["Ctrl", "Shift", "Z"]), t("lng_photo_editor_keys_canvas_redo")),
    ];
    let shapes = vec![
        (with("Shift", "lng_photo_editor_keys_gesture_drag"), t("lng_photo_editor_keys_shapes_proportions")),
        (with("Shift", "lng_photo_editor_keys_gesture_click"), t("lng_photo_editor_keys_shapes_instant")),
    ];
    let things = vec![
        (with("Shift", "lng_photo_editor_keys_gesture_drag"), t("lng_photo_editor_keys_objects_snap")),
        (with("Shift", "lng_photo_editor_keys_gesture_drag_handle"), t("lng_photo_editor_keys_objects_rotate")),
        (with("Ctrl", "lng_photo_editor_keys_gesture_drag_handle"), t("lng_photo_editor_keys_objects_stretch")),
        (keys(&["Ctrl", "D"]), t("lng_photo_editor_keys_objects_duplicate")),
        (keys(&["Ctrl", "S"]), t("lng_photo_editor_keys_objects_flip")),
        (keys(&["Ctrl", "]"]), t("lng_photo_editor_keys_objects_raise")),
        (keys(&["Ctrl", "["]), t("lng_photo_editor_keys_objects_lower")),
        (keys(&["Del"]), t("lng_photo_editor_keys_objects_delete")),
        (keys(&[t("lng_photo_editor_keys_double_click")]), t("lng_photo_editor_keys_objects_text")),
    ];
    vec![
        (t("lng_photo_editor_keys_canvas"), canvas),
        (t("lng_photo_editor_keys_shapes"), shapes),
        (t("lng_photo_editor_keys_objects"), things),
        last,
    ]
}

impl Editor {
    pub(super) fn legend_rows(&self, window: &Window) -> Vec<Stateful<Div>> {
        let sections = sections(self.paints, self.story);
        // In the font of the keys, which is smaller than the usual one
        let wide = |key: &SharedString| {
            (measure(key, 1000., FontWeight::SEMIBOLD, window).0 / 13. * 12. + PADDING * 2. + 1.).clamp(LEAST, MOST)
        };
        let row_wide = |(keys, _): &Row| keys.iter().map(|key| wide(key) + GAP).sum::<f32>() - GAP;
        let column = sections.iter().flat_map(|(_, rows)| rows.iter().map(row_wide)).fold(0., f32::max).ceil();
        let small = || div().text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD);
        let grey = c("groupCallMemberNotJoinedStatus");
        let count = sections.len();
        let sections = sections.into_iter().enumerate().map(|(number, (title, rows))| {
            let rows = rows.into_iter().map(|(keys, text)| {
                let keys = keys.into_iter().map(|key| {
                    let cap = small().w(px(wide(&key))).min_h(px(20.)).py(px(1.)).px(px(PADDING - 1.)).rounded(px(4.));
                    let cap = cap.border_1().border_color(grey).bg(c("groupCallMenuBgOver")).text_center();
                    cap.whitespace_normal().child(key)
                });
                let keys = div().flex_none().w(px(column)).flex().gap(px(GAP)).children(keys);
                // photoEditorKeysTextWidth
                let text = div().max_w(px(360.)).whitespace_normal().child(text);
                div().flex().items_center().gap(px(12.)).min_h(px(20.)).child(keys).child(text)
            });
            let body = div().px(px(14.)).py(px(8.)).flex().flex_col().gap(px(6.));
            let body = body.when(!title.is_empty(), |el| el.child(small().text_color(grey).child(title)));
            let body = body.children(rows);
            // A line before the last row
            div().relative().child(body).when(number + 2 == count, |el| el.mb(px(11.)).child(divider()))
        });
        let most = (window.viewport_size().height.as_f32() - 16.).max(100.);
        let list = div().id("editor-keys-list").max_h(px(most)).overflow_y_scroll().children(sections);
        let list = scroll::scrolled("editor-keys-scroll", list, |bar| bar);
        vec![div().id("editor-keys-menu").min_w(px(220.)).on_scroll(|_, _, cx| cx.stop_propagation()).child(list)]
    }
}
