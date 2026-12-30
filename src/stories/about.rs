//! What is known of a story besides its picture and its words: whom it is for,
//! whose it was first, how many have seen it and what lies on it.

use crate::{
    kit::{lang::{t, tf, tn}, theme::c},
    messages::about::who,
    stories::areas::Area,
    telegram::{
        model::{self, ReactionKind},
        requests::{reaction_kind, story_media},
        written::Written,
    },
    ui::Rustgram,
};
use gpui::Context;
use std::rc::Rc;
use tdlib_rs::{
    enums::{StoryContent, StoryOrigin, StoryPrivacySettings},
    types,
};

/// Who may see a story that is not for everybody
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum For {
    Close,
    Contacts,
    Chosen,
}

impl For {
    pub fn of(settings: &StoryPrivacySettings) -> Option<Self> {
        match settings {
            StoryPrivacySettings::Everyone(_) => None,
            StoryPrivacySettings::Contacts(_) => Some(Self::Contacts),
            StoryPrivacySettings::CloseFriends => Some(Self::Close),
            StoryPrivacySettings::SelectedUsers(_) => Some(Self::Chosen),
        }
    }

    /// The badge on the photo in the header (LookupPrivacyBadge) with the
    /// colours of its ground, which are those of a person
    pub fn badge(self) -> (&'static str, [gpui::Hsla; 2]) {
        let peer = |i: u8| ["", "2"].map(|end| c(&format!("historyPeer{i}UserpicBg{end}")));
        match self {
            Self::Close => ("mediaview_mini_close_friends", peer(2)),
            Self::Contacts => ("mediaview_mini_contacts", peer(5)),
            Self::Chosen => ("mediaview_mini_selected_contacts", peer(8)),
        }
    }

    /// What the badge says under the mouse, with the name of the author or
    /// about a story of the user
    pub fn words(self, author: Option<&str>) -> String {
        let user = [("user", author.unwrap_or_default())];
        match (self, author) {
            (Self::Close, Some(_)) => tf("lng_stories_about_close_friends", &user),
            (Self::Contacts, Some(_)) => tf("lng_stories_about_contacts", &user),
            (Self::Chosen, Some(_)) => tf("lng_stories_about_selected_contacts", &user),
            (Self::Close, None) => t("lng_stories_about_close_friends_my").into(),
            (Self::Contacts, None) => t("lng_stories_about_contacts_my").into(),
            (Self::Chosen, None) => t("lng_stories_about_selected_contacts_my").into(),
        }
        .replace("**", "")
    }
}

/// Whose story it was first, or who has published it in the name of a chat
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Nothing for somebody who does not show their account
    pub peer: Option<i64>,
    pub name: String,
    pub repost: bool,
}

/// How many have seen a story, passed it on and reacted to it, and the last
/// ones who did
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub views: i32,
    pub passed: i32,
    pub liked: i32,
    pub people: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct About {
    pub badge: Option<For>,
    pub edited: bool,
    pub source: Option<Source>,
    pub seen: Option<Seen>,
    pub reaction: Option<ReactionKind>,
    pub areas: Vec<Area>,
    /// A film without a sound
    pub silent: bool,
    pub may: May,
}

/// What Telegram lets the user do with a story
#[derive(Clone, Copy, Debug, Default)]
pub struct May {
    pub pass: bool,
    pub delete: bool,
    pub stats: bool,
    /// See who has seen it
    pub views: bool,
}

impl About {
    pub fn new(story: &types::Story) -> Self {
        let source = story.repost_info.as_ref().map(|info| match &info.origin {
            StoryOrigin::PublicStory(from) => Source { peer: Some(from.chat_id), name: String::new(), repost: true },
            StoryOrigin::HiddenUser(from) => Source { peer: None, name: from.poster_name.clone(), repost: true },
        });
        let author = story.poster_id.as_ref().map(who).filter(|author| *author != story.poster_chat_id);
        let source = author.map(|peer| Source { peer: Some(peer), name: String::new(), repost: false }).or(source);
        let seen = story.interaction_info.as_ref().map(|info| Seen {
            views: info.view_count,
            passed: info.forward_count,
            liked: info.reaction_count,
            people: info.recent_viewer_user_ids.clone(),
        });
        Self {
            badge: For::of(&story.privacy_settings),
            edited: story.is_edited,
            source,
            seen,
            reaction: story.chosen_reaction_type.as_ref().map(reaction_kind),
            areas: story.areas.iter().filter_map(Area::new).collect(),
            silent: matches!(&story.content, StoryContent::Video(content) if content.video.is_animation),
            may: May {
                pass: story.can_be_forwarded,
                delete: story.can_be_deleted,
                stats: story.can_get_statistics,
                views: story.can_get_interactions,
            },
        }
    }

