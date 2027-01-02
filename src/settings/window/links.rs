//! Links to the pages and the rows of the settings: tg://settings/…,
//! core/deep_links/deep_links_settings.cpp.

use super::*;
use crate::kit::boxes::Dialog;
use tdlib_rs::enums::SettingsSection;

/// The path, the page and the row there. The longest path that a link begins
/// with counts, and the first one of a row is the one that is copied.
const LINKS: &[(&str, Page, &str)] = &[
    ("edit", Page::Account, ""),
    ("edit/birthday", Page::Account, "account-birthday"),
    ("edit/change-number", Page::Account, "account-phone"),
    ("edit/your-color", Page::Account, "account-color"),
    ("edit/profile-color", Page::Account, "account-color"),
    ("edit/emoji-status", Page::Account, "account-status"),
    ("edit/channel", Page::Account, "account-channel"),
    ("edit/log-out", Page::Account, "account-exit"),
    ("notifications", Page::Notifications, ""),
    ("notifications/private-chats", Page::Notifications, "scope-private"),
    ("notifications/private-chats/edit", Page::Kind(0), ""),
    ("notifications/private-chats/show", Page::Kind(0), "kind-on"),
    ("notifications/private-chats/sound", Page::Kind(0), "kind-tone"),
    ("notifications/private-chats/add-exception", Page::Kind(0), "kind-add"),
    ("notifications/private-chats/delete-exceptions", Page::Kind(0), "kind-clear"),
    ("notifications/groups", Page::Notifications, "scope-groups"),
    ("notifications/groups/edit", Page::Kind(1), ""),
    ("notifications/groups/show", Page::Kind(1), "kind-on"),
    ("notifications/groups/sound", Page::Kind(1), "kind-tone"),
    ("notifications/groups/add-exception", Page::Kind(1), "kind-add"),
    ("notifications/groups/delete-exceptions", Page::Kind(1), "kind-clear"),
    ("notifications/channels", Page::Notifications, "scope-channels"),
    ("notifications/channels/edit", Page::Kind(2), ""),
    ("notifications/channels/show", Page::Kind(2), "kind-on"),
    ("notifications/channels/sound", Page::Kind(2), "kind-tone"),
    ("notifications/channels/add-exception", Page::Kind(2), "kind-add"),
    ("notifications/channels/delete-exceptions", Page::Kind(2), "kind-clear"),
    ("notifications/accounts", Page::Notifications, "notify-accounts"),
    ("notifications/include-muted-chats", Page::Notifications, "unread-muted"),
    ("notifications/badge/muted_folders", Page::Notifications, "unread-folders"),
    ("notifications/count-unread-messages", Page::Notifications, "unread-messages"),
    ("notifications/new-contacts", Page::Notifications, "event-joined"),
    ("notifications/pinned-messages", Page::Notifications, "event-pinned"),
    ("notifications/reactions/messages", Page::Notifications, "react-messages"),
    ("notifications/reactions/stories", Page::Notifications, "react-stories"),
    ("notifications/reactions", Page::Notifications, "react-messages"),
    ("notifications/in-app-sounds", Page::Notifications, "notify-sound"),
    ("notifications/in-app-preview", Page::Notifications, "notify-text"),
    ("notifications/reset", Page::Apart, "reset-notifications"),
    ("privacy", Page::Privacy, ""),
    ("privacy/blocked", Page::Blocked, ""),
    ("privacy/blocked/block-user", Page::Blocked, "block-user"),
    ("privacy/active-websites", Page::Sites, ""),
    ("privacy/active-websites/disconnect-all", Page::Sites, "leave-sites"),
    ("privacy/passcode", Page::Code, ""),
    ("privacy/passcode/disable", Page::Code, "code-off"),
    ("privacy/passcode/change", Page::Code, "code-change"),
    ("privacy/passkey", Page::Passkeys, ""),
    ("privacy/passkey/create", Page::Passkeys, "passkey-add"),
    ("privacy/login-email", Page::Privacy, "privacy-email"),
    ("privacy/2sv", Page::Password, ""),
    ("privacy/2sv/change", Page::Password, "password-change"),
    ("privacy/2sv/disable", Page::Password, "password-drop"),
    ("privacy/2sv/change-email", Page::Password, "password-email"),
    ("privacy/auto-delete", Page::Timer, ""),
    ("privacy/auto-delete/set-custom", Page::Timer, "timer-custom"),
    ("privacy/phone-number", Page::Rule(Private::Phone), ""),
    ("privacy/last-seen", Page::Rule(Private::Status), ""),
    ("privacy/last-seen/hide-read-time", Page::Privacy, "read-date"),
    ("privacy/profile-photos", Page::Rule(Private::Photo), ""),
    ("privacy/profile-photos/set-public", Page::Rule(Private::Photo), "public-photo"),
    ("privacy/profile-photos/update-public", Page::Rule(Private::Photo), "public-photo"),
    ("privacy/profile-photos/remove-public", Page::Rule(Private::Photo), "public-photo-drop"),
    ("privacy/bio", Page::Rule(Private::Bio), ""),
    ("privacy/birthday", Page::Rule(Private::Birthday), ""),
    ("privacy/birthday/add", Page::Account, "account-birthday"),
    ("privacy/forwards", Page::Rule(Private::Forwards), ""),
    ("privacy/calls", Page::Rule(Private::Calls), ""),
    ("privacy/calls/p2p", Page::Rule(Private::Peer), ""),
    ("privacy/voice", Page::Rule(Private::Voices), ""),
    ("privacy/messages", Page::Messages, ""),
    ("privacy/messages/set-price", Page::Messages, "writers-paying"),
    ("privacy/messages/remove-fee", Page::Messages, "writers-free"),
    ("privacy/gifts", Page::Rule(Private::Gifts), ""),
    ("privacy/gifts/show-icon", Page::Rule(Private::Gifts), "gifts-icon"),
    ("privacy/gifts/accepted-types", Page::Rule(Private::Gifts), "gifts-limited"),
    ("privacy/saved-music", Page::Rule(Private::Music), ""),
    ("privacy/invites", Page::Rule(Private::Invites), ""),
    ("privacy/self-destruct", Page::Privacy, "account-ttl"),
    ("privacy/archive-and-mute", Page::Privacy, "hide-unknown"),
    ("privacy/data-settings/suggest-contacts", Page::Privacy, "top-people"),
    ("privacy/data-settings/clear-payment-info", Page::Privacy, "forget-payments"),
    ("data/show-18-content", Page::Privacy, "sensitive"),
    ("devices", Page::Sessions, ""),
    ("devices/terminate-sessions", Page::Sessions, "end-sessions"),
    ("devices/auto-terminate", Page::Sessions, "session-ttl"),
    ("stars", Page::Stars { ton: false }, ""),
    ("stars/top-up", Page::Stars { ton: false }, "star-top-up"),
    ("stars/stats", Page::Stars { ton: false }, "star-stats"),
    ("stars/gift", Page::Stars { ton: false }, "star-gift"),
    ("ton", Page::Stars { ton: true }, ""),
    ("premium", Page::Premium, ""),
    ("business", Page::Business(Area::Home), ""),
    ("business/greeting", Page::Business(Area::Hello), ""),
    ("business/away", Page::Business(Area::Away), ""),
    ("business/replies", Page::Business(Area::Replies), ""),
    ("business/links", Page::Business(Area::Links), ""),
    ("business/intro", Page::Business(Area::Intro), ""),
    ("business/bots", Page::Business(Area::Bots), ""),
    ("business/hours", Page::Business(Area::Hours), ""),
    ("business/location", Page::Business(Area::Place), ""),
    ("business/do-not-hide-ads", Page::Business(Area::Home), "ads-wanted"),
    ("folders", Page::Folders, ""),
    ("folders/create", Page::Folders, "settings-new-folder"),
    ("folders/show-tags", Page::Folders, "folder-tags"),
    ("data", Page::Data, ""),
    ("data/storage/clear-cache", Page::Data, "cache"),
    ("data/proxy", Page::Data, "proxies"),
    ("appearance", Page::Chats, ""),
    ("appearance/auto-night-mode", Page::Chats, "auto-night"),
    ("appearance/animations", Page::Chats, "moving"),
    ("appearance/stickers-and-emoji", Page::Stickers, ""),
    ("appearance/stickers-and-emoji/emoji/quick-reaction", Page::Chats, "quick-reaction"),
    ("power-saving", Page::Chats, "moving"),
    ("ask-question", Page::Main, "settings-ask"),
    ("features", Page::Main, "settings-features"),
    ("language", Page::Language, ""),
    ("language/show-button", Page::Language, "translate-show"),
    ("language/do-not-translate", Page::Language, "translate-skip"),
];

