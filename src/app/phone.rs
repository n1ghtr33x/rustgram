//! The country and the number on the way in: the fields of intro_phone.cpp
//! and special_fields.cpp, and the list of country_select_box.cpp.

use crate::{
    app::login::Login,
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    kit::lang::{self, t},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, Window, div, prelude::*, px};
use std::rc::Rc;
use tdlib_rs::{enums, functions};

/// A country with one of its calling codes: CountrySelectBox::Entry
#[derive(Clone, Debug, PartialEq)]
pub struct Country {
    pub iso: String,
    pub name: String,
    /// Its name in English, which finds it too
    english: String,
    pub code: String,
}

/// The fields of the step beside the number itself
#[derive(Clone)]
pub struct Phone {
    /// `+` and the digits of the country
    pub code: Entity<TextInput>,
    /// The country that was chosen or that the code belongs to
    pub country: Option<Country>,
    countries: Rc<Vec<Country>>,
    /// The digits that are still expected, as dashes behind the number
    pub rest: String,
    /// The cursor is to go to the number when the step is drawn next.
    pub on: bool,
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The countries of the example, with how their numbers are written
const EXAMPLE: [(&str, &str, &str, &str, &str); 12] = [
    ("RU", "Россия", "Russian Federation", "7", "--- --- ----"),
    ("BY", "Беларусь", "Belarus", "375", "-- --- ----"),
    ("BR", "Бразилия", "Brazil", "55", "-- ----- ----"),
    ("GB", "Великобритания", "United Kingdom", "44", "---- ------"),
    ("DE", "Германия", "Germany", "49", ""),
    ("DO", "Доминикана", "Dominican Rep.", "1809", "--- ----"),
    ("DO", "Доминикана", "Dominican Rep.", "1829", "--- ----"),
    ("KZ", "Казахстан", "Kazakhstan", "7", "--- --- -- --"),
    ("CA", "Канада", "Canada", "1", "--- --- ----"),
    ("US", "США", "USA", "1", "--- --- ----"),
    ("UA", "Украина", "Ukraine", "380", "-- --- -- --"),
    ("FR", "Франция", "France", "33", "- -- -- -- --"),
];

fn example() -> Vec<Country> {
    let russian = lang::code() == "ru";
    let country = |(iso, name, english, code, _): (&str, &str, &str, &str, &str)| Country {
        iso: iso.into(),
        name: if russian { name } else { english }.into(),
        english: english.into(),
        code: code.into(),
    };
    EXAMPLE.into_iter().map(country).collect()
}

/// The chosen country under its name in another list
fn renamed(chosen: &mut Option<Country>, countries: &[Country]) {
    let same = |old: &Country| countries.iter().find(|new| (&new.iso, &new.code) == (&old.iso, &old.code)).cloned();
    if let Some(new) = chosen.as_ref().and_then(same) {
        *chosen = Some(new);
    }
}

/// CountryCodeInput::correctValue: the code of a country, and the digits
/// after it that belong to the number already.
fn split(typed: &str, countries: &[Country]) -> (String, String) {
    let known = |code: &str| countries.iter().any(|country| country.code == code);
    let begins = |part: &str| countries.iter().any(|country| country.code.starts_with(part));
    let longest = (1..=typed.len()).rev().find(|end| known(&typed[..*end]));
    match longest {
        // A longer code may still come out of it.
        _ if begins(typed) || typed.is_empty() => (typed.into(), String::new()),
        Some(end) => (typed[..end].into(), typed[end..].into()),
        None => (typed.chars().take(4).collect(), String::new()),
    }
}

/// Puts digits into a number as it is written, where dashes stand for those
/// that are expected. Returns the number and what of it is still missing.
fn written(digits: &str, pattern: &str) -> (String, String) {
    let mut left = digits.chars();
    let mut number = String::new();
    let mut signs = pattern.chars().peekable();
    while let Some(sign) = signs.peek() {
        let place = *sign == '-' || sign.is_ascii_digit();
        if !place {
            // What stands between digits comes with the digit after it.
            let more = left.clone().next().is_some();
            if !more {
                break;
            }
            number.push(*sign);
        } else if let Some(digit) = left.next() {
            number.push(digit);
        } else {
            break;
        }
        signs.next();
    }
    number.extend(left);
    // A figure dash is as wide as a digit.
    let rest = signs.map(|sign| if sign == '-' || sign.is_ascii_digit() { '\u{2012}' } else { sign });
    (number, rest.collect())
}

/// Where the cursor stands after as many digits as before.
fn after(number: &str, count: usize) -> usize {
    let mut found = number.char_indices().filter(|(_, sign)| sign.is_ascii_digit());
    match count {
        0 => 0,
        count => found.nth(count - 1).map_or(number.len(), |(at, _)| at + 1),
    }
}

/// CountrySelectBox::Inner::updateFilter: every word begins a word of the name.
fn found(query: &str, countries: &[Country]) -> Vec<i64> {
    let query = query.to_lowercase();
    let wanted: Vec<&str> = query.split([' ', '-']).filter(|word| !word.is_empty()).collect();
    let fits = |country: &Country| {
        let names = format!("{} {}", country.name, country.english).to_lowercase();
        let words: Vec<&str> = names.split([' ', '-']).collect();
        wanted.iter().all(|word| words.iter().any(|name| name.starts_with(word)))
    };
    let fitting = countries.iter().enumerate().filter(|(_, country)| fits(country));
    fitting.map(|(at, _)| at as i64).collect()
}

impl Rustgram {
    /// The fields around the number, with the countries that Telegram names
    /// and the one that the computer seems to be in.
    pub fn phone_fields(&mut self, cx: &mut Context<Self>) -> Phone {
        let code = cx.new(|cx| TextInput::new("", cx));
        code.update(cx, |field, cx| field.set("+", cx));
        cx.subscribe(&code, |this, field, event, cx| match event {
            InputEvent::Changed => this.phone_code_typed(&field, cx),
            // Enter goes on to the number.
            InputEvent::Submitted => this.phone_focus_number(cx),
            _ => {}
        })
        .detach();
        let mut phone = Phone { code, country: None, countries: Rc::default(), rest: String::new(), on: false };
        if self.client().is_none() {
            phone.countries = Rc::new(example());
            phone.country = phone.countries.first().cloned();
            phone.code.update(cx, |field, cx| field.set("+7", cx));
        }
        // Once the fields are there
        cx.spawn(async move |this, cx| this.update(cx, |this, cx| this.phone_countries(cx))).detach();
        phone
    }

