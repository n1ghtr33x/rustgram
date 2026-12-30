//! One's own name, birthday and the like.

use super::*;
use crate::{
    app::hidden,
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf},
    kit::theme::c,
    settings::account::Step,
    telegram::model,
    ui::Rustgram,
};
use gpui::{
    AnyElement, ClipboardItem, Context, Div, Entity, Window, div, px,
};
use std::time::Duration;
use tdlib_rs::{
    enums::{CheckChatUsernameResult, UserFullInfo},
    functions, types,
};

/// How many letters are kept about the user, and with Premium:
/// Data::PremiumLimits::aboutLengthDefault and aboutLengthPremium
const BIO: (i64, i64) = (70, 140);
const LONGEST: &str = "bio_length_max";
/// Ui::EditPeer::kMinUsernameLength and kUsernameCheckTimeout
const SHORTEST: usize = 5;
/// Ui::EditPeer::kMaxUsernameLength
const LONGEST_NAME: usize = 32;
const PAUSE: Duration = Duration::from_millis(200);
/// Data::Birthday::kYearMin
const FIRST_YEAR: i32 = 1875;

/// What is known about the name in the field: UsernameCheckInfo
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum NameCheck {
    /// Nothing is typed, or Telegram has not answered yet.
    #[default]
    Unknown,
    Free,
    /// The words for what is wrong
    Wrong(&'static str),
    /// It can be bought on Fragment.
    Sale,
}

/// What is seen to be wrong with a name before Telegram is asked
fn wrong_name(name: &str) -> Option<&'static str> {
    if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return Some(t("lng_username_bad_symbols"));
    }
    (name.len() < SHORTEST).then(|| t("lng_username_too_short"))
}

/// A field takes no more letters than that: setMaxLength.
pub fn keep_short(field: &Entity<TextInput>, most: usize, cx: &mut Context<Rustgram>) {
    cx.subscribe(field, move |_, field, event, cx| {
        let text = field.read(cx).text();
        if matches!(event, InputEvent::Changed) && text.chars().count() > most {
            let text: String = text.chars().take(most).collect();
            field.update(cx, |field, cx| field.set(&text, cx));
        }
    })
    .detach();
}

/// How many days a month has. Without a year it can be a leap one.
fn month_days(month: i32, year: i32) -> Option<i32> {
    let year = if year == 0 { 2000 } else { year as i64 };
    (1..=12).contains(&month).then(|| crate::messages::dates::shape((year, month as u32)).2 as i32)
}

fn today() -> types::Birthdate {
    let (year, month, day) = model::civil(model::day(model::now()));
    types::Birthdate { day: day as i32, month: month as i32, year: year as i32 }
}

/// The day, the month and the year in the box: EditBirthdayBox. The last of
/// the years is none.
fn birthday_wheels(date: &types::Birthdate, today: &types::Birthdate) -> [Wheel; 3] {
    let years = today.year - FIRST_YEAR + 2;
    let year = if date.year == 0 { years - 1 } else { (date.year - FIRST_YEAR).max(0) };
    let wheel = |count: i32, index: i32| Wheel::new(count as usize, index as usize);
    let mut wheels = [wheel(31, date.day - 1), wheel(12, date.month - 1), wheel(years, year)];
    fit_birthday(&mut wheels, today);
    wheels
}

fn chosen_birthday([day, month, year]: &[Wheel; 3], today: &types::Birthdate) -> types::Birthdate {
    let at = |wheel: &Wheel| wheel.index() as i32;
    let year = Some(FIRST_YEAR + at(year)).filter(|year| *year <= today.year).unwrap_or(0);
    types::Birthdate { day: at(day) + 1, month: at(month) + 1, year }
}

/// Leaves only the days that the month has and that have come already.
fn fit_birthday(wheels: &mut [Wheel; 3], today: &types::Birthdate) {
    let this_year = chosen_birthday(wheels, today).year == today.year;
    wheels[1].fit(if this_year { today.month as usize } else { 12 });
    let chosen = chosen_birthday(wheels, today);
    let days = match this_year && chosen.month == today.month {
        true => today.day,
        false => month_days(chosen.month, chosen.year).unwrap_or(31),
    };
    wheels[0].fit(days as usize);
}

