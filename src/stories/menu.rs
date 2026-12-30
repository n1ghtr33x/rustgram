//! The menus of the stories: of the one that is watched, of an author in the
//! strip above the chats and of somebody who has seen a story; and passing a
//! story on. fillContextMenuActions and dialogs_stories_content.cpp

use crate::{
    kit::{anim, boxes::Dialog, icons::icon, lang::t, theme::c},
    messages::forward::Parcel,
    people::profile::Section,
    stories::{post::{Made, Task}, story::{Watching, message}},
    telegram::model::{ChatKind, Message},
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, ClickEvent, Context, Div, Pixels, Point, SharedString, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{enums::StoryList, functions};

/// Whose menu is open
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// Of a story in the profile, by its number
    Kept(i32),
    /// Of the story that is watched
    Watched,
    /// Of an author in the strip, by the chat
    Author(i64),
    /// Of somebody who has seen a story
    Viewer(i64),
    /// In whose name a new story is published, and the albums it goes to
    Place,
    Albums,
}

/// The address of a story of somebody with a public name
fn address(name: &str, id: i32) -> Option<String> {
    (!name.is_empty()).then(|| format!("https://t.me/{name}/s/{id}"))
}

impl Rustgram {
    /// The public name of the author of a story
    fn story_name(&self, chat: i64) -> String {
        let person = self.people.get(&chat).map(|person| person.username.clone());
        person.filter(|name| !name.is_empty()).unwrap_or_else(|| self.public_link(chat))
    }

    pub fn story_menu_open(&mut self, which: Which, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.albums.menu = Some((which, at));
        cx.notify();
    }

    /// "Forward" of a story: the same box as for messages, with the story in
    /// the place of one.
    pub fn story_pass(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        let (chat, id) = watching.now();
        let media = watching.story().and_then(|story| story.media.clone());
        let message = Message { story: Some((chat, id)), sender_id: chat, sender: self.chat_name(chat), media, ..Message::default() };
        let parcel = Parcel { from: chat, messages: vec![message], nameless: false, may_hide: false, at: None };
        self.ask_forward(parcel, window, cx);
    }

