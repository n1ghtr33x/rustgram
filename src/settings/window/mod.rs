//! The settings: the account, notifications, privacy, chats and storage.

use crate::{
    kit::input::TextInput,
    kit::lang::t,
    telegram::model::plural,
    ui::Rustgram,
};
use gpui::{
    Context, Entity, Pixels, Point, ScrollHandle, SharedString, Window, prelude::*,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};
use tdlib_rs::{
    enums::{
        UserPrivacySetting, UserPrivacySettingRule as Rule,
    }, types,
};

mod account_page;
mod links;
mod main_page;
mod notifications;
mod privacy;
mod rows;
mod search;
mod shortcuts;
mod storage;
mod themes;
mod wallpapers;

pub use account_page::*;
pub use rows::*;
pub use wallpapers::Wallpapers;

const WIDTH: f32 = 392.;
/// Muted for good, as Telegram writes it
const FOREVER: i32 = i32::MAX;
/// Sizes of the text in messages
pub const SIZES: std::ops::RangeInclusive<u32> = 12..=20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Main,
    Account,
    Notifications,
    /// Chats with notifications of their own
    Apart,
    Privacy,
    Rule(Private),
    Blocked,
    Sessions,
    Sites,
    Password,
    /// The passcode of this computer
    Code,
    Chats,
    Data,
    Downloads,
    Folders,
    Stickers,
    System,
    /// The key combinations
    Shortcuts,
    /// The search over all the others
    Search,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Main => "Настройки",
            Self::Account => "Мой аккаунт",
            Self::Notifications => "Уведомления и звуки",
            Self::Apart => "Исключения",
            Self::Downloads => "Загрузки",
            Self::Privacy => "Конфиденциальность",
            Self::Rule(private) => private.label(),
            Self::Blocked => "Чёрный список",
            Self::Sessions => "Устройства",
            Self::Sites => "Сайты",
            Self::Password => "Облачный пароль",
            Self::Code => "Код-пароль",
            Self::Chats => "Настройки чатов",
            Self::Stickers => "Наборы стикеров",
            Self::Data => "Данные и память",
            Self::Folders => "Папки с чатами",
            Self::System => "Система",
            Self::Shortcuts => t("lng_settings_shortcuts"),
            Self::Search => t("lng_dlg_filter"),
        }
    }

    /// The page that a row with this name leads to
    fn titled(label: &str) -> Option<Self> {
        const NAMED: [Page; 16] = [
            Page::Account,
            Page::Notifications,
            Page::Apart,
            Page::Downloads,
            Page::Privacy,
            Page::Blocked,
            Page::Sessions,
            Page::Sites,
            Page::Password,
            Page::Code,
            Page::Chats,
            Page::Stickers,
            Page::Data,
            Page::Folders,
            Page::System,
            Page::Shortcuts,
        ];
        let rules = PRIVATE.into_iter().map(Self::Rule);
        NAMED.into_iter().chain(rules).find(|page| page.title() == label)
    }

    /// The page that one step back leads to
    pub fn up(self) -> Option<Self> {
        match self {
            Self::Main => None,
            Self::Rule(_) | Self::Blocked | Self::Sessions | Self::Sites | Self::Password | Self::Code => Some(Self::Privacy),
            Self::Apart => Some(Self::Notifications),
            Self::Downloads => Some(Self::Data),
            _ => Some(Self::Main),
        }
    }
}

/// What others may see or do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Private {
    Status,
    Phone,
    Photo,
    Bio,
    Birthday,
    Forwards,
    Calls,
    Invites,
}

const PRIVATE: [Private; 8] = [
    Private::Phone,
    Private::Status,
    Private::Photo,
    Private::Bio,
    Private::Birthday,
    Private::Forwards,
    Private::Calls,
    Private::Invites,
];

