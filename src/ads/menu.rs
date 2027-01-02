//! What can be done with an ad: menu_sponsored.cpp.

use super::Which;
use crate::{
    kit::{
        anim,
        boxes::Dialog,
        icons::icon,
        lang::{t, tf, tn},
        scroll::scrolled,
        theme::c,
    },
    messages::reactions::pixels,
    settings::window::{note, note_link},
    stars::sheet::{big_button, centered, title},
    ui::{Rustgram, list_room, menu_item, menu_more, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseDownEvent, Pixels, Point, Window, div, prelude::*, px,
};
use tdlib_rs::{enums::ChatBoostFeatures, functions};

/// kUrl of menu_sponsored.cpp, and where the rules are
const PROMOTE: &str = "https://promote.telegram.org";
const RULES: &str = "https://promote.telegram.org/guidelines";
/// How many boosts a channel needs to have no ads, until Telegram has told
const LEVEL: i32 = 50;

/// The menu of an ad
#[derive(Clone)]
pub struct Menu {
    pub at: Point<Pixels>,
    pub which: Which,
    /// What is told about who pays for it
    pub payer: Vec<String>,
    pub reported: bool,
    /// Whether that is shown now instead of the entries
    pub told: bool,
    /// Whether it leads to the box about ads, and is not opened from there
    pub about: bool,
}

/// The box about ads, with the menu of the ad that it was opened from
#[derive(Clone)]
pub struct About {
    which: Which,
    payer: Vec<String>,
    reported: bool,
    level: i32,
}

/// SponsoredPhrases
#[derive(Clone, Copy, PartialEq)]
enum Words {
    Channel,
    Bot,
    Search,
}

impl Rustgram {
    fn ad_words(&self, which: Which) -> Words {
        match which {
            Which::Found(_) => Words::Search,
            Which::Post { chat, .. } if self.ad_of_bot(chat) => Words::Bot,
            _ => Words::Channel,
        }
    }

    /// FillSponsored
    pub fn ad_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.ads.menu.clone()?;
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.ads.menu = None;
            cx.notify();
        });
        let Menu { at, which, payer, reported, .. } = menu;
        if menu.told {
            let lines = payer.into_iter().enumerate().map(|(at, line)| {
                div()
                    .id(("ad-payer", at))
                    .relative()
                    .max_w(px(300.))
                    .px(px(17.))
                    .py(px(8.))
                    .whitespace_normal()
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(crate::kit::emoji::text(&line))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ads.menu = None;
                        crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(line.clone()));
                        this.notify_user(t("lng_text_copied").into(), cx);
                    }))
            });
            return Some(popup(at, lines.collect(), close));
        }
        let mut items = Vec::new();
        if !payer.is_empty() {
            let label = t("lng_sponsored_info_menu");
            let item = menu_item("ad-who", "menu_channel", label, scale);
            items.push(menu_more(item, scale, cx, |this, _| {
                if let Some(menu) = &mut this.ads.menu {
                    menu.told = true;
                }
            }));
        }
        if reported {
            if menu.about {
                let label = t("lng_sponsored_menu_revenued_about");
                let item = menu_item("ad-about", "menu_info", label, scale);
                items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                    this.ads.menu = None;
                    this.ad_about(which, payer.clone(), true, window, cx);
                })));
            }
            let label = t("lng_sponsored_menu_revenued_report");
            let item = menu_item("ad-report", "menu_block", label, scale);
            items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                this.ads.menu = None;
                this.report_ad(which, String::new(), window, cx);
            })));
        }
        let label = t("lng_sponsored_hide_ads");
        let hide = menu_item("ad-hide", "menu_cancel", label, scale);
        items.push(hide.on_click(cx.listener(move |this, _, _, cx| this.ad_hide(which, cx))));
        Some(popup(at, items, close))
    }

    /// Out of what is told about who pays, back to the menu
    pub fn ad_menu_back(&mut self) -> bool {
        self.ads.menu.as_mut().is_some_and(|menu| std::mem::take(&mut menu.told))
    }

    /// Only people with Premium have no ads; the others are told of it.
    pub fn ad_hide(&mut self, which: Which, cx: &mut Context<Self>) {
        self.ads.menu = None;
        match self.may_have_status() {
            true => self.ad_gone(which, cx),
            false => self.premium_needed("no_ads", t("own_ads_are_hidden_with_premium").into(), cx),
        }
        cx.notify();
    }

    /// An ad is shown no more.
    pub fn ad_gone(&mut self, which: Which, cx: &mut Context<Self>) {
        self.ads.drop(which);
        self.refresh();
        cx.notify();
    }

    /// The words under the first question of a complaint
    pub fn ad_rules(&self, cx: &mut Context<Self>) -> Div {
        let link = t("lng_report_sponsored_reported_link");
        let words = tf("lng_report_sponsored_reported_learn", &[("link", link)]);
        let press = cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.open_address(RULES, cx));
        note_link("ad-rules", words, link, press).px_0().pt(px(10.)).pb_0()
    }

    pub fn ad_about(&mut self, which: Which, payer: Vec<String>, reported: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ads.menu = None;
        self.ask(Dialog::AboutAds(About { which, payer, reported, level: LEVEL }), window, cx);
        let Some(client) = self.client().filter(|_| self.ad_words(which) == Words::Channel) else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_boost_features(true, client).await;
            let Ok(ChatBoostFeatures::ChatBoostFeatures(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                let about = this.open_box(|dialog| match dialog {
                    Dialog::AboutAds(about) => Some(about),
                    _ => None,
                });
                if let Some(about) = about.filter(|_| found.min_sponsored_message_disable_boost_level > 0) {
                    about.level = found.min_sponsored_message_disable_boost_level;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// AboutBox
    pub fn ad_about_box(&self, about: &About, cx: &mut Context<Self>) -> Div {
        let words = self.ad_words(about.which);
        let of = |channel, bot, search| match words {
            Words::Channel => channel,
            Words::Bot => bot,
            Words::Search => search,
        };
        let entry = |sign: &'static str, title: &'static str, text: AnyElement| {
            div()
                .relative()
                .mt(px(16.))
                .pl(px(60.)) // settingsButton.padding.left
                .pr(px(24.))
                .child(icon(sign, c("boxTextFg"), pixels()).absolute().left(px(18.)).top(px(2.)))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t(title)))
                .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(text))
        };
        let plain = |key| note(t(key)).px_0().pt_0().pb_0().into_any_element();
        let premium = match words {
            Words::Search => tf("lng_sponsored_revenued_info3_search_link", &[("arrow", "\u{203a}")]),
            _ => t("lng_settings_privacy_premium_link").to_string(),
        };
        let link = [("link", premium.as_str())];
        let removes = match words {
            Words::Channel => tn("lng_sponsored_revenued_info3_description", about.level as i64, &link),
            Words::Bot => tf("lng_sponsored_revenued_info3_bot_description", &link),
            Words::Search => tf("lng_sponsored_revenued_info3_search_description", &link),
        };
        let removes = note_link("ad-premium", removes, &premium, cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.premium_needed("no_ads", t("own_ads_are_hidden_with_premium").into(), cx)
        }));
        let more = tf("lng_channel_earn_about_link", &[("emoji", "\u{203a}")]);
        let launch = of(
            "lng_sponsored_revenued_footer_description",
            "lng_sponsored_revenued_footer_bot_description",
            "lng_sponsored_revenued_footer_search_description",
        );
        // ponytail: one text has either links or bold words here.
        let launch = tf(launch, &[("link", &more)]).replace("**", "");
        let launch = note_link("ad-launch", launch, &more, cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.open_address(PROMOTE, cx)));
        let sign = div()
            .mt(px(24.))
            .mx_auto()
            .size(px(64.))
            .rounded_full()
            .bg(c("activeButtonBg"))
            .flex()
            .items_center()
            .justify_center()
            .child(icon("sponsored_large_about", c("activeButtonFg"), pixels()));
        let privacy = of(
            "lng_sponsored_revenued_info1_description",
            "lng_sponsored_revenued_info1_bot_description",
            "lng_sponsored_revenued_info1_search_description",
        );
        let split = [
            of("lng_sponsored_revenued_info2_title", "lng_sponsored_revenued_info2_bot_title", ""),
            of("lng_sponsored_revenued_info2_description", "lng_sponsored_revenued_info2_bot_description", ""),
        ];
        let removes = removes.px_0().pt_0().pb_0().into_any_element();
        let list = div()
            .id("ads-about")
            .max_h(px(list_room(110., 560.)))
            .overflow_y_scroll()
            .child(sign)
            .child(title(t("lng_sponsored_menu_revenued_about")))
            .child(centered(t("lng_sponsored_revenued_subtitle")).text_color(c("windowSubTextFg")))
            .child(entry("sponsored_privacy_about", "lng_sponsored_revenued_info1_title", plain(privacy)))
            .when(words != Words::Search, |el| {
                el.child(entry("sponsored_revenue_split", split[0], plain(split[1])))
            })
            .child(entry("sponsored_remove_about", "lng_sponsored_revenued_info3_title", removes))
            .child(title(t("lng_sponsored_revenued_footer_title")))
            .child(launch.text_center().pt(px(6.)).pb(px(6.)));
        let (which, payer, reported) = (about.which, about.payer.clone(), about.reported);
        let dots = div()
            .id("ads-about-menu")
            .absolute()
            .right(px(6.))
            .top(px(6.))
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(18.), "windowBgOver"))
            .child(icon("title_menu_dots", c("boxTitleCloseFg"), pixels()))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                let at = event.position();
                this.ads.menu = Some(Menu { at, which, payer: payer.clone(), reported, told: false, about: false });
                cx.notify();
            }));
        let ok = big_button("ads-about-ok", t("lng_box_ok"), false)
            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)));
        div()
            .relative()
            .child(scrolled("ads-about-scroll", list, |bar| bar.solid().edges()))
            .when(words != Words::Channel, |el| el.child(dots))
            .child(div().p(px(16.)).child(ok))
    }
}
