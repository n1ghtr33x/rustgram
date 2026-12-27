//! The list of contacts, and adding someone by the phone number.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::{InputEvent, TextInput},
    people::profile::Person,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums::ImportedContacts, functions, types};

#[derive(Clone)]
pub struct Contacts {
    find: Entity<TextInput>,
    /// Name, last name and phone number of someone new
    new: Option<[Entity<TextInput>; 3]>,
}

/// Only the digits, if there can be a phone number in the text.
fn phone(text: &str) -> Option<String> {
    let allowed = |ch: char| ch.is_ascii_digit() || " +-()".contains(ch);
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    (text.trim().chars().all(allowed) && (7..=15).contains(&digits.len())).then_some(digits)
}

/// Those who are online first, then by name.
fn sorted<'a>(
    people: impl Iterator<Item = (&'a i64, &'a Person)>,
    query: &str,
) -> Vec<(i64, &'a Person)> {
    let query = query.trim().to_lowercase();
    let name = query.trim_start_matches('@');
    let mut found: Vec<_> = people
        .filter(|(_, person)| person.contact)
        .filter(|(_, person)| {
            person.name.to_lowercase().contains(&query)
                || (!name.is_empty() && person.username.to_lowercase().starts_with(name))
        })
        .map(|(id, person)| (*id, person))
        .collect();
    found.sort_by_key(|(id, person)| (!person.online, person.name.to_lowercase(), *id));
    found
}

impl Rustgram {
    pub fn ask_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let find = cx.new(|cx| TextInput::new("Поиск", cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        let focus = find.focus_handle(cx);
        self.ask(Dialog::Contacts(Contacts { find, new: None }), window, cx);
        window.focus(&focus, cx);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            // The people themselves arrive as updates.
            cx.spawn(async move |this, cx| {
                if let Err(error) = functions::get_contacts(client).await {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                }
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// The main button: from the list to the fields, and then to Telegram.
    pub fn submit_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Contacts(contacts)) = self.dialog.clone() else { return };
        let Some(fields) = contacts.new else {
            let new = [
                self.box_field("Имя", "", window, cx),
                self.box_field("Фамилия", "", window, cx),
                self.box_field("Номер телефона с кодом страны", "", window, cx),
            ];
            window.focus(&new[0].focus_handle(cx), cx);
            self.dialog = Some(Dialog::Contacts(Contacts { find: contacts.find, new: Some(new) }));
            cx.notify();
            return;
        };
        let [first, last, number] =
            fields.map(|field| field.read(cx).text().trim().to_string());
        if first.is_empty() {
            self.notify_user("Впишите имя".into(), cx);
            return;
        }
        let Some(number) = phone(&number) else {
            self.notify_user("Впишите номер целиком, вместе с кодом страны".into(), cx);
            return;
        };
        self.close_dialog(window, cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user("В примере контакты не добавляются".into(), cx);
            return;
        };
        let contact = types::ImportedContact {
            phone_number: number,
            first_name: first.clone(),
            last_name: last,
            note: types::FormattedText::default(),
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = functions::import_contacts(vec![contact], client).await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(ImportedContacts::ImportedContacts(found)) => {
                    match found.user_ids.first().copied().filter(|user| *user != 0) {
                        Some(user) => this.write_to(user, window, cx),
                        None => {
                            this.notify_user(format!("{first}: этого номера нет в Telegram"), cx)
                        }
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    pub fn contacts_box(
        &self,
        contacts: &Contacts,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let dim = c("windowSubTextFg");
        let field = |input: &Entity<TextInput>| {
            div().mb(px(12.)).pb(px(6.)).border_b_1().border_color(c("shadowFg")).child(input.clone())
        };
        if let Some(new) = &contacts.new {
            return ("Новый контакт", div().children(new.iter().map(field)), "Добавить");
        }
        let found = sorted(self.people.iter(), contacts.find.read(cx).text());
        let empty = found.is_empty();
        let rows: Vec<_> = found
            .into_iter()
            .map(|(id, person)| {
                let status = if person.online { "в сети" } else { person.status.as_str() };
                let color = c(if person.online { "windowActiveTextFg" } else { "windowSubTextFg" });
                div()
                    .id(("contact", id as u64))
                    .flex()
                    .items_center()
                    // peerListBoxItem: 56 high, the photo at (16, 7), the name at (74, 9), the status at (74, 30)
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(7.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(avatar(id, &person.name, self.files.get(&person.photo), 42.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&person.name)),
                            )
                            .child(div().mt(px(3.)).truncate().text_color(color).child(status.to_string())),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.write_to(id, window, cx);
                    }))
            })
            .collect();
        let list = div()
            .id("contacts")
            .mx(px(-24.))
            .h(px(380.))
            .overflow_y_scroll()
            .when(empty, |el| {
                el.child(div().px(px(24.)).text_color(dim).child("Никого не нашлось"))
            })
            .children(rows);
        let list = crate::kit::scroll::scrolled("contacts-scroll", list, |bar| bar.solid().edges());
        ("Контакты", div().child(field(&contacts.find)).child(list), "Добавить контакт")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_numbers_are_read() {
        assert_eq!(phone("+7 (900) 000-00-00").as_deref(), Some("79000000000"));
        for text in ["", "123", "позвони 79000000000", "1234567890123456"] {
            assert_eq!(phone(text), None, "{text}");
        }
    }

    #[test]
    fn contacts_are_found_and_sorted() {
        let person = |name: &str, online, contact| Person {
            name: name.into(),
            username: name.to_lowercase(),
            online,
            contact,
            ..Person::default()
        };
        let people = std::collections::BTreeMap::from([
            (1, person("Zoe", true, true)),
            (2, person("Bob", false, true)),
            (3, person("Ann", false, true)),
            (4, person("Eve", true, false)),
        ]);
        let ids = |query| sorted(people.iter(), query).iter().map(|(id, _)| *id).collect::<Vec<_>>();
        assert_eq!(ids(""), [1, 3, 2]);
        assert_eq!(ids("@bo"), [2]);
        assert!(ids("eve").is_empty());
    }
}
