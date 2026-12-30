//! Stories that stay in a profile, the archive of one's own, and what can be
//! thrown out of the sticker panel.

use crate::{
    kit::{icons::icon, input::TextInput, lang::{say, t, tn}},
    telegram::model::{self, Media, MediaKind, StickerItem},
    people::profile::{Profile, Section},
    stories::{post::Task, story::Stories},
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, ObjectFit, Pixels, Point, Stateful, Window, div, img, prelude::*, px,
};
use tdlib_rs::{enums, functions, types};

const PAGE: i32 = 60;

/// A story in a profile
#[derive(Clone)]
pub struct Kept {
    pub id: i32,
    pub media: Option<Media>,
}

/// Something in the sticker panel that was clicked with the right button
#[derive(Clone)]
pub enum Thing {
    Gif(Media),
    /// The sticker and the title it is under
    Sticker(StickerItem, String),
}

fn is_album(section: Section) -> bool {
    matches!(section, Section::Stories | Section::OldStories)
}

/// Where the next page begins. Pinned stories come first, out of order.
fn next_page(found: &types::Stories) -> i32 {
    let ids = found.stories.iter().map(|story| story.id);
    ids.filter(|id| !found.pinned_story_ids.contains(id)).min().unwrap_or(0)
}

/// Puts the number of something in a profile, stories before the rest.
fn put_count(counts: &mut Vec<(Section, i32)>, section: Section, count: i32) {
    counts.retain(|(old, _)| *old != section);
    if count > 0 {
        let at = (section == Section::OldStories && counts.first().is_some_and(|(s, _)| *s == Section::Stories)) as usize;
        counts.insert(at, (section, count));
    }
}

async fn page(chat: i64, old: bool, from: i32, limit: i32, client: i32) -> Result<types::Stories, types::Error> {
    let found = match old {
        true => functions::get_chat_archived_stories(chat, from, limit, client).await,
        false => functions::get_chat_posted_to_chat_page_stories(chat, from, limit, client).await,
    };
    found.map(|enums::Stories::Stories(found)| found)
}

impl Rustgram {
    /// How many stories a profile has.
    pub fn count_stories(&mut self, peer: i64, cx: &mut Context<Self>) {
        let own = peer == self.me;
        let Some(client) = self.client() else {
            if let Some(profile) = self.profile.as_mut().filter(|_| own || peer == 3) {
                put_count(&mut profile.counts, Section::Stories, 4);
                put_count(&mut profile.counts, Section::OldStories, if own { 7 } else { 0 });
            }
            return;
        };
        let Some(since) = self.profile.as_ref().map(|profile| profile.since) else { return };
        cx.spawn(async move |this, cx| {
            for section in [Section::Stories, Section::OldStories] {
                let old = section == Section::OldStories;
                if old && !own {
                    break;
                }
                // Not every chat may have them.
                let Ok(found) = page(peer, old, 0, 1, client).await else { continue };
                Self::update_profile(&this, since, cx, |_, profile, _| {
                    put_count(&mut profile.counts, section, found.total_count)
                });
            }
        })
        .detach();
    }