impl Private {
    fn label(self) -> &'static str {
        match self {
            Self::Status => "Время захода",
            Self::Phone => "Номер телефона",
            Self::Photo => "Фотографии профиля",
            Self::Bio => "О себе",
            Self::Birthday => "День рождения",
            Self::Forwards => "Пересылка сообщений",
            Self::Calls => "Звонки",
            Self::Invites => "Группы и каналы",
        }
    }

    fn question(self) -> &'static str {
        match self {
            Self::Status => "Кто видит, когда я в сети",
            Self::Phone => "Кто видит мой номер телефона",
            Self::Photo => "Кто видит мои фотографии",
            Self::Bio => "Кто видит раздел «О себе»",
            Self::Birthday => "Кто видит мой день рождения",
            Self::Forwards => "Кто может ссылаться на мой аккаунт при пересылке",
            Self::Calls => "Кто может мне звонить",
            Self::Invites => "Кто может добавлять меня в группы и каналы",
        }
    }

    fn setting(self) -> UserPrivacySetting {
        match self {
            Self::Status => UserPrivacySetting::ShowStatus,
            Self::Phone => UserPrivacySetting::ShowPhoneNumber,
            Self::Photo => UserPrivacySetting::ShowProfilePhoto,
            Self::Bio => UserPrivacySetting::ShowBio,
            Self::Birthday => UserPrivacySetting::ShowBirthdate,
            Self::Forwards => UserPrivacySetting::ShowLinkInForwardedMessages,
            Self::Calls => UserPrivacySetting::AllowCalls,
            Self::Invites => UserPrivacySetting::AllowChatInvites,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    All,
    Contacts,
    Nobody,
}

impl Who {
    fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::Contacts => "Мои контакты",
            Self::Nobody => "Никто",
        }
    }
}

/// Whom the rules let in when no exception applies. The first match counts.
fn who(rules: &[Rule]) -> Who {
    let found = rules.iter().find_map(|rule| match rule {
        Rule::AllowAll => Some(Who::All),
        Rule::AllowContacts => Some(Who::Contacts),
        Rule::RestrictAll => Some(Who::Nobody),
        _ => None,
    });
    found.unwrap_or(Who::Nobody)
}

/// The same rules for other people; the exceptions stay.
fn changed(rules: &[Rule], who: Who) -> Vec<Rule> {
    let general = |rule: &Rule| {
        matches!(
            rule,
            Rule::AllowAll | Rule::AllowContacts | Rule::RestrictAll | Rule::RestrictContacts
        )
    };
    let mut new: Vec<Rule> = rules.iter().filter(|rule| !general(rule)).cloned().collect();
    match who {
        Who::All => new.push(Rule::AllowAll),
        Who::Contacts => new.extend([Rule::AllowContacts, Rule::RestrictAll]),
        Who::Nobody => new.push(Rule::RestrictAll),
    }
    new
}

/// How many are always and never let in.
fn exceptions(rules: &[Rule]) -> (usize, usize) {
    let count = |rule: &Rule| match rule {
        Rule::AllowUsers(rule) => (rule.user_ids.len(), 0),
        Rule::AllowChatMembers(rule) => (rule.chat_ids.len(), 0),
        Rule::RestrictUsers(rule) => (0, rule.user_ids.len()),
        Rule::RestrictChatMembers(rule) => (0, rule.chat_ids.len()),
        _ => (0, 0),
    };
    rules.iter().map(count).fold((0, 0), |sum, more| (sum.0 + more.0, sum.1 + more.1))
}

fn describe(rules: &[Rule]) -> String {
    let base = who(rules).label();
    match exceptions(rules) {
        (0, 0) => base.into(),
        (allowed, 0) => format!("{base} (+{allowed})"),
        (0, refused) => format!("{base} (−{refused})"),
        (allowed, refused) => format!("{base} (+{allowed}, −{refused})"),
    }
}

/// The fields of the account.
#[derive(Clone)]
struct Fields {
    first: Entity<TextInput>,
    last: Entity<TextInput>,
    username: Entity<TextInput>,
    bio: Entity<TextInput>,
    /// What Telegram has, or nothing before it has answered
    old_bio: Option<String>,
}

/// How high the layer is, as it was drawn last: Info::LayerWidget
#[derive(Default)]
struct Layer {
    /// Everything that the page has
    content: Cell<f32>,
    shown: Cell<f32>,
    /// With the page before this one
    before: Cell<f32>,
}

