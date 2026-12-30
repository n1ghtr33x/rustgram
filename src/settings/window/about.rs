//! What this program is, the answers of Telegram and its volunteers:
//! about_box.cpp and BuildHelpSection of settings_main.cpp.

use super::*;
use crate::{
    kit::lang::{t, tf},
    kit::theme::c,
    settings::account::{Step, explain},
};
use gpui::{AnyElement, ClickEvent, Div, Stateful, div, px};
use tdlib_rs::{enums, functions};

pub const RELEASE: &str = env!("CARGO_PKG_VERSION");
const LICENCE: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

fn link(id: &'static str, words: String, press: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static) -> Stateful<Div> {
    let link = div().id(id).text_color(c("windowActiveTextFg")).cursor_pointer().hover(|s| s.underline()).child(words);
    crate::ui::key_stop(link, "windowBgOver").on_click(press)
}

impl Rustgram {
    /// OpenFaq
    pub fn open_faq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faq = t("lng_settings_faq_link").to_string();
        // Telegram gives articles only to those who have signed in.
        if self.login.is_some() {
            return self.open_address(&faq, cx);
        }
        self.settings = None;
        self.open_article(faq, window, cx);
    }

    pub fn help_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let [faq, tips, ask] = [t("lng_settings_faq"), t("lng_settings_features"), t("lng_settings_ask_question")];
        vec![
            page_row("settings-faq", "menu_faq", faq, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.open_faq(window, cx)))
                .into_any_element(),
            page_row("settings-features", "emoji_emoji_objects", tips, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_settings(window, cx);
                    this.open_telegram_link(t("lng_telegram_features_url").to_string(), false, window, cx)
                }))
                .into_any_element(),
            page_row("settings-ask", "menu_discussion", ask, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.ask_form(Step::Support, window, cx)))
                .into_any_element(),
        ]
    }

    /// OpenAskQuestionConfirm, after the question
    pub fn ask_support(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.notify_user(t("own_support_demo").into(), cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = async {
                let enums::User::User(user) = functions::get_support_user(client).await?;
                functions::create_private_chat(user.id, false, client).await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                // Whoever has left the settings is busy with something else.
                Ok(enums::Chat::Chat(chat)) if this.settings.is_some() => {
                    this.close_settings(window, cx);
                    this.open_peer(chat.id, window, cx);
                }
                Ok(_) => {}
                Err(error) => this.notify_user(explain(&error.message), cx),
            });
        })
        .detach();
    }

    /// The line under the first page
    pub fn about_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let words = format!("Rustgram {RELEASE}");
        let open = cx.listener(|this, _, window, cx| this.ask_form(Step::About, window, cx));
        note(link("settings-about", words, open)).pt(px(10.)).into_any_element()
    }

    /// AboutBox; a click on the version copies it.
    pub fn about_card(&self, cx: &mut Context<Self>) -> Div {
        let copy = cx.listener(|this, _, _, cx| this.copy_text(format!("Rustgram {RELEASE}"), cx));
        let licence = cx.listener(|this, _, _, cx| this.open_address(LICENCE, cx));
        let faq = cx.listener(|this, _, window, cx| {
            this.close_dialog(window, cx);
            this.open_faq(window, cx)
        });
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .child(link("about-version", tf("lng_about_version", &[("version", RELEASE)]), copy))
            .child(div().line_height(px(20.)).child(t("own_about_text")))
            .child(link("about-licence", t("own_about_licence").into(), licence))
            .child(link("about-faq", t("lng_about_text3_faq").into(), faq))
    }
}
