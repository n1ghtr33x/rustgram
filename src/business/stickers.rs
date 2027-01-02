//! Choosing one sticker, for a quick reply and for what an empty chat shows.
//! The ones of the panel are offered.

use super::Ask;
use crate::{
    kit::{boxes::{Dialog, label}, lang::t, scroll::list_bar, theme::c},
    stickers::{custom::thing_picture, panel::StickerRow, panel_find::want},
    telegram::model::StickerItem,
    ui::{Rustgram, list_room},
};
use gpui::{Context, Div, FontWeight, ListAlignment, ListState, Window, div, list, prelude::*, px};

/// What the sticker is for
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum For {
    Reply,
    Intro,
}

/// A cell and a title in the box; five cells stand in a row of the panel.
const CELL: f32 = 62.;
const HEAD: f32 = 30.;

impl Rustgram {
    pub fn business_ask_sticker(&mut self, goal: For, window: &mut Window, cx: &mut Context<Self>) {
        self.panel_load(cx);
        let list = ListState::new(0, ListAlignment::Top, px(300.));
        self.ask(Dialog::Business(Box::new(Ask::Stickers { goal, list })), window, cx);
    }

    fn business_sticker_chosen(&mut self, item: &StickerItem, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ask::Stickers { goal, .. }) = self.business_ask() else { return };
        let goal = *goal;
        if item.effect != 0 && !self.may_have_status() {
            return self.notify_user(t("lng_premium_summary_about_premium_stickers").into(), cx);
        }
        self.close_dialog(window, cx);
        match goal {
            For::Reply => self.business_reply_sticker(item, cx),
            For::Intro => self.business_intro_sticker(Some(item.clone()), cx),
        }
        cx.notify();
    }

    pub fn business_sticker_box(&self, state: &ListState, cx: &mut Context<Self>) -> Div {
        let rows = self.panel.stickers_known();
        if rows.is_empty() {
            return label(t("own_loading"));
        }
        // More of them come while the box is open.
        if state.item_count() != rows.len() {
            let top = state.logical_scroll_top();
            state.reset(rows.len());
            state.scroll_to(top);
        }
        let (files, motions, view) = (self.files.clone(), self.motions.clone(), cx.weak_entity());
        let shown = list(state.clone(), move |at, window, cx| {
            let row = rows.get(at);
            want(row, &files, &view, cx);
            match row {
                Some(StickerRow::Header(title)) => div()
                    .h(px(HEAD))
                    .px(px(8.))
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowSubTextFg"))
                    .child(div().truncate().child(title.clone()))
                    .into_any_element(),
                Some(StickerRow::Cells(cells)) => div()
                    .flex()
                    .children(cells.iter().enumerate().map(|(place, item)| {
                        let (view, chosen) = (view.clone(), item.clone());
                        div()
                            .id(("business-sticker-cell", (at * 10 + place) as u64))
                            .size(px(CELL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(c("windowBgOver")))
                            .children(thing_picture(item, CELL - 8., window.scale_factor(), &files, &motions))
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| this.business_sticker_chosen(&chosen, window, cx));
                            })
                    }))
                    .into_any_element(),
                None => div().into_any_element(),
            }
        });
        let high = list_room(150., 360.);
        div().relative().mx(px(-19.)).h(px(high)).child(shown.size_full()).child(list_bar(state))
    }
}
