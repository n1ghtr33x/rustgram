//! Ordinary videos that play in the chat by themselves, without sound and
//! over and over, while they are seen (autoplayEnabled of history_view_gif.cpp).

use crate::{
    media::options::{self, Kind, Limits},
    media::player::{Player, Source, State, Track},
    media::power,
    telegram::model::{ChatKind, Clip, Media, MediaKind},
    ui::{RowContext, Rustgram},
};
use gpui::{App, Context, EntityId, RenderImage, WeakEntity};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

/// A film that has not been drawn for so long is out of sight.
const UNSEEN: Duration = Duration::from_millis(400);

/// A film that is seen in the chat, by its chat and message
struct Film {
    clip: Clip,
    /// How large it is drawn, in screen pixels
    size: (f32, f32),
    player: Option<Player>,
    /// It is known not to play by itself.
    refused: bool,
    /// Nobody looks at the chat, so it stands.
    held: bool,
    /// When it was drawn last
    seen: Instant,
}

/// What an account knows about what plays in its chats
#[derive(Default)]
struct Own {
    films: HashMap<(i64, i64), Film>,
    /// Whether somebody follows the films
    followed: bool,
    /// How large the files are that play, and whether they are gone once they
    /// have been looked at
    files: HashMap<i32, (i64, bool)>,
    /// GIFs that a click has begun, where they do not play by themselves
    begun: HashSet<(i64, i64)>,
    /// What plays by itself, as of the last picture of the window
    limits: [Limits; 3],
}

thread_local! {
    /// By account: the files of two of them have the same numbers.
    static OWN: RefCell<HashMap<EntityId, Own>> = RefCell::default();
}

fn with<R>(account: EntityId, act: impl FnOnce(&mut Own) -> R) -> R {
    OWN.with_borrow_mut(|all| act(all.entry(account).or_default()))
}

/// Remembers how large a file is that plays, and whether it vanishes.
pub fn sized(account: EntityId, file: i32, size: i64, vanishes: bool) {
    with(account, |own| own.files.insert(file, (size, vanishes)));
}

/// How large a file is that plays, or zero
pub fn size(account: EntityId, file: i32) -> i64 {
    with(account, |own| own.files.get(&file).map_or(0, |(size, _)| *size))
}

/// The same for a film in the chat. The files of the made-up chats are all alike.
pub fn size_of(file: i32, context: &RowContext) -> i64 {
    let progress = context.progress.get(&file).map(|(_, total)| *total);
    progress.unwrap_or_else(|| size(context.view.entity_id(), file))
}

/// Whether a film goes once it has been looked at: it waits for the user.
pub fn vanishes(account: EntityId, file: i32) -> bool {
    with(account, |own| own.files.get(&file).is_some_and(|(_, vanishes)| *vanishes))
}

/// Whether a GIF or round message plays by itself in such a chat.
pub fn alone(account: EntityId, chat: (i64, ChatKind), kind: MediaKind, file: i32) -> bool {
    let kind = if kind == MediaKind::Circle { Kind::Round } else { Kind::Gif };
    let size = size(account, file);
    !vanishes(account, file) && with(account, |own| options::within(options::limit_in(chat, kind, &own.limits), size))
}

/// Whether a click has begun a GIF that would stand
pub fn begun(account: EntityId, key: (i64, i64)) -> bool {
    with(account, |own| own.begun.contains(&key))
}

/// A click on such a GIF: it begins, or stops again (Gif::playAnimation).
pub fn begin(account: EntityId, key: (i64, i64)) {
    with(account, |own| {
        if !own.begun.remove(&key) {
            own.begun.insert(key);
        }
    });
}

/// The picture of a film at this moment, once it plays by itself. `drawn` is
/// its size in screen pixels.
pub fn frame(message: i64, media: &Media, context: &RowContext, drawn: (f32, f32)) -> Option<Arc<RenderImage>> {
    let clip = media.clip.filter(|_| media.kind == MediaKind::Video)?;
    if vanishes(context.view.entity_id(), clip.file) {
        return None;
    }
    with(context.view.entity_id(), |own| {
        let new = || Film { clip, size: drawn, player: None, refused: false, held: false, seen: Instant::now() };
        let film = own.films.entry((context.chat, message)).or_insert_with(new);
        if film.clip != clip {
            *film = new();
        }
        (film.size, film.seen) = (drawn, Instant::now());
        film.player.as_ref()?.shown.clone()
    })
}

/// How far a film is that plays by itself
pub fn state(account: EntityId, chat: i64, message: i64) -> Option<State> {
    with(account, |own| {
        let player = own.films.get(&(chat, message))?.player.as_ref()?;
        player.shown.is_some().then(|| player.state.clone())
    })
}

/// Whether the parts of this file are asked for only to be played.
pub fn streams(account: EntityId, chat: i64, message: i64) -> bool {
    with(account, |own| {
        own.films.get(&(chat, message)).and_then(|film| film.player.as_ref()).is_some_and(|player| player.link.is_some())
    })
}

/// The settings of all accounts have changed: what may play now is asked
/// about again. Returns the pictures that were shown.
pub fn ask_again() -> Vec<Arc<RenderImage>> {
    OWN.with_borrow_mut(|all| {
        all.values_mut().for_each(|own| own.begun.clear());
        let films = all.values_mut().flat_map(|own| std::mem::take(&mut own.films).into_values());
        films.filter_map(|film| film.player?.shown.clone()).collect()
    })
}

