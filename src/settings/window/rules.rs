//! Who is let in by each privacy setting, and the rules for Telegram that say
//! so: Api::UserPrivacy of api/api_user_privacy.cpp. A mistake in them shows
//! the user's data to somebody, so they are made in one place only.

use crate::kit::lang::{t, tf, tn};
use tdlib_rs::{
    enums::{UserPrivacySetting, UserPrivacySettingRule as Rule},
    types,
};

/// What others may see or do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Private {
    Phone,
    Status,
    Photo,
    Forwards,
    Calls,
    Voices,
    Birthday,
    Gifts,
    Bio,
    Music,
    Invites,
    /// Calls without the servers of Telegram between
    Peer,
    /// Who finds the user by the phone number
    Finding,
    /// Who writes for free when messages cost stars
    Unpaid,
}

/// All of them, first those that have a row on the page.
pub const PRIVATE: [Private; 14] = [
    Private::Phone,
    Private::Status,
    Private::Photo,
    Private::Forwards,
    Private::Calls,
    Private::Voices,
    Private::Birthday,
    Private::Gifts,
    Private::Bio,
    Private::Music,
    Private::Invites,
    Private::Peer,
    Private::Finding,
    Private::Unpaid,
];
pub const ROWS: usize = 11;

impl Private {
    pub fn label(self) -> &'static str {
        t(match self {
            Self::Phone => "lng_settings_phone_number_privacy",
            Self::Status => "lng_settings_last_seen",
            Self::Photo => "lng_settings_profile_photo_privacy",
            Self::Forwards => "lng_settings_forwards_privacy",
            Self::Calls => "lng_settings_calls",
            Self::Voices => "lng_settings_voices_privacy",
            Self::Birthday => "lng_settings_birthday_privacy",
            Self::Gifts => "lng_settings_gifts_privacy",
            Self::Bio => "lng_settings_bio_privacy",
            Self::Music => "lng_settings_saved_music_privacy",
            Self::Invites => "lng_settings_groups_invite",
            Self::Peer => "lng_edit_privacy_calls_p2p_title",
            Self::Finding => "lng_edit_privacy_phone_number_find",
            Self::Unpaid => "lng_messages_privacy_remove_fee",
        })
    }

    /// The words of its page: `lng_edit_privacy_…_header` and the like
    pub fn words(self, what: &str) -> String {
        let name = match self {
            // The last two have no page of their own and need the label only.
            Self::Phone | Self::Finding | Self::Unpaid => "phone number",
            Self::Status => "lastseen",
            Self::Photo => "profile photo",
            Self::Forwards => "forwards",
            Self::Calls => "calls",
            Self::Voices => "voices",
            Self::Birthday => "birthday",
            Self::Gifts => "gifts",
            Self::Bio => "about",
            Self::Music => "saved music",
            Self::Invites => "groups",
            Self::Peer => "calls p2p",
        };
        tf(&format!("lng_edit_privacy_{}_{what}", name.replace(' ', "_")), &[])
    }

    pub fn setting(self) -> UserPrivacySetting {
        match self {
            Self::Phone => UserPrivacySetting::ShowPhoneNumber,
            Self::Status => UserPrivacySetting::ShowStatus,
            Self::Photo => UserPrivacySetting::ShowProfilePhoto,
            Self::Forwards => UserPrivacySetting::ShowLinkInForwardedMessages,
            Self::Calls => UserPrivacySetting::AllowCalls,
            Self::Voices => UserPrivacySetting::AllowPrivateVoiceAndVideoNoteMessages,
            Self::Birthday => UserPrivacySetting::ShowBirthdate,
            Self::Gifts => UserPrivacySetting::AutosaveGifts,
            Self::Bio => UserPrivacySetting::ShowBio,
            Self::Music => UserPrivacySetting::ShowProfileAudio,
            Self::Invites => UserPrivacySetting::AllowChatInvites,
            Self::Peer => UserPrivacySetting::AllowPeerToPeerCalls,
            Self::Finding => UserPrivacySetting::AllowFindingByPhoneNumber,
            Self::Unpaid => UserPrivacySetting::AllowUnpaidMessages,
        }
    }

    /// Whether everybody with Premium can be let in: allowPremiumsToggle
    pub fn by_premium(self, allow: bool) -> bool {
        self == Self::Invites && allow
    }

    /// Whether bots and mini apps can be chosen: allowMiniAppsToggle
    pub fn by_bots(self) -> bool {
        self == Self::Gifts
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Who {
    All,
    Contacts,
    #[default]
    Nobody,
}

impl Who {
    pub fn label(self, private: Private) -> &'static str {
        t(match self {
            Self::All => "lng_edit_privacy_everyone",
            Self::Contacts => "lng_edit_privacy_contacts",
            Self::Nobody if private == Private::Peer => "lng_edit_privacy_calls_p2p_nobody",
            Self::Nobody => "lng_edit_privacy_nobody",
        })
    }
}

