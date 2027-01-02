//! The language of the interface: the list of LanguageBox of
//! boxes/language_box.cpp and the question of lang/lang_cloud_manager.cpp,
//! with the packs of Telegram and a .strings file of the user. Until somebody
//! has signed in the language changes at once; after that the chats are full of
//! words in the old one, so the program starts anew.

use super::*;
use crate::{
    app::{accounts::Ask, login::Login},
    kit::{
        boxes::{Dialog, label},
        icons::icon,
        lang::{self, Pack, t, tf},
        lang_pack::{self, OWN},
        theme::c,
    },
    messages::interact::web_address,
    settings::account::explain,
};
use std::{cell::RefCell, rc::Rc};
use gpui::{AnyElement, ClipboardItem, Div, HighlightStyle, InteractiveText, PathPromptOptions, Stateful, StyledText, div, px};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tdlib_rs::{enums, functions, types};

/// Which of the choices is the last one: the words of another that come
/// later are not wanted. The language is one for the whole program.
static TURN: AtomicU64 = AtomicU64::new(0);

/// A language that the interface can be in: Lang::Language
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tongue {
    pub code: String,
    native: String,
    name: String,
    plural: String,
    base: String,
    /// How much of it is translated, in percent
    done: i32,
    official: bool,
    /// Where corrections are suggested
    site: String,
}

impl Tongue {
    fn new(code: &str, native: &str, name: &str) -> Self {
        let [code, native, name] = [code, native, name].map(String::from);
        Self { plural: code.clone(), code, native, name, done: 100, official: true, ..Self::default() }
    }

    fn of_telegram(info: types::LanguagePackInfo) -> Self {
        Self {
            code: info.id,
            native: info.native_name,
            name: info.name,
            plural: info.plural_code,
            base: info.base_language_pack_id,
            done: (i64::from(info.translated_string_count) * 100 / i64::from(info.total_string_count).max(1)) as i32,
            official: info.is_official,
            site: info.translation_url,
        }
    }
}

/// A language with its words that is to be on
#[derive(Clone)]
pub struct Switch {
    code: String,
    pack: Option<Rc<Pack>>,
}

impl Switch {
    /// What the program says before it starts anew, in both languages
    pub fn question(&self) -> String {
        let key = "lng_sure_save_language";
        format!("{}\n\n{}", t(key), lang::of(&self.code, self.pack.as_deref(), key))
    }
}

/// What the link to another language says, in that language
const OFFERS: &str = "lng_switch_to_this";

thread_local! {
    /// What Telegram suggests to this computer before anybody has signed in
    static OFFER: RefCell<Option<(Tongue, String)>> = const { RefCell::new(None) };
}
static ASKED: AtomicBool = AtomicBool::new(false);

/// CloudManager::suggestedLanguage, with the words of the link. Telegram says
/// it some time after the connection is there.
async fn suggested(client: i32, cx: &mut gpui::AsyncApp) -> Option<(Tongue, String)> {
    let mut code = String::new();
    for _ in 0..30 {
        if let Ok(enums::OptionValue::String(found)) = functions::get_option("suggested_language_pack_id".into(), client).await {
            code = found.value;
        }
        if !code.is_empty() {
            break;
        }
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
    }
    if code == "ru" || !valid(&code) {
        return None;
    }
    if let Some(tongue) = own().into_iter().find(|tongue| tongue.code == code) {
        return Some((tongue, lang::of(&code, None, OFFERS)));
    }
    aim(client).await;
    let enums::LanguagePackInfo::LanguagePackInfo(info) = functions::get_language_pack_info(code.clone(), client).await.ok()?;
    let enums::LanguagePackStrings::LanguagePackStrings(found) =
        functions::get_language_pack_strings(code, vec![OFFERS.into()], client).await.ok()?;
    let (_, words) = words(found.strings).find(|(key, words)| key == OFFERS && !words.is_empty())?;
    Some((Tongue::of_telegram(info), words))
}

/// The two languages that are in the program itself
fn own() -> [Tongue; 2] {
    [Tongue::new("ru", "Русский", "Russian"), Tongue::new("en", "English", "English")]
}

