//! The signs after a name: verified, a scam, Premium, or a custom emoji.

use crate::kit::lang::t;
use crate::{
    kit::icons::icon,
    telegram::model::{Reaction, ReactionKind},
    kit::theme::c,
    ui::{Rustgram, custom_picture},
};
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use tdlib_rs::{enums::EmojiStatusType, types};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Badge {
    pub verified: bool,
    /// What Telegram warns of
    pub warning: Option<&'static str>,
    pub premium: bool,
    /// A custom emoji in place of the star
    pub emoji: Option<i64>,
}

impl Badge {
    /// Keeps the emoji, which comes on its own.
    pub fn update(&mut self, status: Option<&types::VerificationStatus>, premium: bool) {
        self.verified = status.is_some_and(|status| status.is_verified);
        self.warning = match status {
            Some(status) if status.is_scam => Some(t("own_scam")),
            Some(status) if status.is_fake => Some(t("own_fake")),
            _ => None,
        };
        self.premium = premium;
    }
}

pub fn emoji_of(status: Option<&types::EmojiStatus>) -> Option<i64> {
    match &status?.r#type {
        EmojiStatusType::CustomEmoji(kind) => Some(kind.custom_emoji_id),
        EmojiStatusType::UpgradedGift(gift) => Some(gift.model_custom_emoji_id),
    }
}

impl Rustgram {
    pub fn set_status_emoji(
        &mut self,
        id: i64,
        status: Option<&types::EmojiStatus>,
        cx: &mut Context<Self>,
    ) {
        let emoji = emoji_of(status);
        self.gift_learn_worn(id, status);
        self.badges.entry(id).or_default().emoji = emoji;
        if let Some(emoji) = emoji {
            let kind = ReactionKind::Custom(emoji);
            self.want_custom(&[Reaction { kind, count: 1, chosen: false }], cx);
        }
    }

    /// What follows the name of a person, group or channel.
    pub fn badge(&self, id: i64, active: bool, scale: f32) -> Option<Div> {
        let badge = self.badges.get(&id).filter(|_| id != self.me)?;
        let pick = |name: &str| c(&if active { format!("{name}Active") } else { name.to_string() });
        let base = || div().flex_none().relative().ml(px(3.)).w(px(18.)).h(px(18.));
        let sign = |name, color| icon(name, color, scale).absolute().left_0().top(px(1.));
        if let Some(warning) = badge.warning {
            return Some(
                div()
                    .flex_none()
                    .ml(px(5.))
                    .mt(px(2.))
                    .h(px(14.))
                    .px(px(3.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(c("dialogsDraftFg"))
                    .text_color(c("dialogsDraftFg"))
                    .text_size(px(9.))
                    .line_height(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(warning),
            );
        }
        if badge.verified {
            return Some(
                base()
                    .child(sign("dialogs_dialogs_verified_star", pick("dialogsVerifiedIconBg")))
                    .child(sign("dialogs_dialogs_verified_check", pick("dialogsVerifiedIconFg"))),
            );
        }
        let own = badge.emoji.and_then(|emoji| {
            custom_picture(emoji, 18., scale, &self.custom, &self.files, &self.motions.of(crate::media::power::EMOJI_STATUS))
        });
        match own {
            Some(own) => Some(base().child(own)),
            None => (badge.premium || badge.emoji.is_some()).then(|| {
                base().child(sign("dialogs_dialogs_premium", pick("dialogsVerifiedIconBg")))
            }),
        }
    }

    pub fn add_demo_badges(&mut self) {
        let verified = Badge { verified: true, ..Badge::default() };
        let premium = Badge { premium: true, ..Badge::default() };
        let emoji = Badge { emoji: Some(crate::telegram::model::DEMO_EMOJI), ..premium };
        let warning = Badge { warning: Some("МОШЕННИКИ"), ..Badge::default() };
        self.badges.extend([(101, verified), (13, premium), (3, emoji)]);
        let shop = self.chats.iter().find(|chat| chat.title == "Доставка").map(|chat| chat.peer);
        self.badges.extend(shop.map(|id| (id, warning)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scam_is_told_before_a_fake() {
        let mut badge = Badge { emoji: Some(7), ..Badge::default() };
        let mut status = types::VerificationStatus {
            is_verified: false,
            is_scam: true,
            is_fake: true,
            bot_verification_icon_custom_emoji_id: 0,
        };
        badge.update(Some(&status), true);
        assert_eq!(badge, Badge { warning: Some("МОШЕННИКИ"), premium: true, emoji: Some(7), verified: false });
        status.is_scam = false;
        badge.update(Some(&status), true);
        assert_eq!(badge.warning, Some("ФЕЙК"));
        badge.update(None, false);
        assert_eq!(badge, Badge { emoji: Some(7), ..Badge::default() });
    }
}