#[derive(Clone, Default)]
pub struct Settings {
    /// Windows starts the program
    pub autostart: bool,
    page: Page,
    /// How far the pages on the way here are scrolled
    scrolls: HashMap<Page, ScrollHandle>,
    layer: Rc<Layer>,
    fields: Option<Fields>,
    pub downloads: Option<Vec<crate::media::downloads::Loaded>>,
    /// Chats with notifications of their own
    pub apart: Option<Vec<i64>>,
    /// By kind of chat
    scopes: [Option<types::ScopeNotificationSettings>; 3],
    pub rules: HashMap<Private, Vec<Rule>>,
    blocked: Option<Vec<i64>>,
    pub sessions: Option<Vec<types::Session>>,
    pub password: Option<types::PasswordState>,
    /// Size of the downloaded files
    /// What goes to the archive by itself, if Telegram lets one choose
    archive: Option<types::ArchiveChatListSettings>,
    /// The channel in the user's profile, or zero
    pub channel: Option<i64>,
    /// Whether others see when the user has read their messages
    read_date: Option<bool>,
    storage: Option<i64>,
    clearing: bool,
    /// Days until an unused session or the whole account is gone
    idle: HashMap<Idle, i32>,
    /// Nothing until it is known whether there is one
    birthday: Option<Option<types::Birthdate>>,
    /// Folders that Telegram suggests
    pub offers: Vec<types::RecommendedChatFolder>,
    /// Sites where Telegram was used to sign in
    sites: Option<Vec<types::ConnectedWebsite>>,
    /// The field of the search, the page that it has led to, and the
    /// questions about Telegram that are found along with the settings
    find: Option<Entity<TextInput>>,
    searched: Option<Page>,
    faq: Option<Vec<search::Finding>>,
    menu: Option<(Point<Pixels>, Menu)>,
}

/// A menu over the settings
#[derive(Clone)]
enum Menu {
    /// Under the three dots
    Main,
    /// One thing to copy: what the entry says, and the text
    Copy(&'static str, String),
    /// Of something that was found: its link, and what to forget
    Found { link: Option<String>, recent: Option<SharedString> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Idle {
    Session,
    Account,
    /// Seconds, not days
    Messages,
}

impl Settings {
    pub fn page(&self) -> Page {
        self.page
    }
}

impl Idle {
    pub fn title(self) -> &'static str {
        match self {
            Self::Session => "Завершать сеансы",
            Self::Account => "Удалить аккаунт",
            Self::Messages => "Автоудаление",
        }
    }

    fn days(self) -> &'static [i32] {
        match self {
            Self::Session => &[7, 30, 90, 180, 365],
            Self::Account => &[30, 90, 180, 365, 548, 730],
            Self::Messages => &[0, 86400, 7 * 86400, 31 * 86400],
        }
    }

    fn name(self, value: i32) -> String {
        match self {
            Self::Messages => crate::chats::secret::timer_name(value),
            _ => idle_name(value),
        }
    }
}

fn idle_name(days: i32) -> String {
    match days {
        7 => "1 неделя".into(),
        365 | 366 => "1 год".into(),
        548 => "1,5 года".into(),
        730 => "2 года".into(),
        days if days >= 30 => {
            let months = (days as f32 / 30.4).round() as i32;
            format!("{months} {}", plural(months, ["месяц", "месяца", "месяцев"]))
        }
        days => format!("{days} {}", plural(days, ["день", "дня", "дней"])),
    }
}

impl Rustgram {
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let scrolls = [(Page::Main, ScrollHandle::new())].into();
        self.settings = Some(Settings { scrolls, ..Settings::default() });
        if self.td.is_none() {
            self.reaction_alerts.get_or_insert_with(crate::chats::greet::demo_alerts);
        }
        // Otherwise Enter would send what is in the composer.
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        window.focus(&gpui::Focusable::focus_handle(&self.composer, cx), cx);
        cx.notify();
    }