/// Packs of a chat that is made up, and the few words they have
fn made_up() -> [(Tongue, &'static [(&'static str, &'static str)]); 2] {
    let site = |code: &str| format!("https://translations.telegram.org/{code}/");
    let uk = Tongue { base: "ru".into(), site: site("uk"), ..Tongue::new("uk", "Українська", "Ukrainian") };
    let de = Tongue { done: 87, site: site("de"), ..Tongue::new("de", "Deutsch", "German") };
    [
        (uk, &[
            ("lng_settings_language", "Мова"),
            ("lng_translate_settings_subtitle", "Переклад повідомлень"),
            ("lng_settings_spellchecker", "Перевірка правопису"),
            ("lng_languages_count#one", "{count} мова"),
            ("lng_languages_count#few", "{count} мови"),
            ("lng_languages_count#many", "{count} мов"),
        ]),
        (de, &[
            ("lng_settings_language", "Sprache"),
            ("lng_translate_settings_subtitle", "Nachrichten übersetzen"),
            ("lng_settings_spellchecker", "Rechtschreibprüfung"),
            ("lng_languages_count#one", "{count} Sprache"),
            ("lng_languages_count#other", "{count} Sprachen"),
        ]),
    ]
}

/// A code goes into the settings and into a request, and it can come from a link.
fn valid(code: &str) -> bool {
    (1..=64).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The words of a pack, as they are written in a file
fn words(strings: Vec<types::LanguagePackString>) -> impl Iterator<Item = (String, String)> {
    use enums::LanguagePackStringValue as Value;
    strings.into_iter().flat_map(|string| {
        let key = string.key;
        match string.value {
            Some(Value::Ordinary(value)) => vec![(key, value.value)],
            Some(Value::Pluralized(value)) => [
                ("zero", value.zero_value),
                ("one", value.one_value),
                ("two", value.two_value),
                ("few", value.few_value),
                ("many", value.many_value),
                ("other", value.other_value),
            ]
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(form, value)| (format!("{key}#{form}"), value))
            .collect(),
            Some(Value::Deleted) | None => vec![],
        }
    })
}

/// The language that Telegram is told of. It knows nothing of a file of the
/// user: Instance::cloudLangCode.
pub fn cloud() -> &'static str {
    if lang::code() == OWN { "en" } else { lang::code() }
}

/// Telegram has packs for every program of its own, and these words are of
/// the one for computers. In the chosen language it writes its own messages
/// and names the countries.
pub async fn aim(client: i32) {
    for (name, value) in [("localization_target", "tdesktop"), ("language_pack_id", cloud())] {
        let value = enums::OptionValue::String(types::OptionValueString { value: value.into() });
        if let Err(error) = functions::set_option(name.into(), Some(value), client).await {
            eprintln!("TDLib: {name}, {}", error.message);
        }
    }
}

impl Rustgram {
    /// What the language of the interface is called
    pub fn interface_name(&self) -> String {
        t(if lang::code() == OWN { "lng_languages_custom" } else { "lng_language_name" }).into()
    }

