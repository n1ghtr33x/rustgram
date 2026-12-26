//! What the first link of a message will look like, shown above the composer
//! before it is sent. The cross sends the link without it.

use crate::{kit::emoji, kit::icons::icon, people::profile::find_link, kit::theme::c, ui::Rustgram};
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{enums::LinkPreview, functions, types};

pub const HEIGHT: f32 = 49.; // historyReplyHeight
/// Telegram is asked when the user stops typing for this long.
const PAUSE: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct LinkBar {
    link: Option<String>,
    /// The first line and the second one
    page: Option<(String, String)>,
    /// The link that should go without its page
    off: Option<String>,
    number: u64,
}

fn lines(site: &str, title: &str, about: &str, url: &str) -> (String, String) {
    let parts: Vec<&str> = [site, title, about].into_iter().filter(|part| !part.is_empty()).collect();
    let first = parts.first().copied().unwrap_or("Ссылка");
    let second = parts.get(1).copied().unwrap_or(url);
    (first.replace('\n', " "), second.replace('\n', " "))
}

/// What is sent along with a text.
fn options(off: &Option<String>, text: &str) -> Option<types::LinkPreviewOptions> {
    let off = off.is_some() && *off == find_link(text);
    off.then(|| types::LinkPreviewOptions { is_disabled: true, ..Default::default() })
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
        self.link_bar = LinkBar { link: link.clone(), page: None, off, number };
        cx.notify();
        let Some(link) = link.filter(|_| self.link_bar.off.is_none()) else { return };
        let Some(client) = self.client() else {
            let site = "Пример";
            self.link_bar.page = Some(lines(site, "Так ссылка будет выглядеть в чате", "", &link));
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
                    let about = &page.description.text;
                    this.link_bar.page = Some(lines(&page.site_name, &page.title, about, &link));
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
        options(&self.link_bar.off, text)
    }

    pub fn render_link_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (first, second) = self.link_bar.page.as_ref()?;
        let line = || div().absolute().left(px(53.)).right(px(49.)).h(px(18.)).truncate();
        Some(
            div()
                .relative()
                .flex_none()
                .h(px(HEIGHT))
                .bg(c("historyReplyBg"))
                .child(
                    icon("menu_link", c("historyReplyIconFg"), scale)
                        .absolute()
                        .left(px(14.))
                        .top(px(12.)),
                )
                .child(
                    line()
                        .top(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(emoji::text(first)),
                )
                .child(
                    line()
                        .top(px(24.))
                        .text_color(c("historyComposeAreaFg"))
                        .child(emoji::text(second)),
                )
                .child(
                    div()
                        .id("cancel-link")
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(px(HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("box_button_close", c("historyReplyCancelFg"), scale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.link_bar.off = this.link_bar.link.clone();
                            this.link_bar.page = None;
                            cx.notify();
                        })),
                ),
        )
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
        let off = Some("https://a.example/x".to_string());
        assert!(options(&off, "смотри https://a.example/x").is_some_and(|o| o.is_disabled));
        assert!(options(&off, "смотри https://b.example/x").is_none());
        assert!(options(&None, "без ссылок").is_none());
    }
}
