//! The keys in the panel: the arrow down leads from the field for the search to
//! the emoji, the arrows go through them, and Enter takes the one they are at.
//! emoji_list_widget_keyboard.cpp

use super::panel::{EMOJI_HEIGHT, EmojiRow, Tab};
use crate::{kit::emoji, ui::Rustgram};
use gpui::{Context, Focusable, ListOffset, Window, px};

/// Where a key leads from a cell, a row of the list and a column, through the
/// rows that have cells: MoveEmojiKeyboardSelection. A page has so many rows.
fn moved(key: &str, rows: &[(usize, usize)], from: Option<(usize, usize)>, page: usize) -> Option<(usize, usize)> {
    let last = rows.len().checked_sub(1)?;
    let at = from.and_then(|(row, _)| rows.iter().position(|(other, _)| *other == row));
    let (at, column) = match (key, at.zip(from)) {
        ("home", _) => (0, 0),
        ("end", _) => (last, usize::MAX),
        (_, None) => (0, 0),
        ("up", Some((at, (_, column)))) => (at.saturating_sub(1), column),
        ("down", Some((at, (_, column)))) => (at + 1, column),
        ("pageup", Some((at, (_, column)))) => (at.saturating_sub(page), column),
        ("pagedown", Some((at, (_, column)))) => (at + page, column),
        ("left", Some((0, (_, 0)))) => (0, 0),
        ("left", Some((at, (_, 0)))) => (at - 1, usize::MAX),
        ("left", Some((at, (_, column)))) => (at, column - 1),
        (_, Some((at, (_, column)))) if column + 1 >= rows[at].1 && at < last => (at + 1, 0),
        (_, Some((at, (_, column)))) => (at, column + 1),
    };
    let (row, count) = rows[at.min(last)];
    Some((row, column.min(count - 1)))
}

impl Rustgram {
    /// A key in the field of the panel, or among the emoji once the arrows have
    /// come to them: then the window has the focus. Returns whether there was a
    /// use for it.
    pub fn panel_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let panel = &mut self.panel;
        if panel.tab != Tab::Emoji || panel.skins.is_some() {
            return false;
        }
        let field = panel.find.focus_handle(cx);
        // The field has its own use for the arrows.
        let picked = panel.picked.filter(|_| !field.is_focused(window));
        match (key, picked) {
            ("enter", Some((row, column))) => {
                match panel.emoji_rows.get(row) {
                    Some(EmojiRow::Cells(cells)) if column < cells.len() => {
                        let index = panel.shown_emoji(row, cells[column]);
                        self.insert_emoji(emoji::symbol(index), window, cx);
                    }
                    Some(EmojiRow::Custom(cells)) if column < cells.len() => {
                        let item = cells[column].clone();
                        self.emoji_put_custom(&item, window, cx);
                    }
                    _ => return false,
                }
                // Several can be taken one after another.
                window.focus(&self.root_focus, cx);
            }
            ("down", _) | ("up" | "left" | "right" | "home" | "end" | "pageup" | "pagedown", Some(_)) => {
                let count = |row: &EmojiRow| match row {
                    EmojiRow::Cells(cells) => cells.len(),
                    EmojiRow::Custom(cells) => cells.len(),
                    _ => 0,
                };
                let rows = panel.emoji_rows.iter().map(count).enumerate();
                let rows: Vec<(usize, usize)> = rows.filter(|(_, count)| *count > 0).collect();
                let page = panel.emoji.viewport_bounds().size.height.as_f32() / EMOJI_HEIGHT;
                let to = moved(key, &rows, picked, page as usize);
                // focusSearch: from the first row back to the field
                panel.picked = to.filter(|_| !(key == "up" && to == picked));
                match panel.picked {
                    Some((row, _)) => {
                        // The list knows no heights of what it has not shown.
                        let top = panel.emoji.logical_scroll_top().item_ix;
                        match (top..=top + page as usize + 1).contains(&row) {
                            true => panel.emoji.scroll_to_reveal_item(row),
                            false => panel.emoji.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) }),
                        }
                        window.focus(&self.root_focus, cx);
                    }
                    None => window.focus(&field, cx),
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn arrows_go_over_the_heads() {
        // Heads are at 0 and 3.
        let rows = [(1, 8), (2, 3), (4, 8), (5, 2)];
        let go = |key, from| moved(key, &rows, Some(from), 2).unwrap();
        assert_eq!(moved("down", &rows, None, 2), Some((1, 0)));
        assert_eq!([go("down", (1, 5)), go("down", (2, 1)), go("down", (5, 1))], [(2, 2), (4, 1), (5, 1)]);
        assert_eq!([go("up", (4, 7)), go("up", (1, 4))], [(2, 2), (1, 4)]);
        assert_eq!([go("right", (2, 2)), go("right", (5, 1)), go("right", (1, 0))], [(4, 0), (5, 1), (1, 1)]);
        assert_eq!([go("left", (4, 0)), go("left", (1, 0)), go("left", (4, 3))], [(2, 2), (1, 0), (4, 2)]);
        assert_eq!([go("home", (4, 3)), go("end", (1, 0))], [(1, 0), (5, 1)]);
        assert_eq!([go("pagedown", (1, 1)), go("pageup", (5, 1)), go("pagedown", (4, 1))], [(4, 1), (2, 1), (5, 1)]);
        assert_eq!(moved("down", &[], None, 2), None);
    }
}