/// Those who are always let in, or never.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exceptions {
    pub people: Vec<i64>,
    pub groups: Vec<i64>,
    /// Everybody with Premium
    pub premium: bool,
    /// Bots and mini apps
    pub bots: bool,
}

impl Exceptions {
    /// A group counts as its members: ExceptionUsersCount
    fn count(&self, crowd: impl Fn(i64) -> usize) -> usize {
        self.people.len() + self.groups.iter().map(|id| crowd(*id)).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What the row says about them
    pub fn words(&self, crowd: impl Fn(i64) -> usize) -> String {
        let count = self.count(crowd);
        let users = || tn("lng_edit_privacy_exceptions_count", count as i64, &[]);
        match (self.premium, self.bots, count) {
            (false, false, 0) => t("lng_edit_privacy_exceptions_add").into(),
            (false, false, _) => users(),
            (true, _, 0) => t("lng_edit_privacy_premium").into(),
            (false, true, 0) => t("lng_edit_privacy_miniapps").into(),
            (true, ..) => tf("lng_edit_privacy_exceptions_premium_and", &[("users", &users())]),
            _ => tf("lng_edit_privacy_exceptions_miniapps_and", &[("users", &users())]),
        }
    }
}

/// What the user has chosen for one privacy setting
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub who: Who,
    pub always: Exceptions,
    pub never: Exceptions,
    /// Contacts are refused. No program offers it, but it must not get lost.
    no_contacts: bool,
}

impl Access {
    /// Reads the rules of Telegram. The first that fits counts, so who is
    /// named twice stays where the name comes first.
    pub fn read(rules: &[Rule]) -> Self {
        fn add(to: &mut Vec<i64>, other: &[i64], ids: &[i64]) {
            for id in ids {
                if !to.contains(id) && !other.contains(id) {
                    to.push(*id);
                }
            }
        }
        let mut read = Self::default();
        let mut who = None;
        for rule in rules {
            let Self { always, never, .. } = &mut read;
            match rule {
                Rule::AllowUsers(rule) => add(&mut always.people, &never.people, &rule.user_ids),
                Rule::RestrictUsers(rule) => add(&mut never.people, &always.people, &rule.user_ids),
                Rule::AllowChatMembers(rule) => add(&mut always.groups, &never.groups, &rule.chat_ids),
                Rule::RestrictChatMembers(rule) => add(&mut never.groups, &always.groups, &rule.chat_ids),
                Rule::AllowPremiumUsers => always.premium = true,
                Rule::AllowBots => always.bots = !never.bots,
                Rule::RestrictBots => never.bots = !always.bots,
                Rule::RestrictContacts => read.no_contacts = who != Some(Who::Contacts),
                Rule::AllowAll => _ = who.get_or_insert(Who::All),
                Rule::AllowContacts => _ = who.get_or_insert(Who::Contacts),
                Rule::RestrictAll => _ = who.get_or_insert(Who::Nobody),
            }
        }
        // Without a rule nobody is let in.
        read.who = who.unwrap_or_default();
        read
    }

    /// The rules for Telegram. The first that fits counts: a person is more
    /// exact than a group, and a group than a kind of users. The reference
    /// puts all that let in before all that refuse, so with it a refused
    /// person with Premium would get in.
    pub fn rules(&self) -> Vec<Rule> {
        let Self { who, always, never, no_contacts } = self;
        let mut rules = Vec::new();
        if !always.people.is_empty() {
            let user_ids = always.people.clone();
            rules.push(Rule::AllowUsers(types::UserPrivacySettingRuleAllowUsers { user_ids }));
        }
        if !never.people.is_empty() {
            let user_ids = never.people.clone();
            rules.push(Rule::RestrictUsers(types::UserPrivacySettingRuleRestrictUsers { user_ids }));
        }
        if !always.groups.is_empty() {
            let chat_ids = always.groups.clone();
            rules.push(Rule::AllowChatMembers(types::UserPrivacySettingRuleAllowChatMembers { chat_ids }));
        }
        if !never.groups.is_empty() {
            let chat_ids = never.groups.clone();
            rules.push(Rule::RestrictChatMembers(types::UserPrivacySettingRuleRestrictChatMembers { chat_ids }));
        }
        // Kinds that the choice covers already are left out: RulesToTL.
        if never.bots && *who != Who::Nobody {
            rules.push(Rule::RestrictBots);
        }
        if always.premium && *who != Who::All {
            rules.push(Rule::AllowPremiumUsers);
        }
        if always.bots && *who != Who::All {
            rules.push(Rule::AllowBots);
        }
        if *no_contacts {
            rules.push(Rule::RestrictContacts);
        }
        rules.extend(match who {
            Who::All => vec![Rule::AllowAll],
            Who::Contacts => vec![Rule::AllowContacts, Rule::RestrictAll],
            Who::Nobody => vec![Rule::RestrictAll],
        });
        rules
    }

