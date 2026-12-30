//! What comes and plays by itself in each kind of chats
//! (data_auto_download.cpp of Telegram Desktop), kept in `layout.txt`.

use crate::{app::layout::Layout, media::{cache, power, round_float, viewer_film}, telegram::model::ChatKind, ui::Rustgram};
use gpui::{App, EntityId, WeakEntity};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
};

/// AutoDownload::Type, without what Telegram Desktop never shows a switch for
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Photo,
    File,
    Round,
    Film,
    Gif,
}

/// The largest size in megabytes of each kind that comes or plays by itself;
/// zero where none does.
pub type Limits = [u32; 5];

/// SetDefaultsForSource, by kind of chats: private, groups and channels
pub const USUAL: [Limits; 3] = [[8, 8, 50, 50, 50], [8, 8, 50, 50, 50], [8, 0, 50, 50, 50]];

/// How the lines of `layout.txt` are called
const NAMES: [&str; 3] = ["auto_private", "auto_groups", "auto_channels"];

thread_local! {
    static LIMITS: Cell<[Limits; 3]> = const { Cell::new(USUAL) };
    /// Files of messages that have been seen, by account and chat: whether
    /// they come by themselves has been decided.
    static SEEN: RefCell<HashSet<(EntityId, i64, i32)>> = RefCell::default();
}

/// The place of a kind of chats among the sources (SourceFromPeer)
pub fn source(kind: ChatKind) -> usize {
    match kind {
        ChatKind::Private => 0,
        ChatKind::Group => 1,
        ChatKind::Channel => 2,
    }
}

/// What the user has chosen, by kind of chats. The switches that there were
/// before turned something off in all of them.
pub fn limits(layout: &Layout) -> [Limits; 3] {
    let mut limits = LIMITS.get();
    for limits in &mut limits {
        if layout.no_photos {
            limits[Kind::Photo as usize] = 0;
        }
        if layout.no_films {
            (limits[Kind::Round as usize], limits[Kind::Gif as usize]) = (0, 0);
        }
    }
    limits
}

/// shouldDownload: whether something of so many bytes comes by itself.
pub fn within(limit: u32, size: i64) -> bool {
    limit > 0 && size <= (limit as i64) << 20
}

/// A file that is not here is seen in a chat: it comes by itself if it is
/// small enough (automaticLoad). It is called while the chat is being drawn.
pub fn seen(view: &WeakEntity<Rustgram>, chat: i64, file: i32, size: i64, cx: &mut App) {
    if !SEEN.with_borrow_mut(|seen| seen.insert((view.entity_id(), chat, file))) {
        return;
    }
    let view = view.clone();
    cx.defer(move |cx| {
        let _ = view.update(cx, |this, cx| {
            if this.chat(chat).is_some_and(|chat| this.comes_alone(chat.kind, Kind::File, size)) {
                this.want_files(&[file], cx);
            }
        });
    });
}

impl Rustgram {
    /// Whether something of this size comes or plays by itself in such a chat.
    pub fn comes_alone(&self, chat: ChatKind, kind: Kind, size: i64) -> bool {
        // Photos have no size worth asking about.
        let size = if kind == Kind::Photo { 0 } else { size };
        within(limits(&self.layout)[source(chat)][kind as usize], size)
    }

    pub fn set_limits(&mut self, source: usize, new: Limits, cx: &mut gpui::Context<Self>) {
        let mut all = limits(&self.layout);
        all[source] = new;
        LIMITS.set(all);
        SEEN.with_borrow_mut(HashSet::clear);
        for frame in crate::media::autoplay::ask_again() {
            cx.drop_image(frame, None);
        }
        self.change_layout(|layout| (layout.no_photos, layout.no_films) = (false, false), cx);
    }
}

/// The lines of `layout.txt` about all of this
pub fn lines() -> String {
    let mut lines = String::new();
    for ((name, limits), usual) in NAMES.iter().zip(LIMITS.get()).zip(USUAL) {
        if limits != usual {
            let limits = limits.map(|limit| limit.to_string()).join(" ");
            lines += &format!("{name} = {limits}\n");
        }
    }
    lines + &viewer_film::lines() + &round_float::lines() + &cache::lines() + &power::lines()
}

/// Takes one of those lines. Returns whether it was one.
pub fn read(name: &str, value: &str) -> bool {
    let Some(source) = NAMES.iter().position(|known| *known == name) else {
        return [viewer_film::read, round_float::read, cache::read, power::read].iter().any(|read| read(name, value));
    };
    let numbers: Vec<u32> = value.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if let Ok(limits) = Limits::try_from(numbers) {
        let mut all = LIMITS.get();
        all[source] = limits.map(|limit| limit.min(4000));
        LIMITS.set(all);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_alone_is_kept_in_layout_txt() {
        assert!(lines().is_empty());
        assert!(read("auto_groups", "0 0 50 0 9000") && read("auto_private", "1 2 x"));
        assert!(!read("auto", "1 2 3 4 5"));
        assert_eq!(lines(), "auto_groups = 0 0 50 0 4000\n");
        let mut layout = Layout::default();
        assert_eq!(limits(&layout)[0], USUAL[0]);
        layout.no_films = true;
        assert_eq!(limits(&layout)[source(ChatKind::Channel)], [8, 0, 0, 50, 0]);
        LIMITS.set(USUAL);
        // How films sound and how fast they are is there too.
        assert!(read("film_volume", "0.35") && read("film_speed", "1.5") && read("film_speed", "9"));
        assert_eq!((viewer_film::volume() as f32, viewer_film::speed()), (0.35, 1.5));
        assert_eq!(lines(), "film_volume = 0.35\nfilm_speed = 1.50\n");
        assert!(read("film_volume", "1") && read("film_speed", "1") && lines().is_empty());
    }

    #[test]
    fn only_what_is_small_enough_comes_alone() {
        assert!(within(8, 8 << 20) && !within(8, (8 << 20) + 1));
        assert!(!within(0, 0) && within(1, 0));
    }
}
