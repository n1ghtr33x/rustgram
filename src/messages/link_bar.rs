//! What the first link of a message will look like, shown above the composer
//! before it is sent. The cross sends the links without it, and a click on the
//! bar offers where the page stands, how large its picture is and which of the
//! links it is of.

use crate::{
    kit::emoji,
    kit::lang::t,
    kit::theme::c,
    messages::{previews, thumb},
    people::profile::find_link,
    telegram::model::{Media, MediaKind, demo_media},
    ui::{Rustgram, field_bar, menu_item, popup},
};
use gpui::{AnyElement, ClickEvent, Context, Div, Pixels, Point, Stateful, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{
    enums::{LinkPreview, MessageContent},
    functions, types,
};

pub const HEIGHT: f32 = 49.; // historyReplyHeight
/// Telegram is asked when the user stops typing for this long.
const PAUSE: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct LinkBar {
    /// All that are in the text, and the one that the page is of
    links: Vec<String>,
    link: Option<String>,
    page: Option<Shown>,
    /// Whether the text should go without a page
    off: bool,
    /// Above the text, and whether the picture is large if that was chosen
    way: (bool, Option<bool>),
    pub menu: Option<Point<Pixels>>,
    number: u64,
}

struct Shown {
    /// The first line and the second one
    lines: (String, String),
    picture: Option<Media>,
    /// Whether the picture may be large, whether it is, and whether it is of a film
    sizes: (bool, bool),
    film: bool,
}

fn lines(site: &str, title: &str, about: &str, url: &str) -> (String, String) {
    let parts: Vec<&str> = [site, title, about].into_iter().filter(|part| !part.is_empty()).collect();
    let first = parts.first().copied().unwrap_or(t("lng_create_group_link"));
    let second = parts.get(1).copied().unwrap_or(url);
    (first.replace('\n', " "), second.replace('\n', " "))
}

fn links(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for link in text.split_whitespace().filter_map(find_link) {
        if !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

/// What is sent along with a text. Telegram takes the first link by itself.
fn options(bar: &LinkBar, text: &str) -> Option<types::LinkPreviewOptions> {
    let links = links(text);
    if bar.off && !links.is_empty() {
        return Some(types::LinkPreviewOptions { is_disabled: true, ..Default::default() });
    }
    let link = bar.link.as_ref().filter(|link| links.contains(link))?;
    let (above, large) = bar.way;
    let chosen = above || large.is_some() || *link != links[0];
    chosen.then(|| types::LinkPreviewOptions {
        url: link.clone(),
        show_above_text: above,
        force_large_media: large == Some(true),
        force_small_media: large == Some(false),
        ..Default::default()
    })
}

impl LinkBar {
    /// The text goes without a page, also without the one that is on its way.
    fn refuse(&mut self) {
        (self.off, self.page) = (true, None);
        self.number += 1;
    }
}

impl Rustgram {
    /// Another chat is open: nothing that was chosen for a link holds there.
    pub fn link_bar_anew(&mut self, cx: &mut Context<Self>) {
        self.link_bar = LinkBar { number: self.link_bar.number + 1, ..LinkBar::default() };
        self.update_link_bar(cx);
    }

    /// Looks at the composer again after its text has changed.
    pub fn update_link_bar(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        // Telegram must not hear about links in secret chats.
        let secret = self.selected.and_then(|id| self.chat(id)).is_some_and(|c| c.secret.is_some());
        let found = if secret || self.editing.is_some() { Vec::new() } else { links(&text) };
        let bar = &mut self.link_bar;
        if found == bar.links {
            return;
        }
        cx.notify();
        let stays = bar.page.is_some() && bar.link.as_ref().is_some_and(|link| found.contains(link));
        if stays {
            bar.links = found;
            return;
        }
        // «Do not preview» is for all the links, until there are none.
        let off = bar.off && !found.is_empty();
        *bar = LinkBar { links: found.clone(), off, number: bar.number + 1, ..LinkBar::default() };
        if !off && !found.is_empty() {
            self.load_link(found, false, cx);
        }
    }

    /// Shows the page of the first of the links that has one. The user chose
    /// it from the menu if it is `chosen`.
    fn load_link(&mut self, links: Vec<String>, chosen: bool, cx: &mut Context<Self>) {
        self.link_bar.number += 1;
        let number = self.link_bar.number;
        let Some(client) = self.client() else {
            let picture = Media { preview: Some(thumb::made_up()), ..demo_media(MediaKind::Photo) };
            // The first link has the name of an example, and the others their own.
            let site = links[0].split('/').nth(2).filter(|_| chosen).unwrap_or(t("own_example"));
            self.link_bar.page = Some(Shown {
                lines: lines(site, t("own_this_is_how_the"), "", &links[0]),
                picture: Some(picture),
                sizes: (true, true),
                film: false,
            });
            self.link_bar.link = links.into_iter().next();
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            if !chosen {
                cx.background_executor().timer(PAUSE).await;
            }
            let mut found = None;
            for link in links {
                let same = this.update(cx, |this, _| this.link_bar.number == number);
                if !same.unwrap_or(false) {
                    return;
                }
                let text = types::FormattedText { text: link.clone(), entities: Vec::new() };
                // Many links have no page, that is not a mistake.
                if let Ok(LinkPreview::LinkPreview(page)) = functions::get_link_preview(text, None, client).await {
                    found = Some((link, page));
                    break;
                }
            }
            let Some((link, page)) = found else {
                if chosen {
                    let _ = this.update(cx, |this, cx| this.notify_user(t("lng_preview_cant").into(), cx));
                }
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.link_bar.number == number {
                    let sizes = (page.has_large_media, page.show_large_media);
                    let lines = lines(&page.site_name, &page.title, &page.description.text, &link);
                    // As it will be in the message
                    let content = MessageContent::MessageText(types::MessageText {
                        text: Default::default(),
                        link_preview: Some(page),
                        link_preview_options: None,
                    });
                    let (picture, film) = match previews::page(&content) {
                        Some((page, file)) => {
                            this.want_files(&file.map(|file| file.id).into_iter().collect::<Vec<_>>(), cx);
                            (page.picture, page.film)
                        }
                        None => (None, false),
                    };
                    this.link_bar.page = Some(Shown { lines, picture, sizes, film });
                    this.link_bar.link = Some(link);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The keys take the page of the link away, or bring it back: the command
    /// that Telegram Desktop calls «Toggle link preview».
    pub fn toggle_link_page(&mut self, cx: &mut Context<Self>) -> bool {
        let bar = &mut self.link_bar;
        if bar.links.is_empty() {
            return false;
        }
        if bar.off {
            // Telegram is asked about the page anew.
            bar.off = false;
            let links = bar.links.clone();
            self.load_link(links, false, cx);
        } else {
            bar.refuse();
        }
        cx.notify();
        true
    }

    pub fn link_options(&self, text: &str) -> Option<types::LinkPreviewOptions> {
        options(&self.link_bar, text)
    }

    pub fn render_link_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Shown { lines: (first, second), picture, .. } = self.link_bar.page.as_ref()?;
        let picture = picture.as_ref().and_then(|media| thumb::square(media, false, &self.files, 32.));
        let bar = field_bar("menu_link", first, emoji::text(second), picture, scale, cx, |this, cx| {
            this.link_bar.refuse();
            cx.notify();
        });
        Some(bar.id("link-options").cursor_pointer().on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
            this.link_bar.menu = Some(event.position());
            cx.notify();
        })))
    }

    /// What Telegram Desktop has in the box «Настройки предпросмотра».
    /// ponytail: a menu, without the message drawn above it, so that the links
    /// to choose from stand in the menu and not in the text.
    pub fn link_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, page) = (self.link_bar.menu?, self.link_bar.page.as_ref()?);
        let (above, large) = (self.link_bar.way.0, self.link_bar.way.1.unwrap_or(page.sizes.1));
        let item = |id, name, words, act: fn(&mut LinkBar, bool), now: bool| {
            menu_item(id, name, t(words), scale).on_click(cx.listener(move |this, _, _, cx| {
                this.link_bar.menu = None;
                act(&mut this.link_bar, !now);
                cx.notify();
            }))
        };
        let (name, words) = match above {
            true => ("menu_link_below", "lng_link_move_down"),
            false => ("menu_link_above", "lng_link_move_up"),
        };
        let mut items = vec![item("link-place", name, words, |bar, above| bar.way.0 = above, above)];
        if page.sizes.0 {
            let (name, words) = match (large, page.film) {
                (true, false) => ("menu_link_shrink", "lng_link_shrink_photo"),
                (true, true) => ("menu_link_shrink", "lng_link_shrink_video"),
                (false, false) => ("menu_link_enlarge", "lng_link_enlarge_photo"),
                (false, true) => ("menu_link_enlarge", "lng_link_enlarge_video"),
            };
            items.push(item("link-size", name, words, |bar, large| bar.way.1 = Some(large), large));
        }
        let remove = |bar: &mut LinkBar, _| bar.refuse();
        items.push(item("link-remove", "menu_delete", "lng_link_remove", remove, false));
        let several = self.link_bar.links.iter().enumerate().filter(|_| self.link_bar.links.len() > 1);
        for (at, link) in several {
            let now = self.link_bar.link.as_ref() == Some(link);
            let name = if now { "player_player_check" } else { "menu_link" };
            let words = link.split_once("://").map_or(&**link, |(_, words)| words).to_string();
            let link = link.clone();
            let item = menu_item(("link-of", at), name, words, scale).max_w(px(320.)).truncate();
            items.push(item.when(at == 0, |s| s.border_t_1().border_color(c("menuSeparatorFg"))).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.link_bar.menu = None;
                    if !now {
                        this.load_link(vec![link.clone()], true, cx);
                    }
                    cx.notify();
                },
            )));
        }
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.link_bar.menu = None;
            cx.notify();
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_told_in_two_lines() {
        let two = |site, title, about| lines(site, title, about, "https://a.example");
        assert_eq!(two("Блог", "Запись", "О чём"), ("Блог".into(), "Запись".into()));
        assert_eq!(two("", "Запись", "О\nчём"), ("Запись".into(), "О чём".into()));
        assert_eq!(two("Блог", "", ""), ("Блог".into(), "https://a.example".into()));
    }

    #[test]
    fn what_was_chosen_for_a_link_goes_with_it() {
        let link = Some("https://a.example/x".to_string());
        let off = LinkBar { off: true, ..LinkBar::default() };
        assert!(options(&off, "смотри https://a.example/x").is_some_and(|o| o.is_disabled));
        assert!(options(&off, "без ссылок").is_none());
        assert!(options(&LinkBar::default(), "смотри https://a.example/x").is_none());
        // Only a link that is not the first one has to be named.
        let bar = LinkBar { link: link.clone(), ..LinkBar::default() };
        assert!(options(&bar, "https://a.example/x и https://b.example/x").is_none());
        let second = options(&bar, "https://b.example/x и https://a.example/x").unwrap();
        assert_eq!(second.url, "https://a.example/x");
        // What was chosen for one link is not for another.
        let way = LinkBar { link, way: (true, Some(false)), ..LinkBar::default() };
        let chosen = options(&way, "смотри https://a.example/x").unwrap();
        assert!(chosen.show_above_text && chosen.force_small_media && !chosen.force_large_media && !chosen.is_disabled);
        assert!(options(&way, "смотри https://b.example/x").is_none());
    }
}
