//! The settings: the account, notifications, privacy, chats and storage.

use crate::kit::lang::{say, word};
use crate::{
    business::Area,
    kit::input::TextInput,
    kit::lang::t,
    telegram::model::ChatKind,
    ui::Rustgram,
};
use gpui::{
    Context, Entity, Pixels, Point, ScrollHandle, SharedString, Window, prelude::*,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};
use tdlib_rs::{enums::OptionValue, types};

mod about;
mod account_page;
mod devices;
mod guests;
pub mod interface;
mod language;
mod links;
mod main_page;
mod notifications;
mod palette;
mod privacy;
mod quick;
mod rows;
mod rules;
mod scale;
mod search;
mod shortcuts;
mod storage;
mod theme_file;
mod themes;
mod timer;
mod wallpapers;
mod wheel;

pub use account_page::*;
pub use devices::{DEVICE_NAME, Glyph};
use notifications::KINDS;
pub use quick::Reactions;
pub use rows::*;
pub use rules::*;
pub use theme_file::{ThemeFile, ThemeKeep};
pub use timer::after;
pub use wallpapers::Wallpapers;
pub use wheel::{Wheel, wheels};
pub(crate) use timer::{PERIODS, period};

pub const WIDTH: f32 = 392.;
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
    /// Notifications of one of `KINDS`
    Kind(u8),
    Privacy,
    Rule(Private),
    /// Who may write to the user, and for how much
    Messages,
    /// After how long messages delete themselves
    Timer,
    Blocked,
    Sessions,
    Sites,
    Password,
    Passkeys,
    /// The passcode of this computer
    Code,
    Chats,
    Data,
    Downloads,
    Folders,
    Stickers,
    System,
    /// The language, and what is translated
    Language,
    /// In which language the interface is
    Interface,
    TranslateTo,
    TranslateSkip,
    /// The reaction of a double click
    Quick,
    /// All the colours
    Palette,
    /// The key combinations
    Shortcuts,
    /// The stars of the user, or the Toncoins
    Stars { ton: bool },
    /// What Telegram Premium gives, and its price
    Premium,
    /// What a company shows of itself and answers by itself
    Business(Area),
    /// The search over all the others
    Search,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Main => t("lng_bot_settings"),
            Self::Account => t("lng_settings_my_account"),
            Self::Notifications => t("lng_settings_section_notify"),
            Self::Apart => t("lng_notification_exceptions_title"),
            Self::Kind(kind) => t(match KINDS[kind as usize] {
                ChatKind::Private => "lng_notification_private_chats",
                ChatKind::Group => "lng_notification_groups",
                ChatKind::Channel => "lng_notification_channels",
            }),
            Self::Downloads => t("lng_all_downloads"),
            Self::Privacy => t("lng_settings_section_privacy"),
            Self::Rule(private) => private.label(),
            Self::Messages => t("lng_settings_messages_privacy"),
            Self::Timer => t("lng_settings_ttl_title"),
            Self::Blocked => t("own_blocked_users"),
            Self::Sessions => t("own_devices"),
            Self::Sites => t("own_sites"),
            Self::Password => t("lng_settings_cloud_password_start_title"),
            Self::Passkeys => t("lng_settings_passkeys_title"),
            Self::Code => t("lng_settings_passcode_title"),
            Self::Chats => t("lng_settings_section_chat_settings"),
            Self::Stickers => t("own_sticker_sets"),
            Self::Data => t("lng_settings_data_storage"),
            Self::Folders => t("lng_filters_title"),
            Self::System => t("own_system"),
            Self::Quick => t("lng_settings_chat_reactions_title"),
            Self::Palette => t("lng_theme_editor_title"),
            Self::Language => t("lng_settings_language"),
            Self::Interface => t("own_interface_language"),
            Self::TranslateTo => t("own_translate_to"),
            Self::TranslateSkip => t("lng_translate_settings_choose"),
            Self::Shortcuts => t("lng_settings_shortcuts"),
            Self::Stars { ton: false } => t("lng_settings_credits"),
            Self::Stars { ton: true } => t("lng_settings_currency"),
            Self::Premium => t("lng_premium_summary_title"),
            Self::Business(area) => area.title(),
            Self::Search => t("lng_dlg_filter"),
        }
    }

    /// The page that a row with this name leads to
    fn titled(label: &str) -> Option<Self> {
        const NAMED: [Page; 32] = [
            Page::Account,
            Page::Notifications,
            Page::Apart,
            Page::Kind(0),
            Page::Kind(1),
            Page::Kind(2),
            Page::Downloads,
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
            Page::Quick,
            Page::Palette,
            Page::Language,
            Page::Interface,
            Page::TranslateTo,
            Page::TranslateSkip,
            Page::Shortcuts,
            Page::Stars { ton: false },
            Page::Stars { ton: true },
            Page::Premium,
            Page::Business(Area::Home),
        ];
        let rules = PRIVATE[..ROWS].iter().copied().chain([Private::Peer]).map(Self::Rule);
        NAMED.into_iter().chain(rules).find(|page| page.title() == label)
    }

    /// The page that one step back leads to
    pub fn up(self) -> Option<Self> {
        match self {
            Self::Main => None,
            Self::Rule(Private::Peer) => Some(Self::Rule(Private::Calls)),
            Self::Rule(_) | Self::Messages | Self::Timer | Self::Blocked | Self::Sessions | Self::Sites | Self::Password | Self::Passkeys | Self::Code => {
                Some(Self::Privacy)
            }
            Self::Apart | Self::Kind(_) => Some(Self::Notifications),
            Self::Downloads => Some(Self::Data),
            Self::Interface | Self::TranslateTo | Self::TranslateSkip => Some(Self::Language),
            Self::Quick | Self::Palette => Some(Self::Chats),
            Self::Business(area) => Some(area.up().map_or(Self::Main, Self::Business)),
            _ => Some(Self::Main),
        }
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
    /// Whether the username can be had
    check: account_page::NameCheck,
}

