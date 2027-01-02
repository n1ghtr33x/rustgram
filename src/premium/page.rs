//! The page about Telegram Premium: what it gives, what it costs, and the
//! button that leads to paying for it. The button only opens the bill or the
//! bot of Telegram, like premiumPaymentOption wants it: nothing is paid here.
//! settings/sections/settings_premium.cpp, boxes/premium_preview_box.cpp

use super::{Sheet, draw};
use crate::{
    bots::pay::price,
    kit::{
        emoji,
        icons::icon,
        lang::{maybe, t, tf},
        theme::c,
        toggles::radio,
    },
    messages::reactions::pixels,
    settings::window::{Page, gap, plain_row},
    stars::sheet::{Bill, WIDE},
    ui::{Rustgram, key_stop},
};
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, InputInvoice, InternalLinkType, PremiumFeature, PremiumSource, TelegramPaymentPurpose},
    functions, types,
};

/// What the premium pages say of one thing that Premium gives
#[derive(Debug)]
pub struct Feature {
    /// lng_premium_summary_subtitle_… and lng_premium_summary_about_…
    name: &'static str,
    sign: &'static str,
}

const fn feature(name: &'static str, sign: &'static str) -> Feature {
    Feature { name, sign }
}

/// FallbackOrder, without what TDLib knows nothing of
pub const FEATURES: [Feature; 22] = [
    feature("stories", "settings_stories"),
    feature("double_limits", "settings_premium_double"),
    feature("more_upload", "settings_premium_files"),
    feature("last_seen", "settings_premium_lastseen"),
    feature("voice_to_text", "settings_premium_voice"),
    feature("faster_download", "settings_premium_speed"),
    feature("translation", "settings_premium_translations"),
    feature("animated_emoji", "settings_emoji"),
    feature("emoji_status", "settings_premium_status"),
    feature("tags_for_messages", "settings_premium_tags"),
    feature("peer_colors", "settings_premium_peer_colors"),
    feature("wallpapers", "settings_photo"),
    feature("profile_badge", "settings_premium_star"),
    feature("message_privacy", "settings_premium_privacy"),
    feature("advanced_chat_management", "settings_chat"),
    feature("no_ads", "settings_premium_channels_off"),
    feature("infinite_reactions", "settings_premium_like"),
    feature("animated_userpics", "settings_premium_play"),
    feature("premium_stickers", "settings_stickers"),
    feature("business", "settings_premium_market"),
    feature("effects", "settings_premium_effects"),
    feature("todo_lists", "settings_premium_checklist"),
];

impl Feature {
    fn title(&self) -> &'static str {
        maybe(&format!("lng_premium_summary_subtitle_{}", self.name)).unwrap_or_default()
    }

    fn about(&self) -> &'static str {
        maybe(&format!("lng_premium_summary_about_{}", self.name)).unwrap_or_default()
    }

    /// The place in `FEATURES` of what TDLib tells of. Telegram Desktop shows
    /// no icons of the app and no icons of topics.
    pub fn place(of: &PremiumFeature) -> Option<usize> {
        use PremiumFeature as F;
        let name = match of {
            F::IncreasedLimits => "double_limits",
            F::IncreasedUploadFileSize => "more_upload",
            F::ImprovedDownloadSpeed => "faster_download",
            F::VoiceRecognition => "voice_to_text",
            F::DisabledAds => "no_ads",
            F::UniqueReactions => "infinite_reactions",
            F::UniqueStickers => "premium_stickers",
            F::CustomEmoji => "animated_emoji",
            F::AdvancedChatManagement => "advanced_chat_management",
            F::ProfileBadge => "profile_badge",
            F::EmojiStatus => "emoji_status",
            F::AnimatedProfilePhoto => "animated_userpics",
            F::RealTimeChatTranslation => "translation",
            F::UpgradedStories => "stories",
            F::AccentColor => "peer_colors",
            F::BackgroundForBoth => "wallpapers",
            F::SavedMessagesTags => "tags_for_messages",
            F::MessagePrivacy => "message_privacy",
            F::LastSeenTimes => "last_seen",
            F::Business => "business",
            F::MessageEffects => "effects",
            F::Checklists => "todo_lists",
            F::ForumTopicIcon | F::AppIcons | F::ChatBoost | F::PaidMessages => return None,
        };
        FEATURES.iter().position(|feature| feature.name == name)
    }
}