    /// The same of a made-up story
    pub fn demo(chat: i64, id: i32, me: i64) -> Self {
        let own = chat == me;
        let seen = own.then(|| Seen { views: 12, passed: 1, liked: 3, people: vec![3, 13, 120] });
        let badge = match id {
            _ if own => Some(For::Contacts),
            1 => Some(For::Contacts),
            2 => Some(For::Close),
            9 => Some(For::Chosen),
            _ => None,
        };
        Self {
            badge,
            edited: id == 1,
            source: (id == 4).then(|| Source { peer: Some(55), name: String::new(), repost: true }),
            seen,
            areas: Area::demo(id),
            silent: id == 2,
            may: May { pass: true, delete: own, stats: own, views: own },
            ..Self::default()
        }
    }
}

/// ComposeTimestamp and ComposeDetails: when a story was published
pub fn when(date: i64, edited: bool) -> String {
    let ago = (model::now() - date).max(0);
    let time = model::clock(date);
    let words = match (ago / 60, model::day(model::now()) - model::day(date)) {
        (0, _) => t("lng_mediaview_just_now").into(),
        (minutes @ 1..60, _) => tn("lng_mediaview_minutes_ago", minutes, &[]),
        (minutes @ 60..720, _) => tn("lng_mediaview_hours_ago", minutes / 60, &[]),
        (_, 0) => tf("lng_mediaview_today", &[("time", &time)]),
        (_, 1) => tf("lng_mediaview_yesterday", &[("time", &time)]),
        (_, _) => tf("lng_mediaview_date_time", &[("date", &model::day_label(date)), ("time", &time)]),
    };
    if edited { format!("{words} • {}", t("lng_edited")) } else { words }
}

impl Rustgram {
    /// What is known of the story that is watched
    pub fn story_about(&self) -> Option<&About> {
        let watching = self.story.as_ref()?;
        Some(&watching.near.get(&watching.now())?.about)
    }

    /// Changes what is known of a story, if it is among those that are near.
    pub fn story_changed(&mut self, key: (i64, i32), change: impl FnOnce(&mut About)) {
        if let Some(watching) = &mut self.story
            && let Some(near) = Rc::make_mut(&mut watching.near).get_mut(&key)
        {
            change(&mut near.about);
        }
    }

    /// Telegram tells what has changed in a story.
    pub fn on_story(&mut self, story: &types::Story, cx: &mut Context<Self>) {
        let key = (story.poster_chat_id, story.id);
        let about = About::new(story);
        let media = story_media(&story.content);
        let Some(watching) = &mut self.story else { return };
        let mut other = false;
        if let Some(shown) = watching.shown_mut(key) {
            shown.caption = Written::read(&story.caption);
            shown.kept = shown.kept.map(|_| story.is_posted_to_chat_page);
            shown.audience = shown.audience.take().map(|_| story.privacy_settings.clone());
            let file = |media: &Option<model::Media>| media.as_ref().map(|media| media.file);
            other = file(&shown.media) != file(&media);
        }
        if let Some(near) = Rc::make_mut(&mut watching.near).get_mut(&key) {
            (near.about, near.media) = (about, media);
        }
        // The author has given it another picture.
        if other {
            self.load_story(key.0, key.1, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_story_says_when_it_was_published() {
        let now = model::now();
        assert_eq!(when(now, false), t("lng_mediaview_just_now"));
        assert_eq!(when(now - 5 * 60, false), tn("lng_mediaview_minutes_ago", 5, &[]));
        assert_eq!(when(now - 3 * 3600, false), tn("lng_mediaview_hours_ago", 3, &[]));
        assert!(when(now - 60, true).ends_with(t("lng_edited")));
        assert!(when(now - 40 * 3600, false).contains(&model::clock(now - 40 * 3600)));
    }
}
