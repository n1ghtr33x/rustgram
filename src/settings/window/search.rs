//! The search of the settings: settings/settings_search.cpp. What it finds is
//! told by the rows of the pages themselves, see `told` in rows.rs.

use crate::kit::lang::say;
use super::*;
use crate::{
    kit::icons::icon,
    kit::input::{Down, InputEvent, PageDown, TextInput},
    kit::lang::t,
    kit::theme::c,
    ui::{page_focus, step_focus},
};
use gpui::{AnyElement, Div, MouseButton, MouseDownEvent, SharedString, div, px};
use std::cmp::Reverse;
use tdlib_rs::{
    enums::{PageBlock, RichText, WebPageInstantView},
    functions,
};

/// infoLayerMediaSearch
pub const FIELD: f32 = 46.;
/// kLimit of settings_recent_searches.cpp
const RECENT: usize = 32;

/// Something that the search finds
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// The id of the row, or the address of an answer
    pub id: SharedString,
    label: SharedString,
    icon: Option<&'static str>,
    /// Where it lies: "Настройки > Конфиденциальность"
    place: String,
    /// How many pages lead to it
    depth: usize,
    to: To,
}

#[derive(Clone, Debug, PartialEq)]
enum To {
    Page(Page),
    Row(Page),
    /// An answer to a question about Telegram
    Answer,
}

/// The pages that have rows of their own to be found. The others are lists of
/// people, chats and files.
const PAGES: [Page; 23] = [
    Page::Main,
    Page::Account,
    Page::Notifications,
    Page::Kind(0),
    Page::Kind(1),
    Page::Kind(2),
    Page::Privacy,
    Page::Messages,
    Page::Timer,
    Page::Blocked,
    Page::Sessions,
    Page::Sites,
    Page::Password,
    Page::Passkeys,
    Page::Code,
    Page::Chats,
    Page::Stickers,
    Page::Data,
    Page::Folders,
    Page::System,
    Page::Language,
    Page::Stars { ton: false },
    Page::Business(Area::Home),
];