/// What a box tells: one of the features, by its place in `FEATURES`, or only
/// that Premium is needed
#[derive(Clone)]
pub struct Hint {
    place: Option<usize>,
    /// Why it is told right now, in place of the usual words
    why: Option<String>,
}

/// One way to pay: for so many months at once
#[derive(Clone, Debug)]
pub struct Plan {
    months: i64,
    currency: String,
    amount: i64,
    discount: i32,
    link: Option<InternalLinkType>,
}

/// A part of a sum in its smallest units, to the nearest one
fn share(amount: i64, parts: i64) -> i64 {
    (amount + parts / 2) / parts.max(1)
}

impl Plan {
    fn read(option: types::PremiumPaymentOption) -> Option<Self> {
        let months = i64::from(option.month_count);
        (months > 0 && option.amount > 0).then_some(Self {
            months,
            currency: option.currency,
            amount: option.amount,
            discount: option.discount_percentage,
            link: option.payment_link,
        })
    }

    fn by_month(&self) -> String {
        price(share(self.amount, self.months), &self.currency)
    }

    /// What a year comes to, for those who do not pay by the month
    fn by_year(&self) -> Option<String> {
        (self.months > 1).then(|| {
            let year = price(share(self.amount * 12, self.months), &self.currency);
            tf("lng_premium_subscribe_total", &[("cost", &year)])
        })
    }

    fn name(&self) -> String {
        match self.months {
            1 => t("lng_premium_subscribe_months_1").into(),
            6 => t("lng_premium_subscribe_months_6").into(),
            12 => t("lng_premium_subscribe_months_12").into(),
            24 => t("lng_premium_subscribe_months_24").into(),
            other => crate::kit::lang::tn("lng_months", other, &[]),
        }
    }
}

/// What Telegram says about Premium to this user
#[derive(Clone, Default)]
pub struct Offer {
    /// How long it goes on, for those who have it
    told: String,
    plans: Vec<Plan>,
    chosen: usize,
    /// Places in `FEATURES`
    features: Vec<usize>,
    /// Where to pay when there are no plans
    link: Option<InternalLinkType>,
}

impl Offer {
    fn plan(&self) -> Option<&Plan> {
        self.plans.get(self.chosen)
    }

    /// Where the button leads. A price is promised only with the link of its
    /// own plan: behind the common one there may be another.
    fn way(&self) -> Option<(Option<&Plan>, &InternalLinkType)> {
        let own = self.plan().and_then(|plan| Some((Some(plan), plan.link.as_ref()?)));
        own.or(self.link.as_ref().map(|link| (None, link)))
    }
}