    /// The names of the countries in the language that is on, for the page that
    /// asks for a number. A country that was chosen stays.
    pub fn phone_countries(&mut self, cx: &mut Context<Self>) {
        if self.phone_mut().is_none() {
            return;
        }
        let Some(client) = self.client() else { return self.phone_named(example(), cx) };
        let asked = lang::code();
        cx.spawn(async move |this, cx| {
            let Ok(enums::Countries::Countries(list)) = functions::get_countries(client).await else { return };
            let mut countries: Vec<Country> = Vec::new();
            for info in list.countries.into_iter().filter(|info| !info.is_hidden) {
                countries.extend(info.calling_codes.iter().map(|code| Country {
                    iso: info.country_code.clone(),
                    name: info.name.clone(),
                    english: info.english_name.clone(),
                    code: code.clone(),
                }));
            }
            countries.sort_by(|a, b| a.name.cmp(&b.name));
            let here = match functions::get_country_code(client).await {
                Ok(enums::Text::Text(here)) => here.text,
                Err(_) => String::new(),
            };
            let _ = this.update(cx, |this, cx| {
                // They are asked for once more with every language.
                if lang::code() != asked {
                    return;
                }
                let own = countries.iter().find(|country| country.iso == here).cloned();
                this.phone_named(countries, cx);
                let Some(phone) = this.phone_mut() else { return };
                // Something may have been typed meanwhile.
                let untouched = digits(phone.code.read(cx).text()).is_empty();
                if let Some(own) = own.filter(|_| untouched) {
                    this.phone_choose(own, cx);
                }
            });
        })
        .detach();
    }

