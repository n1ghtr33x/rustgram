//! The box of this folder: the list of contacts, someone new by the phone
//! number, the name of a contact, and what the other files here ask about.

use crate::kit::lang::say;
use crate::{
    kit::boxes::{Dialog, button, label},
    kit::emoji,
    kit::field::{field, search},
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf, tn},
    kit::theme::c,
    people::{actions::Block, invite::Invite, making::Making, profile::Person, strangers::Stranger},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, Focusable, FontWeight, MouseButton, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{enums, enums::ImportedContacts, functions, types};

/// What the box shows
#[derive(Clone)]
pub enum Contacts {
    All(List),
    /// Name, last name and phone number of someone new, and whether Telegram
    /// is asked already
    New([Entity<TextInput>; 3], bool),
    /// The name that the user has given to a contact
    Name { user: i64, fields: [Entity<TextInput>; 2] },
    /// Whether to take these from the list
    Drop(Vec<i64>),
    Block(Block),
    Stranger(Stranger),
    Making(Making),
    Invite(Invite),
}

impl Contacts {
    /// Which of the boxes it is
    pub fn step(&self) -> impl PartialEq + use<> {
        let making = match self {
            Self::Making(page) => Some(std::mem::discriminant(page)),
            _ => None,
        };
        (std::mem::discriminant(self), making)
    }

    /// The field that filters the list
    pub fn find(&self) -> Option<&Entity<TextInput>> {
        match self {
            Self::All(list) => Some(&list.find),
            Self::Making(Making::People(page)) => Some(&page.find),
            _ => None,
        }
    }

    /// Of the main button: attentionBoxButton under what cannot be taken back
    pub fn color(&self) -> &'static str {
        match self {
            Self::Drop(_) | Self::Block(_) | Self::Stranger(Stranger::Spam { .. }) => "attentionButtonFg",
            _ => "lightButtonFg",
        }
    }
}

#[derive(Clone)]
pub struct List {
    find: Entity<TextInput>,
    /// By name; those who are online go first otherwise
    by_name: bool,
    /// Those that are to be deleted
    chosen: Vec<i64>,
    scale: f32,
}

/// Puts an entry into a list, or takes it out.
pub fn toggle<T: PartialEq>(list: &mut Vec<T>, entry: T) {
    match list.iter().position(|other| *other == entry) {
        Some(at) => drop(list.remove(at)),
        None => list.push(entry),
    }
}

/// Only the digits, if there can be a phone number in the text.
fn phone(text: &str) -> Option<String> {
    let allowed = |ch: char| ch.is_ascii_digit() || " +-()".contains(ch);
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    (text.trim().chars().all(allowed) && (7..=15).contains(&digits.len())).then_some(digits)
}

/// Those who are online first unless `by_name`, then by name.
fn sorted<'a>(
    people: impl Iterator<Item = (&'a i64, &'a Person)>,
    query: &str,
    by_name: bool,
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
    found.sort_by_key(|(id, person)| (!person.online && !by_name, person.name.to_lowercase(), *id));
    found
}

impl Rustgram {
    pub fn ask_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let find = self.people_field(t("lng_participant_filter"), cx);
        let focus = find.focus_handle(cx);
        let list = List { find, by_name: false, chosen: Vec::new(), scale: window.scale_factor() };
        self.ask(Dialog::Contacts(Contacts::All(list)), window, cx);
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

    /// A field that filters a list as it is written in
    pub fn people_field(&self, hint: &'static str, cx: &mut Context<Self>) -> Entity<TextInput> {
        let find = cx.new(|cx| TextInput::new(hint, cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        find
    }

    /// The page of the open box, to be changed
    pub fn contacts_page(&mut self) -> Option<&mut Contacts> {
        self.open_box(|dialog| match dialog {
            Dialog::Contacts(contacts) => Some(contacts),
            _ => None,
        })
    }

    fn contacts_list(&mut self, change: impl FnOnce(&mut List), cx: &mut Context<Self>) {
        if let Some(Contacts::All(list)) = self.contacts_page() {
            change(list);
        }
        cx.notify();
    }

    /// EditContactBox for somebody who is a contact already
    pub fn ask_contact_name(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.people.get(&user).cloned().unwrap_or_default();
        let fields = [
            self.box_field(t("lng_signup_firstname"), &person.first, window, cx),
            self.box_field(t("lng_signup_lastname"), &person.last, window, cx),
        ];
        let focus = fields[0].focus_handle(cx);
        self.ask(Dialog::Contacts(Contacts::Name { user, fields }), window, cx);
        window.focus(&focus, cx);
    }

    /// The main button of the box
    pub fn submit_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Contacts(contacts)) = self.dialog.clone() else { return };
        match contacts {
            Contacts::All(list) if !list.chosen.is_empty() => {
                self.ask(Dialog::Contacts(Contacts::Drop(list.chosen)), window, cx)
            }
            Contacts::All(_) => {
                let new = [
                    self.box_field(t("lng_signup_firstname"), "", window, cx),
                    self.box_field(t("lng_signup_lastname"), "", window, cx),
                    self.box_field(t("own_phone_number_with_the"), "", window, cx),
                ];
                let focus = new[0].focus_handle(cx);
                self.ask(Dialog::Contacts(Contacts::New(new, false)), window, cx);
                window.focus(&focus, cx);
            }
            Contacts::New(_, true) => {}
            Contacts::New(fields, _) => self.import_contact(fields, window, cx),
            Contacts::Name { user, fields } => self.rename_contact(user, fields, window, cx),
            Contacts::Drop(people) => self.drop_contacts(people, window, cx),
            Contacts::Block(block) => self.do_block(block, window, cx),
            Contacts::Stranger(page) => self.stranger_do(page, window, cx),
            Contacts::Making(page) => self.making_do(page, window, cx),
            Contacts::Invite(invite) => self.invite_join(invite, window, cx),
        }
    }