/// How high the layer is, as it was drawn last: Info::LayerWidget
#[derive(Default)]
struct Layer {
    /// Everything that the page has
    content: Cell<f32>,
    shown: Cell<f32>,
    /// With the page before this one
    before: Cell<f32>,
    /// The whole window
    window: Cell<f32>,
}

#[derive(Clone, Default)]
pub struct Settings {
    /// Windows starts the program
    pub autostart: bool,
    /// «Send to» of Explorer knows the program.
    pub send_to: bool,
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
    pub rules: HashMap<Private, Access>,
    /// Options of Telegram that rows here show
    options: HashMap<&'static str, OptionValue>,
    newcomers: Option<types::NewChatPrivacySettings>,
    gifts: Option<types::GiftSettings>,
    /// The picture for those from whom the others are hidden: its id and
    /// file, if there is one. The next one that is chosen is for them too.
    pub public_photo: Option<Option<(i64, i32)>>,
    pub public_next: bool,
    pub blocked: privacy::Blocked,
    pub sessions: Option<Vec<types::Session>>,
    pub password: Option<types::PasswordState>,
    /// The channel in the user's profile, or zero
    pub channel: Option<i64>,
    /// Whether others see when the user has read their messages
    read_date: Option<bool>,
    /// Size of the downloaded files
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
    /// The field above a list of languages, and those that were chosen when
    /// the page opened, which stay at the top
    narrow: Option<Entity<TextInput>>,
    tongues: Vec<String>,
    /// The languages of the interface that Telegram has
    packs: Vec<interface::Tongue>,
    /// The languages whose spelling Windows can check
    spelling: Vec<String>,
    /// The percent under the pointer while the line of the scale is held
    scale_tried: Option<u32>,
    /// Dots for one at a hundred percents: scale::ratio
    dense: u32,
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
    /// Of the pages about the company
    Business(crate::business::Menu),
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

    /// Scrolls the open page to its last row.
    pub fn to_end(&self) {
        if let Some(scroll) = self.scrolls.get(&self.page) {
            scroll.scroll_to_bottom();
        }
    }

    /// Whether an option of Telegram is on, once that is known
    fn on(&self, option: &str) -> Option<bool> {
        match self.options.get(option)? {
            OptionValue::Boolean(value) => Some(value.value),
            // What was never set
            _ => Some(false),
        }
    }

    fn number(&self, option: &str, usual: i64) -> i64 {
        match self.options.get(option) {
            Some(OptionValue::Integer(value)) => value.value,
            _ => usual,
        }
    }
}