    fn phone_named(&mut self, countries: Vec<Country>, cx: &mut Context<Self>) {
        let Some(phone) = self.phone_mut() else { return };
        renamed(&mut phone.country, &countries);
        phone.countries = Rc::new(countries);
        cx.notify();
    }

    fn phone_mut(&mut self) -> Option<&mut Phone> {
        match &mut self.login {
            Some(Login::Entry(entry)) => entry.phone.as_mut(),
            _ => None,
        }
    }

    fn phone_choose(&mut self, country: Country, cx: &mut Context<Self>) {
        let Some(phone) = self.phone_mut() else { return };
        let (field, code) = (phone.code.clone(), format!("+{}", country.code));
        phone.country = Some(country);
        field.update(cx, |field, cx| field.set(&code, cx));
        self.phone_typed(cx);
        cx.notify();
    }

    fn phone_focus_number(&mut self, cx: &mut Context<Self>) {
        if let Some(phone) = self.phone_mut() {
            phone.on = true;
        }
        cx.notify();
    }

    /// The code was typed: what it cannot take goes on into the number.
    fn phone_code_typed(&mut self, field: &Entity<TextInput>, cx: &mut Context<Self>) {
        let typed = digits(field.read(cx).text());
        let Some(Login::Entry(entry)) = &mut self.login else { return };
        let (number, Some(phone)) = (entry.field.clone(), &mut entry.phone) else { return };
        // Nothing is known about codes before the list has come.
        let (code, more) = match phone.countries.is_empty() {
            true => (typed, String::new()),
            false => split(&typed, &phone.countries),
        };
        if phone.country.as_ref().is_none_or(|country| country.code != code) {
            phone.country = phone.countries.iter().find(|country| country.code == code).cloned();
        }
        entry.error = None;
        let text = format!("+{code}");
        if field.read(cx).text() != text {
            let end = text.len();
            field.update(cx, |field, cx| field.rewritten(&text, end, cx));
        }
        if !more.is_empty() {
            let whole = more + &digits(number.read(cx).text());
            number.update(cx, |number, cx| number.set(&whole, cx));
            self.phone_focus_number(cx);
        }
        self.phone_typed(cx);
        cx.notify();
    }

