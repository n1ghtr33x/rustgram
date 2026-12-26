//! One's own name, birthday and the like.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    AnyElement, Context, Entity, Window, div, px,
};
use tdlib_rs::{
    enums::UserFullInfo,
    functions, types,
};

/// A day and a month, with or without a year
pub fn read_birthday(text: &str) -> Option<types::Birthdate> {
    let parts: Vec<i32> = text.split('.').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    let (day, month, year) = match parts[..] {
        [day, month] => (day, month, 0),
        [day, month, year] if (1900..=2100).contains(&year) => (day, month, year),
        _ => return None,
    };
    let leap = year == 0 || (year % 4 == 0 && (year % 100 != 0 || year % 400 == 0));
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=last).contains(&day).then_some(types::Birthdate { day, month, year })
}

impl Rustgram {
    pub fn load_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        let mut field = |hint: &'static str, text: &str| {
            let field = cx.new(|cx| TextInput::new(hint, cx));
            field.update(cx, |field, cx| field.set(text, cx));
            cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                InputEvent::Submitted => this.save_account(cx),
                _ => cx.notify(),
            })
            .detach();
            field
        };
        let fields = Fields {
            first: field("Имя", &me.first),
            last: field("Фамилия", &me.last),
            username: field("Имя пользователя", &me.username),
            bio: field("Пара слов о себе", ""),
            old_bio: None,
        };
        let bio = fields.bio.clone();
        self.change_settings(|settings| settings.fields = Some(fields), cx);
        let put = move |this: &mut Self, text: String, cx: &mut Context<Self>| {
            let fields = this.settings.as_mut().and_then(|settings| settings.fields.as_mut());
            if let Some(fields) = fields.filter(|fields| fields.bio == bio) {
                fields.old_bio = Some(text.clone());
                bio.update(cx, |field, cx| field.set(&text, cx));
            }
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            put(self, "Люблю горы и настолки".into(), cx);
            let date = types::Birthdate { day: 5, month: 3, year: 0 };
            self.change_settings(|s| _ = s.birthday.get_or_insert(Some(date)), cx);
            self.change_settings(|s| _ = s.channel.get_or_insert(0), cx);
            return;
        };
        let me = self.me;
        cx.spawn(async move |this, cx| {
            let found = functions::get_user_full_info(me, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(UserFullInfo::UserFullInfo(info)) => {
                    let date = info.birthdate.clone();
                    this.change_settings(|settings| settings.birthday = Some(date), cx);
                    let channel = info.personal_chat_id;
                    this.change_settings(|settings| settings.channel = Some(channel), cx);
                    put(this, info.bio.map(|bio| bio.text).unwrap_or_default(), cx)
                }
                Err(error) => this.settings_failed(error, cx),
            });
        })
        .detach();
    }

    /// The fields with what they would change, if they differ from what is there.
    pub fn account_changes(&self, cx: &Context<Self>) -> Option<AccountChanges> {
        let fields = self.settings.as_ref()?.fields.as_ref()?;
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        let text = |field: &Entity<TextInput>| field.read(cx).text().trim().to_string();
        let (first, last) = (text(&fields.first), text(&fields.last));
        let username = text(&fields.username).trim_start_matches('@').to_string();
        let bio = text(&fields.bio);
        let changes = AccountChanges {
            name: ((&first, &last) != (&me.first, &me.last)).then_some((first, last)),
            username: (username != me.username).then_some(username),
            // Not before the old one is known, or it would be lost.
            bio: fields.old_bio.as_ref().is_some_and(|old| *old != bio).then_some(bio),
        };
        (changes != AccountChanges::default()).then_some(changes)
    }

    pub fn save_account(&mut self, cx: &mut Context<Self>) {
        let Some(changes) = self.account_changes(cx) else { return };
        if changes.name.as_ref().is_some_and(|(first, _)| first.is_empty()) {
            self.notify_user("Введите имя".into(), cx);
            return;
        }
        let noted = |this: &mut Self, bio: Option<String>, cx: &mut Context<Self>| {
            let fields = this.settings.as_mut().and_then(|settings| settings.fields.as_mut());
            if let (Some(fields), Some(bio)) = (fields, bio) {
                fields.old_bio = Some(bio);
            }
            cx.notify();
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(me) = self.people.get_mut(&self.me) {
                if let Some((first, last)) = changes.name {
                    me.name = format!("{first} {last}").trim().to_string();
                    (me.first, me.last) = (first, last);
                }
                if let Some(username) = changes.username {
                    me.username = username;
                }
            }
            noted(self, changes.bio, cx);
            self.notify_user("Сохранено".into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut result = Ok(());
            if let Some((first, last)) = changes.name {
                result = functions::set_name(first, last, client).await;
            }
            if let (Ok(()), Some(bio)) = (&result, changes.bio) {
                result = functions::set_bio(bio.clone(), client).await;
                if result.is_ok() {
                    let _ = this.update(cx, |this, cx| noted(this, Some(bio), cx));
                }
            }
            if let (Ok(()), Some(username)) = (&result, changes.username) {
                result = functions::set_username(username, client).await;
            }
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.notify_user("Сохранено".into(), cx),
                Err(error) => this.settings_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn log_out(&mut self, cx: &mut Context<Self>) {
        match self.td.as_ref().map(|td| td.client) {
            Some(client) => {
                self.attempt("Не удалось выйти", cx, functions::log_out(client));
                self.settings = None;
            }
            None => self.notify_user("Это выдуманные чаты, выходить не из чего".into(), cx),
        }
    }

    pub fn ask_birthday(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.settings.as_ref().and_then(|settings| settings.birthday.clone().flatten());
        let old = old.map(|date| match date.year {
            0 => format!("{:02}.{:02}", date.day, date.month),
            year => format!("{:02}.{:02}.{year}", date.day, date.month),
        });
        let date = self.box_field("ДД.ММ.ГГГГ", &old.unwrap_or_default(), window, cx);
        self.ask(Dialog::Birthday { date }, window, cx);
    }

    pub fn save_birthday(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Birthday { date }) = &self.dialog else { return };
        let text = date.read(cx).text().trim().to_string();
        let new = if text.is_empty() { None } else { read_birthday(&text) };
        if new.is_none() && !text.is_empty() {
            return self.notify_user("Такой даты нет. Впишите день и месяц, например 05.03".into(), cx);
        }
        self.close_dialog(window, cx);
        let mut old = None;
        self.change_settings(|settings| old = settings.birthday.replace(new.clone()), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_birthdate(new, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.birthday = old, cx);
                    this.settings_failed(error, cx);
                });
            }
        })
        .detach();
    }

    pub fn account_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(fields) = &settings.fields else { return Vec::new() };
        let field = |label: &'static str, input: &Entity<TextInput>| {
            div()
                .flex_none()
                .px(px(22.))
                .pt(px(14.))
                .child(div().text_color(c("windowActiveTextFg")).child(label))
                .child(
                    div()
                        .pt(px(4.))
                        .pb(px(6.))
                        .border_b_1()
                        .border_color(c("inputBorderFg"))
                        .child(input.clone()),
                )
                .into_any_element()
        };
        let may_save = self.account_changes(cx).is_some();
        let save = crate::ui::active_button("account-save", "Сохранить")
            .when(!may_save, |el| el.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| this.save_account(cx)));
        let id = self.me;
        let mut body = self.picture_rows(cx);
        body.extend([
            field("Имя", &fields.first),
            field("Фамилия", &fields.last),
            field("О себе", &fields.bio),
            field("Имя пользователя", &fields.username),
            note("По имени пользователя вас можно найти без номера телефона. Пустое поле его убирает.")
                .pt(px(8.))
                .into_any_element(),
            div().flex_none().px(px(22.)).pb(px(16.)).child(save).into_any_element(),
            gap().into_any_element(),
            row(
                "account-birthday",
                "День рождения",
                match &settings.birthday {
                    None => "...".into(),
                    Some(None) => "Не указан".into(),
                    Some(Some(date)) => crate::telegram::td::birthday(date),
                },
            )
            .when(settings.birthday.is_some(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_birthday(window, cx)))
            })
            .into_any_element(),
            row("account-names", "Имена пользователя", self.names.active.len().to_string())
                .when(!self.names.many(), |el| el.hidden())
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::Names, window, cx)))
                .into_any_element(),
            row(
                "account-status",
                "Эмодзи-статус",
                if self.may_have_status() { "Выбрать" } else { "Нужен Premium" }.into(),
            )
            .when(self.may_have_status(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_status(window, cx)))
            })
            .into_any_element(),
            row(
                "account-color",
                "Цвет имени",
                if self.may_have_status() { "Выбрать" } else { "Нужен Premium" }.into(),
            )
            .when(self.may_have_status(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_color(window, cx)))
            })
            .into_any_element(),
            row(
                "account-channel",
                "Личный канал",
                match settings.channel {
                    None => "...".into(),
                    Some(0) => "Не показан".into(),
                    Some(id) => self.chat_name(id),
                },
            )
            .when(settings.channel.is_some(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_own_channel(window, cx)))
            })
            .into_any_element(),
            row("account-id", "ID", id.to_string())
                .on_click(cx.listener(move |this, _, _, cx| this.copy_text(id.to_string(), cx)))
                .into_any_element(),
            gap().into_any_element(),
            danger("account-exit", "Выйти из аккаунта")
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::LogOut, window, cx)))
                .into_any_element(),
        ]);
        body
    }
}
