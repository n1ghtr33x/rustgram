//! What strangers may do: write to the user, for stars too, and give gifts,
//! and which picture they see: EditMessagesPrivacyBox of
//! boxes/edit_privacy_box.cpp and the controllers of
//! settings/settings_privacy_controllers.cpp.

use crate::kit::lang::t;
use super::*;
use crate::{
    kit::emoji,
    kit::icons::icon,
    kit::lang::tf,
    kit::theme::c,
    people::face::Whose,
    settings::account::Step,
    ui::avatar,
};
use gpui::{AnyElement, FontWeight, div, px};
use tdlib_rs::{
    enums::{self, UserFullInfo},
    functions,
};

/// kDefaultPrivateMessagesPrice
const PRICE: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Writers {
    All,
    /// Contacts and those with Premium
    Known,
    /// Others pay so many stars for a message
    Paying(i64),
}

impl Writers {
    fn read(settings: &types::NewChatPrivacySettings) -> Self {
        match (settings.incoming_paid_message_star_count, settings.allow_new_chats_from_unknown_users) {
            (1.., _) => Self::Paying(settings.incoming_paid_message_star_count),
            (_, true) => Self::All,
            (_, false) => Self::Known,
        }
    }

    fn settings(self) -> types::NewChatPrivacySettings {
        types::NewChatPrivacySettings {
            allow_new_chats_from_unknown_users: self != Self::Known,
            incoming_paid_message_star_count: if let Self::Paying(stars) = self { stars } else { 0 },
        }
    }
}

/// The prices that the slider goes through, with the one that is set:
/// SetupChargeSlider
fn prices(most: i64, now: i64) -> Vec<i64> {
    let mut all: Vec<i64> = (1..most.min(100)).collect();
    all.extend((100..most.min(1000)).step_by(10));
    all.extend((1000..=most).step_by(100));
    all.push(now.max(1));
    all.sort();
    all.dedup();
    all
}

/// The kinds of gifts, as the page names them
const GIFTS: [(&str, &str); 5] = [
    ("gifts-limited", "lng_edit_privacy_gifts_limited"),
    ("gifts-unlimited", "lng_edit_privacy_gifts_unlimited"),
    ("gifts-unique", "lng_edit_privacy_gifts_unique"),
    ("gifts-channels", "lng_edit_privacy_gifts_channels"),
    ("gifts-premium", "lng_edit_privacy_gifts_premium"),
];

fn gift_kinds(types: &mut types::AcceptedGiftTypes) -> [&mut bool; 5] {
    [
        &mut types.limited_gifts,
        &mut types.unlimited_gifts,
        &mut types.upgraded_gifts,
        &mut types.gifts_from_channels,
        &mut types.premium_subscription,
    ]
}

