//! The sounds of notifications: the usual one, none, or those that the user
//! has saved in Telegram.

use crate::kit::lang::{say, t};
use crate::{
    kit::{boxes::Dialog, icons::icon, theme::c, tooltip::tip},
    telegram::model::{self, ChatKind},
    settings::window::{choice, note, row},
    ui::Rustgram,
};
use gpui::{Context, Div, PathPromptOptions, Window, div, prelude::*, px};
use std::{collections::HashMap, path::PathBuf};
use tdlib_rs::{enums, functions, types};

/// What Telegram calls the sound of the application itself.
pub const USUAL: i64 = -1;

/// Whose sound is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    Kind(ChatKind),
    Chat(i64),
    /// A topic of a forum
    Topic(i64, i32),
}

#[derive(Clone, Debug, PartialEq)]
struct Tune {
    id: i64,
    title: String,
}

#[derive(Default)]
pub struct Tunes {
    /// Nothing until Telegram has answered
    saved: Option<Vec<Tune>>,
    paths: HashMap<i64, PathBuf>,
}

impl Tunes {
    fn read(&mut self, sounds: Vec<types::NotificationSound>) {
        let title = |sound: &types::NotificationSound| match sound.title.trim() {
            "" => say("own_sound", &[("value", &model::duration(sound.duration))]),
            title => title.to_string(),
        };
        let tune = |sound: &types::NotificationSound| Tune { id: sound.id, title: title(sound) };
        self.saved = Some(sounds.iter().map(tune).collect());
    }

    pub fn name(&self, id: i64) -> String {
        match id {
            USUAL => t("lng_photo_editor_font_default").into(),
            0 => t("lng_ringtones_box_no_sound").into(),
            id => {
                let saved = self.saved.iter().flatten().find(|tune| tune.id == id);
                saved.map_or_else(|| t("own_own").into(), |tune| tune.title.clone())
            }
        }
    }
}

