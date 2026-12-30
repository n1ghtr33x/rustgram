//! What Telegram warns about and offers: people who are not among the contacts,
//! sign-ins that nobody confirmed, and the sticker set behind a sticker.

use crate::{
    kit::boxes::{Dialog, label},
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf, tn},
    people::contacts::Contacts,
    telegram::model::{ChatKind, StickerItem},
    messages::pinned::HEIGHT,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, SharedString, Stateful, Window, div, img, prelude::*, px};
use tdlib_rs::{
    enums::{ChatActionBar, Countries, Message, MessageContent, StickerSet, UserFullInfo},
    functions, types,
};

/// What is offered above a chat
#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    /// To add the person, and with `block` to block them too. `known` is what
    /// Telegram tells about them.
    Person { block: bool, known: Option<types::AccountInfo> },
    /// To show the person the user's phone number
    Phone,
    /// Somebody unknown has brought the user into this group.
    Group,
    /// Who answers a request to join is from the chat with this title.
    Request { title: String, channel: bool, date: i32 },
}

impl Offer {
    pub fn new(bar: &ChatActionBar, kind: ChatKind) -> Option<Self> {
        match bar {
            ChatActionBar::ReportAddBlock(bar) => {
                Some(Self::Person { block: true, known: bar.account_info.clone() })
            }
            ChatActionBar::AddContact => Some(Self::Person { block: false, known: None }),
            ChatActionBar::ReportSpam(_) if kind == ChatKind::Private => {
                Some(Self::Person { block: true, known: None })
            }
            ChatActionBar::ReportSpam(_) => Some(Self::Group),
            ChatActionBar::SharePhoneNumber => Some(Self::Phone),
            ChatActionBar::JoinRequest(asked) => Some(Self::Request {
                title: asked.title.clone(),
                channel: asked.is_channel,
                date: asked.request_date,
            }),
            ChatActionBar::InviteMembers => None,
        }
    }

    /// Whether the chat can be reported from here
    pub fn spam(&self) -> bool {
        matches!(self, Self::Person { block: true, .. } | Self::Group)
    }

    /// What `--strangers` shows, or `--strangers=phone` and the like
    pub fn demo(kind: ChatKind, which: &str) -> Self {
        let known = types::AccountInfo {
            registration_month: 3,
            registration_year: 2026,
            phone_number_country_code: "PT".into(),
            last_name_change_date: crate::telegram::model::now() as i32 - 3 * 86400,
            last_photo_change_date: 0,
        };
        match which {
            "phone" => Self::Phone,
            "add" => Self::Person { block: false, known: None },
            "request" => Self::Request { title: "Rust по вечерам".into(), channel: false, date: 1_780_000_000 },
            _ if kind == ChatKind::Private => Self::Person { block: true, known: Some(known) },
            _ => Self::Group,
        }
    }
}

/// How long ago something was changed: lng_new_contact_updated_*
fn ago(seconds: i64) -> String {
    let words = |key: &str, count: i64| tn(&format!("lng_new_contact_updated_{key}"), count, &[]);
    match seconds {
        ..3600 => t("lng_new_contact_updated_now").into(),
        3600..86400 => words("hours", seconds / 3600),
        86400..2_592_000 => words("days", seconds / 86400),
        _ => words("months", seconds / 2_592_000),
    }
}

/// AboutView::makeNewPeerInfo: the lines about somebody unknown. `common` is
/// how many groups they share with the user.
pub fn stranger_lines(known: &types::AccountInfo, country: String, common: i32, now: i64) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    let mut add = |key, value| lines.push((t(key).to_string(), value));
    if !country.is_empty() {
        add("lng_new_contact_phone_number", country);
    }
    if (1..=12).contains(&known.registration_month) {
        let month = MONTHS[known.registration_month as usize - 1];
        add("lng_new_contact_registration", format!("{} {}", t(month), known.registration_year));
    }
    if common > 0 {
        add("lng_new_contact_common_groups", common.to_string());
    }
    for (key, date) in [
        ("lng_new_contact_updated_name", known.last_name_change_date),
        ("lng_new_contact_updated_photo", known.last_photo_change_date),
    ] {
        if date > 0 {
            lines.push((tf(key, &[("when", &ago(now - date as i64))]), String::new()));
        }
    }
    lines
}

