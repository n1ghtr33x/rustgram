//! What comes and plays by itself in each kind of chats
//! (data_auto_download.cpp of Telegram Desktop), kept in `layout.txt`.

use crate::{app::layout::Layout, media::{cache, power, round_float, viewer_film}, people::media, telegram::model::ChatKind, ui::Rustgram};
use gpui::{App, Context, Entity, EntityId, WeakEntity};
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
const EXCEPT: [(&str, bool); 2] = [("auto_always", true), ("auto_never", false)];

thread_local! {
    static LIMITS: Cell<[Limits; 3]> = const { Cell::new(USUAL) };
    /// Files of messages that have been seen, by account and chat: whether
    /// they come by themselves has been decided.
    static SEEN: RefCell<HashSet<(EntityId, i64, i32)>> = RefCell::default();
    /// AutoDownload::Override: the chats where everything comes by itself,
    /// and those where nothing does
    static FORCED: RefCell<[Vec<i64>; 2]> = RefCell::default();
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

/// The limit in one chat, which may be an exception: ForceAllowLimit.
pub fn limit_in((chat, of): (i64, ChatKind), kind: Kind, limits: &[Limits; 3]) -> u32 {
    let (source, kind) = (source(of), kind as usize);
    let own = limits[source][kind];
    FORCED.with_borrow(|[always, never]| match own {
        _ if never.contains(&chat) => 0,
        // kDefaultMaxSize where there is nothing usual
        0 if always.contains(&chat) => Some(USUAL[source][kind]).filter(|usual| *usual > 0).unwrap_or(8),
        own => own,
    })
}

/// The chats where everything comes by itself, or nothing does.
pub fn forced(always: bool) -> Vec<i64> {
    FORCED.with_borrow(|forced| forced[usize::from(!always)].clone())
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
            if this.chat(chat).is_some_and(|chat| this.comes_alone((chat.id, chat.kind), Kind::File, size)) {
                this.want_files(&[file], cx);
            }
        });
    });
}

impl Rustgram {
    /// Writes down how films and the player are set. Those settings are common
    /// to all the windows, and only the main one has the file.
    pub fn media_settings_save(&self, cx: &mut Context<Self>) {
        self.layout.save();
        if self.windows.kind.is_none() {
            return;
        }
        let (number, others) = (self.number, self.room_others(cx));
        // Another window may be the one that has asked for it.
        cx.defer(move |cx| {
            let main = |view: &&Entity<Self>| view.read(cx).windows.kind.is_none() && view.read(cx).number == number;
            if let Some(main) = others.iter().find(main) {
                main.read(cx).layout.save();
            }
        });
    }

    /// Whether something of this size comes or plays by itself in such a chat.
    pub fn comes_alone(&self, chat: (i64, ChatKind), kind: Kind, size: i64) -> bool {
        // Photos have no size worth asking about.
        let size = if kind == Kind::Photo { 0 } else { size };
        within(limit_in(chat, kind, &limits(&self.layout)), size)
    }

    /// The exceptions among the chats of one kind. A chat that joins one of
    /// the two lists leaves the other.
    pub fn force_downloads(&mut self, of: usize, always: bool, chosen: Vec<i64>, cx: &mut gpui::Context<Self>) {
        let same = |id: &i64| self.chat(*id).is_some_and(|chat| source(chat.kind) == of);
        FORCED.with_borrow_mut(|forced| {
            forced[usize::from(!always)].retain(|id| !same(id));
            forced[usize::from(always)].retain(|id| !chosen.contains(id));
            forced[usize::from(!always)].extend(chosen);
        });
        let limits = limits(&self.layout)[of];
        self.set_limits(of, limits, cx);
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
    for (name, always) in EXCEPT {
        let chats = forced(always);
        if !chats.is_empty() {
            lines += &format!("{name} = {}\n", chats.iter().map(i64::to_string).collect::<Vec<_>>().join(" "));
        }
    }
    lines + &viewer_film::lines() + &round_float::lines() + &cache::lines() + &power::lines() + &media::lines()
}

/// Takes one of those lines. Returns whether it was one.
pub fn read(name: &str, value: &str) -> bool {
    if let Some((_, always)) = EXCEPT.iter().find(|(known, _)| *known == name) {
        let chats = value.split_whitespace().filter_map(|id| id.parse().ok()).collect();
        FORCED.with_borrow_mut(|forced| forced[usize::from(!always)] = chats);
        return true;
    }
    let Some(source) = NAMES.iter().position(|known| *known == name) else {
        return [viewer_film::read, round_float::read, cache::read, power::read, media::read].iter().any(|read| read(name, value));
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

    #[test]
    fn some_chats_are_exceptions() {
        assert!(read("auto_always", "5 -7 x") && read("auto_never", "9"));
        assert_eq!(lines(), "auto_always = 5 -7\nauto_never = 9\n");
        let mut limits = USUAL;
        let of = |chat, kind, limits: &_| limit_in((chat, ChatKind::Channel), kind, limits);
        assert_eq!([5, 6, 9].map(|chat| of(chat, Kind::Film, &limits)), [50, 50, 0]);
        // What is off in channels comes in an exception up to a usual size.
        assert_eq!([5, 6, 9].map(|chat| of(chat, Kind::File, &limits)), [8, 0, 0]);
        limits[2][Kind::Film as usize] = 3;
        assert_eq!(of(5, Kind::Film, &limits), 3);
        assert!(read("auto_always", "") && read("auto_never", "") && lines().is_empty());
    }
}
