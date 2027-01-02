//! What Telegram allows only so many of, and how many more with Premium.
//! boxes/premium_limits_box.cpp

use super::{Sheet, draw};
use crate::{
    kit::{
        boxes::{button, buttons, heading, label_rich},
        lang::{t, tf, tn},
    },
    stars::sheet::{Bill, WIDE},
    telegram::model::{ALL, ARCHIVE},
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{enums::{PremiumLimit, PremiumLimitType}, functions};

/// What there is too much of
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pins,
    ArchivePins,
    /// Pinned, added to or kept out of a folder
    FolderPins,
    Inside,
    Outside,
    Folders,
    /// Folders with links, and the links of one
    Shared,
    Invites,
    Channels,
    Links,
    Caption,
    File,
}

#[derive(Clone, Copy, Debug)]
pub struct Limit {
    kind: Kind,
    usual: i64,
    more: i64,
}

/// The biggest file without Premium and with it: kFileSizeLimit
pub const FILE: [u64; 2] = [2000 << 20, 4000 << 20];

impl Kind {
    /// What an error of Telegram or of TDLib means. `folder` is the one whose
    /// chats were on the screen.
    pub fn of(message: &str, folder: i32) -> Option<Self> {
        let known = [
            ("number of pinned chats exceeded", Self::pins(folder)),
            ("PINNED_DIALOGS_TOO_MUCH", Self::pins(folder)),
            ("number of included chats exceeded", Self::Inside),
            ("FILTER_INCLUDE_TOO_MUCH", Self::Inside),
            ("number of excluded chats exceeded", Self::Outside),
            ("number of chat folders exceeded", Self::Folders),
            ("DIALOG_FILTERS_TOO_MUCH", Self::Folders),
            ("FILTERS_TOO_MUCH", Self::Folders),
            ("CHATLISTS_TOO_MUCH", Self::Shared),
            ("INVITES_TOO_MUCH", Self::Invites),
            ("CHANNELS_TOO_MUCH", Self::Channels),
            ("ADMIN_PUBLIC_TOO_MUCH", Self::Links),
            ("CAPTION_TOO_LONG", Self::Caption),
            ("caption is too long", Self::Caption),
            ("File is too big", Self::File),
        ];
        // Of somebody who is invited, it says nothing about the user.
        if message.contains("USER_CHANNELS_TOO_MUCH") {
            return None;
        }
        known.into_iter().find(|(part, _)| message.contains(part)).map(|(_, kind)| kind)
    }

    pub fn pins(folder: i32) -> Self {
        match folder {
            ALL => Self::Pins,
            ARCHIVE => Self::ArchivePins,
            _ => Self::FolderPins,
        }
    }

