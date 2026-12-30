//! Several usernames of the user, and suggesting a birthday to a contact.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    messages::later::small,
    settings::window::{read_birthday, toggle_named},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{functions, types};

/// The usernames of the user: those people see, in order, then the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    pub active: Vec<String>,
    pub idle: Vec<String>,
}

impl Names {
    pub fn read(names: &types::Usernames) -> Self {
        Self { active: names.active_usernames.clone(), idle: names.disabled_usernames.clone() }
    }

    pub fn many(&self) -> bool {
        self.active.len() + self.idle.len() > 1
    }

    pub fn turn(&mut self, name: &str) -> bool {
        if let Some(at) = self.active.iter().position(|known| known == name) {
            let name = self.active.remove(at);
            self.idle.insert(0, name);
            return false;
        }
        if let Some(at) = self.idle.iter().position(|known| known == name) {
            let name = self.idle.remove(at);
            self.active.push(name);
        }
        true
    }

    pub fn first(&mut self, name: &str) {
        if let Some(at) = self.active.iter().position(|known| known == name) {
            self.active[..=at].rotate_right(1);
        }
    }
}

impl Rustgram {
    pub fn names_box(&self, cx: &mut Context<Self>) -> Div {
        let names = &self.names;
        let on = names.active.iter().enumerate().map(|(at, name)| (Some(at), name));
        let all = on.chain(names.idle.iter().map(|name| (None, name)));
        let rows: Vec<_> = all
            .map(|(at, name)| {
                let (turned, raised) = (name.clone(), name.clone());
                let raise = at.is_some_and(|at| at > 0).then(|| {
                    small(format!("raise-{name}"), t("own_make_it_the_first"), "windowActiveTextFg").on_click(
                        cx.listener(move |this, _, _, cx| this.raise_name(&raised, cx)),
                    )
                });
                div()
                    .child(
                        toggle_named(format!("name-{name}"), format!("@{name}"), at.is_some())
                            .on_click(cx.listener(move |this, _, _, cx| this.turn_name(&turned, cx))),
                    )
                    .children(raise.map(|raise| div().px(px(22.)).pb(px(6.)).flex().child(raise)))
            })
            .collect();
        let note = t("own_the_first_name_is");
        div()
            .child(div().mx(px(-24.)).children(rows))
            .child(div().mt(px(8.)).text_color(c("windowSubTextFg")).child(note))
    }

    fn turn_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let old = self.names.clone();
        let on = self.names.turn(name);
        cx.notify();
        let Some(client) = self.client() else { return };
        self.save_names(old, functions::toggle_username_is_active(name.into(), on, client), cx);
    }

    fn raise_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let old = self.names.clone();
        self.names.first(name);
        cx.notify();
        let Some(client) = self.client() else { return };
        let order = self.names.active.clone();
        self.save_names(old, functions::reorder_active_usernames(order, client), cx);
    }

    fn save_names(
        &mut self,
        old: Names,
        request: impl Future<Output = Result<(), types::Error>> + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Err(error) = request.await else { return };
            eprintln!("TDLib: {} {}", error.code, error.message);
            let _ = this.update(cx, |this, cx| {
                this.names = old;
                let text = match error.message.as_str() {
                    "USERNAMES_ACTIVE_TOO_MUCH" => t("own_too_many_names_are").to_string(),
                    message => say("own_it_did_not_work", &[("message", &message)]),
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    pub fn ask_offer_birthday(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        let date = self.box_field(t("own_dd_mm_yyyy"), "", window, cx);
        self.ask(Dialog::OfferBirthday { user, date }, window, cx);
    }

    pub fn offer_birthday(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::OfferBirthday { user, date }) = &self.dialog else { return };
        let (user, text) = (*user, date.read(cx).text().trim().to_string());
        let Some(date) = read_birthday(&text) else {
            return self.notify_user(t("own_there_is_no_such_date").into(), cx);
        };
        self.close_dialog(window, cx);
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::suggest_user_birthdate(user, date, client).await,
                None => Ok(()),
            };
            let text = match done {
                Ok(()) => t("own_the_date_is_suggested").to_string(),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    say("own_it_did_not_work", &[("message", &error.message)])
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_turned_off_and_moved_up() {
        let list = |all: &[&str]| all.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let mut names = Names { active: list(&["a", "b", "c"]), idle: list(&["d"]) };
        names.first("c");
        assert_eq!(names.active, ["c", "a", "b"]);
        assert!(!names.turn("a"));
        assert!(names.turn("d"));
        assert_eq!(names, Names { active: list(&["c", "b", "d"]), idle: list(&["a"]) });
        assert!(names.many());
    }
}