    /// The next page of stories. False for other sections.
    pub fn load_album(&mut self, cx: &mut Context<Self>) -> bool {
        let client = self.client();
        let Some(profile) = &mut self.profile else { return false };
        let Some(section) = profile.section.filter(|section| is_album(*section)) else { return false };
        let old = section == Section::OldStories;
        let album = if old { 0 } else { self.albums.open };
        let Some(client) = client else {
            let count = if old { 7 } else { 4 };
            let media = |id| match id % 2 {
                0 => MediaKind::Video,
                _ => MediaKind::Photo,
            };
            profile.stories = (1..=count)
                .rev()
                .filter(|id| old || self.albums.holds(*id))
                .map(|id| Kept { id, media: Some(model::demo_media(media(id))) })
                .collect();
            if !old && album == 0 {
                let pinned = &self.tales.pinned;
                profile.stories.sort_by_key(|kept| pinned.iter().position(|id| *id == kept.id).unwrap_or(usize::MAX));
            }
            return true;
        };
        profile.loading = true;
        let (peer, since, from) = (profile.peer, profile.since, profile.next as i32);
        cx.spawn(async move |this, cx| {
            let found = match album {
                0 => page(peer, old, from, PAGE, client).await,
                album => crate::stories::albums::album_page(peer, album, from, PAGE, client).await,
            };
            Self::update_profile(&this, since, cx, |this, profile, cx| {
                if profile.section != Some(section) || (!old && this.albums.open != album) {
                    return;
                }
                profile.loading = false;
                let found: types::Stories = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        return;
                    }
                };
                // Only the first page tells it.
                if !old && album == 0 && peer == this.me && from == 0 {
                    this.tales.pinned = found.pinned_story_ids.clone();
                }
                let next = next_page(&found) as i64;
                let stories: Vec<Kept> = found
                    .stories
                    .iter()
                    .filter(|story| profile.stories.iter().all(|kept| kept.id != story.id))
                    .map(|story| Kept {
                        id: story.id,
                        media: crate::telegram::requests::story_media(&story.content),
                    })
                    .collect();
                let files: Vec<i32> =
                    stories.iter().filter_map(|kept| Some(kept.media.as_ref()?.file)).collect();
                this.want_files(&files, cx);
                let fresh = !stories.is_empty();
                profile.stories.extend(stories);
                let all = profile.stories.len() as i32 >= found.total_count;
                // Albums go on after so many stories, the rest after a story.
                let next = if album == 0 { next } else { profile.stories.len() as i64 };
                profile.next = if fresh && !all { next } else { 0 };
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// A story that is gone, or is no longer shown in the profile
    pub fn drop_story(&mut self, (chat, id): (i64, i32), deleted: bool, cx: &mut Context<Self>) {
        let Some(profile) = self.profile.as_mut().filter(|profile| profile.peer == chat) else { return };
        if deleted || profile.section == Some(Section::Stories) {
            profile.stories.retain(|kept| kept.id != id);
        }
        self.count_stories(chat, cx);
        cx.notify();
    }

    /// Shows a story in the profile for good, or stops that.
    pub fn keep_story(&mut self, (chat, id): (i64, i32), keep: bool, cx: &mut Context<Self>) {
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::toggle_story_is_posted_to_chat_page(chat, id, keep, client).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(()) => {
                        if let Some(shown) = this.story.as_mut().and_then(|watching| watching.shown_mut((chat, id))) {
                            shown.kept = Some(keep);
                        }
                        if keep {
                            this.count_stories(chat, cx);
                        } else {
                            this.drop_story((chat, id), false, cx);
                        }
                        let text = if keep { t("own_the_story_is_shown") } else { t("own_the_story_is_removed") };
                        text.to_string()
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        say("own_it_did_not_work", &[("message", &error.message)])
                    }
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    /// Puts a story to the top of the profile, before those that are there, or
    /// takes it from there: togglePinnedInTop
    pub fn story_pin(&mut self, id: i32, pin: bool, cx: &mut Context<Self>) {
        self.albums.menu = None;
        let mut pinned = self.tales.pinned.clone();
        pinned.retain(|known| *known != id);
        if pin {
            // stories_pinned_to_top_count_max
            if pinned.len() >= 3 {
                self.notify_user(tn("lng_mediaview_pin_limit", 3, &[]), cx);
                return cx.notify();
            }
            pinned.insert(0, id);
        }
        let (me, client) = (self.me, self.client());
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::set_chat_pinned_stories(me, pinned.clone(), client).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| {
                let said = match done {
                    Ok(()) => {
                        this.tales.pinned = pinned;
                        // They have other places now.
                        if let Some(profile) = this.profile.as_mut().filter(|profile| profile.peer == me) {
                            (profile.next, profile.loading) = (0, false);
                            profile.stories.clear();
                        }
                        this.load_album(cx);
                        t(if pin { "lng_mediaview_pin_story_done" } else { "lng_mediaview_unpin_story_done" }).to_string()
                    }
                    Err(error) => error.message,
                };
                this.notify_user(said, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Asks for other words, or another picture, for the story that is watched.
    pub fn ask_caption(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        let story = watching.now();
        let old = watching.story().map(|story| story.caption.clone()).unwrap_or_default();
        let field = cx.new(|cx| TextInput::new(t("lng_story_caption_ph"), cx).multiline().rich());
        field.update(cx, |field, cx| field.put(&old, cx));
        self.story_ask(field, Task::Edit { story, old, ready: None, busy: false }, window, cx);
    }

    pub fn render_album(&self, profile: &Profile, width: f32, cx: &mut Context<Self>) -> Div {
        let top = profile.peer == self.me && profile.section == Some(Section::Stories) && self.albums.open == 0;
        let side = ((width - 7. - 4.) / 3.).floor();
        let peer = profile.peer;
        div().px(px(3.)).flex().flex_wrap().gap(px(2.)).children(
            profile.stories.iter().enumerate().map(|(at, kept)| {
                let layer = |image: gpui::Img| {
                    image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Cover)
                };
                let story = kept.id;
                let media = kept.media.as_ref();
                let seconds = media.and_then(|media| media.clip).map(|clip| clip.seconds);
                div()
                    .id(("album", at))
                    .relative()
                    .flex_none()
                    .w(px(side))
                    .h(px((side * 1.4).round()))
                    .overflow_hidden()
                    .bg(c("windowBgOver"))
                    .cursor_pointer()
                    .children(media.and_then(|m| m.preview.clone()).map(|p| layer(img(p))))
                    .children(
                        media.and_then(|m| self.files.get(&m.file).cloned()).map(|p| layer(img(p))),
                    )
                    .when(top && self.tales.pinned.contains(&story), |el| {
                        let pin = icon("menu_pin", c("msgDateImgFg"), 1.);
                        el.child(div().absolute().right(px(2.)).top(px(2.)).child(pin))
                    })
                    .children(seconds.map(|seconds| {
                        div()
                            .absolute()
                            .left(px(4.))
                            .bottom(px(4.))
                            .px(px(5.))
                            .rounded(px(9.))
                            .bg(c("msgDateImgBg"))
                            .text_color(c("msgDateImgFg"))
                            .text_size(px(12.))
                            .child(model::duration(seconds))
                    }))
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(
                        move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.open_story_menu(story, event.position, cx)
                        },
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let Some(profile) = &this.profile else { return };
                        let ids: Vec<i32> = profile.stories.iter().map(|kept| kept.id).collect();
                        if at < ids.len() {
                            let all = vec![Stories { chat: peer, order: 1, read: 0, ids }];
                            this.watch_all(all, 0, at, window, cx);
                        }
                    }))
            }),
        )
    }

    // The sticker panel

    pub fn open_thing(&mut self, thing: Thing, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.thing_menu = Some((thing, at));
        cx.notify();
    }

    pub fn render_thing_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (thing, at) = self.thing_menu.clone()?;
        let send = thing.clone();
        let words = t("lng_about_random_send");
        let mut items: Vec<Stateful<Div>> = vec![
            menu_item("thing-send", "menu_forward", words, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.thing_menu = None;
                    match &send {
                        Thing::Gif(gif) => this.send_gif(gif, cx),
                        Thing::Sticker(sticker, _) => this.send_sticker(sticker, cx),
                    }
                },
            )),
        ];
        items.extend(self.thing_send_items(&thing, scale, cx));
        match thing {
            Thing::Gif(gif) => {
                let words = t("own_delete_from_the_saved");
                items.push(
                    menu_item("thing-delete", "menu_delete", words, scale)
                        .on_click(cx.listener(move |this, _, _, cx| this.forget(gif.motion, true, cx))),
                );
            }
            Thing::Sticker(sticker, title) => {
                let (file, set) = (sticker.file, sticker.set);
                if set != 0 {
                    items.push(crate::stickers::sets::entry("thing-set", "menu_stickers", "lng_context_pack_info", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.thing_menu = None;
                            this.open_set_of(set, window, cx);
                        }),
                    ));
                }
                let kept = title == t("own_favorites");
                let (name, label) = match kept {
                    true => ("menu_unfavorite", t("own_remove_from_favorites")),
                    false => ("menu_favorite", t("lng_faved_stickers_add")),
                };
                items.push(menu_item("thing-keep", name, label, scale).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.thing_menu = None;
                        this.set_favorite(file, !kept, cx);
                    },
                )));
                if title == t("lng_recent_title") {
                    let (one, all) = (t("lng_recent_remove"), t("lng_settings_clear_recent_stickers"));
                    items.push(
                        menu_item("thing-delete", "menu_delete", one, scale)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.forget(Some(file), false, cx)
                            })),
                    );
                    items.push(
                        menu_item("thing-clear", "menu_clear", all, scale)
                            .on_click(cx.listener(|this, _, _, cx| this.clear_stickers(cx))),
                    );
                }
            }
        }
        let view = cx.entity().downgrade();
        Some(popup(at, items, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.thing_menu = None;
                cx.notify();
            });
        }))
    }

    /// Throws out a saved GIF or a recent sticker.
    fn forget(&mut self, file: Option<i32>, gif: bool, cx: &mut Context<Self>) {
        self.thing_menu = None;
        cx.notify();
        let Some(id) = file else { return };
        let text = if gif { t("own_the_gif_is_deleted") } else { t("own_the_sticker_is_removed_from") };
        let Some(client) = self.client() else {
            return self.notify_user(text.into(), cx);
        };
        let file = enums::InputFile::Id(types::InputFileId { id });
        cx.spawn(async move |this, cx| {
            let done = match gif {
                true => functions::remove_saved_animation(file, client).await,
                false => functions::remove_recent_sticker(false, file, client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.notify_user(text.into(), cx);
                    if gif {
                        this.load_gifs(cx);
                    } else {
                        this.reload_stickers(cx);
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stories_come_before_the_rest() {
        let mut counts = vec![(Section::Photos, 5)];
        put_count(&mut counts, Section::OldStories, 7);
        put_count(&mut counts, Section::Stories, 4);
        put_count(&mut counts, Section::OldStories, 8);
        assert_eq!(counts, [(Section::Stories, 4), (Section::OldStories, 8), (Section::Photos, 5)]);
        put_count(&mut counts, Section::Stories, 0);
        assert_eq!(counts, [(Section::OldStories, 8), (Section::Photos, 5)]);
    }
}
