//! The sets of custom emoji in the panel, the heads of all the sets there with
//! their buttons and menus, and what the panel does when a set comes or goes.

use super::{
    ask::{Ask, Change},
    footer::{Kind, Part},
    panel::{Panel, StickerRow, header},
    sets::{Menu, Pack, Sign, entry},
};
use crate::{
    kit::{lang::t, theme::c},
    media::motion::Motions,
    telegram::model::{StickerItem, fit},
    ui::{Files, Rustgram},
};
use gpui::{
    AnyElement, Context, FontWeight, Img, MouseButton, Stateful, WeakEntity, div, img, prelude::*, px,
};
use std::{ops::Range, rc::Rc};

/// Where the part with this number is among the rows of stickers
fn part_rows(rows: &[StickerRow], at: usize) -> Range<usize> {
    let mut heads = rows.iter().enumerate().filter(|(_, row)| matches!(row, StickerRow::Header(_))).map(|(at, _)| at).skip(at);
    let from = heads.next().unwrap_or(rows.len());
    from..heads.next().unwrap_or(rows.len())
}

/// The number of the set that a part is
fn number(part: &Part) -> Option<i64> {
    match part.kind {
        Kind::Set(id) => Some(id),
        _ => None,
    }
}

impl Panel {
    /// A set of the panel by its number, and what it is made of
    pub fn set_of(&self, id: i64) -> Option<(Pack, &Part)> {
        let own = |part: &&Part| number(part) == Some(id);
        self.parts.iter().find(own).map(|part| (Pack::Stickers, part))
    }

    /// Sets were added, or are not the user's own any more. What is on the
    /// screen stays where it is.
    pub fn sets_changed(&mut self, ids: &[i64], change: Change) {
        let one = |part: &Part| number(part).is_some_and(|id| ids.contains(&id));
        if change == Change::Add {
            let parts = Rc::make_mut(&mut self.parts).iter_mut();
            return parts.filter(|part| one(part)).for_each(|part| part.mine = true);
        }
        for at in (0..self.parts.len()).rev() {
            if one(&self.parts[at]) {
                Rc::make_mut(&mut self.parts).remove(at);
                let rows = part_rows(&self.sticker_rows, at);
                Rc::make_mut(&mut self.sticker_rows).drain(rows.clone());
                if self.found_stickers.is_none() {
                    self.stickers.splice(rows, 0);
                }
            }
        }
    }
}

/// The head of a part of the panel. A set opens in a box, and has a button
/// that adds it or takes it away. Without Premium custom emoji are locked.
pub fn part_head(
    id: (&'static str, usize),
    title: &str,
    part: Option<&Part>,
    locked: bool,
    view: &WeakEntity<Rustgram>,
) -> AnyElement {
    let head = header(title);
    let Some((set, mine)) = part.and_then(|part| Some((number(part)?, part.mine))) else {
        return head.into_any_element();
    };
    let title = part.map_or(String::new(), |part| part.title.clone());
    let [opened, asked, view] = [(); 3].map(|_| view.clone());
    let button = div().id(("part-button", set as u64)).absolute().cursor_pointer().on_click(move |_, window, cx| {
        cx.stop_propagation();
        let title = Some(title.clone());
        let _ = view.update(cx, |this, cx| match mine {
            true => this.ask_about_stickers(Ask::Change { ids: vec![set], title, change: Change::Remove }, window, cx),
            false => this.change_sets(vec![set], Change::Add, cx),
        });
    });
    let button = match mine {
        // stickerPanRemoveSet, emojiPanRemoveSkip and emojiPanRemoveTop
        true => {
            let button = button.right(px(10.)).top(px(8.)).size(px(20.)).flex().items_center().justify_center();
            button.rounded_full().hover(|s| s.bg(c("windowBgOver"))).child(Sign("simple_close", c("smallCloseIconFg")))
        }
        // emojiPanButton
        false => button
            .right(px(7.))
            .top(px(8.))
            .h(px(23.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded_full()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("activeButtonFg"))
            .bg(c("activeButtonBg"))
            .hover(|s| s.bg(c("activeButtonBgOver")))
            .child(t("lng_stickers_featured_add")),
    };
    // headerLockLeft and headerLockedLeft
    let lock = locked.then(|| div().absolute().left(px(0.)).top(px(10.)).child(Sign("emoji_premium_lock", c("windowSubTextFg"))));
    head.id(id)
        .relative()
        .pr(px(if mine { 36. } else { 120. }))
        .when(locked, |el| el.pl(px(19.)))
        .children(lock)
        .cursor_pointer()
        .child(button)
        .on_click(move |_, window, cx| {
            let _ = opened.update(cx, |this, cx| this.open_set_of(set, window, cx));
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            let _ = asked.update(cx, |this, cx| {
                this.sets.menu = Some((Menu::Part(set), event.position));
                cx.notify();
            });
        })
        .into_any_element()
}

/// The picture of a sticker or of a custom emoji in a square
pub fn thing_picture(item: &StickerItem, side: f32, scale: f32, files: &Files, motions: &Motions) -> Option<Img> {
    let (w, h) = fit(item.width, item.height, side, side);
    let path = files.get(&item.file).filter(|_| item.animated);
    let frame = path.and_then(|path| motions.show(item.file, path, (w * scale, h * scale)));
    let picture = match frame {
        Some(frame) => img(frame),
        None => img(files.get(&item.thumbnail)?.clone()),
    };
    Some(picture.w(px(w)).h(px(h)))
}

impl Rustgram {
    /// FillStickerSetContextMenu
    pub fn set_part_menu(&self, id: i64, scale: f32, cx: &mut Context<Self>) -> Option<Vec<Stateful<gpui::Div>>> {
        let (pack, part) = self.panel.set_of(id)?;
        let (name, title, link) = (part.name.clone(), part.title.clone(), pack.link(&part.name));
        let mut items = Vec::new();
        if !part.mine {
            let words = if pack == Pack::Emoji { "lng_stickers_add_emoji" } else { "lng_stickers_add_pack" };
            items.push(
                entry("part-add", "menu_add", words, scale)
                    .on_click(cx.listener(move |this, _, _, cx| this.change_sets(vec![id], Change::Add, cx))),
            );
        }
        items.push(
            entry("part-share", "menu_share", "lng_chat_link_share", scale)
                .on_click(cx.listener(move |this, _, window, cx| this.share_sets(vec![link.clone()], window, cx))),
        );
        items.push(entry("part-link", "menu_copy", "lng_context_copy_link", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.sets.menu = None;
                this.copy_set_link(pack, &name, cx);
            },
        )));
        if part.mine {
            items.push(
                entry("part-remove", "menu_delete", "lng_stickers_remove_pack_confirm", scale)
                    .text_color(c("attentionButtonFg"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let ask = Ask::Change { ids: vec![id], title: Some(title.clone()), change: Change::Remove };
                        this.ask_about_stickers(ask, window, cx)
                    })),
            );
        }
        Some(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::demo_stickers;

    #[test]
    fn sets_leave_with_their_rows() {
        let many: Vec<StickerItem> = demo_stickers().into_iter().cycle().take(9).collect();
        let mut rows = Vec::new();
        crate::stickers::panel::add_rows(&mut rows, "One".into(), &many);
        crate::stickers::panel::add_rows(&mut rows, "Two".into(), &many[..1]);
        assert_eq!([0, 1, 2].map(|at| part_rows(&rows, at)), [0..3, 3..5, 5..5]);
    }
}