    /// The option of TDLib with the limit of this user
    fn option(self) -> &'static str {
        match self {
            Self::Pins => "pinned_chat_count_max",
            Self::ArchivePins => "pinned_archived_chat_count_max",
            Self::FolderPins | Self::Inside | Self::Outside => "chat_folder_chosen_chat_count_max",
            Self::Folders => "chat_folder_count_max",
            _ => "",
        }
    }

    /// How Telegram calls it, and the usual numbers
    fn asked(self) -> (Option<PremiumLimitType>, i64, i64) {
        use PremiumLimitType as T;
        match self {
            Self::Pins => (Some(T::PinnedChatCount), 5, 10),
            Self::ArchivePins => (Some(T::PinnedArchivedChatCount), 100, 200),
            Self::FolderPins | Self::Inside | Self::Outside => (Some(T::ChatFolderChosenChatCount), 100, 200),
            Self::Folders => (Some(T::ChatFolderCount), 10, 20),
            Self::Shared => (Some(T::ShareableChatFolderCount), 2, 20),
            Self::Invites => (Some(T::ChatFolderInviteLinkCount), 3, 100),
            Self::Channels => (Some(T::SupergroupCount), 500, 1000),
            Self::Links => (Some(T::CreatedPublicChatCount), 10, 20),
            Self::Caption => (Some(T::CaptionLength), 1024, 2048),
            Self::File => (None, 2, 4),
        }
    }

    /// The sign in the bubble, the title, and what is said in two parts
    fn look(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Pins | Self::ArchivePins | Self::FolderPins => {
                ("limits_pins", "lng_filter_pin_limit_title", "lng_filter_pin_limit1", "lng_filter_pin_limit2")
            }
            Self::Inside => {
                ("limits_chats", "lng_filter_chats_limit_title", "lng_filter_chats_limit1", "lng_filter_chats_limit2")
            }
            Self::Outside => {
                ("limits_chats", "lng_filter_chats_limit_title", "lng_filter_chats_exlude_limit1", "lng_filter_chats_limit2")
            }
            Self::Folders => ("limits_folders", "lng_filters_limit_title", "lng_filters_limit1", "lng_filters_limit2"),
            Self::Shared => {
                ("limits_folders", "lng_filter_shared_limit_title", "lng_filter_shared_limit1", "lng_filter_shared_limit2")
            }
            Self::Invites => {
                ("limits_links", "lng_filter_links_limit_title", "lng_filter_links_limit1", "lng_filter_links_limit2")
            }
            Self::Channels => ("limits_groups", "lng_channels_limit_title", "lng_channels_limit1", "lng_channels_limit2"),
            Self::Links => ("limits_links", "lng_links_limit_title", "lng_links_limit1", "lng_links_limit2"),
            Self::Caption => ("limits_chats", "lng_caption_limit_title", "lng_caption_limit1", "lng_caption_limit2"),
            Self::File => ("limits_files", "lng_file_size_limit_title", "lng_file_size_limit1", "lng_file_size_limit2"),
        }
    }

    fn written(self, count: i64) -> String {
        match self {
            Self::File => tn("lng_file_size_limit", count, &[]),
            _ => count.to_string(),
        }
    }
}

impl Limit {
    /// The words under the line
    fn words(&self, premium: bool, offered: bool) -> String {
        let (_, _, first, second) = self.kind.look();
        let say = |key: &str, count: i64| match self.kind {
            Kind::File => tf(key, &[("size", &self.kind.written(count))]),
            _ => tn(key, count, &[]),
        };
        let first = say(first, if premium { self.more } else { self.usual });
        let second = match (offered, self.kind) {
            (true, _) => say(second, self.more),
            (false, Kind::Channels) => t("lng_channels_limit2_final").into(),
            (false, Kind::Links) => format!("{}.", t("lng_links_limit2_final")),
            (false, _) => String::new(),
        };
        format!("{first} {second}").trim().to_string()
    }
}

impl Rustgram {
    /// Whether one more fits where there are `count` already. TDLib tells how
    /// many there may be.
    pub fn premium_room(&self, kind: Kind, count: usize) -> bool {
        let (_, usual, more) = kind.asked();
        let known = self.premium.most.get(kind.option()).copied();
        (count as i64) < known.unwrap_or(if self.has_premium() { more } else { usual })
    }

    /// Tells that there is no room for more, with what Premium would give.
    pub fn premium_limit(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let (asked, usual, more) = kind.asked();
        let limit = Limit { kind, usual, more };
        let show = |this: &Self, limit, cx: &mut Context<Self>| {
            this.star_with_window(cx, move |this, window, cx| this.premium_open(Sheet::Limit(limit), window, cx))
        };
        let (Some(client), Some(asked)) = (self.client(), asked) else { return show(self, limit, cx) };
        cx.spawn(async move |this, cx| {
            let found = functions::get_premium_limit(asked, client).await;
            let limit = match found {
                Ok(PremiumLimit::PremiumLimit(found)) => {
                    Limit { kind, usual: found.default_value.into(), more: found.premium_value.into() }
                }
                Err(_) => limit,
            };
            let _ = this.update(cx, |this, cx| show(this, limit, cx));
        })
        .detach();
    }

    /// Whether an error was about such a limit. Then a box tells of it.
    pub fn premium_limit_met(&mut self, message: &str, cx: &mut Context<Self>) -> bool {
        let Some(kind) = Kind::of(message, self.folder) else { return false };
        self.premium_limit(kind, cx);
        true
    }

