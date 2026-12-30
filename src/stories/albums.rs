//! Albums that the stories of a profile are sorted into.

use crate::{
    kit::{boxes::Dialog, lang::{say, t}},
    groups::manage::Sure,
    people::{loading::shared_link, profile::{Profile, Section}},
    kit::theme::c,
    stories::menu::Which,
    telegram::written::Written,
    ui::{Rustgram, menu_item},
};
use gpui::{
    Context, Div, Pixels, Point, SharedString, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{enums, functions, types};

/// The longest name Telegram takes
const LONGEST: usize = 12;

#[derive(Clone, Debug, PartialEq)]
struct Album {
    id: i32,
    name: String,
}

/// An album that follows the mouse to its new place
#[derive(Clone)]
struct Carried(Album);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = div().h(px(28.)).px(px(12.)).rounded(px(14.)).flex().items_center().opacity(0.9);
        look.bg(c("windowBgActive")).text_color(c("windowFgActive")).child(crate::kit::emoji::text(&self.0.name))
    }
}

#[derive(Default)]
pub struct Albums {
    /// Whose albums these are
    peer: i64,
    list: Vec<Album>,
    /// The album shown, or zero for all stories
    pub open: i32,
    /// Which of the menus of stories is open, and where
    pub menu: Option<(Which, Point<Pixels>)>,
    /// Made-up albums and the stories in them
    made: Vec<(i32, Vec<i32>)>,
}

impl Albums {
    fn name(&self, id: i32) -> String {
        let found = self.list.iter().find(|album| album.id == id);
        found.map(|album| album.name.clone()).unwrap_or_default()
    }

    /// Whether the albums of this chat are known
    pub fn of(&self, peer: i64) -> bool {
        self.peer == peer
    }

    pub fn names(&self) -> Vec<(i32, String)> {
        self.list.iter().map(|album| (album.id, album.name.clone())).collect()
    }

    /// Puts an album where another one is. False if nothing has changed.
    fn carry(&mut self, id: i32, to: i32) -> bool {
        let at = |id: i32| self.list.iter().position(|album| album.id == id);
        let (Some(from), Some(to)) = (at(id), at(to)) else { return false };
        let album = self.list.remove(from);
        self.list.insert(to, album);
        from != to
    }

    /// Whether a made-up story is in the album shown
    pub fn holds(&self, story: i32) -> bool {
        self.open == 0 || self.made.iter().any(|(id, all)| *id == self.open && all.contains(&story))
    }

    fn made_mut(&mut self, id: i32) -> &mut Vec<i32> {
        let at = self.made.iter().position(|(known, _)| *known == id).unwrap_or_else(|| {
            self.made.push((id, Vec::new()));
            self.made.len() - 1
        });
        &mut self.made[at].1
    }

    fn put(&mut self, album: Album) {
        match self.list.iter_mut().find(|known| known.id == album.id) {
            Some(known) => *known = album,
            None => self.list.push(album),
        }
    }
}

/// Stories of an album, after those already loaded
pub async fn album_page(
    chat: i64,
    album: i32,
    from: i32,
    limit: i32,
    client: i32,
) -> Result<types::Stories, types::Error> {
    let found = functions::get_story_album_stories(chat, album, from, limit, client).await;
    found.map(|enums::Stories::Stories(found)| found)
}

fn read(album: types::StoryAlbum) -> Album {
    Album { id: album.id, name: album.name }
}

