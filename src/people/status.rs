//! Whether the user may have an emoji after the name, and what one has to do in
//! a giveaway.

use crate::{kit::boxes::Dialog, telegram::model, ui::Rustgram};
use gpui::Context;
use tdlib_rs::{
    enums::{GiveawayInfo, GiveawayParticipantStatus as Taking},
    functions,
};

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
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::types;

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
