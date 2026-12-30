//! What the first link of a message will look like, shown above the composer
//! before it is sent. The cross sends the link without it, and a click on the
//! bar offers where the page stands and how large its picture is.

use crate::{
    kit::emoji,
    kit::lang::t,
    messages::{previews, thumb},
    people::profile::find_link,
    telegram::model::{Media, MediaKind, demo_media},
    ui::{Rustgram, field_bar, menu_item, popup},
};
use gpui::{AnyElement, ClickEvent, Context, Div, Pixels, Point, Stateful, prelude::*};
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
    link: Option<String>,
    page: Option<Shown>,
    /// The link that should go without its page
    off: Option<String>,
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

/// What is sent along with a text.
fn options(bar: &LinkBar, text: &str) -> Option<types::LinkPreviewOptions> {
    let link = find_link(text)?;
    if bar.off.as_ref() == Some(&link) {
        return Some(types::LinkPreviewOptions { is_disabled: true, ..Default::default() });
    }
    let (above, large) = bar.way;
    let chosen = bar.link.as_ref() == Some(&link) && (above || large.is_some());
    chosen.then(|| types::LinkPreviewOptions {
        show_above_text: above,
        force_large_media: large == Some(true),
        force_small_media: large == Some(false),
        ..Default::default()
    })
}

impl Rustgram {
    /// Looks at the composer again after its text has changed.
    pub fn update_link_bar(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        // Telegram must not hear about links in secret chats.
        let secret = self.selected.and_then(|id| self.chat(id)).is_some_and(|c| c.secret.is_some());
        let link = find_link(&text).filter(|_| !secret && self.editing.is_none());
        if link == self.link_bar.link {
            return;
        }
        let number = self.link_bar.number + 1;
        let off = self.link_bar.off.take().filter(|off| Some(off) == link.as_ref());
        self.link_bar = LinkBar { link: link.clone(), off, number, ..LinkBar::default() };
        cx.notify();
        let Some(link) = link.filter(|_| self.link_bar.off.is_none()) else { return };
        let Some(client) = self.client() else {
            let site = t("own_example");
            let picture = Media { preview: Some(thumb::made_up()), ..demo_media(MediaKind::Photo) };
            self.link_bar.page = Some(Shown {
                lines: lines(site, t("own_this_is_how_the"), "", &link),
                picture: Some(picture),
                sizes: (true, true),
                film: false,
            });
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let same = this.update(cx, |this, _| this.link_bar.number == number);
            if !same.unwrap_or(false) {
                return;
            }
            let text = types::FormattedText { text: link.clone(), entities: Vec::new() };
            // Many links have no page, that is not a mistake.
            let Ok(LinkPreview::LinkPreview(page)) =
                functions::get_link_preview(text, None, client).await
            else {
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
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The keys take the page of the link away, or bring it back: the command
    /// that Telegram Desktop calls «Toggle link preview».
    pub fn toggle_link_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(link) = self.link_bar.link.clone() else { return false };
        if self.link_bar.off.take().is_none() {
            (self.link_bar.off, self.link_bar.page) = (Some(link), None);
        } else {
            // Telegram is asked about the page anew.
            self.link_bar.link = None;
            self.update_link_bar(cx);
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
            this.link_bar.off = this.link_bar.link.clone();
            this.link_bar.page = None;
            cx.notify();
        });
        Some(bar.id("link-options").cursor_pointer().on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
            this.link_bar.menu = Some(event.position());
            cx.notify();
        })))
    }

    /// What Telegram Desktop has in the box «Настройки предпросмотра».
    /// ponytail: a menu, without the message drawn above it, and the page is
    /// always of the first link.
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
        let remove = |bar: &mut LinkBar, _| (bar.off, bar.page) = (bar.link.clone(), None);
        items.push(item("link-remove", "menu_delete", "lng_link_remove", remove, false));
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
    fn only_the_dismissed_link_goes_without_a_page() {
        let link = Some("https://a.example/x".to_string());
        let off = LinkBar { off: link.clone(), ..LinkBar::default() };
        assert!(options(&off, "смотри https://a.example/x").is_some_and(|o| o.is_disabled));
        assert!(options(&off, "смотри https://b.example/x").is_none());
        assert!(options(&LinkBar::default(), "без ссылок").is_none());
        // What was chosen for one link is not for another.
        let way = LinkBar { link, way: (true, Some(false)), ..LinkBar::default() };
        let chosen = options(&way, "смотри https://a.example/x").unwrap();
        assert!(chosen.show_above_text && chosen.force_small_media && !chosen.force_large_media && !chosen.is_disabled);
        assert!(options(&way, "смотри https://b.example/x").is_none());
    }
}