impl Rustgram {
    /// Opens the page about Premium over everything else.
    pub fn premium_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_boxes();
        if self.settings.is_none() {
            self.open_settings(window, cx);
        }
        self.turn_to(Page::Premium, window, cx);
    }

    /// The same page in a box, for what leads to it from another one
    pub fn premium_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.premium_load(cx);
        self.premium_open(Sheet::Page, window, cx);
    }

    pub fn premium_page_box(&self, bill: &Bill, cx: &mut Context<Self>) -> Div {
        let list = div().id("premium-page").max_h(px(crate::ui::list_room(100., 560.))).overflow_y_scroll().children(self.premium_rows(cx));
        let sheet = self.star_plain(bill, t("lng_premium_summary_title"), cx);
        sheet.child(crate::kit::scroll::scrolled("premium-page-scroll", list, |bar| bar.solid()))
    }

    /// Asks anew every time: the prices may have changed.
    pub fn premium_load(&mut self, cx: &mut Context<Self>) {
        self.ad_read_wish(cx);
        let Some(client) = self.client() else {
            self.premium.offer = Some(made_up(self.has_premium()));
            return cx.notify();
        };
        self.premium.offer = None;
        cx.spawn(async move |this, cx| {
            let state = functions::get_premium_state(client).await;
            let source = PremiumSource::Settings;
            let features = functions::get_premium_features(Some(source), client).await;
            let _ = this.update(cx, |this, cx| {
                let mut offer = Offer::default();
                match state {
                    Ok(enums::PremiumState::PremiumState(state)) => {
                        offer.told = state.state.text;
                        let plans = state.payment_options.into_iter().filter(|option| !option.is_current);
                        offer.plans = plans.filter_map(|option| Plan::read(option.payment_option)).collect();
                        // The longest one comes first, and is the cheapest.
                        offer.plans.sort_by_key(|plan| std::cmp::Reverse(plan.months));
                    }
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
                match features {
                    Ok(enums::PremiumFeatures::PremiumFeatures(found)) => {
                        offer.features = found.features.iter().filter_map(Feature::place).collect();
                        offer.link = found.payment_link;
                    }
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
                if offer.features.is_empty() {
                    offer.features = (0..FEATURES.len()).collect();
                }
                this.premium.offer = Some(offer);
                cx.notify();
            });
        })
        .detach();
    }

    /// The button under the prices. What it opens shows the sum once more, and
    /// is paid by another press there.
    fn premium_subscribe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.premium.offer.clone().filter(|_| self.premium_offered()) else { return };
        let Some(client) = self.client() else {
            let Some(plan) = offer.plan() else { return };
            // The example has the same bill as for what Telegram sells itself.
            let purpose = TelegramPaymentPurpose::PremiumGift(types::TelegramPaymentPurposePremiumGift {
                currency: plan.currency.clone(),
                amount: plan.amount,
                user_id: self.me,
                month_count: plan.months as i32,
                ..Default::default()
            });
            let invoice = InputInvoice::Telegram(types::InputInvoiceTelegram { purpose });
            return self.load_bill(invoice, None, window, cx);
        };
        let Some((_, link)) = offer.way() else {
            return self.notify_user(t("own_premium_no_way").into(), cx);
        };
        let link = link.clone();
        cx.spawn(async move |_, _| functions::click_premium_subscription_button(client).await).detach();
        if !matches!(link, InternalLinkType::Invoice(_)) {
            self.drop_boxes();
        }
        match link {
            InternalLinkType::Invoice(link) => self.open_invoice(link.invoice_name, false, window, cx),
            InternalLinkType::BotStart(link) => {
                self.close_settings(window, cx);
                self.open_public(link.bot_username, Some(link.start_parameter), window, cx)
            }
            other => {
                cx.spawn_in(window, async move |this, cx| {
                    crate::telegram::deep::follow(&this, other, String::new(), client, cx).await
                })
                .detach();
            }
        }
    }

    /// TopBar of premium_top_bar.cpp: the star, and what Premium is
    fn premium_cover(&self, offer: Option<&Offer>) -> Div {
        let on = self.has_premium();
        let title = t(if on { "lng_premium_summary_title_subscribed" } else { "lng_premium_summary_title" });
        let told = offer.map(|offer| offer.told.as_str()).filter(|told| on && !told.is_empty());
        cover(title, told.unwrap_or(t("lng_premium_summary_top_about")))
    }

    pub fn premium_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let offer = self.premium.offer.as_ref();
        let mut rows = vec![self.premium_cover(offer).into_any_element()];
        let Some(offer) = offer else {
            let wait = div().flex().justify_center().p(px(30.));
            rows.push(wait.child(crate::kit::anim::infinite_radial("premium-wait", 32., 3., c("windowActiveTextFg"))).into_any_element());
            return rows;
        };
        let offered = self.premium_offered();
        if offered && offer.plans.len() > 1 {
            rows.extend(offer.plans.iter().enumerate().map(|(at, plan)| {
                plan_row(plan, at == offer.chosen)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(offer) = &mut this.premium.offer {
                            offer.chosen = at;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }));
            rows.push(gap().into_any_element());
        }
        let count = offer.features.len().saturating_sub(1).max(1) as f32;
        rows.extend(offer.features.iter().enumerate().filter_map(|(at, place)| {
            let (feature, place) = (FEATURES.get(*place)?, *place);
            Some(
                feature_row(feature, draw::height_color(at as f32 / count))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.premium_open(Sheet::Feature(Hint { place: Some(place), why: None }), window, cx);
                    }))
                    .into_any_element(),
            )
        }));
        if self.premium.closed && !self.has_premium() {
            let words = t("lng_premium_unavailable").split("\n\n").last().unwrap_or_default();
            rows.push(crate::settings::window::note(emoji::rich(words)).into_any_element());
        }
        if offered {
            let button = premium_button("premium-subscribe", self.premium_price())
                .on_click(cx.listener(|this, _, window, cx| this.premium_subscribe(window, cx)));
            // settingsPremiumButtonPadding
            rows.push(div().p(px(11.)).child(button).into_any_element());
        }
        rows.extend(self.ad_switch(cx));
        rows
    }

    /// The words of the button, with the price by the month if it is known
    fn premium_price(&self) -> String {
        match self.premium.offer.as_ref().and_then(|offer| offer.way()?.0) {
            Some(plan) => tf("lng_premium_subscribe_button", &[("cost", &plan.by_month())]),
            None => t("own_premium_subscribe").into(),
        }
    }

    /// ShowPremiumPreviewBox: something works only with Premium. `name` is the
    /// feature. Where Premium cannot be had, `text` is only told.
    pub fn premium_needed(&mut self, name: &str, text: String, cx: &mut Context<Self>) {
        if !self.premium_offered() {
            return self.notify_user(text.replace("**", ""), cx);
        }
        let place = FEATURES.iter().position(|feature| feature.name == name);
        let hint = Hint { place, why: Some(text) };
        self.star_with_window(cx, move |this, window, cx| this.premium_open(Sheet::Feature(hint), window, cx));
    }

    /// PreviewBox: one of the features, with the others to the sides of it
    pub fn feature_box(&self, bill: &Bill, hint: &Hint, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let feature = hint.place.and_then(|place| FEATURES.get(place));
        let (sign, title) = feature.map_or(("settings_premium_star", t("lng_premium_summary_title")), |one| (one.sign, one.title()));
        let about = hint.why.as_deref().or(feature.map(Feature::about)).unwrap_or_default();
        // Without a feature the arrows begin with the first and the last one.
        let (place, back) = (hint.place, hint.place.unwrap_or(0) + FEATURES.len() - 1);
        let next = hint.place.map_or(0, |place| place + 1);
        let turn = move |this: &mut Self, to: usize, cx: &mut Context<Self>| {
            if let Some(bill) = this.star_bill(serial)
                && let crate::stars::sheet::Page::Premium(sheet) = &mut bill.page
            {
                **sheet = Sheet::Feature(Hint { place: Some(to % FEATURES.len()), why: None });
                cx.notify();
            }
        };
        let side = |id: &'static str, sign: &'static str, to: usize| {
            div()
                .id(id)
                .size(px(40.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(sign, c("premiumButtonFg"), pixels()))
                .on_click(cx.listener(move |this, _, _, cx| turn(this, to, cx)))
        };
        // The pictures of Telegram are films of a phone; here the sign of the
        // feature is drawn big instead.
        let top = div()
            .relative()
            .h(px(150.))
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.))
            .child(draw::gradient(8.))
            .child(side("feature-back", "stories_next_flipped", back))
            .child(
                div()
                    .relative()
                    .size(px(84.))
                    .rounded(px(24.))
                    .bg(c("premiumButtonFg").opacity(0.2))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(sign, c("premiumButtonFg"), pixels() * 2.).w(px(48.)).h(px(48.))),
            )
            .child(side("feature-next", "stories_next", next));
        // premiumDot and premiumDotPadding
        let dots = FEATURES.iter().enumerate().map(|(at, _)| {
            let color = if Some(at) == place { c("windowBgActive") } else { c("windowBgRipple") };
            div()
                .id(("feature-dot", at))
                .p(px(4.))
                .cursor_pointer()
                .child(div().size(px(6.)).rounded_full().bg(color))
                .on_click(cx.listener(move |this, _, _, cx| turn(this, at, cx)))
        });
        let press = cx.listener(move |this, _: &gpui::ClickEvent, window: &mut Window, cx| this.star_press(serial, window, cx));
        let words = if self.premium_offered() { t("lng_premium_more_about") } else { t("lng_box_ok") };
        div()
            .relative()
            .w(px(WIDE))
            .flex()
            .flex_col()
            .child(top)
            .child(
                div()
                    .mt(px(19.))
                    .px(px(18.))
                    .text_center()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowBoldFg"))
                    .child(title),
            )
            .child(
                div()
                    .my(px(8.))
                    .px(px(18.))
                    .min_h(px(36.))
                    .text_center()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(c("membersAboutLimitFg"))
                    .child(emoji::rich(about)),
            )
            .child(div().mt(px(5.)).mb(px(6.)).px(px(18.)).flex().flex_wrap().justify_center().children(dots))
            .child(div().p(px(18.)).child(premium_button("feature-ok", words.into()).on_click(press)))
            .child(crate::stars::sheet::cross_of(serial, "premiumButtonFg", cx))
    }
}