    /// The number is written as it is in its country: PhonePartInput. TDLib
    /// knows how, and the example has a few of the ways itself.
    pub fn phone_typed(&mut self, cx: &mut Context<Self>) {
        let Some(Login::Entry(entry)) = &self.login else { return };
        let Some(phone) = &entry.phone else { return };
        let (code, number) = (digits(phone.code.read(cx).text()), digits(entry.field.read(cx).text()));
        let Some(client) = self.client() else {
            let iso = phone.country.as_ref().map(|country| country.iso.as_str());
            let known = EXAMPLE.iter().find(|known| Some(known.0) == iso);
            return self.phone_write(known.map_or("", |known| known.4), cx);
        };
        cx.spawn(async move |this, cx| {
            let info = functions::get_phone_number_info(format!("{code}{number}"), client).await;
            let Ok(enums::PhoneNumberInfo::PhoneNumberInfo(info)) = info else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(Login::Entry(entry)) = &mut this.login else { return };
                let Some(phone) = &mut entry.phone else { return };
                let now = (digits(phone.code.read(cx).text()), digits(entry.field.read(cx).text()));
                // Another key was pressed meanwhile, or the code is not whole.
                if now != (code, number) || info.country_calling_code != now.0 {
                    return;
                }
                // Countries may share a code, and the number tells which it is.
                let same = |country: &&Country| {
                    country.code == now.0 && info.country.as_ref().is_some_and(|info| info.country_code == country.iso)
                };
                if !now.1.is_empty() && let Some(country) = phone.countries.iter().find(same) {
                    phone.country = Some(country.clone());
                }
                this.phone_write(&info.formatted_phone_number, cx);
            });
        })
        .detach();
    }

    fn phone_write(&mut self, pattern: &str, cx: &mut Context<Self>) {
        let Some(Login::Entry(entry)) = &mut self.login else { return };
        let Some(phone) = &mut entry.phone else { return };
        let field = entry.field.clone();
        let text = field.read(cx).text().to_string();
        let (number, rest) = written(&digits(&text), pattern);
        phone.rest = rest;
        if number != text {
            let cursor = field.read(cx).cursor_alone().unwrap_or(text.len());
            let at = after(&number, digits(&text[..cursor]).len());
            field.update(cx, |field, cx| field.rewritten(&number, at, cx));
        }
        cx.notify();
    }

    pub fn ask_country(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        self.ask(Dialog::Country(find), window, cx);
    }

    pub fn country_box(&self, find: &Entity<TextInput>, cx: &mut Context<Self>) -> Div {
        let countries = match &self.login {
            Some(Login::Entry(entry)) => entry.phone.as_ref().map(|phone| phone.countries.clone()),
            _ => None,
        };
        let countries = countries.unwrap_or_default();
        let targets = found(find.read(cx).text(), &countries);
        let rows = countries.clone();
        let pick = move |this: &mut Self, at: i64, window: &mut Window, cx: &mut Context<Self>| {
            let Some(country) = countries.get(at as usize).cloned() else { return };
            this.close_dialog(window, cx);
            this.phone_choose(country, cx);
            this.phone_focus_number(cx);
        };
        let field = div().pb(px(6.)).mb(px(8.)).border_b_2().border_color(c("activeLineFg")).child(find.clone());
        let list = self.picker_of(targets, t("lng_country_none"), cx, pick, |at, row| {
            let country = &rows[at as usize];
            // countryRowHeight and countryRowPadding
            row.h(px(36.))
                .px(px(22.))
                .gap(px(8.))
                .child(div().min_w_0().truncate().child(country.name.clone()))
                .child(div().flex_none().text_color(c("windowSubTextFg")).child(format!("+{}", country.code)))
        });
        div().child(field).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_lets_go_of_the_digits_of_the_number() {
        let split = |typed| split(typed, &example());
        let pair = |code: &str, more: &str| (code.to_string(), more.to_string());
        assert_eq!(split("38"), pair("38", ""));
        assert_eq!(split("380"), pair("380", ""));
        assert_eq!(split("38050"), pair("380", "50"));
        assert_eq!(split("79"), pair("7", "9"));
        // One, or the first digit of the Dominican Republic
        assert_eq!((split("180"), split("1802")), (pair("180", ""), pair("1", "802")));
        assert_eq!((split(""), split("99999")), (pair("", ""), pair("9999", "")));
    }

    #[test]
    fn a_number_is_written_as_in_its_country() {
        let dashes = |text: &str| text.replace('-', "\u{2012}");
        assert_eq!(written("", "-- ---"), (String::new(), dashes("-- ---")));
        assert_eq!(written("50", "-- ---"), ("50".into(), dashes(" ---")));
        assert_eq!(written("501", "-- ---"), ("50 1".into(), dashes("--")));
        // More digits than are expected, and no way that is known
        assert_eq!(written("5012345", "-- ---"), ("50 12345".into(), String::new()));
        assert_eq!(written("5012", ""), ("5012".into(), String::new()));
        // TDLib gives the digits back in their places.
        assert_eq!(written("921", "921 --- --"), ("921".into(), dashes(" --- --")));
        assert_eq!((after("50 12", 0), after("50 12", 2), after("50 12", 3), after("50 12", 9)), (0, 2, 4, 5));
    }

    #[test]
    fn a_country_is_found_by_either_name() {
        let countries = example();
        let names = |query| found(query, &countries).into_iter().map(|at| countries[at as usize].iso.as_str()).collect::<Vec<_>>();
        assert_eq!(names("укр"), ["UA"]);
        assert_eq!(names("united k"), ["GB"]);
        assert_eq!((names("ермания").len(), names("").len()), (0, countries.len()));
    }
}
