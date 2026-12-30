//! Who has read a message and when.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    telegram::model::{self, ChatKind, Message},
    kit::theme::c,
    ui::{Menu, Rustgram, avatar, menu_item},
};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px};
use tdlib_rs::{
    enums::{MessageReadDate, MessageViewers},
    functions,
};

/// What is known about the readers of the message whose menu is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Seen {
    /// Nothing can be known
    #[default]
    Unknown,
    Loading,
    /// The people and when they read it, for a group
    By(Vec<(i64, i64)>),
    /// The time, for a private chat
    At(i64),
    NotYet,
    /// Why there is no time
    Hidden(&'static str),
}

impl Seen {
    /// What the menu says.
    fn label(&self) -> Option<String> {
        Some(match self {
            Self::Unknown => return None,
            Self::Loading => t("own_who_has_read_2").into(),
            Self::By(people) => match people.len() {
                0 => t("own_nobody_has_read_it").into(),
                count => {
                    format!("{} {count}", crate::kit::lang::word(count as i32, "own_word_read_by"))
                }
            },
            Self::At(date) => say("own_read", &[("value", &model::date_time(*date))]),
            Self::NotYet => t("own_not_read_yet").into(),
            Self::Hidden(why) => (*why).into(),
        })
    }
}

impl Rustgram {
    /// In the made-up chats.
    pub fn demo_seen(&self, message: &Message) -> Seen {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return Seen::Unknown };
        match chat.kind {
            _ if !message.out => Seen::Unknown,
            ChatKind::Channel => Seen::Unknown,
            ChatKind::Group => Seen::By(
                [21, 33, 47].iter().enumerate().map(|(i, id)| (*id, message.date + 90 * (i as i64 + 1))).collect(),
            ),
            ChatKind::Private if message.id <= chat.read_outbox => Seen::At(message.date + 60),
            ChatKind::Private => Seen::NotYet,
        }
    }

    /// Asks Telegram, while the menu is already open. `list` is for groups.
    pub fn load_seen(&mut self, chat: i64, message: i64, list: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let seen = if list {
                match functions::get_message_viewers(chat, message, client).await {
                    Ok(MessageViewers::MessageViewers(found)) => {
                        let mut people: Vec<(i64, i64)> = found
                            .viewers
                            .iter()
                            .map(|viewer| (viewer.user_id, viewer.view_date as i64))
                            .collect();
                        people.sort_by_key(|(_, date)| std::cmp::Reverse(*date));
                        Seen::By(people)
                    }
                    Err(_) => Seen::Unknown,
                }
            } else {
                match functions::get_message_read_date(chat, message, client).await {
                    Ok(MessageReadDate::Read(read)) => Seen::At(read.read_date as i64),
                    Ok(MessageReadDate::Unread) => Seen::NotYet,
                    Ok(MessageReadDate::UserPrivacyRestricted) => {
                        Seen::Hidden(t("own_the_other_side_hides"))
                    }
                    Ok(MessageReadDate::MyPrivacyRestricted) => {
                        Seen::Hidden(t("own_your_time_of_reading"))
                    }
                    Ok(MessageReadDate::TooOld) | Err(_) => Seen::Unknown,
                }
            };
            let _ = this.update(cx, |this, cx| {
                let open = this.selected == Some(chat);
                if let Some(menu) = this.menu.as_mut().filter(|m| open && m.message.id == message) {
                    menu.seen = seen;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn seen_box(&self, people: &[(i64, i64)], cx: &mut Context<Self>) -> Div {
        let rows = people.iter().map(|(id, date)| {
            let user = *id;
            let person = self.people.get(id).cloned().unwrap_or_default();
            div()
                .id(("seen", user as u64))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(user, &person.name, self.files.get(&person.photo), 36.).flex_none())
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(&person.name)),
                        )
                        .child(
                            div()
                                .text_color(c("windowSubTextFg"))
                                .child(model::date_time(*date)),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_boxes(window, cx);
                    this.open_profile(user, cx);
                }))
        });
        div().child(
            crate::kit::scroll::scrolled("seen-list-scroll", div().id("seen-list").mx(px(-24.)).max_h(px(360.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
        )
    }
}

/// The entry at the end of the menu.
pub fn entry(menu: &Menu, scale: f32, cx: &mut Context<Rustgram>) -> Option<Stateful<Div>> {
    let label = menu.seen.label()?;
    let item = menu_item("seen-by", "menu_read_ticks", label, scale);
    let people = match &menu.seen {
        Seen::By(people) if !people.is_empty() => people.clone(),
        _ => return Some(item.cursor_default().text_color(c("windowSubTextFg"))),
    };
    Some(item.on_click(cx.listener(move |this, _, window, cx| {
        this.ask(Dialog::Seen { people: people.clone() }, window, cx);
    })))
}

#[cfg(test)]
mod tests {
    use super::Seen;

    #[test]
    fn the_menu_counts_the_readers() {
        let by = |count| Seen::By(vec![(1, 0); count]).label().unwrap();
        assert_eq!(by(0), "Пока никто не прочитал");
        assert_eq!(by(1), "Прочитал 1");
        assert_eq!(by(5), "Прочитали 5");
        assert_eq!(by(21), "Прочитал 21");
        assert_eq!(Seen::Unknown.label(), None);
    }
}
