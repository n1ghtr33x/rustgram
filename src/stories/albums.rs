//! Albums that the stories of a profile are sorted into.

use crate::{
    kit::boxes::Dialog,
    groups::manage::Sure,
    people::profile::{Profile, Section},
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, Pixels, Point, SharedString, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{enums, functions, types};

/// The longest name Telegram takes
const LONGEST: usize = 12;

#[derive(Clone, Debug, PartialEq)]
struct Album {
    id: i32,
    name: String,
}

#[derive(Default)]
pub struct Albums {
    /// Whose albums these are
    peer: i64,
    list: Vec<Album>,
    /// The album shown, or zero for all stories
    pub open: i32,
    /// The story whose menu is open, and where
    pub menu: Option<(i32, Point<Pixels>)>,
    /// Made-up albums and the stories in them
    made: Vec<(i32, Vec<i32>)>,
}

impl Albums {
    fn name(&self, id: i32) -> String {
        let found = self.list.iter().find(|album| album.id == id);
        found.map(|album| album.name.clone()).unwrap_or_default()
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
        let all = std::iter::once((0, "Все".to_string()))
            .chain(albums.list.iter().map(|album| (album.id, album.name.clone())));
        let chips: Vec<_> = all
            .map(|(id, name)| {
                chip(format!("album-{id}").into(), name, albums.open == id)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_album(id, cx)))
            })
            .collect();
        let new = own.then(|| {
            chip("album-new".into(), "+ Альбом".into(), false)
                .on_click(cx.listener(|this, _, window, cx| this.ask_album(0, None, window, cx)))
        });
        let link = |id: &'static str, label: &'static str, color: &str| {
            div().id(id).cursor_pointer().text_color(c(color)).child(label)
        };
        let open = albums.open;
        let links = (own && open != 0).then(|| {
            div()
                .px(px(6.))
                .flex()
                .gap(px(18.))
                .child(link("album-name", "Переименовать", "windowActiveTextFg").on_click(
                    cx.listener(move |this, _, window, cx| this.ask_album(open, None, window, cx)),
                ))
                .child(link("album-drop", "Удалить альбом", "attentionButtonFg").on_click(
                    cx.listener(move |this, _, window, cx| {
                        let name = this.albums.name(open);
                        let sure = Sure::DropAlbum { id: open, name };
                        this.ask(Dialog::Sure(sure), window, cx)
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

    /// Asks for the name of a new album, which gets `story`, or of an old one.
    fn ask_album(
        &mut self,
        id: i32,
        story: Option<i32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.albums.menu = None;
        let field = self.box_field("Название альбома", &self.albums.name(id), window, cx);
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
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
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
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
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
            self.albums.menu = Some((story, at));
            cx.notify();
        }
    }

    pub fn render_story_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (story, at) = self.albums.menu?;
        let open = self.albums.open;
        let mut items: Vec<Stateful<Div>> = Vec::new();
        for album in self.albums.list.iter().filter(|album| album.id != open) {
            let id = album.id;
            let label = format!("В альбом «{}»", album.name);
            items.push(
                menu_item(("story-to", id as u64), "menu_add_to_folder", label, scale)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort_story(story, id, true, cx)
                    })),
            );
        }
        items.push(menu_item("story-new-album", "menu_add", "В новый альбом...", scale).on_click(
            cx.listener(move |this, _, window, cx| this.ask_album(0, Some(story), window, cx)),
        ));
        if open != 0 {
            items.push(menu_item("story-out", "menu_remove", "Убрать из альбома", scale).on_click(
                cx.listener(move |this, _, _, cx| this.sort_story(story, open, false, cx)),
            ));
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
    }
}
