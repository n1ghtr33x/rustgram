//! Music that people show in their profiles.

use crate::kit::lang::{say, t};
use crate::{
    telegram::model::{Card, CardKind, Message},
    people::profile::Section,
    telegram::td,
    ui::Rustgram,
};
use gpui::Context;
use tdlib_rs::{enums::Audios, functions, types};

const PAGE: i32 = 100;

/// Such songs belong to no message, so they get numbers that no message has.
fn number(at: usize) -> i64 {
    -(1 << 41) - at as i64
}

pub fn is_shown(message: i64) -> bool {
    message <= number(0)
}

fn row(at: usize, card: Card) -> Message {
    Message { id: number(at), card: Some(card), ..Message::default() }
}

impl Rustgram {
    pub fn demo_tunes(&self) -> Vec<Message> {
        let song = |name: &str, cover| {
            let kind = CardKind::Song { name: name.into(), seconds: 7, cover };
            Card { file: 8, size: 9000, kind }
        };
        let songs = [song("Северный ветер – Дорога домой", Some(1)), song("Северный ветер – Весна", None)];
        songs.into_iter().enumerate().map(|(at, card)| row(at, card)).collect()
    }

    /// Loads the songs if they are what is open; says whether they are.
    pub fn load_songs(&mut self, cx: &mut Context<Self>) -> bool {
        let client = self.client();
        let Some(profile) = self.profile.as_mut().filter(|p| p.section == Some(Section::Tunes)) else {
            return false;
        };
        let Some(client) = client else { return true };
        profile.loading = true;
        let (since, user) = (profile.since, profile.user);
        let from = profile.next as i32;
        cx.spawn(async move |this, cx| {
            let found = functions::get_user_profile_audios(user, from, PAGE, client).await;
            Self::update_profile(&this, since, cx, |this, profile, cx| {
                if profile.section != Some(Section::Tunes) {
                    return;
                }
                profile.loading = false;
                let Audios::Audios(types::Audios { total_count, audios }) = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        return;
                    }
                };
                let next = from + audios.len() as i32;
                profile.next = if audios.is_empty() || next >= total_count { 0 } else { next as i64 };
                for (at, audio) in audios.iter().enumerate() {
                    let (card, cover) = td::song(audio);
                    if let Some(cover) = cover {
                        this.want_files(&[cover.id], cx);
                    }
                    profile.shared.push(row(from as usize + at, card));
                }
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// Puts a song into the user's profile or takes it out.
    pub fn show_tune(&mut self, file: i32, show: bool, cx: &mut Context<Self>) {
        let text = if show { t("own_the_music_is_added") } else { t("own_the_music_is_removed") };
        let Some(client) = self.client() else {
            if !show {
                self.tune_gone(file);
            }
            return self.notify_user(text.into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let done = match show {
                true => functions::add_profile_audio(file, client).await,
                false => functions::remove_profile_audio(file, client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    if !show {
                        this.tune_gone(file);
                    }
                    this.notify_user(text.into(), cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    fn tune_gone(&mut self, file: i32) {
        let me = self.me;
        let Some(profile) = self.profile.as_mut().filter(|profile| profile.user == me) else { return };
        if profile.section == Some(Section::Tunes) {
            profile.shared.retain(|m| m.card.as_ref().is_none_or(|card| card.file != file));
        }
        for (section, count) in &mut profile.counts {
            if *section == Section::Tunes {
                *count -= 1;
            }
        }
        profile.counts.retain(|(_, count)| *count > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_songs_are_no_messages() {
        assert!(is_shown(number(0)) && is_shown(number(200)));
        assert!(!is_shown(5) && !is_shown(-1));
        // Stories have numbers of their own.
        assert!(!is_shown(-(1 << 40) - i32::MAX as i64));
    }
}