/// settingsPremiumButton: 44 high, with the colours of Premium
pub fn premium_button(id: &'static str, words: String) -> Stateful<Div> {
    key_stop(div().id(id).cursor_pointer(), "windowBgOver")
        .relative()
        .h(px(44.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("premiumButtonFg"))
        .child(draw::gradient(6.))
        .child(div().relative().child(words))
}

/// premiumSubscriptionOption
fn plan_row(plan: &Plan, on: bool) -> Stateful<Div> {
    let months = plan.months;
    let badge = (plan.discount > 0).then(|| {
        div()
            .relative()
            .h(px(15.))
            .px(px(3.))
            .rounded(px(4.))
            .text_size(px(11.))
            .line_height(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("premiumButtonFg"))
            .child(draw::gradient(4.))
            .child(div().relative().child(format!("\u{2212}{}%", plan.discount)))
    });
    plain_row(format!("premium-plan-{months}"))
        .min_h(px(50.))
        .py(px(4.))
        .justify_start()
        .child(radio(format!("plan-{months}"), on))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(plan.name()))
                        .children(badge),
                )
                .children(plan.by_year().map(|year| div().text_color(c("windowSubTextFg")).child(year))),
        )
        .child(
            div()
                .flex_none()
                .text_color(c("windowSubTextFg"))
                .child(tf("lng_premium_gift_per", &[("cost", &plan.by_month())])),
        )
}

