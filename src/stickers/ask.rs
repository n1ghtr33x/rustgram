//! What is asked about emoji and stickers before it is done.

use crate::{groups::manage::Sure, kit::boxes::Dialog, ui::Rustgram};
use gpui::{Context, Window};

/// What happens to a set
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Add,
    Archive,
    Remove,
}

#[derive(Clone, Debug)]
pub enum Ask {
    /// Forgetting which emoji were used
    ResetRecent,
    /// Archiving sets or removing them; one of them may be called by its title.
    Change { ids: Vec<i64>, title: Option<String>, change: Change },
}

impl Rustgram {
    pub fn ask_about_stickers(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.sets.menu = None;
        self.ask(Dialog::Sure(Sure::Stickers(ask)), window, cx);
    }

    pub fn do_about_stickers(&mut self, ask: Ask, cx: &mut Context<Self>) {
        match ask {
            Ask::ResetRecent => self.set_recent_emoji(Vec::clear, cx),
            Ask::Change { ids, change, .. } => self.change_sets(ids, change, cx),
        }
    }
}
