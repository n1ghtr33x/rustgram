//! Posting to a channel without a sound, and facts checked by others.

use crate::kit::lang::t;
use crate::{
    kit::icons::icon,
    messages::later::How,
    telegram::model::ChatKind,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Hsla, SharedString, Stateful, div, prelude::*, px};
use tdlib_rs::{functions, types};

/// The text of a checked fact, once Telegram has sent it
pub fn fact(check: &types::FactCheck) -> Option<SharedString> {
    let text = check.text.text.trim();
    (!text.is_empty()).then(|| text.to_string().into())
}

/// A checked fact, below the text of a post
pub fn fact_view(text: &SharedString, accent: Hsla) -> Div {
    div()
        .pl(px(9.))
        .pr(px(8.))
        .py(px(5.))
        .border_l(px(3.))
        .border_color(accent)
        .rounded(px(4.))
        .bg(accent.opacity(0.1))
        .child(
            div().font_weight(FontWeight::SEMIBOLD).text_color(accent).child(t("lng_factcheck_title")),
        )
        .child(div().child(text.clone()))
}

impl Rustgram {
    /// How the next message goes to a chat.
    pub fn how_for(&self, chat: i64) -> How {
        let quiet = self.how.quiet.unwrap_or_else(|| self.goes_quietly(chat));
        How { quiet: quiet.then_some(true), stars: self.stars.agreed(chat), ..self.how }
    }

    /// Whether messages go to a chat without a sound unless something else is chosen
    pub fn goes_quietly(&self, chat: i64) -> bool {
        self.layout.silent || self.hushed.contains(&chat)
    }

    pub fn note_hushed(&mut self, chat: i64, on: bool) {
        if on {
            self.hushed.insert(chat);
        } else {
            self.hushed.remove(&chat);
        }
    }

    /// The bell next to the text field of a channel
    pub fn bell_button(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.selected.filter(|_| self.thread.is_none())?;
        self.chat(chat).filter(|chat| chat.kind == ChatKind::Channel && chat.power.post)?;
        let quiet = self.hushed.contains(&chat);
        let color = c(if quiet { "windowBgActive" } else { "historyComposeIconFg" });
        Some(
            div()
                .id("bell-button")
                .flex_none()
                .w(px(40.))
                .h(px(46.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("chat_input_silent", color, scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let on = !this.hushed.contains(&chat);
                    this.note_hushed(chat, on);
                    let text = if on {
                        t("own_subscribers_will_get_the")
                    } else {
                        t("own_subscribers_will_hear_the")
                    };
                    this.notify_user(text.into(), cx);
                    if let Some(client) = this.client() {
                        let request =
                            functions::toggle_chat_default_disable_notification(chat, on, client);
                        this.attempt(t("own_could_not_change_the_sound_of"), cx, request);
                    }
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_check_is_not_shown() {
        let check = |text: &str| types::FactCheck {
            text: types::FormattedText { text: text.into(), entities: Vec::new() },
            country_code: "PL".into(),
        };
        assert_eq!(fact(&check(" ")), None);
        assert_eq!(fact(&check("Неверно")).as_deref(), Some("Неверно"));
    }
}