impl Rustgram {
    /// The gifts that the user takes, and the picture for strangers.
    pub fn load_guests(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let types = types::AcceptedGiftTypes {
                unlimited_gifts: true,
                limited_gifts: true,
                upgraded_gifts: true,
                gifts_from_channels: true,
                premium_subscription: true,
            };
            return self.change_settings(
                |settings| {
                    settings.newcomers.get_or_insert(Writers::All.settings());
                    settings.gifts.get_or_insert(types::GiftSettings { show_gift_button: false, accepted_gift_types: types });
                    settings.public_photo.get_or_insert(None);
                },
                cx,
            );
        };
        let me = self.me;
        cx.spawn(async move |this, cx| {
            let writers = functions::get_new_chat_privacy_settings(client).await;
            let info = functions::get_user_full_info(me, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(enums::NewChatPrivacySettings::NewChatPrivacySettings(found)) = writers {
                    this.change_settings(|settings| settings.newcomers = Some(found), cx);
                }
                let Ok(UserFullInfo::UserFullInfo(info)) = info else { return };
                let small = info.public_photo.as_ref().and_then(|photo| {
                    let size = photo.sizes.iter().min_by_key(|size| size.width)?;
                    Some((photo.id, size.photo.clone()))
                });
                if let Some((_, file)) = &small {
                    this.fetch(file, cx);
                }
                this.change_settings(
                    |settings| {
                        settings.gifts = Some(info.gift_settings);
                        settings.public_photo = Some(small.map(|(id, file)| (id, file.id)));
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    /// Says that a setting is for those with Premium, if the user has none.
    pub fn premium_missing(&mut self, text: &'static str, cx: &mut Context<Self>) -> bool {
        let missing = !self.may_have_status();
        if missing {
            let feature = if text == "lng_messages_privacy_premium" { "message_privacy" } else { "" };
            self.premium_needed(feature, tf(text, &[("link", t("lng_settings_generic_subscribe_link"))]), cx);
        }
        missing
    }

    /// Whether a choice needs Premium that the user does not have:
    /// premiumClickedCallback
    pub fn rule_locked(&mut self, private: Private, who: Who, cx: &mut Context<Self>) -> bool {
        private == Private::Voices && who != Who::All && self.premium_missing("lng_settings_privacy_premium", cx)
    }

    // Who may write

    pub fn messages_page(&self, settings: &Settings, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(now) = settings.newcomers.as_ref().map(Writers::read) else {
            return vec![note(t("own_loading")).pt(px(14.)).into_any_element()];
        };
        let paying = matches!(now, Writers::Paying(_));
        // Without this option Telegram takes no stars from anybody here.
        let sells = settings.on("can_enable_paid_messages") == Some(true);
        let mut body = vec![head(t("lng_messages_privacy_subtitle")).into_any_element()];
        for (id, label, writers, shown) in [
            ("writers-all", "lng_messages_privacy_everyone", Writers::All, true),
            ("writers-known", "lng_messages_privacy_restricted", Writers::Known, true),
            ("writers-paying", "lng_messages_privacy_charge", Writers::Paying(PRICE), sells || paying),
        ] {
            let on = now == writers || paying && matches!(writers, Writers::Paying(_));
            let locked = writers != Writers::All && !self.may_have_status();
            let row = if locked { locked_choice(id, t(label), scale) } else { choice(id, t(label), on) };
            body.extend(shown.then(|| {
                row.on_click(cx.listener(move |this, _, _, cx| {
                    if !on && !(locked && this.premium_missing("lng_messages_privacy_premium", cx)) {
                        this.set_writers(writers, true, cx);
                    }
                }))
                .into_any_element()
            }));
        }
        let about = if paying { "lng_messages_privacy_charge_about" } else { "lng_messages_privacy_about" };
        body.push(note(t(about)).into_any_element());
        let Writers::Paying(stars) = now else { return body };
        let all = prices(settings.number("paid_message_star_count_max", 10_000), stars);
        let last = (all.len() - 1).max(1) as f32;
        let at = all.iter().position(|price| *price == stars).unwrap_or(0) as f32 / last;
        let share = settings.number("paid_message_earnings_per_mille", 850);
        let cents = settings.number("thousand_star_to_usd_rate", 1300);
        let dollars = stars as f64 * share as f64 * cents as f64 / 1000. / 1000. / 100.;
        let price = div()
            .flex_none()
            .px(px(22.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(slider_of(
                "writers-price",
                at,
                all.len() - 1,
                cx.listener(move |this, (part, done): &(f32, bool), _, cx| {
                    let stars = all[(part * last).round() as usize];
                    this.set_writers(Writers::Paying(stars), *done, cx)
                }),
            ))
            .child(
                div()
                    .w(px(76.))
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(4.))
                    .text_color(c("windowActiveTextFg"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("menu_star", c("windowActiveTextFg"), scale))
                    .child(stars.to_string()),
            );
        body.extend([
            gap().into_any_element(),
            head(t("lng_messages_privacy_price")).into_any_element(),
            price.into_any_element(),
            note(tf(
                "lng_messages_privacy_price_about",
                &[("percent", &format!("{}%", share as f64 / 10.)), ("amount", &format!("~${dollars:.2}"))],
            ))
            .into_any_element(),
            gap().into_any_element(),
            head(t("lng_messages_privacy_exceptions")).into_any_element(),
        ]);
        let free = settings.rules.get(&Private::Unpaid).map_or("...".into(), |access| access.always.words(|id| self.crowd(id)));
        body.extend([
            row("writers-free", Private::Unpaid.label(), free)
                .on_click(cx.listener(|this, _, window, cx| this.ask_except(Private::Unpaid, true, window, cx)))
                .into_any_element(),
            note(t("lng_messages_privacy_remove_about")).into_any_element(),
        ]);
        body
    }

    /// Shows who may write, and tells Telegram when `done`: not while the
    /// price is still pulled.
    fn set_writers(&mut self, writers: Writers, done: bool, cx: &mut Context<Self>) {
        let new = writers.settings();
        self.change_settings(|settings| settings.newcomers = Some(new.clone()), cx);
        let Some(client) = self.client().filter(|_| done) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_new_chat_privacy_settings(new, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.settings_failed(error, cx);
                    this.load_guests(cx);
                });
            }
        })
        .detach();
    }

    // Gifts

    /// The icon in chats, above the choice
    pub fn gifts_above(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(gifts) = &settings.gifts else { return Vec::new() };
        let on = gifts.show_gift_button && self.may_have_status();
        let about = tf("lng_edit_privacy_gifts_show_icon_about", &[("emoji", "🎁")]);
        vec![
            toggle("gifts-icon", t("lng_edit_privacy_gifts_show_icon"), on)
                .mt(px(6.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_gifts(|gifts| gifts.show_gift_button = !on, cx)
                }))
                .into_any_element(),
            note(emoji::text(&about)).into_any_element(),
            gap().into_any_element(),
        ]
    }

    /// The kinds of gifts, below the exceptions
    pub fn gifts_below(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(mut gifts) = settings.gifts.clone() else { return Vec::new() };
        let on = gift_kinds(&mut gifts.accepted_gift_types).map(|on| *on || !self.may_have_status());
        let mut body = vec![gap().into_any_element(), head(t("lng_edit_privacy_gifts_types")).into_any_element()];
        for (i, (id, label)) in GIFTS.into_iter().enumerate() {
            let on = on[i];
            body.push(
                toggle(id, t(label), on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_gifts(|gifts| *gift_kinds(&mut gifts.accepted_gift_types)[i] = !on, cx)
                    }))
                    .into_any_element(),
            );
        }
        body.push(note(t("lng_edit_privacy_gifts_types_about")).into_any_element());
        body
    }