    /// The same exceptions with another choice
    pub fn with(&self, who: Who) -> Self {
        Self { who, no_contacts: false, ..self.clone() }
    }

    pub fn exceptions(&self, allow: bool) -> &Exceptions {
        if allow { &self.always } else { &self.never }
    }

    /// Other exceptions of one kind. Nobody stays in both.
    pub fn with_exceptions(&self, allow: bool, new: Exceptions) -> Self {
        let mut changed = self.clone();
        let (mine, other) = match allow {
            true => (&mut changed.always, &mut changed.never),
            false => (&mut changed.never, &mut changed.always),
        };
        other.people.retain(|id| !new.people.contains(id));
        other.groups.retain(|id| !new.groups.contains(id));
        other.bots &= !new.bots;
        *mine = new;
        changed
    }

    /// Whether the row of these exceptions means anything with this choice.
    /// Those that are there already are never hidden.
    pub fn offers(&self, allow: bool) -> bool {
        let covered = if allow { Who::All } else { Who::Nobody };
        self.who != covered || !self.exceptions(allow).is_empty()
    }

    /// PrivacyString of settings_privacy_security.cpp
    pub fn describe(&self, private: Private, crowd: impl Fn(i64) -> usize) -> String {
        let Self { who, always, never, .. } = self;
        let base = match who {
            Who::All if never.bots => t("lng_edit_privacy_no_miniapps"),
            Who::Contacts if always.premium => t("lng_edit_privacy_contacts_and_premium"),
            Who::Contacts if always.bots => t("lng_edit_privacy_contacts_and_miniapps"),
            Who::Nobody if always.premium => t("lng_edit_privacy_premium"),
            Who::Nobody if always.bots => t("lng_edit_privacy_miniapps"),
            who => who.label(private),
        };
        match (always.count(&crowd), never.count(&crowd)) {
            (0, 0) => base.into(),
            (allowed, 0) => format!("{base} (+{allowed})"),
            (0, refused) => format!("{base} (−{refused})"),
            (allowed, refused) => format!("{base} (+{allowed}, −{refused})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(ids: &[i64]) -> Exceptions {
        Exceptions { people: ids.to_vec(), ..Default::default() }
    }

    /// Whom rules let in, as Telegram reads them: the first that fits counts.
    fn lets(rules: &[Rule], user: i64, groups: &[i64], (contact, premium, bot): (bool, bool, bool)) -> bool {
        let fits = |rule: &Rule| match rule {
            Rule::AllowUsers(rule) => rule.user_ids.contains(&user).then_some(true),
            Rule::RestrictUsers(rule) => rule.user_ids.contains(&user).then_some(false),
            Rule::AllowChatMembers(rule) => groups.iter().any(|id| rule.chat_ids.contains(id)).then_some(true),
            Rule::RestrictChatMembers(rule) => groups.iter().any(|id| rule.chat_ids.contains(id)).then_some(false),
            Rule::AllowPremiumUsers => premium.then_some(true),
            Rule::AllowBots => bot.then_some(true),
            Rule::RestrictBots => bot.then_some(false),
            Rule::AllowContacts => contact.then_some(true),
            Rule::RestrictContacts => contact.then_some(false),
            Rule::AllowAll => Some(true),
            Rule::RestrictAll => Some(false),
        };
        rules.iter().find_map(fits).unwrap_or(false)
    }

    #[test]
    fn the_rules_let_in_whom_the_user_has_chosen() {
        let always = Exceptions { people: vec![1], groups: vec![-10], premium: true, bots: false };
        let never = Exceptions { people: vec![2], groups: vec![-20], premium: false, bots: true };
        let (stranger, contact, premium, bot) =
            ((false, false, false), (true, false, false), (false, true, false), (false, false, true));
        for who in [Who::All, Who::Contacts, Who::Nobody] {
            let rules = Access { who, always: always.clone(), never: never.clone(), no_contacts: false }.rules();
            // A person is always as chosen, also with Premium and in any group.
            for groups in [&[][..], &[-10], &[-20], &[-10, -20]] {
                for kind in [stranger, contact, premium, bot] {
                    assert!(lets(&rules, 1, groups, kind), "{who:?}");
                    assert!(!lets(&rules, 2, groups, kind), "{who:?}");
                }
            }
            assert!(lets(&rules, 3, &[-10], stranger) && !lets(&rules, 3, &[-20], premium), "{who:?}");
            assert!(lets(&rules, 3, &[], premium) && !lets(&rules, 3, &[], bot), "{who:?}");
            assert_eq!(lets(&rules, 3, &[], contact), who != Who::Nobody);
            assert_eq!(lets(&rules, 3, &[], stranger), who == Who::All);
            assert!(matches!(rules.last(), Some(Rule::AllowAll | Rule::RestrictAll)));
        }
        // Mini apps that are always let in, and nobody else
        let apps = Access { always: Exceptions { bots: true, ..Default::default() }, ..Default::default() };
        assert_eq!(apps.rules(), [Rule::AllowBots, Rule::RestrictAll]);
        assert!(!lets(&[], 1, &[], contact));
    }

    #[test]
    fn exceptions_survive_a_change() {
        let access = Access { who: Who::Contacts, always: people(&[1, 2]), never: people(&[3]), no_contacts: false };
        let rules = access.rules();
        assert_eq!(Access::read(&rules), access);
        assert_eq!(access.describe(Private::Calls, |_| 1), format!("{} (+2, −1)", t("lng_edit_privacy_contacts")));
        let group = Exceptions { groups: vec![-7], ..people(&[1]) };
        assert_eq!(group.count(|id| if id == -7 { 12 } else { 0 }), 13);
        for who in [Who::All, Who::Contacts, Who::Nobody] {
            let new = access.with(who).rules();
            // The exceptions come first, because the first match counts.
            assert_eq!(new[..2], rules[..2]);
            assert_eq!(Access::read(&new), access.with(who));
        }
        assert_eq!(access.with(Who::All).with(Who::Contacts).rules(), rules);
        // Nobody is let in without a rule.
        assert_eq!(Access::read(&[]).who, Who::Nobody);
        // What another program has refused stays refused.
        let odd = [Rule::RestrictContacts, Rule::AllowAll];
        assert_eq!(Access::read(&odd).with_exceptions(true, people(&[])).rules(), odd);
        assert_eq!(Access::read(&odd).with(Who::Nobody).rules(), [Rule::RestrictAll]);
    }

    #[test]
    fn nobody_is_both_let_in_and_refused() {
        let access = Access::read(&[Rule::AllowBots, Rule::AllowContacts, Rule::RestrictAll]);
        let never = Exceptions { people: vec![1, 2], groups: vec![-5], premium: false, bots: true };
        let refused = access.with_exceptions(false, never.clone());
        assert_eq!((&refused.never, refused.always.bots), (&never, false));
        let both = refused.with_exceptions(true, people(&[2, 3]));
        assert_eq!((&both.always.people[..], &both.never.people[..]), (&[2, 3][..], &[1][..]));
        assert_eq!(both.never.groups, [-5]);
        // Rules that name a person twice: the first counts.
        let user_ids = vec![7];
        let twice = [
            Rule::RestrictUsers(types::UserPrivacySettingRuleRestrictUsers { user_ids: user_ids.clone() }),
            Rule::AllowUsers(types::UserPrivacySettingRuleAllowUsers { user_ids }),
            Rule::AllowAll,
        ];
        let read = Access::read(&twice);
        assert_eq!((read.never.people, read.always.people), (vec![7], vec![]));
    }

    #[test]
    fn every_setting_has_its_words() {
        for private in PRIVATE {
            assert!(!private.label().is_empty());
            for what in ["header", "always_empty", "never_empty", "always_title", "never_title", "exceptions"] {
                assert!(!private.words(what).is_empty());
            }
        }
        let all = Access { who: Who::All, ..Default::default() };
        assert!(!all.offers(true) && all.offers(false));
        assert!(all.with_exceptions(true, people(&[1])).offers(true));
    }
}