pub const MONTHS: [&str; 12] = [
    "lng_month1",
    "lng_month2",
    "lng_month3",
    "lng_month4",
    "lng_month5",
    "lng_month6",
    "lng_month7",
    "lng_month8",
    "lng_month9",
    "lng_month10",
    "lng_month11",
    "lng_month12",
];

/// What the bar above a chat asks about before it is done
#[derive(Clone, Debug)]
pub enum Stranger {
    /// What is known about the person
    Known { lines: Vec<(String, String)> },
    Phone { user: i64 },
    /// Reporting a group and leaving it
    Spam { chat: i64 },
    Request { chat: i64, title: String, channel: bool, date: i32 },
}

/// A sign-in that Telegram asks about
#[derive(Clone, Debug)]
pub struct Entrance {
    pub id: i64,
    pub place: String,
}

impl Entrance {
    pub fn new(session: types::UnconfirmedSession) -> Self {
        let parts = [session.device_model, session.location];
        let known: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        Self { id: session.id, place: known.join(", ") }
    }
}

/// A sticker set in its box
#[derive(Clone, Debug)]
pub struct Set {
    pub id: i64,
    pub title: String,
    pub installed: bool,
    pub items: Vec<StickerItem>,
    /// Made by the user, who may take stickers out
    pub owned: bool,
}

/// The number of people that are there now, for the line under the title
pub fn with_online(status: &str, online: i32) -> String {
    match online {
        // The user alone is not worth a word.
        ..=1 => status.to_string(),
        online => format!("{status}, {online} в сети"),
    }
}

fn button(id: &'static str, label: impl Into<SharedString>, color: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(color))
        .hover(|s| s.bg(c("windowBgOver")))
        .child(div().truncate().child(label.into()))
}

impl Rustgram {
    // People the user does not know