/// A day and a month, with or without a year
pub fn read_birthday(text: &str) -> Option<types::Birthdate> {
    let parts: Vec<i32> = text.split('.').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    let (day, month, year) = match parts[..] {
        [day, month] => (day, month, 0),
        [day, month, year] if (1900..=2100).contains(&year) => (day, month, year),
        _ => return None,
    };
    let last = month_days(month, year)?;
    (1..=last).contains(&day).then_some(types::Birthdate { day, month, year })
}

impl Rustgram {
    pub fn load_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        let mut field = |hint: &'static str, text: &str, tall: bool| {
            let field = cx.new(|cx| {
                let field = TextInput::new(hint, cx);
                if tall { field.multiline() } else { field }
            });
            field.update(cx, |field, cx| field.set(text, cx));
            cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                InputEvent::Submitted => this.save_account(cx),
                _ => cx.notify(),
            })
            .detach();
            field
        };
        let fields = Fields {
            first: field(t("lng_passport_first_name"), &me.first, false),
            last: field(t("lng_passport_last_name"), &me.last, false),
            username: field(t("lng_username_title"), &me.username, false),
            bio: field(t("lng_bio_placeholder"), "", true),
            old_bio: None,
            check: NameCheck::default(),
        };
        cx.subscribe(&fields.username, |this, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                this.check_username(cx);
            }
        })
        .detach();
        keep_short(&fields.username, LONGEST_NAME, cx);
        // It is wrapped, but a new line cannot be begun.
        cx.subscribe(&fields.bio, |_, field, event, cx| {
            let text = field.read(cx).text();
            if matches!(event, InputEvent::Changed) && text.contains('\n') {
                let text = text.replace('\n', " ");
                field.update(cx, |field, cx| field.set(&text, cx));
            }
        })
        .detach();
        let bio = fields.bio.clone();
        self.change_settings(|settings| settings.fields = Some(fields), cx);
        self.load_options(&[LONGEST], cx);
        let put = move |this: &mut Self, text: String, cx: &mut Context<Self>| {
            let fields = this.settings.as_mut().and_then(|settings| settings.fields.as_mut());
            if let Some(fields) = fields.filter(|fields| fields.bio == bio) {
                fields.old_bio = Some(text.clone());
                // What has been typed meanwhile stays.
                if bio.read(cx).text().is_empty() {
                    bio.update(cx, |field, cx| field.set(&text, cx));
                }
            }
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            put(self, "Люблю горы и настолки".into(), cx);
            let date = types::Birthdate { day: 5, month: 3, year: 0 };
            self.change_settings(|s| _ = s.birthday.get_or_insert(Some(date)), cx);
            self.change_settings(|s| _ = s.channel.get_or_insert(0), cx);
            return;
        };
        self.load_rules(Private::Birthday, client, cx);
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

    fn typed_username(&self, cx: &Context<Self>) -> Option<String> {
        let fields = self.settings.as_ref()?.fields.as_ref()?;
        Some(fields.username.read(cx).text().trim().trim_start_matches('@').to_string())
    }

    /// Says whether the name in the field can be had, once the typing stops.
    fn check_username(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.typed_username(cx) else { return };
        let wrong = wrong_name(&name).filter(|_| !name.is_empty());
        let note = |this: &mut Self, check: NameCheck, cx: &mut Context<Self>| {
            let fields = this.settings.as_mut().and_then(|settings| settings.fields.as_mut());
            if let Some(fields) = fields {
                fields.check = check;
                cx.notify();
            }
        };
        note(self, wrong.map_or(NameCheck::Unknown, NameCheck::Wrong), cx);
        if name.is_empty() || wrong.is_some() {
            return;
        }
        let (me, client) = (self.me, self.client());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let same = |this: &Self, cx: &Context<Self>| this.typed_username(cx).as_ref() == Some(&name);
            if !this.update(cx, |this, cx| same(this, cx)).unwrap_or(false) {
                return;
            }
            let found = match client {
                Some(client) => {
                    // Telegram asks for the chat with oneself, which has to be known.
                    let _ = functions::create_private_chat(me, false, client).await;
                    functions::check_chat_username(me, name.clone(), client).await
                }
                None => Ok(match name.to_lowercase().as_str() {
                    "durov" | "telegram" => CheckChatUsernameResult::UsernameOccupied,
                    "rustgram" => CheckChatUsernameResult::UsernamePurchasable,
                    _ => CheckChatUsernameResult::Ok,
                }),
            };
            let _ = this.update(cx, |this, cx| {
                if !same(this, cx) {
                    return;
                }
                let own = this.people.get(&this.me).is_some_and(|me| me.username == name);
                let check = match found {
                    Ok(CheckChatUsernameResult::Ok) => NameCheck::Free,
                    Ok(_) if own => NameCheck::Free,
                    Ok(CheckChatUsernameResult::UsernameInvalid) => NameCheck::Wrong(t("lng_username_invalid")),
                    Ok(CheckChatUsernameResult::UsernameOccupied) => NameCheck::Wrong(t("lng_username_occupied")),
                    Ok(CheckChatUsernameResult::UsernamePurchasable) => NameCheck::Sale,
                    // The other answers are about groups.
                    Ok(_) => NameCheck::Unknown,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        NameCheck::Unknown
                    }
                };
                note(this, check, cx);
            });
        })
        .detach();
    }

    /// How many letters more fit in the lines about the user
    fn bio_left(&self, cx: &Context<Self>) -> i64 {
        let Some(settings) = &self.settings else { return 0 };
        let usual = if self.may_have_status() { BIO.1 } else { BIO.0 };
        let typed = settings.fields.as_ref().map_or(0, |fields| fields.bio.read(cx).text().trim().chars().count());
        settings.number(LONGEST, usual) - typed as i64
    }

    /// Nothing in the fields is known to be refused.
    fn may_save_account(&self, cx: &Context<Self>) -> bool {
        let check = self.settings.as_ref().and_then(|settings| settings.fields.as_ref()).map(|fields| fields.check);
        self.bio_left(cx) >= 0 && !matches!(check, Some(NameCheck::Wrong(_) | NameCheck::Sale))
    }

    /// The fields with what they would change, if they differ from what is there.
    pub fn account_changes(&self, cx: &Context<Self>) -> Option<AccountChanges> {
        let fields = self.settings.as_ref()?.fields.as_ref()?;
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        let text = |field: &Entity<TextInput>| field.read(cx).text().trim().to_string();
        let (first, last) = (text(&fields.first), text(&fields.last));
        let username = self.typed_username(cx)?;
        let bio = text(&fields.bio);
        let changes = AccountChanges {
            name: ((&first, &last) != (&me.first, &me.last)).then_some((first, last)),
            username: (username != me.username).then_some(username),
            // Until the old one is known, an empty field does not mean that it goes.
            bio: fields.old_bio.as_ref().map_or(!bio.is_empty(), |old| *old != bio).then_some(bio),
        };
        (changes != AccountChanges::default()).then_some(changes)
    }

    pub fn save_account(&mut self, cx: &mut Context<Self>) {
        let Some(changes) = self.account_changes(cx).filter(|_| self.may_save_account(cx)) else { return };
        if changes.name.as_ref().is_some_and(|(first, _)| first.is_empty()) {
            self.notify_user(t("own_enter_a_name_2").into(), cx);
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
            self.notify_user(t("own_saved").into(), cx);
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
                Ok(()) => this.notify_user(t("own_saved").into(), cx),
                Err(error) => this.settings_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn log_out(&mut self, cx: &mut Context<Self>) {
        match self.td.as_ref().map(|td| td.client) {
            Some(client) => {
                self.attempt(t("own_could_not_log_out_2"), cx, functions::log_out(client));
                self.settings = None;
            }
            None => self.notify_user(t("own_these_chats_are_made").into(), cx),
        }
    }

    pub fn ask_birthday(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.settings.as_ref().and_then(|settings| settings.birthday.clone().flatten());
        let today = today();
        // Without a date the box starts with this day of no year.
        let old = old.unwrap_or_else(|| types::Birthdate { year: 0, ..today.clone() });
        self.ask_form(Step::Birthday { wheels: birthday_wheels(&old, &today) }, window, cx);
    }

    /// The wheels, and the button that takes the date away
    pub fn birthday_box(&self, all: &[Wheel; 3], cx: &mut Context<Self>) -> Div {
        let [day, month, year] = all;
        let last = today().year - FIRST_YEAR + 1;
        let drums = wheels(vec![
            self.wheel(0, 0.25, day, |i| (i + 1).to_string(), cx),
            self.wheel(1, 0.5, month, |i| tf(&format!("lng_month{}", i + 1), &[]), cx),
            self.wheel(
                2,
                0.25,
                year,
                move |i| if i as i32 == last { "\u{2014}".into() } else { (FIRST_YEAR + i as i32).to_string() },
                cx,
            ),
        ]);
        let known = self.settings.as_ref().is_some_and(|settings| matches!(settings.birthday, Some(Some(_))));
        let reset = cx.listener(|this, _, window, cx| {
            this.close_dialog(window, cx);
            this.set_birthday(None, cx)
        });
        let reset = row_link(t("lng_settings_birthday_reset"), reset).text_color(c("attentionButtonFg"));
        div().child(drums).when(known, |el| el.child(div().mt(px(12.)).flex().child(reset)))
    }

    /// After a wheel has moved
    pub fn birthday_turned(wheels: &mut [Wheel; 3]) {
        fit_birthday(wheels, &today());
    }

    pub fn birthday_chosen(wheels: &[Wheel; 3]) -> types::Birthdate {
        chosen_birthday(wheels, &today())
    }

    pub fn set_birthday(&mut self, new: Option<types::Birthdate>, cx: &mut Context<Self>) {
        let mut old = None;
        self.change_settings(|settings| old = settings.birthday.replace(new.clone()), cx);
        let Some(client) = self.client() else {
            return self.notify_user(t("lng_settings_birthday_saved").into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let done = functions::set_birthdate(new, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.notify_user(t("lng_settings_birthday_saved").into(), cx),
                Err(error) => {
                    this.change_settings(|settings| settings.birthday = old, cx);
                    this.settings_failed(error, cx);
                }
            });
        })
        .detach();
    }

    pub fn account_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(fields) = &settings.fields else { return Vec::new() };
        let field = |label: &'static str, input: &Entity<TextInput>, left: Option<i64>| {
            // settingsBioCountdown
            let left = left.map(|left| {
                let color = c(if left < 0 { "boxTextFgError" } else { "windowSubTextFg" });
                div().text_color(color).child(left.to_string())
            });
            div()
                .flex_none()
                .px(px(22.))
                .pt(px(14.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(div().text_color(c("windowActiveTextFg")).child(label))
                        .children(left),
                )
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
        let may_save = self.account_changes(cx).is_some() && self.may_save_account(cx);
        let save = crate::ui::active_button("account-save", t("lng_ai_compose_tone_save"))
            .when(!may_save, |el| el.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| this.save_account(cx)));
        let id = self.me;
        let me = self.people.get(&self.me).map(|me| me.username.clone()).unwrap_or_default();
        let typed = self.typed_username(cx).unwrap_or_default();
        let said = |text: &'static str, color: &str| note(text).pb_0().text_color(c(color)).into_any_element();
        let check = match fields.check {
            NameCheck::Free => Some(said(t("lng_username_available"), "boxTextFgGood")),
            NameCheck::Wrong(why) => Some(said(why, "boxTextFgError")),
            NameCheck::Sale => {
                let link = t("lng_username_purchase_available_link");
                let words = tf("lng_username_purchase_available", &[("link", link)]);
                let url = format!("https://fragment.com/username/{typed}");
                let open = cx.listener(move |this, _, _, cx| this.open_address(&url, cx));
                Some(note_link("username-sale", words, link, open).pb_0().into_any_element())
            }
            NameCheck::Unknown if typed.is_empty() || typed == me => None,
            NameCheck::Unknown => Some(said(t("lng_username_choose"), "windowSubTextFg")),
        };
        let about = format!("{}\n\n{}", t("lng_username_description1"), t("lng_username_description2"));
        let link = (!me.is_empty()).then(|| {
            let link = format!("https://t.me/{me}");
            let words = format!("{}\n{link}", t("lng_username_link"));
            let copied = link.clone();
            let copy = cx.listener(move |this, _, _, cx| {
                hidden::copy(cx, ClipboardItem::new_string(copied.clone()));
                this.notify_user(t("lng_username_copied").into(), cx)
            });
            note_link("username-link", words, &link, copy).into_any_element()
        });
        let to_rule = |this: &mut Self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
            this.turn_to(Page::Rule(Private::Birthday), window, cx)
        };
        let only = |rule: &Access| [true, false].iter().all(|allow| *rule.exceptions(*allow) == Exceptions::default());
        let (who, link_word) = match settings.rules.get(&Private::Birthday) {
            Some(rule) if rule.who == Who::Contacts && only(rule) => ("lng_settings_birthday_contacts", t("lng_settings_birthday_contacts_link")),
            _ => ("lng_settings_birthday_about", t("lng_settings_birthday_about_link")),
        };
        let who = note_link("birthday-who", tf(who, &[("link", link_word)]), link_word, cx.listener(to_rule));
        let mut body = self.picture_rows(cx);
        body.extend([
            field(t("lng_passport_first_name"), &fields.first, None),
            field(t("lng_passport_last_name"), &fields.last, None),
            field(t("lng_bio_placeholder"), &fields.bio, Some(self.bio_left(cx))),
            note(t("lng_settings_about_bio")).pt(px(8.)).pb_0().into_any_element(),
            field(t("lng_username_title"), &fields.username, None),
        ]);
        body.extend(check);
        body.push(note(crate::kit::emoji::rich(&about)).pt(px(8.)).into_any_element());
        body.extend(link);
        body.extend([
            div().flex_none().px(px(22.)).pb(px(16.)).child(save).into_any_element(),
            gap().into_any_element(),
            row(
                "account-birthday",
                t("lng_settings_birthday_label"),
                match &settings.birthday {
                    None => "...".into(),
                    Some(None) => t("lng_settings_birthday_add").into(),
                    Some(Some(date)) => crate::telegram::td::birthday(date),
                },
            )
            .when(settings.birthday.is_some(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_birthday(window, cx)))
            })
            .into_any_element(),
            who.into_any_element(),
            gap().into_any_element(),
            row("account-names", t("own_usernames"), self.names.active.len().to_string())
                .when(!self.names.many(), |el| el.hidden())
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::Names, window, cx)))
                .into_any_element(),
            row(
                "account-status",
                t("lng_profile_bot_emoji_status_access"),
                if self.may_have_status() { t("lng_folder_archive_select") } else { t("own_premium_is_needed") }.into(),
            )
            .when(self.may_have_status(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_status(window, cx)))
            })
            .into_any_element(),
            row(
                "account-color",
                t("lng_settings_theme_name_color"),
                if self.may_have_status() { t("lng_folder_archive_select") } else { t("own_premium_is_needed") }.into(),
            )
            .when(self.may_have_status(), |el| {
                el.on_click(cx.listener(|this, _, window, cx| this.ask_color(window, cx)))
            })
            .into_any_element(),
            row(
                "account-channel",
                t("lng_settings_channel_label"),
                match settings.channel {
                    None => "...".into(),
                    Some(0) => t("own_not_shown").into(),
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
            danger("account-exit", t("own_log_out_of_the_account"))
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::LogOut, window, cx)))
                .into_any_element(),
        ]);
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_looked_at_before_it_is_asked_about() {
        assert_eq!(wrong_name("marta_92"), None);
        assert_eq!(wrong_name("mar"), Some(t("lng_username_too_short")));
        for name in ["марта", "marta 92", "ma-rta", "mar@ta"] {
            assert_eq!(wrong_name(name), Some(t("lng_username_bad_symbols")), "{name}");
        }
    }

    #[test]
    fn the_wheels_have_only_days_that_were() {
        let date = |day, month, year| types::Birthdate { day, month, year };
        let today = date(14, 2, 2026);
        let read = |wheels: &[Wheel; 3]| {
            let date = chosen_birthday(wheels, &today);
            (date.day, date.month, date.year)
        };
        for (day, month, year) in [(5, 3, 0), (29, 2, 2000), (31, 12, 1875), (14, 2, 2026)] {
            assert_eq!(read(&birthday_wheels(&date(day, month, year), &today)), (day, month, year));
        }
        // The 31st becomes the last day of a shorter month.
        let mut wheels = birthday_wheels(&date(31, 1, 2001), &today);
        wheels[1].turn(1);
        fit_birthday(&mut wheels, &today);
        assert_eq!(read(&wheels), (28, 2, 2001));
        // And this year ends today.
        let mut wheels = birthday_wheels(&date(31, 12, 2025), &today);
        wheels[2].turn(1);
        fit_birthday(&mut wheels, &today);
        assert_eq!(read(&wheels), (14, 2, 2026));
    }
}