    pub fn load_interface(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.change_settings(|settings| settings.packs = made_up().map(|(pack, _)| pack).into(), cx);
        };
        cx.spawn(async move |this, cx| {
            aim(client).await;
            let found = functions::get_localization_target_info(false, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::LocalizationTargetInfo::LocalizationTargetInfo(info)) => {
                    let mut packs: Vec<Tongue> = info.language_packs.into_iter().map(Tongue::of_telegram).collect();
                    packs.retain(|pack| !["ru", "en"].contains(&pack.code.as_str()) && valid(&pack.code));
                    packs.sort_by_key(|pack| !pack.official);
                    this.change_settings(|settings| settings.packs = packs, cx);
                }
                Err(error) => this.notify_user(explain(&error.message), cx),
            });
        })
        .detach();
    }

    /// Rows::share
    fn interface_share(&self, code: &str, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let link = format!("https://t.me/setlanguage/{code}");
        let button = div()
            .id("share")
            .flex_none()
            .size(px(36.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(c("windowBgRipple")))
            .child(icon("menu_share", c("menuIconFg"), scale));
        crate::ui::key_stop(button, "windowBgRipple").on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            crate::app::hidden::copy(cx, ClipboardItem::new_string(link.clone()));
            this.notify_user(t("lng_username_copied").into(), cx);
        }))
    }

    /// LanguageBox
    pub fn interface_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let query = self.narrowed(cx);
        let packs = self.settings.as_ref().map(|settings| settings.packs.clone()).unwrap_or_default();
        let now = lang::code();
        let mut body: Vec<AnyElement> = own()
            .into_iter()
            .chain(packs)
            .filter(|tongue| language::matches(&query, &[&tongue.native, &tongue.name]))
            .map(|tongue| {
                let words = div()
                    .min_w_0()
                    .child(div().truncate().child(tongue.native.clone()))
                    .child(div().truncate().text_color(c("windowSubTextFg")).child(tongue.name.clone()));
                plain_row(format!("interface-{}", tongue.code))
                    .min_h(px(52.))
                    .py(px(6.))
                    .justify_start()
                    .child(radio("radio", tongue.code == now))
                    .child(words.flex_1())
                    .child(self.interface_share(&tongue.code, scale, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.interface_choose(tongue.clone(), false, window, cx)))
                    .into_any_element()
            })
            .collect();
        if body.is_empty() {
            let none = div().flex_none().p(px(32.)).flex().justify_center().text_color(c("windowSubTextFg"));
            body.push(none.child(t("lng_languages_none")).into_any_element());
        }
        body.extend([
            gap().into_any_element(),
            plain_row("interface-file")
                .justify_start()
                .child(radio("radio", now == OWN))
                .child(t("own_language_file"))
                .on_click(cx.listener(|this, _, window, cx| this.interface_file(window, cx)))
                .into_any_element(),
            note(t("own_language_file_about")).into_any_element(),
        ]);
        body
    }

    /// A link leads to a language: CloudManager::switchWithWarning. Nothing
    /// changes before the user says so.
    pub fn interface_ask(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        if code == lang::code() {
            return self.ask(Dialog::Notice(t("lng_language_already").into()), window, cx);
        }
        if let Some(tongue) = own().into_iter().find(|tongue| tongue.code == code) {
            return self.ask(Dialog::Language(tongue), window, cx);
        }
        let Some(client) = self.client().filter(|_| valid(&code)) else {
            let found = made_up().into_iter().map(|(pack, _)| pack).find(|pack| pack.code == code);
            return self.interface_question(found.filter(|_| self.client().is_none()), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            aim(client).await;
            let found = functions::get_language_pack_info(code, client).await;
            let found = found.ok().map(|enums::LanguagePackInfo::LanguagePackInfo(info)| Tongue::of_telegram(info));
            let _ = this.update_in(cx, |this, window, cx| {
                // Another box that was opened meanwhile stays, and an account
                // that is no longer shown asks nothing.
                if this.dialog.is_none() && this.shown {
                    this.interface_question(found.filter(|found| valid(&found.code)), window, cx);
                }
            });
        })
        .detach();
    }

    fn interface_question(&mut self, found: Option<Tongue>, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = match found {
            None => Dialog::Notice(t("lng_language_not_found").into()),
            Some(tongue) if tongue.done == 0 => {
                let values = [("lang_name", tongue.native.as_str()), ("link", t("lng_language_not_ready_link"))];
                Dialog::Notice(tf("lng_language_not_ready_about", &values))
            }
            Some(tongue) => Dialog::Language(tongue),
        };
        self.ask(dialog, window, cx);
    }

    /// ConfirmSwitchBox
    pub fn interface_box(&self, tongue: &Tongue) -> Div {
        let Some(site) = web_address(&tongue.site) else {
            return label(&tf("own_language_switch", &[("lang_name", &tongue.native)]));
        };
        let about = match tongue.official {
            true => "lng_language_switch_about_official",
            false => "lng_language_switch_about_unofficial",
        };
        let (done, link) = (tongue.done.to_string(), t("lng_language_switch_link"));
        let text = tf(about, &[("lang_name", &tongue.native), ("percent", &done), ("link", link)]);
        let from = text.rfind(link).unwrap_or(0);
        let range = from..from + link.len();
        let look = HighlightStyle { color: Some(c("windowActiveTextFg")), ..Default::default() };
        let styled = StyledText::new(text).with_highlights([(range.clone(), look)]);
        label("").child(
            InteractiveText::new("language-site", styled).on_click(vec![range], move |_, _, cx| cx.open_url(&site)),
        )
    }

    /// CloudManager::switchToLanguage. `asked` is after the question of a link.
    pub fn interface_choose(&mut self, tongue: Tongue, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        let Tongue { code, plural, base, native, .. } = tongue;
        // Another one may be written down, if the program could not start anew.
        let kept = if self.layout.language.is_empty() { "ru" } else { &self.layout.language };
        if code == lang::code() && code == kept {
            return;
        }
        if own().iter().any(|own| own.code == code) {
            return self.interface_take(Switch { code, pack: None }, asked, window, cx);
        }
        let pack = |mut words: lang::Strings| {
            words.insert("lng_language_name".into(), native);
            Pack { plural, base, words }
        };
        let Some(client) = self.client() else {
            let words = made_up().into_iter().find(|(pack, _)| pack.code == code).map(|(_, words)| words);
            let words = words.unwrap_or_default().iter().map(|(key, value)| (key.to_string(), value.to_string()));
            let pack = Some(Rc::new(pack(lang_pack::taken(words))));
            return self.interface_take(Switch { code, pack }, asked, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            aim(client).await;
            let found = functions::get_language_pack_strings(code.clone(), vec![], client).await;
            let found = found.map(|enums::LanguagePackStrings::LanguagePackStrings(all)| {
                lang_pack::taken(words(all.strings))
            });
            let _ = this.update_in(cx, |this, window, cx| {
                // Another one was chosen meanwhile, or another account is shown.
                if TURN.load(Ordering::Relaxed) != turn || !this.shown {
                    return;
                }
                match found {
                    Ok(words) if words.is_empty() => this.notify_user(t("lng_language_not_found").into(), cx),
                    Ok(words) => {
                        this.interface_take(Switch { code, pack: Some(Rc::new(pack(words))) }, asked, window, cx)
                    }
                    Err(error) => this.notify_user(explain(&error.message), cx),
                }
            });
        })
        .detach();
    }

    /// The link to another language on the way in, `top` below the title, in
    /// the words of that language: Widget::createLanguageLink. From Russian it
    /// leads to what Telegram suggests, and from the others to Russian.
    pub fn interface_offer(&self, top: f32, cx: &mut Context<Self>) -> Option<Div> {
        if !self.interface_at_once(cx) {
            return None;
        }
        let [russian, english] = own();
        let (tongue, words) = match (lang::code(), self.client()) {
            ("ru", Some(client)) => {
                if !ASKED.swap(true, Ordering::Relaxed) {
                    cx.spawn(async move |this, cx| {
                        let found = suggested(client, cx).await;
                        OFFER.set(found);
                        this.update(cx, |_, cx| cx.notify())
                    })
                    .detach();
                }
                OFFER.with_borrow(Clone::clone)?
            }
            ("ru", None) => (english, lang::of("en", None, OFFERS)),
            _ => (russian, lang::of("ru", None, OFFERS)),
        };
        let link = div().id("intro-language").cursor_pointer().text_color(c("windowActiveTextFg")).child(words);
        let link = link.hover(|s| s.underline()).on_click(cx.listener(move |this, _, window, cx| {
            this.interface_choose(tongue.clone(), false, window, cx)
        }));
        let link = crate::ui::key_stop(link, "introBg");
        Some(div().absolute().left_0().w_full().top(px(top)).flex().justify_center().child(link))
    }

    /// Application::canApplyLangPackWithoutRestart: nobody has signed in yet.
    /// The made-up chats never start anew, or the real ones would be there.
    fn interface_at_once(&self, cx: &Context<Self>) -> bool {
        let fresh = |this: &Self| !matches!(this.login, None | Some(Login::Connecting));
        crate::app::outside::is_demo() || (fresh(self) && self.room_others(cx).iter().all(|view| fresh(view.read(cx))))
    }

    fn interface_take(&mut self, switch: Switch, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        match () {
            _ if self.interface_at_once(cx) => self.interface_apply(switch, cx),
            _ if asked => self.interface_restart(switch, window, cx),
            _ => self.ask(Dialog::Restart(switch), window, cx),
        }
    }

    /// Writes the language down for the next start. Says whether it went well.
    fn interface_keep(&mut self, switch: &Switch, cx: &mut Context<Self>) -> bool {
        let kept = switch.pack.as_ref().map_or(Ok(()), |pack| lang_pack::keep(&self.layout.folder(), pack));
        match kept {
            Ok(()) => self.change_layout(|layout| layout.language = switch.code.clone(), cx),
            Err(ref error) => self.notify_user(tf("own_language_not_kept", &[("error", &error.to_string())]), cx),
        }
        kept.is_ok()
    }

    /// CloudManager::performSwitchAndRestart. While something is recorded or
    /// somebody is called nothing changes, and no other copy is started.
    pub fn interface_restart(&mut self, switch: Switch, window: &mut Window, cx: &mut Context<Self>) {
        let again = switch.clone();
        if self.record_first(window, cx, move |this, window, cx| this.interface_restart(again.clone(), window, cx)) {
            return;
        }
        match self.what_goes_on(cx) {
            (true, _) => self.notify_user(t("own_finish_the_recording_first_2").into(), cx),
            (_, true) => self.notify_user(t("own_finish_the_call_first").into(), cx),
            _ if self.interface_keep(&switch, cx) => cx.emit(Ask::Restart),
            _ => {}
        }
    }

    fn interface_apply(&mut self, switch: Switch, cx: &mut Context<Self>) {
        if !self.interface_keep(&switch, cx) {
            return;
        }
        lang::choose(&switch.code, switch.pack.map(Rc::unwrap_or_clone));
        self.interface_relabel(cx);
        for view in self.room_others(cx) {
            view.update(cx, |view, cx| view.interface_relabel(cx));
        }
        // The other windows are in the same language.
        cx.refresh_windows();
    }

    /// What was made in the language before and is still there: Lang::Updated
    fn interface_relabel(&mut self, cx: &mut Context<Self>) {
        self.interface_fields(cx);
        self.entry_relabel(cx);
        if let Some(settings) = &self.settings {
            for (field, words) in [(&settings.find, "lng_dlg_filter"), (&settings.narrow, "lng_participant_filter")] {
                field.iter().for_each(|field| field.update(cx, |field, _| field.say(t(words))));
            }
        }
        let client = self.client();
        cx.spawn(async move |this, cx| {
            if let Some(client) = client {
                aim(client).await;
            }
            let _ = this.update(cx, |this, cx| this.phone_countries(cx));
        })
        .detach();
        cx.notify();
    }

    /// The words in the fields that are there as long as the window
    pub fn interface_fields(&self, cx: &mut Context<Self>) {
        for (field, words) in [
            (&self.search, "lng_dlg_filter"),
            (&self.panel.find, "lng_dlg_filter"),
            (&self.find_input, "own_search_in_the_chat"),
            (&self.story_reply, "lng_story_reply_ph"),
            (&self.caption, "lng_story_caption_ph"),
        ] {
            field.update(cx, |field, _| field.say(t(words)));
        }
    }

    /// The window of Windows for choosing a file: CustomFileFallback
    fn interface_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("own_language_file").into()),
        });
        let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(files))) = picked.await else { return };
            let Some(file) = files.into_iter().next() else { return };
            let pack = cx.background_spawn(async move { lang_pack::open(&file) }).await;
            let _ = this.update_in(cx, |this, window, cx| match pack {
                _ if TURN.load(Ordering::Relaxed) != turn || !this.shown => {}
                Some(pack) => {
                    this.interface_take(Switch { code: OWN.into(), pack: Some(Rc::new(pack)) }, false, window, cx)
                }
                None => this.notify_user(t("own_language_file_bad").into(), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_become_words_and_strange_codes_are_refused() {
        let string = |key: &str, value| types::LanguagePackString { key: key.into(), value: Some(value) };
        let many = types::LanguagePackStringValuePluralized {
            one_value: "{count} Sprache".into(),
            other_value: "{count} Sprachen".into(),
            ..Default::default()
        };
        let one = types::LanguagePackStringValueOrdinary { value: "Sprache".into() };
        let all = vec![
            string("lng_languages_count", enums::LanguagePackStringValue::Pluralized(many)),
            string("lng_settings_language", enums::LanguagePackStringValue::Ordinary(one)),
            string("lng_languages", enums::LanguagePackStringValue::Deleted),
        ];
        let keys: Vec<String> = words(all).map(|(key, _)| key).collect();
        assert_eq!(keys, ["lng_languages_count#one", "lng_languages_count#other", "lng_settings_language"]);
        assert!(["de", "pt-br", "zh_TW"].into_iter().all(valid));
        assert!(["", "de\ntheme = day", "../de", "a b"].into_iter().all(|code| !valid(code)));
        for (_, words) in made_up() {
            let all = words.iter().map(|(key, value)| (key.to_string(), value.to_string()));
            assert_eq!(lang_pack::taken(all).len(), words.len());
        }
    }
}