/// The head of a page about what Premium gives: Ui::Premium::TopBar
pub fn cover(title: &'static str, about: &str) -> Div {
    let light = c("windowBg").l > 0.5;
    div()
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .pt(px(37.)) // starTopSkip
        .pb(px(18.))
        .when(light, |el| el.child(draw::gradient(0.)))
        .child(div().relative().child(draw::star(light)))
        .child(
            div()
                .relative()
                .mt(px(18.))
                .mb(px(11.))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if light { "premiumButtonFg" } else { "windowBoldFg" }))
                .child(title),
        )
        .child(
            div()
                .relative()
                .px(px(40.))
                .text_center()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(c(if light { "premiumButtonFg" } else { "windowSubTextFg" }))
                .child(emoji::rich(about)),
        )
}

fn feature_row(feature: &Feature, color: gpui::Hsla) -> Stateful<Div> {
    feature_line(format!("premium-{}", feature.name), feature.sign, feature.title(), feature.about(), color)
}

/// AddPremiumSummaryRow, also for what a company gets
pub fn feature_line(id: String, sign: &'static str, title: &'static str, about: &'static str, color: gpui::Hsla) -> Stateful<Div> {
    plain_row(id)
        .items_start()
        .pl(px(59.)) // settingsPremiumRowTitlePadding
        .pr(px(46.))
        .pt(px(5.))
        .pb(px(6.))
        .child(
            div()
                .absolute()
                .left(px(19.))
                .top(px(9.))
                .size(px(24.))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(color)
                .child(icon(sign, c("settingsIconFg"), pixels())),
        )
        .child(
            div()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_size(px(12.)).line_height(px(18.)).text_color(c("windowSubTextFg")).child(about)),
        )
        .child(icon("settings_premium_arrow", c("menuIconFg"), pixels()).absolute().right(px(13.)).top(px(18.)))
}

