//! The page about languages: LanguageBox of boxes/language_box.cpp with the
//! boxes of translate_box.cpp that choose a language to translate into and
//! those that are not translated.

use super::*;
use crate::{
    kit::input::{InputEvent, TextInput},
    kit::lang::{self, t, tn},
    kit::theme::c,
    messages::{tongue, translate},
};
use gpui::{AnyElement, div, px};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, length: i32) -> i32;
}

/// kSkipAtLeastOneDuration has the words for it: one language stays.
const ONE: &str = "lng_translate_settings_one";

/// The languages of one of the lists: the chosen ones first, then the one of
/// the interface, then as Telegram has them. FillChooseLanguageBox.
fn listed(chosen: &[String], home: &str) -> Vec<String> {
    let strange = chosen.iter().filter(|code| !tongue::ALL.contains(&code.as_str())).cloned();
    let mut all: Vec<String> = tongue::ALL.iter().map(|code| code.to_string()).chain(strange).collect();
    all.sort_by_key(|code| (!chosen.contains(code), code != home));
    all
}

/// What a language is called in the language of the interface: LanguageName.
/// Only packs of Telegram have words for it, and else it is the English name.
fn known_as(code: &str) -> String {
    if let Some(name) = lang::maybe(&format!("cloud_lng_language_{code}")) {
        return name.into();
    }
    locale(code, ENGLISH)
}

/// LOCALE_SENGLISHLANGUAGENAME and LOCALE_SNATIVEDISPLAYNAME
const ENGLISH: u32 = 0x1001;
const NATIVE: u32 = 0x73;

/// What Windows calls a language
fn locale(code: &str, kind: u32) -> String {
    let locale: Vec<u16> = code.encode_utf16().chain([0]).collect();
    let mut data = [0u16; 86];
    // SAFETY: the name ends with a zero, and the length is that of the array.
    let length = unsafe { GetLocaleInfoEx(locale.as_ptr(), kind, data.as_mut_ptr(), data.len() as i32) };
    String::from_utf16_lossy(&data[..(length.max(1) - 1) as usize])
}

/// Row::filtered: a language is found by the beginning of either name.
pub fn matches(query: &str, names: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    names.iter().any(|name| name.to_lowercase().starts_with(&query))
}

