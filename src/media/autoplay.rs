//! Ordinary videos that play in the chat by themselves, without sound and
//! over and over, while they are seen (autoplayEnabled of history_view_gif.cpp).

use crate::{
    media::options::Kind,
    media::player::{Player, Source, State, Track},
    telegram::model::{Clip, Media, MediaKind},
    ui::{RowContext, Rustgram},
};
use gpui::{App, Context, RenderImage, WeakEntity};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

/// A film whose new pictures have not been drawn for so long is out of sight.
const UNSEEN: Duration = Duration::from_millis(400);

/// A film that is seen in the chat, by its chat and message
struct Film {
    clip: Clip,
    /// How large it is drawn, in screen pixels
    size: (f32, f32),
    player: Option<Player>,
    /// It is known not to play by itself.
    refused: bool,
    /// Something covers the chat, so it stands.
    held: bool,
    /// Since when a new picture waits to be drawn
    waits: Option<Instant>,
}

thread_local! {
    static FILMS: RefCell<HashMap<(i64, i64), Film>> = RefCell::default();
    /// Whether somebody follows the films
    static FOLLOWED: Cell<bool> = const { Cell::new(false) };
    /// How large the files of films are, by account and file
    static SIZES: RefCell<HashMap<(i32, i32), i64>> = RefCell::default();
    /// Films in the small places of albums, which stand (fullFeaturedGrouped)
    static SMALL: RefCell<HashSet<(i64, i64)>> = RefCell::default();
}

/// Remembers how large the file of a film is.
pub fn sized(client: i32, file: i32, size: i64) {
    SIZES.with_borrow_mut(|sizes| sizes.insert((client, file), size));
}

/// How large the file of a film in the chat is, or zero. The files of the
/// made-up chats are all alike.
pub fn size_of(file: i32, context: &RowContext) -> i64 {
    let of_it = |sizes: &HashMap<(i32, i32), i64>| {
        // ponytail: files of two accounts may have one number, and then the
        // plate may tell the size of the other one; the rows do not know their account.
        sizes.iter().find(|((_, known), _)| *known == file).map(|(_, size)| *size)
    };
    let progress = context.progress.get(&file).map(|(_, total)| *total);
    progress.or_else(|| SIZES.with_borrow(of_it)).unwrap_or(0)
}

pub fn small(chat: i64, message: i64) {
    SMALL.with_borrow_mut(|small| small.insert((chat, message)));
}

/// The picture of a film at this moment, once it plays by itself. `drawn` is
/// its size in screen pixels.
#[allow(dead_code)] // ui/pictures.rs calls it once both branches are merged.
pub fn frame(message: i64, media: &Media, context: &RowContext, drawn: (f32, f32)) -> Option<Arc<RenderImage>> {
    let clip = media.clip.filter(|_| media.kind == MediaKind::Video)?;
    let key = (context.chat, message);
    if SMALL.with_borrow(|small| small.contains(&key)) {
        return None;
    }
    FILMS.with_borrow_mut(|films| {
        let new = || Film { clip, size: drawn, player: None, refused: false, held: false, waits: None };
        let film = films.entry(key).or_insert_with(new);
        if film.clip != clip {
            *film = new();
        }
        (film.size, film.waits) = (drawn, None);
        film.player.as_ref()?.shown.clone()
    })
}

/// How far a film is that plays by itself
pub fn state(chat: i64, message: i64) -> Option<State> {
    FILMS.with_borrow(|films| {
        let player = films.get(&(chat, message))?.player.as_ref()?;
        player.shown.is_some().then(|| player.state.clone())
    })
}

/// Whether the parts of this file are asked for only to be played.
pub fn streams(chat: i64, message: i64) -> bool {
    FILMS.with_borrow(|films| {
        films.get(&(chat, message)).and_then(|film| film.player.as_ref()).is_some_and(|player| player.link.is_some())
    })
}

/// The settings have changed: what may play now is asked about again. Returns
/// the pictures that were shown.
pub fn ask_again() -> Vec<Arc<RenderImage>> {
    FILMS.take().into_values().filter_map(|film| film.player?.shown.clone()).collect()
}

/// Follows the films from now on, if there is one that nobody follows yet.
/// It is called while the chat is being drawn, and so waits for its end.
pub fn wake(view: &WeakEntity<Rustgram>, cx: &mut App) {
    let new = |film: &Film| film.player.is_none() && !film.refused;
    if FOLLOWED.get() || !FILMS.with_borrow(|films| films.values().any(new)) {
        return;
    }
    FOLLOWED.set(true);
    let view = view.clone();
    cx.spawn(async move |cx| {
        while view.update(cx, |this, cx| this.autoplay_follow(cx)).unwrap_or(false) {
            cx.background_executor().timer(Duration::from_millis(16)).await;
        }
        FOLLOWED.set(false);
    })
    .detach();
}

impl Rustgram {
    /// Whether the films of a chat play by themselves.
    fn autoplays(&self, chat: i64, file: i32) -> bool {
        let Some(found) = self.chat(chat) else { return false };
        let known = self.client().map(|client| SIZES.with_borrow(|sizes| sizes.get(&(client, file)).copied()));
        // The made-up films are small.
        let size = known.map_or(Some(0), |size| size.filter(|size| *size > 0));
        (self.files.contains_key(&file) || self.streams_in(chat))
            && size.is_some_and(|size| self.comes_alone(found.kind, Kind::Film, size))
    }

    /// Starts the films that have come into view, takes over their new
    /// pictures and lets those go that are seen no longer. False when there
    /// is nothing left to follow.
    fn autoplay_follow(&mut self, cx: &mut Context<Self>) -> bool {
        let covered = self.viewer.is_some() || self.story.is_some();
        let (mut old, mut changed) = (Vec::new(), false);
        FILMS.with_borrow_mut(|films| {
            films.retain(|(chat, message), film| {
                // One's own player shows it now, with sound.
                let playing = self.playing.borrow();
                let heard = playing.as_ref().is_some_and(|p| p.plays(*chat, *message) && p.shown.is_some());
                let gone = heard || film.waits.is_some_and(|since| since.elapsed() > UNSEEN);
                if gone {
                    old.extend(film.player.take().and_then(|player| player.shown.clone()));
                }
                !gone
            });
            for ((chat, message), film) in films.iter_mut() {
                if film.player.is_none() && !film.refused && !covered {
                    let Clip { file, seconds } = film.clip;
                    film.refused = !self.autoplays(*chat, file);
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
                if std::mem::replace(&mut film.held, covered) != covered {
                    player.toggle();
                }
                let second = player.state.position as i64;
                let fresh = player.poll();
                if fresh.is_some() || player.shown.is_some() && second != player.state.position as i64 {
                    changed = true;
                    film.waits.get_or_insert_with(Instant::now);
                }
                old.extend(fresh);
                if player.state.failed {
                    film.player = None;
                    film.refused = true;
                }
            }
        });
        for frame in old {
            cx.drop_image(frame, None);
        }
        if changed {
            cx.notify();
        }
        FILMS.with_borrow(|films| films.values().any(|film| film.player.is_some()))
    }
}