/// Other words for the rows, in both languages: the keywords of the entries
/// in Telegram Desktop, which has English ones only.
const KEYWORDS: &[(&str, &str)] = &[
    ("settings-account", "профиль имя пользователя себе profile account edit name username bio"),
    ("settings-notifications", "оповещения звуки значок notifications alerts sounds badge"),
    ("settings-privacy", "безопасность приватность privacy security passcode password 2fa"),
    ("settings-chats", "оформление темы внешний вид themes appearance chat"),
    ("settings-folders", "фильтры вкладки folders filters tabs"),
    ("settings-stickers", "эмодзи наклейки stickers emoji sets"),
    ("settings-data", "кэш загрузка файлы data storage cache download files"),
    ("settings-business", "бизнес компания магазин business company shop"),
    ("business-greeting", "приветствие привет новые клиенты greeting hello welcome"),
    ("business-away", "отсутствие нет на месте автоответ отпуск away absence auto reply"),
    ("business-replies", "быстрые ответы шаблоны команды quick replies templates shortcuts"),
    ("business-links", "ссылка на чат переходы qr chat link clicks"),
    ("business-intro", "вступление начальная страница пустой чат стикер start page intro empty chat"),
    ("business-bots", "чат-бот автоматизация автоответчик chatbot automation bot"),
    ("business-hours", "расписание график открыто закрыто часовой пояс schedule open closed time zone"),
    ("business-location", "адрес карта место address map place"),
    ("settings-system", "продвинутые автозапуск трей advanced system startup tray windows"),
    ("settings-shortcuts", "горячие клавиши keyboard shortcuts hotkeys keys"),
    ("settings-devices", "микрофон динамики веб камера звонки devices microphone speakers camera calls"),
    ("settings-stars", "звёзды баланс stars balance credits"),
    ("settings-ton", "тон криптовалюта кошелёк ton toncoin crypto wallet"),
    ("star-top-up", "купить пополнить buy top up stars"),
    ("star-stats", "доходы вывод earnings withdraw stars"),
    ("star-gift", "подарить gift stars"),
    ("account-phone", "телефон сменить phone number change"),
    ("account-birthday", "дата birthday date birth"),
    ("account-names", "ники usernames links"),
    ("account-status", "emoji status premium"),
    ("account-color", "color name colour"),
    ("account-channel", "personal channel"),
    ("account-id", "идентификатор identifier"),
    ("account-exit", "выход log out logout sign"),
    ("notify-all", "оповещения рабочий стол desktop notifications alerts show"),
    ("notify-sound", "sound mute беззвучно"),
    ("notify-text", "предпросмотр preview text message"),
    ("scope-private", "люди private chats notifications"),
    ("scope-groups", "groups notifications"),
    ("scope-channels", "channels notifications"),
    ("notify-accounts", "аккаунты accounts all active"),
    ("notify-flash", "мигание значок flash bounce taskbar blink"),
    ("notify-name", "отправитель sender name preview"),
    ("notify-focus", "не беспокоить do not disturb focus assist quiet"),
    ("event-joined", "contacts joined signup"),
    ("event-pinned", "pinned messages"),
    ("unread-muted", "значок badge counter unread muted"),
    ("unread-folders", "значок папки badge counter unread muted folders"),
    ("unread-messages", "значок badge counter unread messages count"),
    ("react-sender", "reactions sender name"),
    ("kind-on", "показывать enable show notifications mute"),
    ("kind-sound", "беззвучно sound audio mute"),
    ("kind-tone", "мелодия звук sound tone ringtone"),
    ("kind-add", "exceptions add exclude"),
    ("kind-clear", "exceptions clear delete"),
    ("react-messages", "reactions messages likes лайки"),
    ("react-stories", "reactions stories likes лайки"),
    ("notify-apart", "exceptions chats"),
    ("privacy-blocked", "заблокированные блокировка blocked users block"),
    ("privacy-sessions", "сеансы активные sessions devices active"),
    ("privacy-sites", "подключённые сайты websites connected login"),
    ("privacy-password", "двухэтапная аутентификация two step verification cloud password 2fa 2sv"),
    ("privacy-email", "почта login email code sign in"),
    ("privacy-passkeys", "ключ доступа вход passkey webauthn windows hello face finger"),
    ("password-reset", "забыл сброс forgot reset password"),
    ("account-delete", "удалить самоуничтожение delete account now destroy"),
    ("code-encrypt", "шифрование диск база encrypt disk files key"),
    ("code-hello", "лицо отпечаток пин windows hello face finger pin biometric"),
    ("privacy-code", "блокировка пин локальный passcode lock pin local"),
    ("privacy-Phone", "phone number"),
    ("privacy-Status", "был в сети онлайн last seen online"),
    ("privacy-Photo", "аватар profile photo picture"),
    ("privacy-Bio", "bio about"),
    ("privacy-Birthday", "birthday date birth"),
    ("privacy-Forwards", "forwarded messages forwards"),
    ("privacy-Calls", "calls call"),
    ("privacy-Invites", "группы каналы добавлять groups channels invites"),
    ("privacy-Voices", "видеосообщения кружки voice video messages"),
    ("privacy-messages", "незнакомцы платные звёзды messages strangers paid stars new chats"),
    ("privacy-Gifts", "подарок gifts"),
    ("privacy-Music", "песни профиль saved music audio profile"),
    ("writers-known", "contacts premium messages"),
    ("writers-paying", "платные paid messages stars price"),
    ("forget-payments", "карта доставка бот clear payment shipping info card bots"),
    ("top-people", "часто поиск frequent contacts top peers suggest"),
    ("sensitive", "взрослых цензура sensitive content 18 nsfw adult"),
    ("archive-settings", "папки archive settings unmuted folders keep"),
    ("timer-custom", "таймер свой auto delete timer ttl custom period"),
    ("close-friends", "close friends stories"),
    ("default-timer", "исчезающие таймер auto delete messages timer ttl"),
    ("account-ttl", "самоуничтожение delete account self destruct away"),
    ("read-date", "прочитано read time"),
    ("hide-unknown", "архивировать спам незнакомцы archive mute spam unknown"),
    ("leave-sites", "отключить disconnect websites all"),
    ("block-user", "заблокировать block ban add"),
    ("session-ttl", "terminate old sessions inactive"),
    ("end-sessions", "выйти terminate all other sessions log out"),
    ("password-new", "two step verification cloud password 2fa 2sv set"),
    ("password-change", "change cloud password"),
    ("password-email", "email recovery mail"),
    ("password-forgot", "forgot reset password"),
    ("password-drop", "disable turn off password"),
    ("code-on", "passcode lock pin turn on"),
    ("code-now", "lock now passcode"),
    ("code-change", "change passcode"),
    ("code-off", "turn off disable passcode"),
    ("show-tray", "значок часы tray icon system"),
    ("show-taskbar", "кнопка taskbar window button"),
    ("plain-icon", "чёрно-белый монохром monochrome tray icon"),
    ("close-to-taskbar", "закрыть свернуть close minimize taskbar"),
    ("native-frame", "системная рамка заголовок окна native window frame title bar"),
    ("send-to", "отправить проводник меню send to explorer context menu"),
    ("code-after-own", "автоблокировка время auto lock time custom inactive"),
    ("settings-faq", "помощь вопросы ответы help support questions faq"),
    ("settings-features", "советы tips tutorial features"),
    ("settings-ask", "поддержка написать contact feedback support ask question"),
    ("auto-night", "тёмная ночь auto night dark mode"),
    ("font-family", "font шрифт"),
    ("theme-editor", "цвета палитра редактор тема colors palette theme editor edit"),
    ("theme-file", "тема палитра файл theme palette tdesktop-theme custom"),
    ("wallpaper-tile", "обои фон wallpaper background tile"),
    ("send-enter", "без звука колокольчик enter send silent sound bell"),
    ("send-ctrl", "ctrl enter send"),
    ("double-reply", "double click reply"),
    ("double-react", "double click reaction"),
    ("quick-reaction", "quick reaction emoji"),
    ("quick-dialog-action", "жест свайп swipe middle click gesture"),
    ("moving", "анимация плавность энергосбережение animations motion power battery saving"),
    ("settings-new-folder", "новая folder create new"),
    ("folder-tags", "folder tags premium"),
    ("load-voices", "автозагрузка auto download voice"),
    ("downloads", "downloads files"),
    ("downloads-place", "папка загрузок download path folder"),
    ("downloads-ask", "спрашивать куда ask download path"),
    ("cache", "очистить кэш память clear cache storage local"),
    ("power", "анимация энергосбережение battery animations power saving"),
    ("proxies", "прокси vpn proxy socks mtproto connection"),
    ("settings-scale", "масштаб крупнее мельче размер интерфейса zoom size interface ui scale"),
    ("settings-language", "перевод локализация language translate localization"),
    ("translate-show", "перевод кнопка translate button show"),
    ("interface", "язык интерфейса программы перевод локализация interface language translation"),
    ("interface-file", "свой перевод файл strings language pack file custom"),
    ("translate-to", "язык перевода translate language target"),
    ("translate-skip", "перевод не переводить do not translate skip languages"),
    ("spelling", "орфография правописание словарь язык spelling spellcheck dictionary"),
    ("autostart", "автозапуск launch startup windows autostart"),
    ("start-in-tray", "свёрнуто launch minimized tray"),
    ("close-to-tray", "крестик выход close tray background"),
];