/// The link as it was written, without `tg://settings/`
fn written(section: &SettingsSection) -> String {
    use SettingsSection as S;
    let (name, rest) = match section {
        S::AskQuestion => ("ask-question", ""),
        S::Features => ("features", ""),
        S::Appearance(section) => ("appearance", section.subsection.as_str()),
        S::ChatFolders(section) => ("folders", section.subsection.as_str()),
        S::DataAndStorage(section) => ("data", section.subsection.as_str()),
        S::Devices(section) => ("devices", section.subsection.as_str()),
        S::EditProfile(section) => ("edit", section.subsection.as_str()),
        S::Language(section) => ("language", section.subsection.as_str()),
        S::Notifications(section) => ("notifications", section.subsection.as_str()),
        S::PowerSaving(section) => ("power-saving", section.subsection.as_str()),
        S::PrivacyAndSecurity(section) => ("privacy", section.subsection.as_str()),
        S::MyStars(section) => ("stars", section.subsection.as_str()),
        S::MyToncoins => ("ton", ""),
        S::Premium => ("premium", ""),
        S::Business(section) => ("business", section.subsection.as_str()),
        _ => ("", ""),
    };
    [name, rest].join("/").trim_end_matches('/').into()
}

/// The page and the row that a path means. What there is no page for leads
/// to the first one.
fn meant(path: &str) -> (Page, &'static str) {
    let begins = |link: &str| path.strip_prefix(link).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let found = LINKS.iter().filter(|(link, ..)| begins(link)).max_by_key(|(link, ..)| link.len());
    let (page, row) = found.map_or((Page::Main, ""), |(_, page, row)| (*page, *row));
    // Every privacy setting has its exceptions.
    match (page, path.rsplit('/').next()) {
        (Page::Rule(_), Some("always")) => (page, "except-allow"),
        (Page::Rule(_), Some("never")) => (page, "except-refuse"),
        _ => (page, row),
    }
}