    /// The bubble and the line, which are not there when nothing is for sale
    fn limit_graphic(&self, limit: &Limit, room: f32) -> Div {
        let (kind, premium, closed) = (limit.kind, self.has_premium(), self.premium.closed);
        // kLimitRowRatio: the line is always cut in the middle, and there the
        // bubble of somebody without Premium stands.
        let (now, part) = if premium && !closed { (limit.more, 1.) } else { (if premium { limit.more } else { limit.usual }, 0.5) };
        let more = kind.written(limit.more);
        div()
            .pt(px(10.))
            .pb(px(15.))
            .child(draw::bubble(kind.look().0, &kind.written(now), part, room, &draw::LIMIT))
            .when(!closed, |el| {
                let line = draw::line((t("lng_premium_free"), ""), (t("lng_premium"), &more), 0.5, false);
                el.child(div().pt(px(11.)).child(line))
            })
    }

    /// The top of PublicLinksLimitBox for somebody who may have `now` links
    pub fn premium_links_head(&self, now: i64, room: f32) -> (Div, String) {
        // With Premium it is always twice as many.
        let limit = match self.has_premium() {
            true => Limit { kind: Kind::Links, usual: now / 2, more: now },
            false => Limit { kind: Kind::Links, usual: now, more: now * 2 },
        };
        (self.limit_graphic(&limit, room), limit.words(self.has_premium(), self.premium_offered()))
    }

    /// SimpleLimitBox
    pub fn limit_box(&self, bill: &Bill, limit: &Limit, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let (premium, offered) = (self.has_premium(), self.premium_offered());
        let (_, title, ..) = limit.kind.look();
        let close = cx.listener(move |this, _: &gpui::ClickEvent, window: &mut Window, cx| this.star_close(serial, window, cx));
        let room = WIDE - 2. * 24.; // boxRowPadding
        div()
            .flex()
            .flex_col()
            .child(heading(t(title)))
            .child(div().px(px(24.)).child(self.limit_graphic(limit, room)))
            .child(div().px(px(24.)).pb(px(8.)).child(label_rich(&limit.words(premium, offered))))
            .child(match offered {
                false => buttons().child(button("box-ok", t("lng_box_ok"), "lightButtonFg").on_click(close)),
                true => buttons()
                    .child(button("box-cancel", t("lng_cancel"), "lightButtonFg").on_click(close))
                    .child(button("box-ok", t("lng_limits_increase"), "lightButtonFg").on_click(
                        cx.listener(move |this, _, window, cx| this.star_press(serial, window, cx)),
                    )),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_about_limits_are_known() {
        for (message, folder, kind) in [
            ("The maximum number of pinned chats exceeded", ALL, Some(Kind::Pins)),
            ("The maximum number of pinned chats exceeded", 7, Some(Kind::FolderPins)),
            ("The maximum number of pinned chats exceeded", ARCHIVE, Some(Kind::ArchivePins)),
            ("The maximum number of chat folders exceeded", ALL, Some(Kind::Folders)),
            ("The maximum number of excluded chats exceeded", 7, Some(Kind::Outside)),
            ("CHATLISTS_TOO_MUCH", ALL, Some(Kind::Shared)),
            ("CHANNELS_TOO_MUCH", ALL, Some(Kind::Channels)),
            ("CHANNELS_ADMIN_PUBLIC_TOO_MUCH", ALL, Some(Kind::Links)),
            // It is about somebody else.
            ("USER_CHANNELS_TOO_MUCH", ALL, None),
            ("USERS_TOO_MUCH", ALL, None),
            ("CHAT_ADMIN_REQUIRED", ALL, None),
        ] {
            assert_eq!(Kind::of(message, folder), kind, "{message}");
        }
    }

    #[test]
    fn a_limit_offers_more_only_to_those_who_may_buy_it() {
        let limit = Limit { kind: Kind::Folders, usual: 10, more: 20 };
        let words = limit.words(false, true);
        assert!(words.contains("10") && words.contains("20"), "{words}");
        // With Premium the limit is the big one, and nothing is offered.
        let words = limit.words(true, false);
        assert!(words.contains("20") && !words.contains("Premium"), "{words}");
        let words = Limit { kind: Kind::File, usual: 2, more: 4 }.words(false, true);
        assert!(words.contains('2') && words.contains('4') && !words.contains('{'), "{words}");
    }
}