/// The row without the number of the page that follows its name
fn row_id(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}

fn keywords(id: &str) -> &'static str {
    let id = row_id(id);
    KEYWORDS.iter().find(|(name, _)| *name == id).map_or("", |(_, words)| words)
}

/// TextUtilities::PrepareSearchWords
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('ё', "е");
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
}

/// What the words of the query begin the words of. Whoever has more of them
/// comes first, then whoever has them in its own name, and then by how deep
/// it lies and by name.
fn found(all: &[Finding], query: &str) -> Vec<Finding> {
    let asked = words(query);
    let count = |terms: &[String]| {
        asked.iter().filter(|word| terms.iter().any(|term| term.starts_with(word.as_str()))).count()
    };
    let mut found: Vec<_> = all
        .iter()
        .filter_map(|entry| {
            let label = words(&entry.label);
            let own = count(&label);
            // The heads above the rows and the names of the pages are in `place`.
            let above = match &entry.to {
                To::Row(_) => entry.place.rsplit(" > ").next().unwrap_or_default(),
                _ => "",
            };
            let any = count(&[label, words(keywords(&entry.id)), words(above)].concat());
            (any > 0).then(|| ((Reverse(any), Reverse(own), entry.depth, entry.label.to_lowercase()), entry))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, entry)| entry.clone()).collect()
}