/// Follows the films from now on, if there is one that nobody follows yet.
/// It is called while the chat is being drawn, and so waits for its end.
pub fn wake(view: &WeakEntity<Rustgram>, cx: &mut App) {
    let account = view.entity_id();
    let new = |film: &Film| film.player.is_none() && !film.refused;
    let begins = with(account, |own| !own.followed && own.films.values().any(new));
    if !begins {
        return;
    }
    with(account, |own| own.followed = true);
    let view = view.clone();
    cx.spawn(async move |cx| {
        let mut goes_on = Ok(true);
        while goes_on.is_ok_and(|goes_on| goes_on) {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            goes_on = view.update(cx, |this, cx| this.autoplay_follow(cx)).map_err(drop);
        }
        with(account, |own| own.followed = false);
        // The account has been taken away, and its films with it.
        if goes_on.is_err() {
            OWN.with_borrow_mut(|all| drop(all.remove(&account)));
        }
    })
    .detach();
}

/// Whether a film may go: another chat is open or none at all, or it has not
/// been drawn for a while. What stands is not drawn again, so it may stay.
fn leaves(open: bool, held: bool, unseen: Duration) -> bool {
    !open || !held && unseen > UNSEEN
}

impl Rustgram {
    /// The window is about to be drawn: what plays by itself in it, and
    /// whether somebody looks (isGifPausedAtLeastFor).
    pub fn autoplay_look(&self, cx: &Context<Self>) {
        let limits = options::limits(&self.layout);
        with(cx.entity_id(), |own| own.limits = limits);
        power::hold(self.autoplay_held());
    }

    /// Whether nobody looks at the chat: the window is not in front, or
    /// something lies over it.
    fn autoplay_held(&self) -> bool {
        let layer = self.settings.is_some() || self.dialog.is_some() || self.drawer || !self.photos.is_empty();
        let covered = layer || self.viewer_covers() || self.story.is_some();
        // A hidden check never is in front.
        covered || !(self.active || crate::app::hidden::on())
    }

    /// Whether the films of a chat play by themselves.
    fn autoplays(&self, chat: i64, file: i32, cx: &Context<Self>) -> bool {
        let Some(found) = self.chat(chat) else { return false };
        let size = size(cx.entity_id(), file);
        // The made-up films are small.
        (size > 0 || self.client().is_none())
            && (self.files.contains_key(&file) || self.streams_in(chat))
            && self.comes_alone((chat, found.kind), Kind::Film, size)
    }

    /// Starts the films that have come into view, takes over their new
    /// pictures and lets those go that are seen no longer. False when there
    /// is nothing left to follow.
    fn autoplay_follow(&mut self, cx: &mut Context<Self>) -> bool {
        let (account, held) = (cx.entity_id(), self.autoplay_held());
        let (mut old, mut changed) = (Vec::new(), false);
        let mut films = with(account, |own| std::mem::take(&mut own.films));
        films.retain(|(chat, message), film| {
            if film.held && !held {
                film.seen = Instant::now();
            }
            // One's own player shows it now, with sound.
            let playing = self.playing.borrow();
            let heard = playing.as_ref().is_some_and(|p| p.plays(*chat, *message) && p.shown.is_some());
            // Behind the passcode and in another account no chat is open.
            let open = self.shown && self.selected == Some(*chat);
            let unseen = film.seen.elapsed();
            let gone = heard || leaves(open, held, unseen);
            if gone {
                old.extend(film.player.take().and_then(|player| player.shown.clone()));
            }
            // Something that has no new picture is drawn again to see whether it is still there.
            changed |= !gone && !held && film.player.is_some() && unseen > UNSEEN / 2;
            !gone
        });
        for ((chat, message), film) in films.iter_mut() {
            if film.player.is_none() && !film.refused && !held {
                let Clip { file, seconds } = film.clip;
                film.refused = !self.autoplays(*chat, file, cx);
                if !film.refused {
                    let track = Track { chat: *chat, message: *message, film: true, seconds, file, ..Track::default() };
                    let source = match self.files.get(&file) {
                        Some(path) => Source::File(path.clone()),
                        None => Source::Remote(self.remote(file, seconds)),
                    };
                    film.player = Some(Player::silent(track, source));
                }
            }
            let Some(player) = &mut film.player else { continue };
            player.resize(film.size);
            if std::mem::replace(&mut film.held, held) != held {
                player.toggle();
            }
            let second = player.state.position as i64;
            let fresh = player.poll();
            changed |= fresh.is_some() || player.shown.is_some() && second != player.state.position as i64;
            old.extend(fresh);
            if player.state.failed {
                film.player = None;
                film.refused = true;
            }
        }
        let goes_on = films.values().any(|film| film.player.is_some());
        with(account, |own| own.films = films);
        for frame in old {
            cx.drop_image(frame, None);
        }
        if changed {
            cx.notify();
        }
        goes_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_goes_when_nobody_sees_it() {
        let (now, later) = (Duration::ZERO, UNSEEN * 2);
        assert!(!leaves(true, false, now) && leaves(true, false, later));
        // Under a layer nothing is drawn anew, but another chat ends it at once.
        assert!(!leaves(true, true, later) && leaves(false, true, now));
    }

    #[test]
    fn accounts_do_not_share_their_files() {
        let [one, other] = [11, 12].map(EntityId::from);
        sized(one, 5, 60 << 20, false);
        sized(other, 5, 1 << 20, false);
        for account in [one, other] {
            with(account, |own| own.limits = options::USUAL);
        }
        let gif = |account| alone(account, (1, ChatKind::Group), MediaKind::Gif, 5);
        assert!(!gif(one) && gif(other));
        begin(one, (1, 1));
        assert!(begun(one, (1, 1)) && !begun(other, (1, 1)));
        begin(one, (1, 1));
        assert!(!begun(one, (1, 1)));
    }
}