impl Rustgram {
    pub fn load_tunes(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let tune = |(id, title): (i64, &str)| Tune { id, title: title.into() };
            self.tunes.saved = Some([(7, t("own_drop")), (8, t("own_bell"))].map(tune).to_vec());
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_saved_notification_sounds(client).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(enums::NotificationSounds::NotificationSounds(found)) => {
                        this.tunes.read(found.notification_sounds)
                    }
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn ask_tune(&mut self, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        self.load_tunes(cx);
        self.ask(Dialog::Tune(whose), window, cx);
    }

    /// The sound of one chat, unless it is the one of all chats of its kind.
    pub fn chat_tune(&self, chat: i64) -> Option<i64> {
        let settings = self.td.as_ref()?.notify.get(&chat)?;
        (!settings.use_default_sound).then_some(settings.sound_id)
    }

    pub fn tune_box(&self, whose: Whose, scale: f32, cx: &mut Context<Self>) -> Div {
        let now = self.tune_of(whose);
        let mut offered: Vec<(Option<i64>, String)> = Vec::new();
        if !matches!(whose, Whose::Kind(_)) {
            offered.push((None, t("own_as_in_the_other").into()));
        }
        let saved = self.tunes.saved.iter().flatten().map(|tune| tune.id);
        let known = [USUAL, 0].into_iter().chain(saved);
        offered.extend(known.map(|id| (Some(id), self.tunes.name(id))));
        let rows: Vec<_> = offered
            .into_iter()
            .enumerate()
            .map(|(at, (id, name))| {
                let own = id.filter(|id| ![USUAL, 0].contains(id));
                choice(format!("tune-{at}"), name, id == now)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_tune(whose, id, cx)))
                    // The menu of a sound has nothing else in Telegram Desktop.
                    .when_some(own, |el, own| {
                        let name = gpui::SharedString::from(format!("tune-{at}-row"));
                        let drop = div().id("tune-drop").flex_none().size(px(24.)).rounded_full().cursor_pointer();
                        let drop = drop.flex().items_center().justify_center().invisible();
                        let drop = crate::ui::key_stop(drop, "windowBgRipple")
                            .child(icon("menu_delete", c("menuIconFg"), scale))
                            .group_hover(name.clone(), |s| s.visible())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.drop_tune(whose, own, cx);
                            }));
                        el.group(name).child(div().flex_1()).child(tip(drop, t("lng_box_delete")))
                    })
            })
            .collect();
        let hint = if self.tunes.saved.is_none() {
            t("lng_community_chat_loading")
        } else {
            t("own_a_short_mp3_will")
        };
        div()
            .mx(px(-24.))
            .child(
                crate::kit::scroll::scrolled("tunes-scroll", div().id("tunes").max_h(px(300.)).overflow_y_scroll().flex().flex_col().children(rows), |bar| bar.solid().edges()),
            )
            .child(
                row("tune-add", t("own_upload_your_own_sound"), String::new())
                    .on_click(cx.listener(|this, _, _, cx| this.pick_tune(cx))),
            )
            .child(note(hint))
    }

    fn choose_tune(&mut self, whose: Whose, id: Option<i64>, cx: &mut Context<Self>) {
        match whose {
            Whose::Kind(kind) => {
                let id = id.unwrap_or(USUAL);
                self.change_scope(kind, |scope| scope.sound_id = id, cx);
            }
            Whose::Chat(chat) => {
                let Some(td) = &mut self.td else { return };
                let Some(settings) = td.notify.get_mut(&chat) else { return };
                settings.use_default_sound = id.is_none();
                settings.sound_id = id.unwrap_or(USUAL);
                let (settings, client) = (settings.clone(), td.client);
                let request = functions::set_chat_notification_settings(chat, settings, client);
                self.attempt(t("own_could_not_change_the_sound_2"), cx, request);
            }
            Whose::Topic(chat, topic) => self.mute_topic_tune(chat, topic, id, cx),
        }
        if let Some(id) = id {
            let kind = match whose {
                Whose::Kind(kind) => Some(kind),
                Whose::Chat(chat) | Whose::Topic(chat, _) => self.chat(chat).map(|chat| chat.kind),
            };
            self.play_tune(id, self.layout.volume(kind), cx);
        }
        cx.notify();
    }

    fn tune_of(&self, whose: Whose) -> Option<i64> {
        match whose {
            Whose::Kind(kind) => self.scope_sound(kind),
            Whose::Chat(chat) => self.chat_tune(chat),
            Whose::Topic(chat, id) => self.topic_tune(chat, id),
        }
    }

    /// Takes a sound out of those that are saved.
    fn drop_tune(&mut self, whose: Whose, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return self.tune_dropped(whose, id, cx) };
        cx.spawn(async move |this, cx| {
            let done = functions::remove_saved_notification_sound(id, client).await;
            let _ = this.update(cx, |this, cx| {
                let Err(error) = done else { return this.tune_dropped(whose, id, cx) };
                eprintln!("TDLib: {} {}", error.code, error.message);
                this.notify_user(t("own_tune_drop_failed").into(), cx);
                this.load_tunes(cx);
            });
        })
        .detach();
    }

    /// The sound is gone. Whoever still has it gets the usual one.
    fn tune_dropped(&mut self, whose: Whose, id: i64, cx: &mut Context<Self>) {
        if let Some(saved) = &mut self.tunes.saved {
            saved.retain(|tune| tune.id != id);
        }
        self.tunes.paths.remove(&id);
        if self.tune_of(whose) == Some(id) {
            self.choose_tune(whose, Some(USUAL), cx);
        }
        cx.notify();
    }

    /// Plays a sound of notifications, so many percent loud; the usual one if
    /// it cannot be loaded.
    pub fn play_tune(&mut self, id: i64, volume: u32, cx: &mut Context<Self>) {
        if id == 0 || std::env::var_os("RUSTGRAM_MUTE").is_some() {
            return;
        }
        let play = move |path: Option<PathBuf>| {
            std::thread::spawn(move || crate::app::notify::play(path, volume));
        };
        let known = self.tunes.paths.get(&id).cloned();
        let client = self.client().filter(|_| id != USUAL && known.is_none());
        let Some(client) = client else {
            play(known);
            return;
        };
        cx.spawn(async move |this, cx| {
            let path = fetch(id, client).await;
            if let Some(path) = path.clone() {
                let _ = this.update(cx, |this, _| this.tunes.paths.insert(id, path));
            }
            play(path);
        })
        .detach();
    }

    fn pick_tune(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("lng_ringtones_box_upload_choose").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let Ok(Some(client)) = this.update(cx, |this, _| this.client()) else { return };
            let path = path.to_string_lossy().into_owned();
            let file = enums::InputFile::Local(types::InputFileLocal { path });
            let added = functions::add_saved_notification_sound(file, client).await;
            let _ = this.update(cx, |this, cx| match added {
                Ok(_) => this.load_tunes(cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_the_sound_will_not", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }
}

async fn fetch(id: i64, client: i32) -> Option<PathBuf> {
    let found = functions::get_saved_notification_sound(id, client).await.ok()?;
    let enums::NotificationSounds::NotificationSounds(found) = found;
    let file = found.notification_sounds.first()?.sound.id;
    let enums::File::File(file) =
        functions::download_file(file, 32, 0, 0, true, client).await.ok()?;
    file.local.is_downloading_completed.then(|| file.local.path.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_have_names() {
        let mut tunes = Tunes::default();
        assert_eq!(tunes.name(7), "Свой");
        tunes.saved = Some(vec![Tune { id: 7, title: "Капля".into() }]);
        assert_eq!([USUAL, 0, 7].map(|id| tunes.name(id)), ["Обычный", "Без звука", "Капля"]);
    }
}