    pub fn stranger_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.selected.filter(|_| self.thread.is_none())?;
        let chat = self.chat(id)?;
        let (offer, user) = (chat.offer.clone()?, chat.peer);
        let bar = div()
            .flex_none()
            .h(px(HEIGHT))
            .flex()
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"));
        // The buttons of the bar are written in capitals.
        let press = |id: &'static str, words: String, color: &str| button(id, words.to_uppercase(), color);
        let ask = |page: Stranger| {
            cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                this.ask(Dialog::Contacts(Contacts::Stranger(page.clone())), window, cx)
            })
        };
        let bar = match offer {
            Offer::Person { block, known } => bar
                .children(known.map(|known| {
                    div()
                        .id("stranger-known")
                        .flex_none()
                        .w(px(49.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("menu_info", c("windowActiveTextFg"), scale))
                        .on_click(cx.listener(move |this, _, window, cx| this.ask_known(user, known.clone(), window, cx)))
                }))
                .child({
                    let words = match block {
                        true => t("lng_new_contact_add").to_string(),
                        false => tf("lng_new_contact_add_name", &[("user", &self.chat_name(user))]),
                    };
                    press("stranger-add", words, "windowActiveTextFg").on_click(
                        cx.listener(move |this, _, window, cx| this.ask_contact(user, window, cx)),
                    )
                })
                .when(block, |el| {
                    let words = t("lng_new_contact_block").to_string();
                    el.child(press("stranger-block", words, "attentionButtonFg").on_click(
                        cx.listener(move |this, _, window, cx| this.ask_block(user, true, window, cx)),
                    ))
                }),
            Offer::Phone => {
                let words = t("lng_new_contact_share").to_string();
                bar.child(press("stranger-phone", words, "windowActiveTextFg").on_click(ask(Stranger::Phone { user })))
            }
            Offer::Group => {
                let words = t("lng_report_spam_and_leave").to_string();
                bar.child(press("stranger-leave", words, "attentionButtonFg").on_click(ask(Stranger::Spam { chat: id })))
            }
            Offer::Request { title, channel, date } => {
                let words = if channel { "lng_new_contact_from_request_channel" } else { "lng_new_contact_from_request_group" };
                let words = tf(words, &[("user", &self.chat_name(user)), ("name", &title)]);
                let row = div()
                    .id("stranger-request")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_center()
                    .line_height(px(17.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(div().line_clamp(2).child(emoji::text(&words)));
                return Some(bar.child(row.on_click(ask(Stranger::Request { chat: id, title, channel, date }))));
            }
        };
        Some(
            bar.child(
                div()
                    .id("stranger-close")
                    .flex_none()
                    .w(px(49.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon("box_button_close", c("historyReplyCancelFg"), scale))
                    .on_click(cx.listener(move |this, _, _, cx| this.stranger_hide(id, cx))),
            ),
        )
    }

    fn stranger_hide(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.offer = None;
        }
        if let Some(client) = self.client() {
            self.attempt("Не удалось скрыть", cx, functions::remove_chat_action_bar(id, client));
        }
        cx.notify();
    }

    fn ask_known(&mut self, user: i64, known: types::AccountInfo, window: &mut Window, cx: &mut Context<Self>) {
        let now = crate::telegram::model::now();
        let Some(client) = self.client() else {
            let lines = stranger_lines(&known, "Португалия".into(), 2, now);
            return self.ask(Dialog::Contacts(Contacts::Stranger(Stranger::Known { lines })), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let code = &known.phone_number_country_code;
            let country = match functions::get_countries(client).await {
                Ok(Countries::Countries(all)) => all.countries.into_iter().find(|country| country.country_code == *code),
                Err(_) => None,
            };
            let common = match functions::get_user_full_info(user, client).await {
                Ok(UserFullInfo::UserFullInfo(info)) => info.group_in_common_count,
                Err(_) => 0,
            };
            let country = country.map_or(code.clone(), |country| country.name);
            let lines = stranger_lines(&known, country, common, now);
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask(Dialog::Contacts(Contacts::Stranger(Stranger::Known { lines })), window, cx)
            });
        })
        .detach();
    }

    pub fn stranger_box(&self, page: &Stranger) -> (&'static str, Div, &'static str) {
        match page {
            Stranger::Known { lines } => {
                let rows = lines.iter().map(|(what, value)| {
                    div()
                        .flex()
                        .gap(px(12.))
                        .py(px(5.))
                        .child(div().when(!value.is_empty(), |el| el.w(px(130.))).text_color(c("windowSubTextFg")).child(what.clone()))
                        .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(emoji::text(value)))
                });
                (t("lng_new_contact_not_contact"), div().children(rows), "")
            }
            Stranger::Phone { user } => {
                let phone = self.people.get(&self.me).map(|own| format!("+{}", own.phone)).unwrap_or_default();
                let words = tf("lng_new_contact_share_sure", &[("phone", &phone), ("user", &self.chat_name(*user))]);
                ("", label(&words), t("lng_box_ok"))
            }
            Stranger::Spam { chat } => {
                let channel = self.chat(*chat).is_some_and(|chat| chat.kind == ChatKind::Channel);
                let words = if channel { "lng_report_spam_sure_channel" } else { "lng_report_spam_sure_group" };
                ("", label(t(words)), t("lng_report_spam_ok"))
            }
            Stranger::Request { title, channel, date, .. } => {
                let head = if *channel { "lng_from_request_title_channel" } else { "lng_from_request_title_group" };
                let date = crate::telegram::model::date_time(*date as i64);
                let words = tf("lng_from_request_body", &[("name", title), ("date", &date)]);
                (t(head), label(&words), t("lng_from_request_understand"))
            }
        }
    }

    /// The main button of that box
    pub fn stranger_do(&mut self, page: Stranger, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        match page {
            Stranger::Known { .. } => {}
            Stranger::Request { chat, .. } => self.stranger_hide(chat, cx),
            Stranger::Phone { user } => {
                if let Some(chat) = self.people_chat(user).and_then(|id| self.chat_mut(id)) {
                    chat.offer = None;
                }
                if let Some(client) = self.client() {
                    self.attempt("Не получилось", cx, functions::share_phone_number(user, client));
                }
                let name = self.chat_name(user);
                self.notify_user(tf("lng_new_contact_share_done", &[("user", &name)]), cx);
            }
            Stranger::Spam { chat } => {
                self.notify_user(t("lng_report_spam_done").into(), cx);
                let Some(client) = self.client() else { return self.quit_chat(chat, cx) };
                cx.spawn(async move |this, cx| {
                    // First, while the bar that allows it is there.
                    if let Err(error) = functions::report_chat(chat, String::new(), Vec::new(), String::new(), client).await {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                    }
                    let _ = this.update(cx, |this, cx| this.quit_chat(chat, cx));
                })
                .detach();
            }
        }
        cx.notify();
    }

    // Sign-ins

    /// Whose birthday it is, above the list of chats
    pub fn birthday_plate(
        &self,
        narrow: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let first = *self.birthdays.first().filter(|_| !narrow)?;
        let names: Vec<String> = self.birthdays.iter().map(|user| self.chat_name(*user)).collect();
        let who = match names.as_slice() {
            [one] => one.clone(),
            [one, other] => format!("{one} и {other}"),
            [one, rest @ ..] => format!("{one} и ещё {}", rest.len()),
            [] => return None,
        };
        let line = || div().truncate();
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .pl(px(16.))
                .pr(px(8.))
                .py(px(8.))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("birthday")
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            line()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("dialogsNameFg"))
                                .child(crate::kit::emoji::text("Сегодня день рождения 🎂")),
                        )
                        .child(
                            line()
                                .text_color(c("windowSubTextFg"))
                                .child(crate::kit::emoji::text(&who)),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.write_to(first, window, cx)
                        })),
                )
                .child(
                    div()
                        .id("birthday-close")
                        .flex_none()
                        .size(px(32.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c("dialogsBgOver")))
                        .child(crate::kit::icons::icon("box_button_close", c("dialogsMenuIconFg"), scale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.birthdays.clear();
                            cx.notify();
                        })),
                ),
        )
    }

    pub fn entrance_plate(&self, narrow: bool, cx: &mut Context<Self>) -> Option<Div> {
        let entrance = self.entrance.as_ref().filter(|_| !narrow)?;
        let id = entrance.id;
        let choice = |key: &'static str, label: &'static str, color: &str, mine: bool| {
            button(key, label, color).h(px(30.)).rounded(px(6.)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.entrance = None;
                    match this.td.as_ref().map(|td| td.client) {
                        Some(client) if mine => {
                            let request = functions::confirm_session(id, client);
                            this.attempt("Не удалось подтвердить вход", cx, request);
                        }
                        Some(_) => this.end_session(Some(id), cx),
                        None if mine => {}
                        None => this.notify_user("Сеанс завершён".into(), cx),
                    }
                    cx.notify();
                },
            ))
        };
        Some(
            div()
                .flex_none()
                .px(px(16.))
                .py(px(8.))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("dialogsNameFg"))
                        .child("Новый вход в аккаунт. Это вы?"),
                )
                .child(
                    div()
                        .line_clamp(2)
                        .text_color(c("windowSubTextFg"))
                        .child(entrance.place.clone()),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .flex()
                        .gap(px(8.))
                        .child(choice("entrance-yes", "Да, это я", "windowActiveTextFg", true))
                        .child(choice("entrance-no", "Нет, не я", "attentionButtonFg", false)),
                ),
        )
    }

    // Sticker sets

    /// Shows the set that the sticker of a message belongs to.
    pub fn show_set(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let items = crate::telegram::model::demo_stickers();
            let set = Set { id: 1, title: "Котики".into(), installed: false, items, owned: false };
            self.ask(Dialog::Stickers(set), window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = async {
                let Message::Message(message) =
                    functions::get_message(chat, message, client).await?;
                let set = match message.content {
                    MessageContent::MessageSticker(m) => m.sticker.set_id,
                    _ => 0,
                };
                if set == 0 {
                    return Ok(None);
                }
                let StickerSet::StickerSet(set) = functions::get_sticker_set(set, client).await?;
                Ok::<_, types::Error>(Some(set))
            };
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Some(set)) => this.present_set(set, window, cx),
                Ok(None) => this.notify_user("Этот стикер не входит в набор".into(), cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось открыть набор".into(), cx);
                }
            });
        })
        .detach();
    }

    /// Adds the set to the user's own ones, or removes it.
    pub fn keep_set(&mut self, set: Set, cx: &mut Context<Self>) {
        let keep = !set.installed;
        let text = if keep { "Набор добавлен" } else { "Набор удалён" };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(text.into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = functions::change_sticker_set(set.id, keep, false, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.notify_user(text.into(), cx);
                    this.reload_stickers(cx);
                    this.refresh_sets(cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    pub fn set_box(&self, set: &Set, cx: &mut Context<Self>) -> (Div, &'static str, &'static str) {
        const SIDE: f32 = 68.;
        let write = self.can_write();
        let cells = set.items.iter().enumerate().map(|(i, item)| {
            let scale = (SIDE - 8.) / item.width.max(item.height).max(1.);
            let picture = self.files.get(&item.thumbnail).map(|path| {
                img(path.clone()).w(px(item.width * scale)).h(px(item.height * scale))
            });
            let (sticker, file, owned) = (item.clone(), item.file, set.owned);
            div()
                .id(("set-sticker", i))
                .flex_none()
                .size(px(SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .map(|el| match picture {
                    Some(picture) => el.child(picture),
                    // Until the picture is there
                    None => el.text_size(px(26.)).child(emoji::text(&item.emoji)),
                })
                .when(owned, |el| {
                    el.on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            this.ask_drop_sticker(file, window, cx)
                        }),
                    )
                })
                .when(write, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.close_dialog(window, cx);
                            this.send_sticker(&sticker, cx);
                        },
                    ))
                })
        });
        let note = match (set.owned, write) {
            (true, _) => "Правая кнопка убирает стикер из набора.",
            (_, true) => "Нажмите на стикер, чтобы отправить его.",
            _ => "",
        };
        let body = div()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&set.title)),
            )
            .when(!note.is_empty(), |el| {
                el.child(div().text_color(c("windowSubTextFg")).child(SharedString::from(note)))
            })
            .child(
                crate::kit::scroll::scrolled(
                    "set-stickers-scroll",
                    div()
                        .id("set-stickers")
                        .mt(px(8.))
                        .mx(px(-24.))
                        .px(px(24.))
                        .max_h(px(340.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .children(cells),
                    |bar| bar.solid().edges(),
                ),
            );
        match set.installed {
            true => (body, "Удалить набор", "attentionButtonFg"),
            false => (body, "Добавить набор", "lightButtonFg"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_can_be_blocked_and_groups_left() {
        let spam = ChatActionBar::ReportSpam(Default::default());
        assert_eq!(Offer::new(&spam, ChatKind::Group), Some(Offer::Group));
        assert_eq!(Offer::new(&spam, ChatKind::Private), Some(Offer::Person { block: true, known: None }));
        let add = Offer::new(&ChatActionBar::AddContact, ChatKind::Private);
        assert_eq!(add, Some(Offer::Person { block: false, known: None }));
        assert_eq!(Offer::new(&ChatActionBar::InviteMembers, ChatKind::Group), None);
    }

    #[test]
    fn what_is_known_about_somebody_is_told() {
        let known = types::AccountInfo {
            registration_month: 3,
            registration_year: 2021,
            last_name_change_date: 1_000_000,
            ..Default::default()
        };
        let lines = stranger_lines(&known, "Германия".into(), 2, 1_000_000 + 2 * 86400);
        let words: Vec<String> = lines.into_iter().map(|(what, value)| format!("{what}|{value}")).collect();
        let changed = "Пользователь обновил имя 2 дня назад|";
        assert_eq!(words, ["Страна телефона|Германия", "Регистрация|Март 2021", "Общие группы|2", changed]);
        assert!(stranger_lines(&types::AccountInfo::default(), String::new(), 0, 0).is_empty());
    }

    #[test]
    fn people_online_are_counted() {
        assert_eq!(with_online("14 участников", 1), "14 участников");
        assert_eq!(with_online("14 участников", 5), "14 участников, 5 в сети");
    }

    #[test]
    fn entrances_say_what_is_known() {
        let session = types::UnconfirmedSession {
            device_model: "Pixel 9".into(),
            ..Default::default()
        };
        assert_eq!(Entrance::new(session).place, "Pixel 9");
    }
}