/// What the example is told
fn made_up(on: bool) -> Offer {
    let link = || Some(InternalLinkType::Invoice(types::InternalLinkTypeInvoice { invoice_name: "example".into() }));
    let plan = |months, amount, discount| Plan { months, currency: "EUR".into(), amount, discount, link: link() };
    Offer {
        told: if on { t("own_premium_goes_on").into() } else { String::new() },
        plans: vec![plan(12, 3_599, 40), plan(6, 2_399, 20), plan(1, 499, 0)],
        chosen: 0,
        features: (0..FEATURES.len()).collect(),
        link: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feature_has_words() {
        for feature in &FEATURES {
            assert!(!feature.title().is_empty() && !feature.about().is_empty(), "{feature:?}");
        }
        // A place for what TDLib tells of, and none for what is not on a computer
        assert_eq!(Feature::place(&PremiumFeature::IncreasedLimits), Some(1));
        assert_eq!(Feature::place(&PremiumFeature::AppIcons), None);
    }

    #[test]
    fn a_plan_is_divided_in_whole_units() {
        let plan = Plan { months: 12, currency: "EUR".into(), amount: 3_599, discount: 40, link: None };
        // 35,99 by 12 is 2,999…, and what comes of a year is the sum itself.
        assert_eq!(plan.by_month(), price(300, "EUR"));
        assert!(plan.by_year().is_some_and(|year| year.contains(&price(3_599, "EUR"))));
        let two = Plan { months: 24, amount: 7_001, ..plan.clone() };
        assert!(two.by_year().is_some_and(|year| year.contains(&price(3_501, "EUR"))));
        let one = Plan { months: 1, amount: 499, ..plan };
        assert_eq!((one.by_month(), one.by_year()), (price(499, "EUR"), None));
        assert_eq!([share(0, 12), share(5, 2), share(7, 0)], [0, 3, 7]);
        // A price is promised only where its own link leads.
        let mut offer = made_up(false);
        let common = InternalLinkType::PremiumFeaturesPage(Default::default());
        offer.link = Some(common.clone());
        assert_eq!(offer.way().map(|(plan, _)| plan.map(|plan| plan.months)), Some(Some(12)));
        offer.plans[0].link = None;
        assert!(matches!(offer.way(), Some((None, link)) if *link == common));
        offer.link = None;
        assert!(offer.way().is_none());
        // Nothing is offered for nothing.
        let nothing = types::PremiumPaymentOption { month_count: 12, ..Default::default() };
        assert!(Plan::read(nothing).is_none());
    }
}
