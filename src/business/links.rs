//! Short links that open a chat with the company and put words into the field
//! of whoever follows them: settings_chat_links.cpp and api_chat_links.cpp

use super::{Area, Ask, Menu, explained, recipients::round};
use crate::{
    kit::{
        boxes::{Dialog, label},
        emoji,
        field::field,
        input::{InputEvent, TextInput},
        lang::{t, tf, tn},
        theme::c,
    },
    settings::window::{gap, note, note_links, person_row, plain_row},
    telegram::written::{Written, markdown},
    ui::{Rustgram, menu_item},
};
use gpui::{AnyElement, App, ClickEvent, ClipboardItem, Context, Div, Entity, Focusable, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{BusinessChatLink, BusinessChatLinks},
    functions, types,
};

type Link = types::BusinessChatLink;

#[derive(Default)]
pub struct Links {
    /// The newest one first. Nothing before Telegram has told of them.
    list: Option<Vec<Link>>,
}

/// The box where one is made or changed
#[derive(Clone)]
pub struct Writing {
    /// The link, or nothing for a new one
    old: Option<String>,
    pub text: Entity<TextInput>,
    name: Entity<TextInput>,
    busy: bool,
    error: Option<String>,
}

impl Links {
    /// LinksController::prepare: Telegram has the newest one at the end.
    fn told(&mut self, mut links: Vec<Link>) {
        links.reverse();
        self.list = Some(links);
    }

    /// The link was made, or `old` was changed.
    fn saved(&mut self, old: Option<&str>, link: Link) {
        let list = self.list.get_or_insert_default();
        match list.iter_mut().find(|one| Some(one.link.as_str()) == old) {
            Some(one) => *one = link,
            None => list.insert(0, link),
        }
    }
}

impl Writing {
    pub fn title(&self) -> &'static str {
        t(if self.old.is_some() { "lng_chat_link_edit_title" } else { "lng_chat_link_new_title" })
    }

    /// What is written now: the words and the name
    fn words(&self, cx: &App) -> (types::FormattedText, String) {
        (self.text.read(cx).written().trim().write(), self.name.read(cx).text().trim().into())
    }
}

/// Row::generateName
fn name(link: &Link) -> String {
    match link.title.as_str() {
        "" => link.link.trim_start_matches("https://").into(),
        title => title.into(),
    }
}

/// ComputeClicks
fn clicks(link: &Link) -> String {
    match link.view_count {
        0 => t("lng_chat_links_no_clicks").into(),
        count => tn("lng_chat_links_clicks", count as i64, &[]),
    }
}