impl Rustgram {
    /// Forgets the albums of the last profile and asks for those of this one.
    pub fn load_albums(&mut self, peer: i64, cx: &mut Context<Self>) {
        self.albums.open = 0;
        self.albums.menu = None;
        if self.albums.peer != peer {
            self.albums = Albums { peer, ..Albums::default() };
        }
        let Some(client) = self.client() else {
            if self.albums.list.is_empty() {
                self.albums.put(Album { id: 1, name: "Горы".into() });
                self.albums.made = vec![(1, vec![1, 3])];
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            // Not every chat may have them.
            let Ok(enums::StoryAlbums::StoryAlbums(found)) =
                functions::get_chat_story_albums(peer, client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.albums.peer == peer {
                    this.albums.list = found.albums.into_iter().map(read).collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_album(&mut self, id: i32, cx: &mut Context<Self>) {
        self.albums.open = id;
        if let Some(profile) = &mut self.profile {
            profile.stories.clear();
            profile.next = 0;
            profile.loading = false;
        }
        self.load_album(cx);
        cx.notify();
    }

    /// The names above the stories
    pub fn album_bar(&self, profile: &Profile, cx: &mut Context<Self>) -> Option<Div> {
        let own = profile.peer == self.me;
        let albums = &self.albums;
        if profile.section != Some(Section::Stories)
            || albums.peer != profile.peer
            || (albums.list.is_empty() && !own)
        {
            return None;
        }
        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .flex_none()
                .h(px(28.))
                .px(px(12.))
                .rounded(px(14.))
                .flex()
                .items_center()
                .cursor_pointer()
                .whitespace_nowrap()
                .map(|el| match on {
                    true => el.bg(c("windowBgActive")).text_color(c("windowFgActive")),
                    false => el.bg(c("windowBgOver")),
                })
                .child(crate::kit::emoji::text(&label))
        };
        let all = std::iter::once((0, t("lng_filters_all_short").to_string()))
            .chain(albums.list.iter().map(|album| (album.id, album.name.clone())));
        let chips: Vec<_> = all
            .map(|(id, name)| {
                let album = Carried(Album { id, name: name.clone() });
                chip(format!("album-{id}").into(), name, albums.open == id)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_album(id, cx)))
                    .when(own && id != 0, |el| {
                        el.on_drag(album, |album, _, _, cx| cx.new(|_| album.clone()))
                            .drag_over::<Carried>(|el, _, _, _| el.bg(c("windowBgRipple")))
                            .on_drop(cx.listener(move |this, album: &Carried, _, cx| this.carry_album(album.0.id, id, cx)))
                    })
            })
            .collect();
        let new = own.then(|| {
            chip("album-new".into(), t("own_album").into(), false)
                .on_click(cx.listener(|this, _, window, cx| this.ask_album(0, None, window, cx)))
        });
        let link = |id: &'static str, label: &'static str, color: &str| {
            div().id(id).cursor_pointer().text_color(c(color)).child(label)
        };
        let open = albums.open;
        let address = profile.lines.iter().find_map(|(value, what)| shared_link(value, what));
        let share = address.filter(|_| open != 0).map(|address| {
            let words = Written::new(format!("{address}/a/{open}"), &[]);
            link("album-share", t("lng_stories_album_share"), "windowActiveTextFg").on_click(
                cx.listener(move |this, _, window, cx| this.ask(Dialog::SendText(words.clone()), window, cx)),
            )
        });
        let links = (open != 0 && (own || share.is_some())).then(|| {
            let row = div().px(px(6.)).flex().flex_wrap().gap(px(18.)).children(share);
            if !own {
                return row;
            }
            row.child(link("album-name", t("lng_settings_rename_device"), "windowActiveTextFg").on_click(
                    cx.listener(move |this, _, window, cx| this.ask_album(open, None, window, cx)),
                ))
                .child(link("album-drop", t("lng_stories_album_delete"), "attentionButtonFg").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.ask(Dialog::Sure(Sure::DropAlbum { id: open }), window, cx)
                    }),
                ))
        });
        Some(
            div()
                .px(px(8.))
                .pt(px(4.))
                .pb(px(10.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().flex().flex_wrap().gap(px(6.)).children(chips).children(new))
                .children(links),
        )
    }

    fn carry_album(&mut self, id: i32, to: i32, cx: &mut Context<Self>) {
        if !self.albums.carry(id, to) {
            return;
        }
        cx.notify();
        let Some(client) = self.client() else { return };
        let order = self.albums.list.iter().map(|album| album.id).collect();
        self.attempt(t("own_settings_failed"), cx, functions::reorder_story_albums(self.me, order, client));
    }

    /// Asks for the name of a new album, which gets `story`, or of an old one.
    fn ask_album(
        &mut self,
        id: i32,
        story: Option<i32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.albums.menu = None;
        let field = self.box_field(t("own_album_name"), &self.albums.name(id), window, cx);
        self.ask(Dialog::Album { id, story, field }, window, cx);
    }

    pub fn save_album(&mut self, id: i32, story: Option<i32>, name: String, cx: &mut Context<Self>) {
        let name: String = name.chars().take(LONGEST).collect();
        let me = self.me;
        let Some(client) = self.client() else {
            let id = match id {
                0 => self.albums.list.iter().map(|album| album.id).max().unwrap_or(0) + 1,
                id => id,
            };
            self.albums.put(Album { id, name });
            self.albums.made_mut(id).extend(story);
            return cx.notify();
        };
        self.change_album(cx, async move {
            match id {
                0 => {
                    let stories = story.into_iter().collect();
                    functions::create_story_album(me, name, stories, client).await
                }
                id => functions::set_story_album_name(me, id, name, client).await,
            }
        });
    }