    fn change_gifts(&mut self, change: impl FnOnce(&mut types::GiftSettings), cx: &mut Context<Self>) {
        if self.premium_missing("lng_settings_generic_subscribe", cx) {
            return;
        }
        let Some(gifts) = self.settings.as_mut().and_then(|settings| settings.gifts.as_mut()) else { return };
        change(gifts);
        let new = gifts.clone();
        cx.notify();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_gift_settings(new, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.settings_failed(error, cx);
                    this.load_guests(cx);
                });
            }
        })
        .detach();
    }

    // The picture for those from whom the others are hidden

    pub fn public_photo_rows(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(photo) = settings.public_photo else { return Vec::new() };
        let label = match photo {
            Some(_) => t("lng_edit_privacy_profile_photo_public_update"),
            None => t("lng_edit_privacy_profile_photo_public_set"),
        };
        let face = photo.map(|(_, file)| avatar(self.me, &self.brief_name(), self.files.get(&file), 28.));
        let mut body = vec![
            gap().into_any_element(),
            row("public-photo", label, String::new())
                .children(face)
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                    this.face_ask(Whose { public: true, ..Whose::default() }, event.position(), cx)
                }))
                .into_any_element(),
        ];
        if photo.is_some() {
            body.push(
                danger("public-photo-drop", t("lng_edit_privacy_profile_photo_public_remove"))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_form(Step::DropPublic, window, cx)))
                    .into_any_element(),
            );
        }
        body.push(note(t("lng_edit_privacy_profile_photo_public_about")).into_any_element());
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_go_in_growing_steps() {
        let all = prices(10_000, 10);
        assert_eq!((all.len(), all[0], all[98]), (99 + 90 + 91, 1, 99));
        assert_eq!((all[99], all[100], all[189], all[190], all.last()), (100, 110, 1000, 1100, Some(&10_000)));
        // A price that another program has set stays among them.
        let odd = prices(10_000, 155);
        assert_eq!((odd.len(), odd.contains(&155)), (all.len() + 1, true));
        assert_eq!(prices(50, 0).len(), 49);
        for writers in [Writers::All, Writers::Known, Writers::Paying(10)] {
            assert_eq!(Writers::read(&writers.settings()), writers);
        }
        // Who pays has to be let in.
        assert!(Writers::Paying(5).settings().allow_new_chats_from_unknown_users);
    }
}
