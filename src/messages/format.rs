//! Formatting what is being written: the boxes for links and blocks of code.

use crate::kit::lang::t;
use crate::{
    kit::boxes::Dialog,
    kit::input::TextInput,
    messages::rich::{Entity as Part, Kind, Link},
    ui::Rustgram,
    telegram::written::{self, Written},
};
use gpui::{Context, Entity, Focusable, Window};

/// An address the user may link to.
fn address(raw: &str) -> Option<String> {
    crate::messages::interact::web_address(raw)
        .or_else(|| crate::messages::interact::is_telegram(raw).then(|| raw.trim().to_string()))
}

impl Rustgram {
    /// The box in which a link is made or changed.
    pub fn ask_link(&mut self, field: Entity<TextInput>, window: &mut Window, cx: &mut Context<Self>) {
        let (part, text, url) = field.read(cx).link_here();
        let text = self.box_field(t("lng_article_insert_text"), &text, window, cx);
        let url = self.box_field(t("lng_create_group_link"), &url, window, cx);
        self.ask(Dialog::Link { field, part, text, url }, window, cx);
    }

    /// The box that asks for the language of a block of code.
    pub fn ask_code(&mut self, field: Entity<TextInput>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((part, language)) = field.read(cx).code_here() else { return };
        let language = self.box_field(t("own_a_language_for_example"), &language, window, cx);
        self.ask(Dialog::Code { field, part, language }, window, cx);
    }

    pub fn put_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Code { field, part, language }) = &self.dialog else { return };
        let (field, part) = (field.clone(), part.clone());
        let language = language.read(cx).text().trim().to_lowercase();
        self.close_dialog(window, cx);
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.put_code(part, language, cx));
        cx.notify();
    }

    /// The box is done, if the address is good.
    pub fn put_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Link { field, part, text, url }) = &self.dialog else { return };
        let (field, part) = (field.clone(), part.clone());
        let (text, url) = (text.read(cx).text().to_string(), url.read(cx).text().to_string());
        let Some(url) = address(&url) else {
            self.notify_user(t("own_check_the_address_of").into(), cx);
            return;
        };
        let text = if text.trim().is_empty() { url.clone() } else { text };
        self.close_dialog(window, cx);
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.put_link(part, &text, url, cx));
        cx.notify();
    }
}

/// Whether a kind of formatting takes whole lines.
pub fn is_block(kind: &Kind) -> bool {
    matches!(kind, Kind::Quote(_) | Kind::Pre(_))
}

/// Puts formatting on a part of a text, or takes it off when all of it has it.
pub fn toggle(entities: &mut Vec<Part>, part: &std::ops::Range<usize>, kind: Kind) {
    let there = entities.iter().any(|entity| {
        entity.kind == kind && entity.range.start <= part.start && entity.range.end >= part.end
    });
    if there {
        written::remove(entities, part, |other| *other == kind);
        return;
    }
    // Code has no other formatting in Telegram, but it may stand in a quote.
    written::remove(entities, part, |other| match &kind {
        Kind::Pre(_) => true,
        Kind::Code => !matches!(other, Kind::Quote(_)),
        Kind::Quote(_) => matches!(other, Kind::Pre(_)),
        _ => matches!(other, Kind::Code | Kind::Pre(_)),
    });
    written::add(entities, part, kind);
}

/// The text with a link in place of a part of it.
pub fn linked(old: &Written, part: std::ops::Range<usize>, text: &str, url: String) -> Written {
    let mut new = old.clone();
    if old.text[part.clone()] != *text {
        new.text.replace_range(part.clone(), text);
        written::replace(&mut new.entities, &part, text.len());
    }
    let part = part.start..part.start + text.len();
    written::remove(&mut new.entities, &part, |other| matches!(other, Kind::Code | Kind::Pre(_)));
    written::add(&mut new.entities, &part, Kind::Link(Link::Hidden(url)));
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_stands_alone() {
        let mut entities = Vec::new();
        toggle(&mut entities, &(0..8), Kind::Bold);
        toggle(&mut entities, &(0..8), Kind::Italic);
        assert_eq!(entities.len(), 2);
        toggle(&mut entities, &(2..4), Kind::Code);
        assert!(written::covered(&entities, &(2..4), &Kind::Code));
        assert!(!written::covered(&entities, &(2..4), &Kind::Bold));
        toggle(&mut entities, &(2..4), Kind::Code);
        assert!(!entities.iter().any(|entity| entity.kind == Kind::Code));
    }

    #[test]
    fn quotes_change_and_keep_what_is_inside() {
        let mut entities = Vec::new();
        toggle(&mut entities, &(0..8), Kind::Quote(false));
        toggle(&mut entities, &(2..4), Kind::Code);
        assert_eq!(entities.len(), 2);
        // Folding it is a change, not taking it off.
        toggle(&mut entities, &(0..8), Kind::Quote(true));
        assert!(entities.iter().any(|entity| entity.kind == Kind::Quote(true)));
        assert!(!entities.iter().any(|entity| entity.kind == Kind::Quote(false)));
        toggle(&mut entities, &(0..8), Kind::Quote(true));
        assert_eq!(entities.len(), 1);
        toggle(&mut entities, &(0..8), Kind::Pre("c".into()));
        assert_eq!(entities, [Part { range: 0..8, kind: Kind::Pre("c".into()) }]);
    }

    #[test]
    fn links_replace_words() {
        let old = Written::from("смотри тут".to_string());
        let part = "смотри ".len()..old.text.len();
        let new = linked(&old, part, "здесь", "https://example.com".into());
        assert_eq!(new.text, "смотри здесь");
        assert_eq!(&new.text[new.entities[0].range.clone()], "здесь");
        assert_eq!(address("example.com").as_deref(), Some("http://example.com"));
        assert_eq!(address("javascript:alert(1)"), None);
        assert!(address("tg://resolve?domain=a").is_some());
    }
}