    /// Publishes the story of somebody else as one's own, with its author on it.
    fn story_repost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        let from = watching.now();
        let Some(media) = watching.story().and_then(|story| story.media.clone()) else { return };
        self.close_story(window, cx);
        self.story_new_box(Made::Repost { from, media }, String::new().into(), window, cx);
    }

    fn story_copy_link(&mut self, cx: &mut Context<Self>) {
        let Some((chat, id)) = self.story.as_ref().map(Watching::now) else { return };
        let Some(address) = address(&self.story_name(chat), id) else { return };
        crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(address));
        self.notify_user(t("lng_username_copied").into(), cx);
    }

    /// Puts the picture or the film of the story into the folder for downloads.
    fn story_save(&mut self, cx: &mut Context<Self>) {
        let media = self.story.as_ref().and_then(|watching| watching.story()?.media.clone());
        let Some(media) = media else { return };
        let file = media.clip.map_or(media.file, |clip| clip.file);
        let (Some(path), Some(folder)) = (self.files.get(&file).cloned(), crate::media::save::downloads()) else {
            return self.notify_user(t("own_file_loading").into(), cx);
        };
        let copy = cx.background_executor().spawn(async move { crate::media::save::copy_free(&path, &folder) });
        cx.spawn(async move |this, cx| {
            let done = copy.await;
            let _ = this.update(cx, |this, cx| {
                let said = match done {
                    Ok(_) => t(if media.clip.is_some() { "lng_mediaview_video_saved_to" } else { "lng_mediaview_saved_to" })
                        .replace("{downloads}", t("lng_mediaview_downloads")),
                    Err(error) => {
                        eprintln!("stories: {error}");
                        t("own_file_save_failed").into()
                    }
                };
                this.notify_user(said, cx);
            });
        })
        .detach();
    }

    /// Hides the stories of somebody in the archive, or brings them back.
    pub fn story_hide(&mut self, chat: i64, hide: bool, cx: &mut Context<Self>) {
        self.albums.menu = None;
        let name = self.chat_name(chat);
        let key = if hide { "lng_stories_hidden_to_contacts" } else { "lng_stories_shown_in_chats" };
        let said = t(key).replace("{user}", &name).replace("**", "");
        let Some(client) = self.client() else {
            self.story_moved(chat, hide);
            return self.notify_user(said, cx);
        };
        let list = if hide { StoryList::Archive } else { StoryList::Main };
        cx.spawn(async move |this, cx| {
            let done = functions::set_chat_active_stories_list(chat, list, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.story_moved(chat, hide);
                    this.notify_user(said, cx)
                }
                Err(error) => this.notify_user(error.message, cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn story_menu_items(&self, which: Which, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        type Act = fn(&mut Rustgram, i64, &mut Window, &mut Context<Rustgram>);
        let mut items: Vec<Stateful<Div>> = Vec::new();
        let mut add = |name: &'static str, words: SharedString, about: i64, act: Act| {
            let item = menu_item(("story-act", items.len()), name, words, scale);
            items.push(item.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.albums.menu = None;
                act(this, about, window, cx);
                cx.notify();
            })));
        };
        let act = |add: &mut dyn FnMut(&'static str, SharedString, i64, Act), chat: i64| {
            let kind = self.chat(chat).map_or(ChatKind::Private, |chat| chat.kind);
            let (open, about) = match kind {
                ChatKind::Group => ("lng_context_open_group", "lng_context_view_group"),
                ChatKind::Channel => ("lng_context_open_channel", "lng_context_view_channel"),
                _ => ("lng_profile_send_message", "lng_context_view_profile"),
            };
            let channel = kind == ChatKind::Channel;
            add(if channel { "menu_channel" } else { "menu_chat_bubble" }, t(open).into(), chat, |this, chat, window, cx| {
                this.close_story(window, cx);
                this.open_peer(chat, window, cx)
            });
            add(if channel { "menu_info" } else { "menu_profile" }, t(about).into(), chat, |this, chat, window, cx| {
                this.close_story(window, cx);
                this.open_profile(chat, cx)
            });
        };
        // What goes up to Telegram, and what has not got there
        let ways = |add: &mut dyn FnMut(&'static str, SharedString, i64, Act)| {
            let Which::Author(chat) = which else { return };
            if let Some(id) = self.tales.going(chat) {
                add("menu_cancel", t("lng_story_sure_stop_title").into(), id as i64, |this, id, window, cx| {
                    this.story_ask_stop(id, window, cx)
                });
            }
            for id in self.tales.broken(chat) {
                add("menu_restore", t("lng_story_upload_retry").into(), id as i64, |this, id, _, cx| this.story_upload_again(id as u64, cx));
                add("menu_delete", t("lng_story_upload_cancel").into(), id as i64, |this, id, _, cx| this.story_upload_stop(id as u64, cx));
            }
        };
        match which {
            Which::Kept(_) => {}
            Which::Place => {
                for chat in &self.tales.places {
                    let name = if *chat == self.me { t("lng_story_post_as_personal").into() } else { self.chat_name(*chat) };
                    add("menu_profile", name.into(), *chat, |this, chat, _, cx| this.story_place(chat, cx));
                }
            }
            Which::Albums => {
                let chosen = self.story_goes().map(|(albums, _)| albums.to_vec()).unwrap_or_default();
                for (id, name) in self.albums.names() {
                    let picture = if chosen.contains(&id) { "menu_remove" } else { "menu_add_to_folder" };
                    add(picture, name.into(), id as i64, |this, id, _, cx| this.story_album(id as i32, cx));
                }
            }
            Which::Viewer(who) => act(&mut add, who),
            Which::Author(chat) if chat == self.me => {
                ways(&mut add);
                if self.tales.waiting().next().is_some() {
                    add("menu_edit", t("lng_story_drafts_button").into(), 0, |this, _, window, cx| {
                        this.story_ask_plain(Task::Drafts, window, cx)
                    });
                }
                add("menu_stories_archive_section", t("lng_stories_archive_button").into(), chat, |this, me, _, cx| {
                    this.open_profile(me, cx);
                    this.open_section(Section::OldStories, cx)
                });
                add("menu_stories_saved_section", t("lng_stories_my_title").into(), chat, |this, me, _, cx| {
                    this.open_profile(me, cx);
                    this.open_section(Section::Stories, cx)
                });
            }
            Which::Author(chat) => {
                ways(&mut add);
                act(&mut add, chat);
                if self.story_state(chat) == Some(true) {
                    add("menu_stealth", t("lng_stealth_mode_menu_item").into(), chat, |this, _, window, cx| this.story_hide_view(window, cx));
                }
                if self.stories_of(chat).is_none() {
                    // Its first story is still on its way.
                } else if self.story_hidden(chat) {
                    add("menu_unarchive", t("lng_stories_unarchive").into(), chat, |this, chat, _, cx| this.story_hide(chat, false, cx));
                } else {
                    add("menu_archive", t("lng_stories_archive").into(), chat, |this, chat, _, cx| this.story_hide(chat, true, cx));
                }
            }
            Which::Watched => {
                let (Some(watching), Some(about)) = (&self.story, self.story_about()) else { return items };
                let (chat, id) = watching.now();
                let story = watching.story();
                if let Some(kept) = story.and_then(|story| story.kept) {
                    let (name, words) = match kept {
                        true => ("menu_stories_archive", "lng_mediaview_archive_story"),
                        false => ("menu_stories_save", "lng_mediaview_save_to_profile"),
                    };
                    add(name, t(words).into(), 0, |this, _, _, cx| {
                        let Some(watching) = &this.story else { return };
                        let kept = watching.story().and_then(|story| story.kept);
                        this.keep_story(watching.now(), kept == Some(false), cx)
                    });
                }
                if about.may.pass {
                    add("menu_forward", t("lng_mediaview_forward").into(), 0, |this, _, window, cx| this.story_pass(window, cx));
                    if chat != self.me {
                        add("menu_stories_save", t("lng_story_repost").into(), 0, |this, _, window, cx| this.story_repost(window, cx));
                    }
                }
                if about.may.stats {
                    add("menu_stats", t("lng_stats_title").into(), chat, |this, chat, window, cx| {
                        let Some((_, id)) = this.story.as_ref().map(Watching::now) else { return };
                        this.close_story(window, cx);
                        this.ask_stats(chat, Some(message(id)), window, cx)
                    });
                }
                if chat != self.me {
                    add("menu_stealth", t("lng_stealth_mode_menu_item").into(), 0, |this, _, window, cx| this.story_hide_view(window, cx));
                }
                if address(&self.story_name(chat), id).is_some() {
                    add("menu_link", t("lng_context_copy_link").into(), 0, |this, _, _, cx| this.story_copy_link(cx));
                }
                if story.is_some_and(|story| story.edit.is_some()) {
                    add("menu_edit", t("lng_story_edit").into(), 0, |this, _, window, cx| this.ask_caption(window, cx));
                }
                if story.is_some_and(|story| story.audience.is_some()) {
                    add("menu_lock", t("lng_story_edit_privacy").into(), 0, |this, _, window, cx| {
                        let Some(watching) = &this.story else { return };
                        let story = watching.now();
                        if let Some(now) = watching.story().and_then(|story| story.audience.clone()) {
                            this.story_ask_privacy(story, &now, window, cx);
                        }
                    });
                }
                if about.may.delete || chat == self.me {
                    add("menu_delete", t("lng_mediaview_delete").into(), 0, |this, _, window, cx| {
                        let Some(story) = this.story.as_ref().map(Watching::now) else { return };
                        this.ask(Dialog::DeleteStory(story), window, cx)
                    });
                }
                if about.may.pass || chat == self.me {
                    add("menu_download", t("lng_mediaview_save_as").into(), 0, |this, _, _, cx| this.story_save(cx));
                }
                if chat != self.me {
                    add("menu_report", t("lng_profile_report").into(), chat, |this, chat, window, cx| {
                        let Some((_, id)) = this.story.as_ref().map(Watching::now) else { return };
                        this.report(chat, vec![], id, String::new(), String::new(), window, cx)
                    });
                }
            }
        }
        items
    }

    pub fn render_story_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (which, at) = self.albums.menu?;
        let items = match which {
            Which::Kept(story) => self.album_items(story, scale, cx),
            _ => self.story_menu_items(which, scale, cx),
        };
        if items.is_empty() {
            return None;
        }
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.albums.menu = None;
                cx.notify();
            }),
        ))
    }

    /// The buttons at the bottom right of the window: the menu, passing on and
    /// saving, as in the viewer of photos
    pub fn story_corner(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(about) = self.story_about() else { return Vec::new() };
        let view = window.viewport_size();
        let own = self.story.as_ref().is_some_and(|watching| watching.now().0 == self.me);
        let button = |id: &'static str, name: &'static str, place: f32| {
            div()
                .id(id)
                .absolute()
                .left(px(view.width.as_f32() - 46. * place))
                .top(px(view.height.as_f32() - 54.))
                .w(px(46.))
                .h(px(54.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .occlude()
                .opacity(0.6)
                .hover(|s| s.opacity(1.))
                .child(icon(name, c("mediaviewControlFg"), scale))
        };
        let mut buttons = vec![
            button("story-more", "title_menu_dots", 1.)
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.story_menu_open(Which::Watched, event.position(), cx)
                }))
                .into_any_element(),
        ];
        let mut place = 2.;
        if about.may.pass {
            let share = button("story-share", "mediaview_viewer_share", place);
            buttons.push(crate::kit::tooltip::tip(share, t("lng_mediaview_forward")).on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.story_pass(window, cx)
            })).into_any_element());
            place += 1.;
        }
        if about.may.pass || own {
            let save = button("story-save", "mediaview_download", place);
            buttons.push(crate::kit::tooltip::tip(save, t("lng_mediaview_save_as")).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.story_save(cx)
            })).into_any_element());
        }
        buttons.extend(anim::shield().map(IntoElement::into_any_element));
        buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_stories_have_an_address() {
        assert_eq!(address("durov", 7).as_deref(), Some("https://t.me/durov/s/7"));
        assert_eq!(address("", 7), None);
    }
}