    fn change_album(
        &mut self,
        cx: &mut Context<Self>,
        request: impl Future<Output = Result<enums::StoryAlbum, types::Error>> + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let done = request.await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(enums::StoryAlbum::StoryAlbum(album)) => {
                    if this.albums.peer == this.me {
                        this.albums.put(read(album));
                    }
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    pub fn drop_album(&mut self, id: i32, cx: &mut Context<Self>) {
        let me = self.me;
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::delete_story_album(me, id, client).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.albums.list.retain(|album| album.id != id);
                    this.albums.made.retain(|(known, _)| *known != id);
                    if this.albums.open == id {
                        this.open_album(0, cx);
                    }
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    fn sort_story(&mut self, story: i32, album: i32, add: bool, cx: &mut Context<Self>) {
        self.albums.menu = None;
        let (me, open) = (self.me, self.albums.open);
        if !add
            && open == album
            && let Some(profile) = &mut self.profile
        {
            profile.stories.retain(|kept| kept.id != story);
        }
        cx.notify();
        let Some(client) = self.client() else {
            let all = self.albums.made_mut(album);
            all.retain(|id| *id != story);
            if add {
                all.push(story);
            }
            return;
        };
        self.change_album(cx, async move {
            let stories = vec![story];
            match add {
                true => functions::add_story_album_stories(me, album, stories, client).await,
                false => functions::remove_story_album_stories(me, album, stories, client).await,
            }
        });
    }

    /// The menu of one's own story in the profile
    pub fn open_story_menu(&mut self, story: i32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let shown = self.profile.as_ref().is_some_and(|profile| {
            profile.peer == self.me && profile.section == Some(Section::Stories)
        });
        if shown {
            self.albums.menu = Some((Which::Kept(story), at));
            cx.notify();
        }
    }

    /// What can be done with a story in the profile
    pub fn album_items(&self, story: i32, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let open = self.albums.open;
        let mut items: Vec<Stateful<Div>> = Vec::new();
        if open == 0 {
            let pinned = self.tales.pinned.contains(&story);
            let (name, words) = match pinned {
                true => ("menu_unpin", "lng_context_unpin_from_top"),
                false => ("menu_pin", "lng_context_pin_to_top"),
            };
            items.push(
                menu_item("story-pin", name, t(words), scale)
                    .on_click(cx.listener(move |this, _, _, cx| this.story_pin(story, !pinned, cx))),
            );
        }
        for album in self.albums.list.iter().filter(|album| album.id != open) {
            let id = album.id;
            let label = say("own_to_the_album", &[("value", &album.name)]);
            items.push(
                menu_item(("story-to", id as u64), "menu_add_to_folder", label, scale)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort_story(story, id, true, cx)
                    })),
            );
        }
        let words = t("own_to_a_new_album");
        items.push(menu_item("story-new-album", "menu_add", words, scale).on_click(
            cx.listener(move |this, _, window, cx| this.ask_album(0, Some(story), window, cx)),
        ));
        if open != 0 {
            let words = t("own_remove_from_the_album");
            items.push(menu_item("story-out", "menu_remove", words, scale).on_click(
                cx.listener(move |this, _, _, cx| this.sort_story(story, open, false, cx)),
            ));
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_album_shows_only_its_stories() {
        let mut albums = Albums::default();
        albums.put(Album { id: 1, name: "Горы".into() });
        albums.made_mut(1).push(3);
        assert!(albums.holds(5));
        albums.open = 1;
        assert!(albums.holds(3) && !albums.holds(5));
        albums.put(Album { id: 1, name: "Море".into() });
        assert_eq!((albums.list.len(), albums.name(1).as_str()), (1, "Море"));
        // Album 1 takes the place of album 3, and nothing moves onto itself.
        albums.put(Album { id: 2, name: "Лес".into() });
        albums.put(Album { id: 3, name: "Дом".into() });
        assert!(albums.carry(1, 3) && !albums.carry(2, 2) && !albums.carry(2, 9));
        assert_eq!(albums.list.iter().map(|album| album.id).collect::<Vec<_>>(), [2, 3, 1]);
    }
}