/// The link to a row, or to a page
pub fn address(page: Page, row: &str) -> Option<String> {
    let found = LINKS.iter().find(|(_, to, at)| (*to, *at) == (page, row));
    found.map(|(path, ..)| format!("tg://settings/{path}"))
}

impl Rustgram {
    /// Follows a link to a section of the settings.
    pub fn open_settings_link(
        &mut self,
        section: Option<SettingsSection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(section, Some(SettingsSection::Faq)) {
            return self.open_faq(window, cx);
        }
        if self.settings.is_none() {
            self.open_settings(window, cx);
        }
        let (page, row) = section.as_ref().map_or((Page::Main, ""), |section| meant(&written(section)));
        let page = if matches!(section, Some(SettingsSection::Search)) { Page::Search } else { page };
        // The list says what each of them gives and how to have it.
        let page = match page {
            Page::Business(area) if area.needs_premium() && !self.may_have_status() => Page::Business(Area::Home),
            _ => page,
        };
        self.turn_to(page, window, cx);
        light(row);
        // Some links open what the row would.
        match row {
            "star-top-up" => self.star_top_up(0, crate::stars::topup::Why::Own, window, cx),
            "star-stats" => self.star_open_earn(self.me, window, cx),
            "star-gift" => self.star_choose_friend(window, cx),
            _ => {}
        }
        let name = self.people.get(&self.me).map(|me| me.username.clone()).filter(|name| !name.is_empty());
        if let (Some(SettingsSection::QrCode(_)), Some(name)) = (section, name) {
            self.ask(Dialog::Qr(format!("https://t.me/{name}")), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_to_the_nearest_row() {
        assert_eq!(meant("privacy/2sv/change-email"), (Page::Password, "password-email"));
        assert_eq!(meant("privacy/calls/never"), (Page::Rule(Private::Calls), "except-refuse"));
        assert_eq!(meant("privacy/calls/p2p/always"), (Page::Rule(Private::Peer), "except-allow"));
        assert_eq!(meant("notifications/groups/preview"), (Page::Notifications, "scope-groups"));
        // Not the beginning of a word
        assert_eq!(meant("privacy/biography"), (Page::Privacy, ""));
        assert_eq!(meant(""), (Page::Main, ""));
        let section = types::SettingsSectionPrivacyAndSecurity { subsection: "last-seen/hide-read-time".into() };
        assert_eq!(meant(&written(&SettingsSection::PrivacyAndSecurity(section))), (Page::Privacy, "read-date"));
        let section = types::SettingsSectionDevices::default();
        assert_eq!(meant(&written(&SettingsSection::Devices(section))), (Page::Sessions, ""));
        assert_eq!(meant(&written(&SettingsSection::Premium)), (Page::Premium, ""));
        let section = types::SettingsSectionBusiness { subsection: "hours/edit".into() };
        assert_eq!(meant(&written(&SettingsSection::Business(section))), (Page::Business(Area::Hours), ""));
        let section = types::SettingsSectionMyStars { subsection: "gift".into() };
        assert_eq!(meant(&written(&SettingsSection::MyStars(section))), (Page::Stars { ton: false }, "star-gift"));
        assert_eq!(meant(&written(&SettingsSection::MyToncoins)), (Page::Stars { ton: true }, ""));
        assert_eq!(address(Page::Privacy, "account-ttl").unwrap(), "tg://settings/privacy/self-destruct");
        assert_eq!(address(Page::Data, "downloads"), None);
    }

    #[test]
    fn every_row_of_a_link_is_somewhere() {
        let sources = crate::app::hidden::sources();
        let named = |id: &str| {
            sources.iter().any(|(file, text)| {
                file != "search.rs" && file != "links.rs" && text.contains(&format!("\"{id}\""))
            })
        };
        let gone: Vec<_> = LINKS.iter().filter(|(_, _, id)| !id.is_empty() && !named(id)).collect();
        assert!(gone.is_empty(), "no such rows: {gone:?}");
    }
}