/// The questions with their addresses out of the page «FAQ»: the first list
/// under every bold line before the answers begin. FaqSuggestions::parse.
fn questions(blocks: &[PageBlock], base: &str) -> Vec<Finding> {
    fn plain(text: &RichText) -> String {
        match text {
            RichText::Plain(text) => text.text.clone(),
            RichText::Bold(text) => plain(&text.text),
            RichText::Url(text) => plain(&text.text),
            RichText::AnchorLink(text) => plain(&text.text),
            RichText::RichTexts(texts) => texts.texts.iter().map(plain).collect(),
            _ => String::new(),
        }
    }
    let mut found = Vec::new();
    let mut section = None;
    for block in blocks {
        match block {
            PageBlock::Paragraph(text) if matches!(text.text, RichText::Bold(_)) => {
                section = Some(plain(&text.text));
            }
            PageBlock::List(list) => {
                let Some(section) = &section else { continue };
                for block in list.items.iter().flat_map(|item| &item.page_blocks) {
                    let PageBlock::Paragraph(text) = block else { continue };
                    let url = match &text.text {
                        RichText::Url(link) => link.url.clone(),
                        RichText::AnchorLink(link) => link.url.clone(),
                        _ => continue,
                    };
                    if url.strip_prefix(base).is_some_and(|rest| rest.starts_with('#')) {
                        found.push(Finding {
                            id: url.into(),
                            label: plain(&text.text).into(),
                            icon: None,
                            place: format!("{} > {section}", t("lng_settings_faq_subtitle")),
                            depth: 9,
                            to: To::Answer,
                        });
                    }
                }
            }
            _ => section = None,
        }
        if section.is_none() && !found.is_empty() {
            break;
        }
    }
    found
}

/// The page of the FAQ without the place on it
fn faq() -> &'static str {
    t("lng_settings_faq_link").split('#').next().unwrap_or_default()
}

/// How many pages lead to this one
fn depth(page: Page) -> usize {
    std::iter::successors(page.up(), |page| page.up()).count()
}

/// SearchRegistry::sectionPath
fn path(page: Page) -> String {
    let mut titles: Vec<&str> = std::iter::successors(Some(page), |page| page.up()).map(Page::title).collect();
    titles.reverse();
    titles.join(" > ")
}

/// From the field to the first row under it
fn into_rows(window: &mut Window, cx: &mut Context<Rustgram>) {
    step_focus(true, &page_focus(cx), window, cx);
    cx.stop_propagation();
    cx.notify();
}