impl Idle {
    pub fn title(self) -> &'static str {
        match self {
            Self::Session => t("own_end_sessions"),
            Self::Account => t("own_delete_the_account"),
            Self::Messages => t("lng_manage_messages_ttl_menu"),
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
        7 => t("own_1_week").into(),
        365 | 366 => t("own_1_year").into(),
        548 => t("own_1_5_years").into(),
        730 => t("own_2_years").into(),
        days if days >= 30 => {
            let months = (days as f32 / 30.4).round() as i32;
            format!("{months} {}", word(months, "own_word_months"))
        }
        days => format!("{days} {}", word(days, "own_word_days")),
    }
}

impl Rustgram {
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let scrolls = [(Page::Main, ScrollHandle::new())].into();
        let dense = crate::kit::scale::ratio(window);
        self.settings = Some(Settings { scrolls, dense, ..Settings::default() });
        if self.td.is_none() {
            self.reaction_alerts.get_or_insert_with(crate::chats::greet::demo_alerts);
        }
        // Otherwise Enter would send what is in the composer.
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.business_stays(None, window, cx) {
            return;
        }
        self.settings = None;
        // A page for signing in takes it from there to its own field.
        let focus = if self.login.is_some() { self.root_focus.clone() } else { gpui::Focusable::focus_handle(&self.composer, cx) };
        window.focus(&focus, cx);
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
        // Before signing in there is only one page with others behind it.
        let up = if self.login.is_none() { page.up() } else { (page != Page::Main).then_some(Page::Main) };
        match up {
            Some(page) => self.turn_to(page, window, cx),
            None => self.close_settings(window, cx),
        }
    }

    pub fn turn_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.business_stays(Some(page), window, cx) {
            return;
        }
        let Some(settings) = &mut self.settings else { return };
        // A page starts at its top, and is found where it was on the way back.
        if settings.page.up() != Some(page) {
            settings.scrolls.remove(&page);
        }
        settings.scrolls.entry(page).or_default();
        settings.layer.before.set(settings.layer.shown.get());
        settings.page = page;
        settings.menu = None;
        // A late answer leads here too, while something else has the keys.
        if self.is_in_front() {
            window.focus(&self.root_focus, cx);
        }
        match page {
            Page::Account => self.load_account(window, cx),
            Page::Notifications | Page::Kind(_) => {
                self.load_scopes(cx);
                self.load_apart(cx);
            }
            Page::Apart => self.load_apart(cx),
            Page::Blocked => self.load_blocked(false, cx),
            Page::Downloads => self.load_downloads(cx),
            Page::Privacy => self.load_privacy(cx),
            Page::Data => self.load_storage(cx),
            Page::Stickers => self.load_sets(cx),
            Page::Folders => self.load_offers(cx),
            Page::System => self.load_system(cx),
            Page::Search => self.load_settings_search(window, cx),
            Page::Quick => self.load_quick(cx),
            Page::Language => self.load_spelling(cx),
            Page::Palette => self.load_narrow(window, cx),
            Page::Stars { ton } => self.star_open_page(ton, cx),
            Page::Premium => self.premium_load(cx),
            Page::Business(area) => self.business_open(area, cx),
            Page::Interface => {
                self.load_interface(cx);
                self.load_narrow(window, cx);
            }
            Page::TranslateTo | Page::TranslateSkip => {
                let chosen = match page {
                    Page::TranslateSkip => crate::messages::translate::skipped(&self.layout),
                    _ => vec![crate::messages::translate::target(&self.layout).to_string()],
                };
                self.change_settings(|settings| settings.tongues = chosen, cx);
                self.load_narrow(window, cx);
            }
            // A link and the search come here past the page with the choices.
            _ if self.settings.as_ref().is_some_and(|settings| settings.rules.len() < PRIVATE.len())
                && std::iter::successors(page.up(), |page| page.up()).any(|page| page == Page::Privacy) =>
            {
                self.load_privacy(cx)
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn business_menu_at(&mut self, menu: crate::business::Menu, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.menu = Some((at, Menu::Business(menu))), cx)
    }

    pub fn business_menu_shut(&mut self, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.menu = None, cx)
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
            "USERNAME_OCCUPIED" => t("own_this_username_is_already").to_string(),
            "USERNAME_INVALID" => t("own_this_username_will_not").to_string(),
            message => say("own_it_did_not_work", &[("message", &message)]),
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