impl Rustgram {
    /// The field above a long list, empty again on every page
    pub fn load_narrow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| TextInput::new(t("lng_participant_filter"), cx));
        cx.subscribe(&field, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        window.focus(&gpui::Focusable::focus_handle(&field, cx), cx);
        self.change_settings(|settings| settings.narrow = Some(field), cx);
    }

    pub fn narrowed(&self, cx: &Context<Self>) -> String {
        let field = self.settings.as_ref().and_then(|settings| settings.narrow.as_ref());
        field.map(|field| field.read(cx).text().to_string()).unwrap_or_default()
    }

    /// LanguageBox::setupTop
    pub fn language_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let layout = &self.layout;
        let (shown, chats) = (!layout.no_translate, !layout.no_translate_chat && self.may_have_status());
        let skip = translate::skipped(layout);
        let skip = match &skip[..] {
            [one] => tongue::name(one),
            several => tn("lng_languages_count", several.len() as i64, &[]),
        };
        let to = tongue::name(translate::target(layout));
        let mut body = vec![
            row("interface", t("own_interface_language"), self.interface_name())
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Interface, window, cx)))
                .into_any_element(),
            gap().into_any_element(),
            head(t("lng_translate_settings_subtitle")).into_any_element(),
            toggle("translate-show", t("lng_translate_settings_show"), shown)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_translate = !layout.no_translate, cx)
                }))
                .into_any_element(),
            toggle("translate-chats", t("lng_translate_settings_chat"), chats)
                .on_click(cx.listener(|this, _, _, cx| match this.may_have_status() {
                    true => this.change_layout(|layout| layout.no_translate_chat = !layout.no_translate_chat, cx),
                    false => this.premium_needed("translation", t("lng_premium_summary_about_translation").into(), cx),
                }))
                .into_any_element(),
        ];
        if shown || chats {
            body.extend([
                row("translate-to", t("own_translate_to"), to)
                    .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::TranslateTo, window, cx)))
                    .into_any_element(),
                row("translate-skip", t("lng_translate_settings_choose"), skip)
                    .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::TranslateSkip, window, cx)))
                    .into_any_element(),
            ]);
        }
        body.push(note(t("lng_translate_settings_about")).into_any_element());
        let checked = !layout.no_spelling;
        body.extend([
            head(t("lng_settings_spellchecker")).into_any_element(),
            toggle("spelling", t("lng_settings_custom_spellchecker"), checked)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_spelling = !layout.no_spelling, cx)
                }))
                .into_any_element(),
        ]);
        let languages = self.settings.as_ref().map(|settings| &settings.spelling[..]).unwrap_or_default();
        body.extend(languages.iter().filter(|_| checked).map(|code| {
            let (name, on) = (locale(code, NATIVE), !layout.spell_skip.contains(code));
            let code = code.clone();
            let id = format!("spelling-{code}");
            plain_row(id.clone())
                .child(div().min_w_0().truncate().child(name))
                .child(switch(format!("{id}-switch"), on))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(
                        |layout| match on {
                            true => layout.spell_skip.push(code.clone()),
                            false => layout.spell_skip.retain(|other| *other != code),
                        },
                        cx,
                    )
                }))
                .into_any_element()
        }));
        body.push(note(t("own_spelling_about")).into_any_element());
        body
    }

    pub fn load_spelling(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = crate::kit::spelling::languages().await;
            let _ = this.update(cx, |this, cx| this.change_settings(|settings| settings.spelling = found, cx));
        })
        .detach();
    }

    /// ChooseTranslateToBox, or EditSkipTranslationLanguages with `skip`
    pub fn tongues_page(&self, skip: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let chosen = match skip {
            true => translate::skipped(&self.layout),
            false => vec![translate::target(&self.layout).to_string()],
        };
        // A language stays where it is while the page is open.
        let first = self.settings.as_ref().map(|settings| settings.tongues.clone()).unwrap_or_default();
        let query = self.narrowed(cx);
        let rows: Vec<AnyElement> = listed(&first, translate::home())
            .into_iter()
            .filter_map(|code| {
                let (native, known) = (tongue::name(&code), known_as(&code));
                matches(&query, &[&native, &known]).then(|| {
                    let on = chosen.contains(&code);
                    let id = format!("tongue-{code}");
                    let words = div()
                        .min_w_0()
                        .child(div().truncate().child(native))
                        .child(div().truncate().text_color(c("windowSubTextFg")).child(known));
                    let row = plain_row(id.clone()).min_h(px(52.)).py(px(6.));
                    let row = match skip {
                        true => row.child(words).child(switch(format!("{id}-switch"), on)),
                        false => row.justify_start().child(radio("radio", on)).child(words),
                    };
                    row.on_click(cx.listener(move |this, _, window, cx| match skip {
                        true => this.translate_skip_turn(&code, cx),
                        false => {
                            this.change_layout(|layout| layout.translate_to = code.clone(), cx);
                            this.settings_back(window, cx);
                        }
                    }))
                    .into_any_element()
                })
            })
            .collect();
        if rows.is_empty() {
            let none = div().flex_none().p(px(32.)).flex().justify_center().text_color(c("windowSubTextFg"));
            return vec![none.child(t("lng_languages_none")).into_any_element()];
        }
        rows
    }

    fn translate_skip_turn(&mut self, code: &str, cx: &mut Context<Self>) {
        let mut skip = translate::skipped(&self.layout);
        match skip.iter().position(|other| other == code) {
            Some(_) if skip.len() == 1 => return self.notify_user(t(ONE).into(), cx),
            Some(at) => drop(skip.remove(at)),
            None => skip.push(code.into()),
        }
        self.change_layout(|layout| layout.translate_skip = skip, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_languages_come_first() {
        let list = listed(&["uk".into(), "xx".into()], "ru");
        assert_eq!(list[..4], ["uk", "xx", "ru", "en"].map(String::from));
        assert_eq!(list.len(), tongue::ALL.len() + 1);
        assert_eq!(known_as("de"), "немецкий");
        assert!(tongue::ALL.iter().all(|code| !known_as(code).is_empty()));
        assert!(matches("укр", &["Українська", "украинский"]) && matches("  УКРАИНС", &["Українська", "украинский"]));
        assert!(!matches("раин", &["Українська", "украинский"]) && matches("", &["any"]));
    }
}