    /// One page back, or out of the settings.
    pub fn settings_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.settings else { return };
        // Esc closes a menu first.
        if settings.menu.take().is_some() {
            return cx.notify();
        }
        let page = settings.page;
        if settings.searched.take_if(|found| *found == page).is_some() {
            return self.turn_to(Page::Search, window, cx);
        }
        match page.up() {
            Some(page) => self.turn_to(page, window, cx),
            None => self.close_settings(window, cx),
        }
    }

    pub fn turn_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.settings else { return };
        // A page starts at its top, and is found where it was on the way back.
        if settings.page.up() != Some(page) {
            settings.scrolls.remove(&page);
        }
        settings.scrolls.entry(page).or_default();
        settings.layer.before.set(settings.layer.shown.get());
        settings.page = page;
        settings.menu = None;
        window.focus(&self.root_focus, cx);
        match page {
            Page::Account => self.load_account(window, cx),
            Page::Notifications => {
                self.load_scopes(cx);
                self.load_apart(cx);
            }
            Page::Apart => self.load_apart(cx),
            Page::Downloads => self.load_downloads(cx),
            Page::Privacy => self.load_privacy(cx),
            Page::Data => self.load_storage(cx),
            Page::Stickers => self.load_sets(cx),
            Page::Folders => self.load_offers(cx),
            Page::System => self.load_system(cx),
            Page::Search => self.load_settings_search(window, cx),
            // A link and the search come here past the page with the choices.
            _ if self.settings.as_ref().is_some_and(|settings| settings.rules.is_empty())
                && std::iter::successors(page.up(), |page| page.up()).any(|page| page == Page::Privacy) =>
            {
                self.load_privacy(cx)
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        if let Some(settings) = &mut self.settings {
            change(settings);
            cx.notify();
        }
    }

    // The account

    fn settings_failed(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        let text = match error.message.as_str() {
            "USERNAME_OCCUPIED" => "Это имя пользователя уже занято".to_string(),
            "USERNAME_INVALID" => "Такое имя пользователя не подходит".to_string(),
            message => format!("Не получилось: {message}"),
        };
        self.notify_user(text, cx);
    }

    // Notifications

    // Privacy

    // Storage

    // What is kept on this computer

    pub fn change_layout(
        &mut self,
        change: impl FnOnce(&mut crate::app::layout::Layout),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.layout);
        self.layout.save();
        self.layout.apply();
        self.list.remeasure();
        cx.notify();
    }

    // The pages
}

#[derive(Debug, Default, PartialEq)]
pub struct AccountChanges {
    name: Option<(String, String)>,
    username: Option<String>,
    bio: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{storage::heavy, *};
    use tdlib_rs::enums::FileType;

    #[test]
    fn exceptions_survive_a_change() {
        let users = |ids: &[i64]| types::UserPrivacySettingRuleAllowUsers { user_ids: ids.to_vec() };
        let never = types::UserPrivacySettingRuleRestrictUsers { user_ids: vec![3] };
        let rules = vec![
            Rule::AllowUsers(users(&[1, 2])),
            Rule::RestrictUsers(never),
            Rule::AllowContacts,
            Rule::RestrictAll,
        ];
        assert_eq!(who(&rules), Who::Contacts);
        assert_eq!(describe(&rules), "Мои контакты (+2, −1)");
        for wanted in [Who::All, Who::Contacts, Who::Nobody] {
            let new = changed(&rules, wanted);
            assert_eq!(who(&new), wanted);
            assert_eq!(exceptions(&new), (2, 1));
            // The exceptions come first, because the first match counts.
            assert_eq!(new[..2], rules[..2]);
        }
        assert_eq!(changed(&changed(&rules, Who::All), Who::Contacts), rules);
        // Nobody is let in without a rule.
        assert_eq!(who(&[]), Who::Nobody);
    }

    #[test]
    fn faces_and_stickers_are_not_cleared() {
        let kinds = heavy();
        assert!(!kinds.contains(&FileType::ProfilePhoto) && !kinds.contains(&FileType::Sticker));
    }

    #[test]
    fn birthdays_are_read() {
        let read = |text| read_birthday(text).map(|date| (date.day, date.month, date.year));
        assert_eq!(read("5.3"), Some((5, 3, 0)));
        assert_eq!(read("29.02.2000"), Some((29, 2, 2000)));
        for text in ["", "31.04", "29.02.1900", "1.13", "0.1", "1.1.90", "5 марта"] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