    fn rename_contact(
        &mut self,
        user: i64,
        fields: [Entity<TextInput>; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [first, last] = fields.map(|field| field.read(cx).text().trim().to_string());
        if first.is_empty() {
            return self.notify_user(t("own_enter_a_name_3").into(), cx);
        }
        self.close_dialog(window, cx);
        let Some(client) = self.client() else {
            let name = format!("{first} {last}").trim().to_string();
            if let Some(person) = self.people.get_mut(&user) {
                (person.first, person.last, person.name) = (first, last, name.clone());
            }
            if let Some(chat) = self.people_chat(user).and_then(|id| self.chat_mut(id)) {
                chat.title = name;
            }
            return cx.notify();
        };
        let phone_number = self.people.get(&user).map(|person| person.phone.clone()).unwrap_or_default();
        self.attempt(t("own_could_not_edit_the"), cx, async move {
            // The note goes along, or Telegram would forget it.
            let enums::UserFullInfo::UserFullInfo(info) = functions::get_user_full_info(user, client).await?;
            let note = info.note.unwrap_or_default();
            let contact = types::ImportedContact { phone_number, first_name: first, last_name: last, note };
            functions::add_contact(user, contact, false, client).await
        });
    }

    fn drop_contacts(&mut self, people: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        self.contacts_list(|list| list.chosen.clear(), cx);
        if let Some(client) = self.client() {
            return self.attempt(t("own_could_not_delete_the_contacts"), cx, functions::remove_contacts(people, client));
        }
        for id in people {
            if let Some(person) = self.people.get_mut(&id) {
                person.contact = false;
            }
        }
    }

    /// Whether the box with this name is still open; marks there whether
    /// Telegram is asked.
    fn contact_waits(&mut self, name: &Entity<TextInput>, busy: bool) -> bool {
        let open = self.open_box(|dialog| match dialog {
            Dialog::Contacts(Contacts::New(fields, busy)) if fields[0] == *name => Some(busy),
            _ => None,
        });
        open.map(|now| *now = busy).is_some()
    }

    fn import_contact(&mut self, fields: [Entity<TextInput>; 3], window: &mut Window, cx: &mut Context<Self>) {
        let name = fields[0].clone();
        let [first, last, number] =
            fields.map(|field| field.read(cx).text().trim().to_string());
        if first.is_empty() {
            self.notify_user(t("own_enter_a_name_3").into(), cx);
            return;
        }
        let Some(number) = phone(&number) else {
            self.notify_user(t("own_enter_the_whole_number").into(), cx);
            return;
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.close_dialog(window, cx);
            self.notify_user(t("own_in_the_example_contacts").into(), cx);
            return;
        };
        self.contact_waits(&name, true);
        let contact = types::ImportedContact {
            phone_number: number,
            first_name: first.clone(),
            last_name: last,
            note: types::FormattedText::default(),
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = functions::import_contacts(vec![contact], client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let waits = this.contact_waits(&name, false);
                match answer {
                    Ok(ImportedContacts::ImportedContacts(found)) => {
                        match found.user_ids.first().copied().filter(|user| *user != 0) {
                            // Who has closed the box is busy with something else.
                            Some(_) if !waits => {}
                            Some(user) => {
                                this.close_boxes(window, cx);
                                this.write_to(user, window, cx)
                            }
                            None => {
                                this.notify_user(say("own_this_number_is_not", &[("first", &first)]), cx)
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                    }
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
        let of = |fields: &[Entity<TextInput>]| div().children(fields.iter().map(field));
        match contacts {
            Contacts::All(list) => self.contacts_all(list, cx),
            Contacts::New(fields, _) => (t("lng_add_contact_button"), of(fields), t("lng_add_contact")),
            Contacts::Name { fields, .. } => (t("lng_edit_contact_title"), of(fields), t("lng_box_done")),
            Contacts::Drop(people) => {
                let words = match people.as_slice() {
                    [one] => tf("lng_sure_delete_contact", &[("contact", &self.chat_name(*one))]),
                    all => tn("lng_sure_delete_contacts", all.len() as i64, &[]),
                };
                ("", label(&words), t("lng_box_delete"))
            }
            Contacts::Block(block) => self.block_box(*block, cx),
            Contacts::Stranger(page) => self.stranger_box(page),
            Contacts::Making(page) => self.making_box(page, cx),
            Contacts::Invite(invite) => self.invite_box(invite),
        }
    }

    /// A row of a list of people: peerListBoxItem. 56 high, the photo at
    /// (16, 7), the name at (74, 9), the status at (74, 30).
    pub fn contact_row(&self, id: i64, chosen: bool) -> Stateful<Div> {
        let person = self.people.get(&id).cloned().unwrap_or_default();
        let status = if person.online { t("lng_status_online").into() } else { person.status };
        let color = if person.online { "contactsStatusFgOnline" } else { "contactsStatusFg" };
        div()
            .id(("contact", id as u64))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .px(px(16.))
            .py(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(
                div()
                    .id("photo")
                    .relative()
                    .flex_none()
                    .child(avatar(id, &person.name, self.files.get(&person.photo), 42.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("contactsNameFg"))
                            .child(emoji::text(&person.name)),
                    )
                    .child(div().mt(px(3.)).truncate().text_color(c(color)).child(status)),
            )
            .when(chosen, |el| el.child(crate::groups::manage::mark()))
    }

    fn contacts_all(&self, list: &List, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let found = sorted(self.people.iter(), list.find.read(cx).text(), list.by_name);
        let empty = found.is_empty();
        let choosing = !list.chosen.is_empty();
        let rows: Vec<_> = found
            .into_iter()
            .map(|(id, _)| {
                let ring = self.story_circle(id, 42., false);
                let ringed = ring.is_some() && !choosing;
                self.contact_row(id, list.chosen.contains(&id))
                    // The photo with its ring lies over the plain one.
                    .when_some(ring, |el, ring| {
                        let ring = div().id("ring").absolute().left(px(16.)).top(px(7.)).size(px(42.)).child(ring);
                        el.relative().child(ring.when(ringed, |el| {
                            el.on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_boxes(window, cx);
                                this.watch_ring(id, window, cx);
                            }))
                        }))
                    })
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if choosing || event.modifiers().control {
                            return this.contacts_list(|list| toggle(&mut list.chosen, id), cx);
                        }
                        this.close_boxes(window, cx);
                        this.write_to(id, window, cx);
                    }))
                    // ContactsListController::rowMiddleClicked
                    .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            this.close_boxes(window, cx);
                            this.write_to_apart(id, window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
                        this.contacts_list(|list| toggle(&mut list.chosen, id), cx)
                    }))
            })
            .collect();
        let rows = div()
            .id("contacts")
            .mx(px(-24.))
            .h(px(380.))
            .overflow_y_scroll()
            .when(empty, |el| {
                el.child(div().px(px(24.)).text_color(c("windowSubTextFg")).child(t("lng_contacts_not_found")))
            })
            .children(rows);
        let rows = crate::kit::scroll::scrolled("contacts-scroll", rows, |bar| bar.solid().edges());
        let sort = div()
            .id("contacts-sort")
            // contactsSortButton, in the title
            .absolute()
            .right(px(-24.))
            .top(px(-48.))
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(if list.by_name { "contacts_online" } else { "contacts_alphabet" }, c("boxTitleCloseFg"), list.scale))
            .on_click(cx.listener(|this, _, _, cx| this.contacts_list(|list| list.by_name = !list.by_name, cx)));
        let top = match choosing {
            true => div()
                .h(px(44.))
                .flex()
                .items_center()
                .child(div().flex_1().child(tn("lng_contacts_selected", list.chosen.len() as i64, &[])))
                .child(
                    button("contacts-clear", t("lng_selected_clear"), "lightButtonFg").on_click(
                        cx.listener(|this, _, _, cx| this.contacts_list(|list| list.chosen.clear(), cx)),
                    ),
                ),
            false => div().relative().child(sort).child(div().mx(px(-24.)).child(search(&list.find))),
        };
        let action = if choosing { t("lng_box_delete") } else { t("lng_add_contact_button") };
        (t("lng_contacts_header"), div().child(top).child(rows), action)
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
        let sort = |query, by_name| sorted(people.iter(), query, by_name).iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let ids = |query| sort(query, false);
        assert_eq!(ids(""), [1, 3, 2]);
        assert_eq!(sort("", true), [3, 2, 1]);
        assert_eq!(ids("@bo"), [2]);
        assert!(ids("eve").is_empty());
    }
}
