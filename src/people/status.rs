//! The emoji after the user's own name, and what one has to do in a giveaway.

use crate::{kit::boxes::Dialog, messages::later::small, telegram::model, kit::theme::c, ui::Rustgram};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{
        EmojiStatusCustomEmojis, EmojiStatusType, EmojiStatuses, GiveawayInfo,
        GiveawayParticipantStatus as Taking,
    },
    functions, types,
};

/// More would take long to load.
const MOST: usize = 72;

fn told(info: &GiveawayInfo) -> String {
    match info {
        GiveawayInfo::Ongoing(info) => {
            let taking = match &info.status {
                Taking::Participating => "Вы участвуете.",
                Taking::Eligible => "Вы ещё не участвуете: подпишитесь на все каналы розыгрыша.",
                Taking::AlreadyWasMember(_) => {
                    "Вы не участвуете: розыгрыш только для новых подписчиков, а вы подписались раньше."
                }
                Taking::Administrator(_) => "Вы не участвуете: админы каналов не могут выиграть.",
                Taking::DisallowedCountry(_) => "Вы не участвуете: розыгрыш не для вашей страны.",
            };
            let end = if info.is_ended { " Приём закончен, подводят итоги." } else { "" };
            format!("{taking}{end}")
        }
        GiveawayInfo::Completed(info) => {
            let own = match (info.was_refunded, info.is_winner) {
                (true, _) => "Розыгрыш отменён, деньги вернули организатору.",
                (_, true) => "Вы выиграли! Приз придёт в чат с Telegram.",
                _ => "Вы не выиграли.",
            };
            let when = model::exact(info.actual_winners_selection_date as i64);
            format!("Розыгрыш завершён {when}. {own}")
        }
    }
}

impl Rustgram {
    /// Tells whether the user takes part. Nothing changes by asking.
    pub fn ask_giveaway(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.dialog = Some(Dialog::Giveaway("Вы участвуете.".into()));
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_giveaway_info(chat, message, client).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(info) => this.dialog = Some(Dialog::Giveaway(told(&info))),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user("Не удалось узнать о розыгрыше".into(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Only people with Premium have such an emoji.
    pub fn may_have_status(&self) -> bool {
        self.td.is_none() || self.badges.get(&self.me).is_some_and(|badge| badge.premium)
    }

    pub fn ask_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let ids = vec![model::DEMO_EMOJI; 12];
            return self.ask(Dialog::Status(Some(ids)), window, cx);
        };
        self.ask(Dialog::Status(None), window, cx);
        cx.spawn(async move |this, cx| {
            let mut ids: Vec<i64> = Vec::new();
            if let Ok(EmojiStatuses::EmojiStatuses(found)) =
                functions::get_recent_emoji_statuses(client).await
            {
                ids.extend(found.emoji_statuses.iter().filter_map(|status| match &status.r#type {
                    EmojiStatusType::CustomEmoji(emoji) => Some(emoji.custom_emoji_id),
                    EmojiStatusType::UpgradedGift(_) => None,
                }));
            }
            let themed = functions::get_themed_emoji_statuses(client).await;
            let usual = functions::get_default_emoji_statuses(client).await;
            for found in [themed, usual].into_iter().flatten() {
                let EmojiStatusCustomEmojis::EmojiStatusCustomEmojis(found) = found;
                ids.extend(found.custom_emoji_ids);
            }
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| seen.insert(*id));
            ids.truncate(MOST);
            let _ = this.update(cx, |this, cx| {
                if let Some(Dialog::Status(list)) = &mut this.dialog {
                    *list = Some(ids.clone());
                    let marks: Vec<model::Mark> = ids.into_iter().map(|id| (0..0, id)).collect();
                    this.want_marks(&marks, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn put_status(&mut self, id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let status = id.map(|custom_emoji_id| types::EmojiStatus {
            r#type: EmojiStatusType::CustomEmoji(types::EmojiStatusTypeCustomEmoji {
                custom_emoji_id,
            }),
            expiration_date: 0,
        });
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let me = self.me;
            return self.set_status_emoji(me, status.as_ref(), cx);
        };
        let request = functions::set_emoji_status(status, client);
        self.attempt("Не удалось поставить статус", cx, request);
    }

    pub fn status_box(&self, ids: Option<&[i64]>, scale: f32, cx: &mut Context<Self>) -> Div {
        let quiet = |text: &'static str| div().text_color(c("windowSubTextFg")).child(text);
        let Some(ids) = ids else { return quiet("Загружаем...") };
        let now = self.badges.get(&self.me).and_then(|badge| badge.emoji);
        let cells = ids.iter().enumerate().map(|(at, id)| {
            let id = *id;
            div()
                .id(("status", at))
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(now == Some(id), |el| el.bg(c("windowBgOver")))
                .children(crate::ui::custom_picture(
                    id,
                    30.,
                    scale,
                    &self.custom,
                    &self.files,
                    &self.motions.of(crate::media::power::EMOJI_PANEL),
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.put_status(Some(id), window, cx)
                }))
        });
        div()
            .child(quiet("Его увидят все рядом с вашим именем."))
            .child(
                crate::kit::scroll::scrolled(
                    "statuses-scroll",
                    div()
                        .id("statuses")
                        .mt(px(10.))
                        .mx(px(-24.))
                        .px(px(24.))
                        .max_h(px(300.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .children(cells),
                    |bar| bar.solid().edges(),
                ),
            )
            .when(now.is_some(), |el| {
                el.child(
                    small("no-status", "Убрать статус", "attentionButtonFg").mt(px(12.)).on_click(
                        cx.listener(|this, _, window, cx| this.put_status(None, window, cx)),
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_giveaway_tells_about_the_user() {
        let going = |status, is_ended| {
            told(&GiveawayInfo::Ongoing(types::GiveawayInfoOngoing {
                creation_date: 0,
                status,
                is_ended,
            }))
        };
        assert_eq!(going(Taking::Participating, false), "Вы участвуете.");
        assert!(going(Taking::Participating, true).ends_with("подводят итоги."));
        assert!(going(Taking::Eligible, false).contains("подпишитесь"));
        let over = |is_winner| {
            told(&GiveawayInfo::Completed(types::GiveawayInfoCompleted {
                is_winner,
                ..Default::default()
            }))
        };
        assert!(over(true).contains("выиграли!") && over(false).ends_with("Вы не выиграли."));
    }
}