impl Rustgram {
    /// Everything that can be found now. It is made anew each time, so it
    /// always has what the pages have.
    pub fn settings_findings(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Finding> {
        let Some(settings) = &self.settings else { return Vec::new() };
        let mut all = Vec::new();
        for page in PAGES {
            let rows = told(|| drop(self.settings_body(page, settings, scale, cx)));
            // Only the row above a page leads to it, not every one of that name.
            let below = |label: &str| Page::titled(label).filter(|to| to.up() == Some(page));
            // Three pages have the same rows.
            let named = |id: SharedString| match page {
                Page::Kind(kind) => format!("{id}@{kind}").into(),
                _ => id,
            };
            all.extend(rows.into_iter().map(|row| match below(&row.label) {
                Some(to) => Finding {
                    id: row.id,
                    label: row.label,
                    icon: row.icon,
                    place: path(page),
                    depth: depth(to),
                    to: To::Page(to),
                },
                None => Finding {
                    id: named(row.id),
                    label: row.label,
                    icon: row.icon,
                    place: match row.head {
                        "" => path(page),
                        head => format!("{} > {head}", path(page)),
                    },
                    depth: depth(page) + 1,
                    to: To::Row(page),
                },
            }));
        }
        all.extend(settings.faq.iter().flatten().cloned());
        all
    }

    /// Asks for all that the pages wait for, or their rows would not be found.
    pub fn load_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_account(window, cx);
        self.load_scopes(cx);
        self.load_privacy(cx);
        self.load_system(cx);
        let new = self.settings.as_ref().is_some_and(|settings| settings.find.is_none());
        if new {
            let find = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
            cx.subscribe_in(&find, window, |this, _, event, window, cx| match event {
                InputEvent::Submitted => {
                    let scale = window.scale_factor();
                    let first = this.settings_found(scale, cx).into_iter().next();
                    if let Some(first) = first {
                        this.open_finding(&first, window, cx);
                    }
                }
                _ => cx.notify(),
            })
            .detach();
            self.change_settings(|settings| settings.find = Some(find), cx);
        }
        if let Some(find) = self.settings.as_ref().and_then(|settings| settings.find.clone()) {
            window.focus(&gpui::Focusable::focus_handle(&find, cx), cx);
        }
        if self.settings.as_ref().is_none_or(|settings| settings.faq.is_some()) {
            return;
        }
        let Some(client) = self.client() else {
            let answer = |label: &'static str, name: &str| Finding {
                id: format!("{}#{name}", faq()).into(),
                label: label.into(),
                icon: None,
                place: say("own_general_questions", &[("value", &t("lng_settings_faq_subtitle"))]),
                depth: 9,
                to: To::Answer,
            };
            let made_up = vec![
                answer("Что такое Telegram?", "q-what-is-telegram-what-do-i-do-here"),
                answer("Как найти человека по номеру?", "q-who-can-see-me"),
            ];
            return self.change_settings(|settings| settings.faq = Some(made_up), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_web_page_instant_view(faq().into(), false, client).await;
            // Without the answers of Telegram the settings are still found.
            if let Ok(WebPageInstantView::WebPageInstantView(view)) = found {
                let found = questions(&view.page_blocks, faq());
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.faq = Some(found), cx)
                });
            }
        })
        .detach();
    }

    /// What the page shows now: what was found, or what was opened before.
    fn settings_found(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Finding> {
        let query = self.settings_query(cx);
        let empty = words(&query).is_empty();
        if empty && self.layout.recent_settings.is_empty() {
            return Vec::new();
        }
        let all = self.settings_findings(scale, cx);
        if empty {
            let opened = |id: &String| all.iter().find(|entry| entry.id == *id).cloned();
            return self.layout.recent_settings.iter().filter_map(opened).collect();
        }
        found(&all, &query)
    }

    fn settings_query(&self, cx: &Context<Self>) -> String {
        let find = self.settings.as_ref().and_then(|settings| settings.find.as_ref());
        find.map(|find| find.read(cx).text().to_string()).unwrap_or_default()
    }

    /// RecentSearches::bump, and the page with the row
    fn open_finding(&mut self, entry: &Finding, window: &mut Window, cx: &mut Context<Self>) {
        let id = entry.id.to_string();
        self.change_layout(
            |layout| {
                layout.recent_settings.retain(|other| *other != id);
                layout.recent_settings.insert(0, id);
                layout.recent_settings.truncate(RECENT);
            },
            cx,
        );
        match entry.to {
            To::Page(page) => self.turn_to(page, window, cx),
            To::Row(page) => {
                self.turn_to(page, window, cx);
                light(row_id(&entry.id).to_string());
            }
            To::Answer => {
                self.close_settings(window, cx);
                return self.open_article(entry.id.to_string(), window, cx);
            }
        }
        self.change_settings(|settings| settings.searched = Some(settings.page), cx);
    }

    pub fn search_field(&self, find: Entity<TextInput>, scale: f32, cx: &mut Context<Self>) -> Div {
        let full = !find.read(cx).text().is_empty();
        let clear = {
            let find = find.clone();
            div()
                .id("settings-search-clear")
                .absolute()
                .right_0()
                .top_0()
                .w(px(50.))
                .h(px(FIELD))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("box_button_close", c("boxTitleCloseFg"), scale))
                .on_click(cx.listener(move |_, _, _, cx| find.update(cx, |find, cx| find.set("", cx))))
        };
        div()
            .relative()
            .flex_none()
            .h(px(FIELD))
            .bg(c("boxSearchBg"))
            // One line has nothing below, so the keys go to what was found.
            .capture_action(cx.listener(|_, _: &Down, window, cx| into_rows(window, cx)))
            .capture_action(cx.listener(|_, _: &PageDown, window, cx| into_rows(window, cx)))
            .child(icon("box_search", c("menuIconFg"), scale).absolute().left(px(17.)).top(px(15.)))
            .child(div().absolute().left(px(50.)).right(px(54.)).top(px(14.)).child(find))
            .when(full, |el| el.child(clear))
    }

    pub fn search_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let found = self.settings_found(scale, cx);
        let asked = !words(&self.settings_query(cx)).is_empty();
        let answers = self.settings.as_ref().and_then(|settings| settings.faq.clone()).unwrap_or_default();
        let mut body = Vec::new();
        if asked && found.is_empty() {
            let none = div().flex_none().p(px(32.)).flex().justify_center().text_color(c("windowSubTextFg"));
            return vec![none.child(t("lng_search_tab_no_results")).into_any_element()];
        }
        if !asked && !found.is_empty() {
            body.push(head(t("lng_recent_title")).into_any_element());
        }
        body.extend(found.into_iter().map(|entry| self.finding_row(entry, !asked, scale, cx)));
        if !asked && !answers.is_empty() {
            if !body.is_empty() {
                body.push(gap().into_any_element());
            }
            body.push(head(t("lng_settings_faq")).into_any_element());
            body.extend(answers.into_iter().map(|entry| self.finding_row(entry, false, scale, cx)));
        }
        body
    }

    /// settingsSearchResult and settingsSearchResultDetails
    fn finding_row(&self, entry: Finding, recent: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let opened = entry.clone();
        let place = entry.place.clone();
        plain_row(format!("found-{recent}-{}", entry.id))
            .h(px(48.))
            .when(entry.icon.is_some(), |el| el.pl(px(60.)))
            .children(entry.icon.map(|name| {
                icon(name, c("menuIconFg"), scale).absolute().left(px(20.)).top(px(12.))
            }))
            .child(
                div()
                    .min_w_0()
                    .child(div().truncate().child(entry.label.clone()))
                    .child(div().truncate().text_color(c("windowSubTextFg")).child(place)),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_finding(&opened, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let link = match entry.to {
                        To::Answer => Some(entry.id.to_string()),
                        To::Page(page) => links::address(page, ""),
                        To::Row(page) => links::address(page, row_id(&entry.id)),
                    };
                    if link.is_some() || recent {
                        let menu = Menu::Found { link, recent: recent.then(|| entry.id.clone()) };
                        this.change_settings(|settings| settings.menu = Some((event.position, menu)), cx);
                    }
                }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &'static str, label: &'static str, page: Page, to: To) -> Finding {
        Finding { id: id.into(), label: label.into(), icon: None, place: path(page), depth: depth(page), to }
    }

    fn all() -> Vec<Finding> {
        vec![
            entry("settings-privacy", "Конфиденциальность", Page::Main, To::Page(Page::Privacy)),
            entry("settings-notifications", "Уведомления и звуки", Page::Main, To::Page(Page::Notifications)),
            entry("notify-sound", "Звук", Page::Notifications, To::Row(Page::Notifications)),
            entry("kind-sound@0", "Звук", Page::Kind(0), To::Row(Page::Kind(0))),
            entry("kind-sound@1", "Звук", Page::Kind(1), To::Row(Page::Kind(1))),
            entry("privacy-code", "Код-пароль", Page::Privacy, To::Page(Page::Code)),
            entry("proxies", "Прокси", Page::Data, To::Row(Page::Data)),
        ]
    }

    #[test]
    fn settings_are_found_by_words_of_both_languages() {
        let all = all();
        let ids = |query: &str| found(&all, query).iter().map(|entry| entry.id.to_string()).collect::<Vec<_>>();
        assert_eq!(ids("прокс"), ["proxies"]);
        assert_eq!(ids("PROXY"), ["proxies"]);
        // The words are taken from their beginning only.
        assert!(ids("рокси").is_empty() && ids("  -").is_empty());
        // Both words, then the name before the keywords
        assert_eq!(ids("звук групп")[0], "kind-sound@1");
        assert_eq!(ids("audio"), ["kind-sound@0", "kind-sound@1"]);
        assert_eq!(ids("passcode"), ["settings-privacy", "privacy-code"]);
        assert_eq!(ids("код"), ["privacy-code"]);
        // «Ё» is written as it is spoken, or not.
        assert_eq!(words("Чёрный список"), words("черный  СПИСОК"));
        assert_eq!(path(Page::Code), "Настройки > Конфиденциальность > Код-пароль");
    }

    #[test]
    fn every_row_with_keywords_is_somewhere() {
        let sources = crate::app::hidden::sources();
        let named = |id: &str| {
            // `privacy-{private:?}` and the like are made out of parts.
            let id = id.strip_prefix("privacy-").filter(|name| name.starts_with(char::is_uppercase)).unwrap_or(id);
            sources.iter().any(|(file, text)| {
                file != "search.rs" && file != "links.rs" && (text.contains(&format!("\"{id}\"")) || text.contains(&format!("Self::{id} ")))
            })
        };
        let gone: Vec<_> = KEYWORDS.iter().map(|(id, _)| *id).filter(|id| !named(id)).collect();
        assert!(gone.is_empty(), "no such rows: {gone:?}");
        for (at, (id, _)) in KEYWORDS.iter().enumerate() {
            assert!(KEYWORDS[..at].iter().all(|(other, _)| other != id), "{id} twice");
        }
    }

    #[test]
    fn questions_are_read_from_the_first_lists() {
        use tdlib_rs::types;
        let plain = |text: &str| RichText::Plain(types::RichTextPlain { text: text.into() });
        let bold = |text| RichText::Bold(Box::new(types::RichTextBold { text: plain(text) }));
        let link = |text, url: &str| {
            RichText::Url(Box::new(types::RichTextUrl { text: plain(text), url: url.into(), is_cached: false }))
        };
        let line = |text| PageBlock::Paragraph(types::PageBlockParagraph { text });
        let list = |texts: Vec<RichText>| {
            let item = |text| types::PageBlockListItem { page_blocks: vec![line(text)], ..Default::default() };
            PageBlock::List(types::PageBlockList { items: texts.into_iter().map(item).collect() })
        };
        let base = "https://telegram.org/faq";
        let blocks = [
            line(plain("Вступление")),
            list(vec![link("Не вопрос", "https://telegram.org/faq#no")]),
            line(bold("Общие")),
            list(vec![link("Что это?", "https://telegram.org/faq#what"), link("Блог", "https://telegram.org/blog")]),
            PageBlock::Divider,
            line(bold("Дальше")),
            list(vec![link("Уже ответы", "https://telegram.org/faq#later")]),
        ];
        let found = questions(&blocks, base);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_ref(), found[0].label.as_ref()), ("https://telegram.org/faq#what", "Что это?"));
        assert!(found[0].place.ends_with(" > Общие"));
    }
}
