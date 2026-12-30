//! Whose stories are hidden in the archive. data_stories.cpp

use crate::{stories::{post::Draft, stealth::Until, story::Stories, uploads::Upload}, telegram::{model::ARCHIVE, written::Written}, ui::Rustgram};

use gpui::Context;
use std::collections::HashMap;

/// What is known of the stories besides those above the chats
#[derive(Default)]
pub struct Tales {
    /// Those in the archive (StorySourcesList::Hidden)
    pub hidden: Vec<Stories>,
    /// Stories on their way, the newest last, and how many there were
    pub uploads: Vec<Upload>,
    pub count: u64,
    /// Stories that the user has put aside, the newest first
    // ponytail: gone with the program; write them to the disk if that is missed.
    pub drafts: Vec<Draft>,
    /// Answers that were written and not sent, by the story
    pub replies: HashMap<(i64, i32), Written>,
    /// The made-up upload that goes wrong has done so.
    pub failed_once: bool,
    /// Those of the user that are at the top of the profile
    pub pinned: Vec<i32>,
    /// Where the user may publish stories
    pub places: Vec<i64>,
    pub stealth: Until,
}

impl Rustgram {
    /// Those above the chats that are shown: the hidden ones are in the archive.
    pub fn story_row(&self) -> &[Stories] {
        if self.folder == ARCHIVE { &self.tales.hidden } else { &self.stories }
    }

    /// Somebody's stories, hidden or not
    pub fn stories_of(&self, chat: i64) -> Option<&Stories> {
        self.stories.iter().chain(&self.tales.hidden).find(|stories| stories.chat == chat)
    }

    /// Whether somebody's stories are hidden in the archive
    pub fn story_hidden(&self, chat: i64) -> bool {
        self.tales.hidden.iter().any(|stories| stories.chat == chat)
    }

    /// Stories of the archive have come, or have changed.
    pub fn place_hidden(&mut self, stories: Stories) {
        self.stories.retain(|old| old.chat != stories.chat);
        self.tales.hidden.retain(|old| old.chat != stories.chat);
        if stories.order != 0 && !stories.ids.is_empty() {
            self.tales.hidden.push(stories);
        }
        self.tales.hidden.sort_by_key(|s| std::cmp::Reverse((s.unread(), s.order, s.chat)));
    }

    /// The same for those above the chats
    pub fn place_unhidden(&mut self, stories: Stories) {
        self.tales.hidden.retain(|old| old.chat != stories.chat);
        self.place_stories(stories);
    }

    /// Somebody's stories go to the archive, or come back above the chats.
    pub fn story_moved(&mut self, chat: i64, hide: bool) {
        let Some(stories) = self.stories_of(chat).cloned() else { return };
        if hide {
            self.place_hidden(stories);
        } else {
            self.place_unhidden(stories);
        }
    }
}

impl Rustgram {
    /// A story has been deleted, here or elsewhere: nobody sees it any more.
    pub fn story_gone(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        for stories in self.stories.iter_mut().chain(&mut self.tales.hidden) {
            if stories.chat == chat {
                stories.ids.retain(|known| *known != id);
            }
        }
        self.stories.retain(|stories| !stories.ids.is_empty());
        self.tales.hidden.retain(|stories| !stories.ids.is_empty());
        if let Some(watching) = &mut self.story {
            watching.forget((chat, id));
        }
        cx.notify();
    }
}