impl Rustgram {
    pub fn business_want_links(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_business_chat_links(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(BusinessChatLinks::BusinessChatLinks(found)) => this.business_links_told(found.links, cx),
                Err(error) if this.business.links.list.is_some() => this.notify_user(explained(&error), cx),
                Err(error) => this.business_failed(explained(&error), cx),
            });
        })
        .detach();
    }

    pub fn business_links_told(&mut self, links: Vec<Link>, cx: &mut Context<Self>) {
        self.business.links.told(links);
        cx.notify();
    }

    pub fn business_links_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(links) = &self.business.links.list else { return self.business_waiting(Area::Links, cx) };
        let mut rows = vec![note(t("lng_chat_links_about")).pt(px(14.)).into_any_element()];
        let most = self.business_most("business_chat_link_count_max", 100);
        if (links.len() as i64) < most {
            rows.push(
                plain_row("business-link-new")
                    .justify_start()
                    .text_color(c("windowActiveTextFg"))
                    .child(round("settings_add", 24.))
                    .child(t("lng_chat_links_create_link"))
                    .on_click(cx.listener(|this, _, window, cx| this.business_ask_link(None, window, cx)))
                    .into_any_element(),
            );
        }
        if !links.is_empty() {
            rows.push(gap().into_any_element());
        }
        for (at, link) in links.iter().enumerate() {
            let url = link.link.clone();
            let menu = move |this: &mut Self, at, cx: &mut Context<Self>| {
                this.business_menu_at(Menu::Link(url.clone()), at, cx)
            };
            let other = menu.clone();
            let count = div().flex_none().text_color(c("windowSubTextFg")).child(clicks(link));
            let words = link.text.text.lines().next().unwrap_or_default();
            rows.push(
                person_row(format!("business-link-{at}"), round("settings_business_links", 36.), &name(link), words)
                    .child(count)
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| menu(this, event.position(), cx)))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| other(this, event.position, cx)),
                    )
                    .into_any_element(),
            );
        }
        rows.push(gap().into_any_element());
        rows.push(self.business_own_links(cx));
        rows
    }

    /// The plain links to the user, which are there without any of this
    fn business_own_links(&self, cx: &mut Context<Self>) -> AnyElement {
        let phone = self.people.get(&self.me).map(|me| format!("t.me/+{}", me.phone.trim_start_matches('+')));
        let phone = phone.filter(|phone| !phone.ends_with('+'));
        let names = self.names.active.first().map(|name| format!("t.me/{name}"));
        let links: Vec<_> = names.into_iter().chain(phone).collect();
        let words = match links.as_slice() {
            [] => return div().into_any_element(),
            [one] => one.clone(),
            [name, phone, ..] => tf("lng_chat_links_footer_both", &[("username", name), ("link", phone)]),
        };
        let words = tf("lng_chat_links_footer", &[("links", &words)]);
        let shown: Vec<_> = links.iter().map(String::as_str).collect();
        let view = cx.entity();
        note_links("business-own-links", words, &shown, {
            let links = links.clone();
            move |at, _, cx| view.update(cx, |this, cx| this.business_copy_link(&format!("https://{}", links[at]), cx))
        })
        .into_any_element()
    }

    fn business_copy_link(&mut self, link: &str, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(link.into()));
        self.notify_user(t("lng_chat_link_copied").into(), cx);
    }

    /// LinksController::createRowContextMenu
    pub fn business_link_menu(&self, link: &str, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        type Press = fn(&mut Rustgram, String, &mut Window, &mut Context<Rustgram>);
        let entries: [(&str, &str, &str, Press); 5] = [
            ("business-link-copy", "menu_copy", "lng_group_invite_context_copy", |this, link, _, cx| {
                this.business_copy_link(&link, cx)
            }),
            ("business-link-share", "menu_share", "lng_group_invite_context_share", |this, link, window, cx| {
                this.ask(Dialog::SendText(Written::new(link, &[])), window, cx)
            }),
            ("business-link-qr", "menu_qr_code", "lng_group_invite_context_qr", |this, link, window, cx| {
                this.ask(Dialog::Qr(link), window, cx)
            }),
            ("business-link-edit", "menu_edit", "lng_group_invite_context_edit", |this, link, window, cx| {
                this.business_ask_link(Some(link), window, cx)
            }),
            ("business-link-delete", "menu_delete", "lng_group_invite_context_delete", |this, link, window, cx| {
                this.ask(Dialog::Business(Box::new(Ask::DeleteLink(link))), window, cx)
            }),
        ];
        entries
            .map(|(id, icon, label, press)| {
                let link = link.to_string();
                menu_item(id, icon, t(label), scale).on_click(cx.listener(move |this, _, window, cx| {
                    this.business_menu_shut(cx);
                    press(this, link.clone(), window, cx)
                }))
            })
            .into()
    }

    /// EditChatLinkBox
    fn business_ask_link(&mut self, old: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let known = self.business.links.list.iter().flatten().find(|link| Some(&link.link) == old.as_ref()).cloned();
        let title = known.as_ref().map(|link| link.title.clone()).unwrap_or_default();
        let name = self.box_field(t("lng_chat_link_name"), &title, window, cx);
        let text = cx.new(|cx| TextInput::new(t("lng_chat_link_placeholder"), cx).multiline().rich());
        if let Some(link) = &known {
            text.update(cx, |field, cx| field.put(&Written::read(&link.text), cx));
        }
        let next = name.clone();
        cx.subscribe_in(&text, window, move |_, _, event, window, cx| match event {
            InputEvent::Submitted => window.focus(&next.focus_handle(cx), cx),
            _ => cx.notify(),
        })
        .detach();
        let writing = Writing { old, text, name, busy: false, error: None };
        self.ask(Dialog::Business(Box::new(Ask::Link(writing))), window, cx);
    }

    pub fn business_link_box(&self, writing: &Writing) -> Div {
        div()
            .child(label(t("lng_chat_link_description")))
            .child(div().mt(px(10.)).child(field(&writing.text)))
            .child(div().mt(px(10.)).child(field(&writing.name)))
            .children(writing.error.as_ref().map(|error| {
                div().mt(px(8.)).text_color(c("boxTextFgError")).line_height(px(18.)).child(emoji::text(error))
            }))
    }

    /// The button of the box. What is written stays there until Telegram has it.
    pub fn business_link_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(Ask::Link(writing)) = self.business_ask() else { return };
        if std::mem::replace(&mut writing.busy, client.is_some()) {
            return;
        }
        writing.error = None;
        // The answer finds the box by its field: there may be another one by then.
        let (old, field, sent) = (writing.old.clone(), writing.text.clone(), writing.words(cx));
        let (text, title) = sent.clone();
        let Some(client) = client else {
            let number = self.business.links.list.as_ref().map_or(0, Vec::len);
            let link = old.clone().unwrap_or_else(|| format!("https://t.me/m/example{number}"));
            let clicks = self.business.links.list.iter().flatten().find(|one| one.link == link).map_or(0, |one| one.view_count);
            return self.business_link_saved(old, (field, sent), Ok(Link { link, text, title, view_count: clicks }), window, cx);
        };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut text = text;
            markdown(&mut text, client).await;
            let info = types::InputBusinessChatLink { text, title };
            let result = match &old {
                Some(link) => functions::edit_business_chat_link(link.clone(), info, client).await,
                None => functions::create_business_chat_link(info, client).await,
            };
            let result = result.map(|BusinessChatLink::BusinessChatLink(link)| link);
            let _ = this.update_in(cx, |this, window, cx| this.business_link_saved(old, (field, sent), result, window, cx));
        })
        .detach();
    }

    fn business_link_saved(
        &mut self,
        old: Option<String>,
        (field, sent): (Entity<TextInput>, (types::FormattedText, String)),
        result: Result<Link, types::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The box may be closed by now, or be about another link.
        let writing = match self.business_ask() {
            Some(Ask::Link(writing)) if writing.text == field => Some(writing),
            _ => None,
        };
        match result {
            Ok(link) => {
                let done = writing.is_some_and(|writing| {
                    // What was written meanwhile is for the same link.
                    (writing.busy, writing.old) = (false, Some(link.link.clone()));
                    writing.words(cx) == sent
                });
                self.business.links.saved(old.as_deref(), link);
                if done {
                    self.close_dialog(window, cx);
                }
                self.notify_user(t("lng_chat_link_saved").into(), cx);
            }
            Err(error) => {
                let words = explained(&error);
                match writing {
                    Some(writing) => (writing.busy, writing.error) = (false, Some(words)),
                    None => self.notify_user(words, cx),
                }
                // A link may have been made before the line broke.
                self.business_want_links(cx);
            }
        }
        cx.notify();
    }

    pub fn business_link_gone(&mut self, link: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.business.links.list.iter_mut().for_each(|list| list.retain(|one| one.link != link));
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let result = functions::delete_business_chat_link(link.clone(), client).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.business.links.list.iter_mut().for_each(|list| list.retain(|one| one.link != link)),
                    Err(error) => this.notify_user(explained(&error), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_link_stands_first() {
        let link = |link: &str, title: &str| {
            let text = types::FormattedText::default();
            Link { link: link.into(), text, title: title.into(), view_count: 0 }
        };
        let names = |links: &Links| links.list.iter().flatten().map(|link| link.title.clone()).collect::<Vec<_>>();
        let mut links = Links::default();
        links.told(vec![link("a", "old"), link("b", "new")]);
        assert_eq!(names(&links), ["new", "old"]);
        links.saved(None, link("c", "newest"));
        // It changes where it stands.
        links.saved(Some("a"), link("a", "other"));
        assert_eq!(names(&links), ["newest", "new", "other"]);
    }

    #[test]
    fn a_link_is_called_by_its_name_or_by_itself() {
        let text = types::FormattedText::default();
        let mut link = Link { link: "https://t.me/m/abc".into(), text, title: String::new(), view_count: 0 };
        assert_eq!((name(&link).as_str(), clicks(&link).as_str()), ("t.me/m/abc", "0 нажатий"));
        (link.title, link.view_count) = ("Лето".into(), 2);
        assert_eq!((name(&link).as_str(), clicks(&link).as_str()), ("Лето", "2 нажатия"));
    }
}
