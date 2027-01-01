//! The sizes in which Telegram keeps a film, and which of them the viewer
//! plays: playbackControlsQualities and applyVideoQuality of
//! media_view_overlay_widget.cpp.

use crate::{kit::lang::{t, tf}, telegram::model::MediaKind, ui::Rustgram};
use gpui::Context;
use std::cell::Cell;
use tdlib_rs::types;

/// The film as its sender has sent it
const ORIGINAL: i32 = -1;

thread_local! {
    /// The size that the user has chosen, for every account as in Telegram
    /// Desktop (videoQuality): zero lets the program choose
    static CHOSEN: Cell<i32> = const { Cell::new(0) };
}

/// One of the sizes of a film
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Quality {
    /// Its shorter side, which it is called by
    pub side: i32,
    pub file: i32,
    size: i64,
}

/// The line of `layout.txt` about it
pub(super) fn line() -> String {
    match CHOSEN.get() {
        0 => String::new(),
        side => format!("film_quality = {side}\n"),
    }
}

pub(super) fn read(value: &str) {
    if let Some(side) = value.parse().ok().filter(|side| (ORIGINAL..=4320).contains(side)) {
        CHOSEN.set(side);
    }
}

/// What Telegram has of a film, the largest first and each size once: the
/// smaller file of two (VideoData::setQualities). Windows plays only one of
/// the ways to pack them everywhere.
pub(super) fn of(found: Vec<types::AlternativeVideo>) -> Vec<Quality> {
    let known = |film: &types::AlternativeVideo| film.codec.is_empty() || film.codec.starts_with("h264");
    let quality = |film: types::AlternativeVideo| Quality {
        side: film.width.min(film.height),
        file: film.video.id,
        size: film.video.size.max(film.video.expected_size),
    };
    let mut all: Vec<Quality> =
        found.into_iter().filter(known).map(quality).filter(|quality| quality.side > 0).collect();
    all.sort_by_key(|quality| (-quality.side, quality.size));
    all.dedup_by_key(|quality| quality.side);
    all
}

/// The same without an account: every size is the same file.
pub(super) fn made_up(file: i32) -> Vec<Quality> {
    [720, 480, 360].map(|side| Quality { side, file, size: 0 }).to_vec()
}

/// The file to play of a film, which is itself `whole` (chooseQuality): the
/// size that is closest to the chosen one, or the film as it was sent.
fn closest(all: &[Quality], whole: i32, chosen: i32) -> i32 {
    let near = all.iter().filter(|_| chosen > 0).min_by_key(|quality| ((quality.side - chosen).abs(), quality.size));
    near.map_or(whole, |quality| quality.file)
}

/// One of the entries of the menu: what it is called, what stands at its
/// right side, whether it is the chosen one, and what it chooses.
pub(super) struct Entry {
    pub name: String,
    pub beside: String,
    pub chosen: bool,
    pub side: i32,
}

/// The entries: the program chooses, the film as it was sent if all of it is
/// `here`, and the other sizes. `whole` is the shorter side of the film, and
/// `sent` tells that it plays as it was sent, whatever was chosen before.
pub(super) fn entries(all: &[Quality], whole: i32, here: bool, sent: bool) -> Vec<Entry> {
    if all.is_empty() {
        return Vec::new();
    }
    let now = if sent && CHOSEN.get() > 0 { ORIGINAL } else { CHOSEN.get() };
    // A size that this film has not is played as the closest one.
    let near = all.iter().min_by_key(|quality| ((quality.side - now).abs(), quality.size)).map_or(0, |quality| quality.side);
    let entry = |name: String, beside: String, chosen: bool, side: i32| Entry { name, beside, chosen, side };
    let first = entry(
        t("lng_mediaview_quality_auto").into(),
        if now == 0 { format!("{whole}p") } else { String::new() },
        now == 0,
        0,
    );
    let name = tf("lng_mediaview_quality_original", &[("quality", &whole.to_string())]);
    let original = here.then(|| entry(name, String::new(), now == ORIGINAL, ORIGINAL));
    let sizes = all.iter().map(|q| entry(format!("{}p", q.side), String::new(), now > 0 && near == q.side, q.side));
    std::iter::once(first).chain(original).chain(sizes).collect()
}

impl Rustgram {
    /// Plays films in this size from now on, the shown one from where it is
    /// (applyVideoQuality).
    pub(super) fn viewer_quality(&mut self, side: i32, cx: &mut Context<Self>) {
        CHOSEN.set(side);
        self.media_settings_save(cx);
        self.viewer_replay(cx);
        cx.notify();
    }

    /// The sizes of the shown film are known: it goes on in the chosen one,
    /// unless all of it is here already (initialPlaybackVideoQuality).
    pub(super) fn viewer_better(&mut self, cx: &mut Context<Self>) {
        let clip = self.viewer.as_ref().and_then(|viewer| viewer.shot().media.clip);
        if clip.is_some_and(|clip| !self.files.contains_key(&clip.file)) {
            self.viewer_replay(cx);
        }
    }

    fn viewer_replay(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.as_ref().filter(|viewer| viewer.shot().media.kind == MediaKind::Video) else { return };
        let (chat, message) = (viewer.shot().chat, viewer.shot().message);
        let Some(clip) = viewer.shot().media.clip.filter(|_| !viewer.more.qualities.is_empty()) else { return };
        let file = closest(&viewer.more.qualities, clip.file, CHOSEN.get());
        let (at, paused, frame) = {
            let mut playing = self.playing.borrow_mut();
            let other = |player: &&mut crate::media::player::Player| player.plays(chat, message) && player.track.file != file;
            let Some(player) = playing.as_mut().filter(other) else { return };
            // The last picture stays until the first one of the other file.
            (player.state.position, player.state.paused, player.shown.take())
        };
        self.start_at = Some((message, at));
        self.start_playing(chat, message, file, cx);
        if let Some(player) = self.playing.borrow_mut().as_mut().filter(|player| player.plays(chat, message)) {
            player.shown = frame;
            if paused {
                player.toggle();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_played_in_the_size_that_is_closest() {
        let quality = |side: i32, file: i32, size: i64| Quality { side, file, size };
        let all = [quality(1080, 1, 900), quality(720, 2, 500), quality(360, 3, 100)];
        assert_eq!(closest(&all, 9, 0), 9);
        assert_eq!(closest(&all, 9, ORIGINAL), 9);
        assert_eq!(closest(&all, 9, 720), 2);
        assert_eq!(closest(&all, 9, 480), 3);
        assert_eq!(closest(&all, 9, 2160), 1);
        // As far from both: the smaller file
        assert_eq!(closest(&all, 9, 540), 3);
        assert_eq!(closest(&[], 9, 720), 9);
    }

    #[test]
    fn the_menu_has_the_film_as_it_was_sent_only_when_it_is_here() {
        let all = made_up(9);
        let names = |here| entries(&all, 1080, here, false).into_iter().map(|entry| entry.name).collect::<Vec<_>>();
        assert_eq!(names(false).len(), 4);
        assert_eq!(names(true).len(), 5);
        assert_eq!(names(true)[2..], ["720p", "480p", "360p"]);
        // The program chooses until the user does.
        let chosen = |sent| entries(&all, 1080, true, sent).iter().position(|entry| entry.chosen);
        assert_eq!(chosen(true), Some(0));
        // A film that is here goes on as it was sent, and the menu says so.
        CHOSEN.set(480);
        assert_eq!([false, true].map(chosen), [Some(3), Some(1)]);
        CHOSEN.set(0);
        assert!(entries(&[], 1080, true, false).is_empty());
    }
}
