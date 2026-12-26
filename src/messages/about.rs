//! More about a message from its menu: its link, who voted or reacted,
//! favourite stickers and complaints.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::TextInput,
    telegram::model::{Card, CardKind, ChatKind, Message},
    telegram::requests::reaction_text,
    kit::theme::c,
    ui::{Menu, Rustgram, avatar, menu_item},
};
use gpui::{
    Context, Div, Entity, Focusable, FontWeight, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{
    enums::{
        AddedReactions, Chats, InputFile, MessageLink, MessageSender, MessageSenders, ReportChatResult,
        ReportStoryResult,
        Stickers, StoryInteractionType, StoryInteractions,
    },
    functions, types,
};

const HIDDEN: &str = "Telegram не показывает, кто это был.";

/// How many people are asked for at once
const PAGE: i32 = 50;

/// People under headings, with a word beside each
#[derive(Clone, Debug, Default)]
pub struct Crowd {
    title: &'static str,
    /// What to say when there is nobody
    none: &'static str,
    message: i64,
    /// Nothing until Telegram has answered
    groups: Option<Vec<Group>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Group {
    name: String,
    people: Vec<(i64, String)>,
    /// How many there are beyond these
    more: i32,
}

/// A complaint: Telegram asks one question after another.
#[derive(Clone)]
pub struct Report {
    chat: i64,
    messages: Vec<i64>,
    /// The story it is about, or zero
    story: i32,
    title: String,
    options: Vec<(String, String)>,
    /// The option chosen last and the words about it, which may be left out
    words: Option<(String, Entity<TextInput>, bool)>,
}

/// Stories are asked about in the same words as messages.
fn same_question(answer: ReportStoryResult) -> ReportChatResult {
    match answer {
        ReportStoryResult::Ok => ReportChatResult::Ok,
        ReportStoryResult::OptionRequired(asked) => {
            let types::ReportStoryResultOptionRequired { title, options } = asked;
            ReportChatResult::OptionRequired(types::ReportChatResultOptionRequired { title, options })
        }
        ReportStoryResult::TextRequired(asked) => {
            let types::ReportStoryResultTextRequired { option_id, is_optional } = asked;
            ReportChatResult::TextRequired(types::ReportChatResultTextRequired { option_id, is_optional })
        }
    }
}

fn who(sender: &MessageSender) -> i64 {
    match sender {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

/// The entries of the menu after copying.
pub fn entries(menu: &Menu, kind: ChatKind, scale: f32, cx: &mut Context<Rustgram>) -> Vec<Stateful<Div>> {
    let message = &menu.message;
    let id = message.id;
    let mut items = Vec::new();
    if menu.may_link {
        let item = menu_item("message-link", "menu_link", "Копировать ссылку на сообщение", scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_message_link(id, cx);
        })));
    }
    if menu.may_embed {
        let album = message.album != 0;
        items.push(menu_item("embed", "menu_copy", "Код для вставки на сайт", scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.copy_embed(id, album, cx);
            }),
        ));
    }
    if message.sums {
        let text = message.text.clone();
        items.push(menu_item("summary", "menu_info", "Пересказать кратко", scale).on_click(
            cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.summarize(id, text.clone(), window, cx);
            }),
        ));
    }
    if let Some((file, faved)) = menu.favorite {
        let (name, label) = match faved {
            true => ("menu_unfavorite", "Убрать из избранных"),
            false => ("menu_favorite", "В избранные стикеры"),
        };
        items.push(menu_item("fave", name, label, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.set_favorite(file, !faved, cx);
            },
        )));
    }
    let card = message.card.as_ref().filter(|_| !message.vanishes);
    if let Some(Card { kind: CardKind::Song { .. }, file, .. }) = card {
        let file = *file;
        items.push(menu_item("tune-show", "menu_profile", "Добавить в профиль", scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.show_tune(file, true, cx);
            }),
        ));
    }
    if message.out
        && let Some(Card { kind: CardKind::Place { live, .. }, .. }) = card
        && live.goes_on(crate::telegram::model::now())
    {
        items.push(menu_item("live-stop", "menu_block", "Остановить трансляцию", scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let (Some(chat), Some(client)) = (this.selected, this.client()) else { return };
                let request = async move {
                    let stop = functions::edit_message_live_location(chat, id, None, 0, 0, 0, client);
                    stop.await.map(|_| ())
                };
                this.attempt("Не удалось остановить", cx, request);
            }),
        ));
    }
    if message.tasks.as_ref().is_some_and(|tasks| tasks.grows) {
        items.push(menu_item("task-add", "menu_create_poll", "Добавить задачу", scale).on_click(
            cx.listener(move |this, _, window, cx| {
                let Some(chat) = this.selected else { return };
                this.ask_task(chat, id, window, cx);
            }),
        ));
    }
    let votes = message.poll.as_ref().filter(|poll| {
        !poll.anonymous && poll.total > 0 && (poll.shows_results() || poll.closed)
    });
    if votes.is_some() {
        items.push(menu_item("voters", "menu_create_poll", "Кто голосовал", scale).on_click(
            cx.listener(move |this, _, window, cx| this.ask_voters(id, window, cx)),
        ));
    }
    if kind == ChatKind::Group && !message.reactions.is_empty() {
        items.push(menu_item("reacted", "menu_read_reactions", "Кто поставил реакцию", scale).on_click(
            cx.listener(move |this, _, window, cx| this.ask_reacted(id, window, cx)),
        ));
    }
    if menu.may_count {
        items.push(menu_item("message-stats", "menu_stats", "Статистика", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(chat) = this.selected else { return };
                this.ask_stats(chat, Some(id), window, cx);
            },
        )));
    }
    if menu.may_report {
        items.push(menu_item("report", "menu_report", "Пожаловаться", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                let Some(chat) = this.selected else { return };
                this.report(chat, vec![id], 0, String::new(), String::new(), window, cx);
            },
        )));
    }
    items
}

impl Rustgram {
    fn copy_embed(&mut self, message: i64, album: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.client() else {
            return self.notify_user("В примере у записей нет кода".into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_message_embedding_code(chat, message, album, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(tdlib_rs::enums::Text::Text(code)) => this.copy_text(code.text, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не удалось получить код: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    fn copy_message_link(&mut self, message: i64, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user("В примере у сообщений нет ссылок".into(), cx);
            return;
        };
        let inside = self.thread.is_some();
        cx.spawn(async move |this, cx| {
            let found = functions::get_message_link(chat, message, 0, false, inside, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(MessageLink::MessageLink(found)) => {
                    this.copy_text(found.link, cx);
                    if !found.is_public {
                        let text = "Ссылка скопирована. Она откроется только у участников чата";
                        this.notify_user(text.into(), cx);
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось получить ссылку".into(), cx);
                }
            });
        })
        .detach();
    }

    // Votes and reactions

    fn ask_voters(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let poll = self.message(chat, message).and_then(|m| m.poll.as_ref());
        let options: Vec<(String, i32)> = poll
            .map(|poll| poll.options.iter().map(|o| (o.text.clone(), o.votes)).collect())
            .unwrap_or_default();
        let mut crowd = Crowd { title: "Кто голосовал", message, none: HIDDEN, groups: None };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let groups = options.into_iter().filter(|(_, votes)| *votes > 0).map(|(name, votes)| {
                let people: Vec<_> =
                    [21, 33, 47].into_iter().take(votes as usize).map(|id| (id, String::new())).collect();
                Group { name, more: votes - people.len() as i32, people }
            });
            crowd.groups = Some(groups.collect());
            self.ask(Dialog::Crowd(crowd), window, cx);
            return;
        };
        self.ask(Dialog::Crowd(crowd), window, cx);
        cx.spawn(async move |this, cx| {
            let mut groups = Vec::new();
            for (at, (name, votes)) in options.into_iter().enumerate() {
                if votes == 0 {
                    continue;
                }
                let found =
                    functions::get_poll_voters(chat, message, at as i32, 0, PAGE, client).await;
                match found {
                    Ok(MessageSenders::MessageSenders(found)) => {
                        let people: Vec<_> =
                            found.senders.iter().map(|sender| (who(sender), String::new())).collect();
                        let more = (found.total_count - people.len() as i32).max(0);
                        groups.push(Group { name, people, more });
                    }
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
            }
            let _ = this.update(cx, |this, cx| this.fill_crowd(message, groups, cx));
        })
        .detach();
    }

    fn ask_reacted(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let mut crowd = Crowd { title: "Реакции", message, none: HIDDEN, groups: None };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let people = vec![(21, "👍".to_string()), (33, "🔥".to_string())];
            crowd.groups = Some(vec![Group { name: String::new(), people, more: 0 }]);
            self.ask(Dialog::Crowd(crowd), window, cx);
            return;
        };
        self.ask(Dialog::Crowd(crowd), window, cx);
        cx.spawn(async move |this, cx| {
            let asked = functions::get_message_added_reactions(
                chat, message, None, String::new(), PAGE, client,
            );
            let groups = match asked.await {
                Ok(AddedReactions::AddedReactions(found)) => {
                    let people: Vec<_> = found
                        .reactions
                        .iter()
                        .map(|added| (who(&added.sender_id), reaction_text(&added.r#type)))
                        .collect();
                    let more = (found.total_count - people.len() as i32).max(0);
                    vec![Group { name: String::new(), people, more }]
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Vec::new()
                }
            };
            let _ = this.update(cx, |this, cx| this.fill_crowd(message, groups, cx));
        })
        .detach();
    }

    /// Who has seen the user's own story
    pub fn ask_viewers(&mut self, story: i32, window: &mut Window, cx: &mut Context<Self>) {
        let message = story as i64;
        let none = "Пока никого. Через сутки после публикации список видно только с Premium.";
        let mut crowd = Crowd { title: "Кто смотрел", none, message, groups: None };
        let client = self.td.as_ref().map(|td| td.client);
        if client.is_none() {
            let people = vec![(3, "❤".to_string()), (13, String::new())];
            crowd.groups = Some(vec![Group { name: String::new(), people, more: 0 }]);
        }
        self.ask(Dialog::Crowd(crowd), window, cx);
        let Some(client) = client else { return };
        cx.spawn(async move |this, cx| {
            let asked = functions::get_story_interactions(
                story, String::new(), false, false, true, String::new(), PAGE, client,
            );
            let groups = match asked.await {
                Ok(StoryInteractions::StoryInteractions(found)) => {
                    let word = |kind: &StoryInteractionType| match kind {
                        StoryInteractionType::View(view) => {
                            view.chosen_reaction_type.as_ref().map(reaction_text).unwrap_or_default()
                        }
                        _ => "↪".into(),
                    };
                    let people: Vec<_> = found
                        .interactions
                        .iter()
                        .map(|one| (who(&one.actor_id), word(&one.r#type)))
                        .collect();
                    let more = (found.total_count - people.len() as i32).max(0);
                    vec![Group { name: String::new(), people, more }]
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Vec::new()
                }
            };
            let _ = this.update(cx, |this, cx| this.fill_crowd(message, groups, cx));
        })
        .detach();
    }

    /// Channels that Telegram finds similar to one
    pub fn ask_similar(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let none = "Telegram не нашёл похожих каналов.";
        let mut crowd = Crowd { title: "Похожие каналы", none, message: chat, groups: None };
        let client = self.td.as_ref().map(|td| td.client);
        if client.is_none() {
            let people = vec![(101, String::new())];
            crowd.groups = Some(vec![Group { name: String::new(), people, more: 0 }]);
        }
        self.ask(Dialog::Crowd(crowd), window, cx);
        let Some(client) = client else { return };
        cx.spawn(async move |this, cx| {
            let people = match functions::get_chat_similar_chats(chat, client).await {
                Ok(Chats::Chats(found)) => found.chat_ids,
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Vec::new()
                }
            };
            let people = people.into_iter().map(|id| (id, String::new())).collect();
            let groups = vec![Group { name: String::new(), people, more: 0 }];
            let _ = this.update(cx, |this, cx| this.fill_crowd(chat, groups, cx));
        })
        .detach();
    }

    fn fill_crowd(&mut self, message: i64, groups: Vec<Group>, cx: &mut Context<Self>) {
        if let Some(Dialog::Crowd(crowd)) = &mut self.dialog
            && crowd.message == message
        {
            crowd.groups = Some(groups);
            cx.notify();
        }
    }

    pub fn crowd_box(&self, crowd: &Crowd, cx: &mut Context<Self>) -> (&'static str, Div) {
        let dim = c("windowSubTextFg");
        let empty = match &crowd.groups {
            None => Some("Загрузка..."),
            Some(groups) if groups.iter().all(|group| group.people.is_empty()) => {
                Some(crowd.none)
            }
            _ => None,
        };
        if let Some(note) = empty {
            return (crowd.title, div().text_color(dim).child(note));
        }
        let mut rows = Vec::new();
        for (at, group) in crowd.groups.iter().flatten().enumerate() {
            if !group.name.is_empty() {
                let head = div()
                    .px(px(24.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowActiveTextFg"))
                    .child(emoji::text(&group.name));
                rows.push(head.into_any_element());
            }
            for (place, (id, word)) in group.people.iter().enumerate() {
                let id = *id;
                let person = self.people.get(&id);
                let chat = self.chat(id);
                let name = person.map(|p| p.name.clone()).or(chat.map(|chat| chat.title.clone()));
                let name = name.unwrap_or_else(|| "Участник".into());
                let photo = person.and_then(|p| self.files.get(&p.photo));
                let photo = photo.or(chat.and_then(|chat| chat.photo.as_ref()));
                rows.push(
                    div()
                        .id(("crowd", at * 1000 + place))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(24.))
                        .py(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .child(avatar(id, &name, photo, 36.).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(&name)),
                        )
                        .child(div().flex_none().text_size(px(18.)).child(emoji::text(word)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_dialog(window, cx);
                            this.open_profile(id, cx);
                        }))
                        .into_any_element(),
                );
            }
            if group.more > 0 {
                let more = format!("и ещё {}", group.more);
                rows.push(
                    div().px(px(24.)).py(px(4.)).text_color(dim).child(more).into_any_element(),
                );
            }
        }
        let list = div().id("crowd-list").mx(px(-24.)).max_h(px(380.)).overflow_y_scroll();
        (crowd.title, div().child(list.children(rows)))
    }

    // Favourite stickers

    pub fn set_favorite(&mut self, file: i32, keep: bool, cx: &mut Context<Self>) {
        let text = if keep { "Стикер в избранных" } else { "Стикер убран из избранных" };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(text.into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let sticker = InputFile::Id(types::InputFileId { id: file });
            let done = match keep {
                true => functions::add_favorite_sticker(sticker, client).await,
                false => functions::remove_favorite_sticker(sticker, client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.notify_user(text.into(), cx);
                    this.reload_stickers(cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    /// The panel asks for everything anew.
    pub fn reload_stickers(&mut self, cx: &mut Context<Self>) {
        if let Some(td) = &mut self.td {
            td.stickers_asked = false;
        }
        self.panel.clear_stickers();
        self.load_stickers(cx);
    }

    // Complaints

    /// Sends the answer to the last question; an empty option begins.
    #[allow(clippy::too_many_arguments)]
    pub fn report(
        &mut self,
        chat: i64,
        messages: Vec<i64>,
        story: i32,
        option: String,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if option.is_empty() {
                let option = |id: &str, text: &str| types::ReportOption { id: id.into(), text: text.into() };
                let options = vec![
                    option("1", "Спам"),
                    option("2", "Мошенничество"),
                    option("3", "Насилие"),
                    option("4", "Другое"),
                ];
                let title = if story == 0 { "Пожаловаться на сообщение" } else { "Пожаловаться на историю" };
                let title = title.into();
                let asked = types::ReportChatResultOptionRequired { title, options };
                let asked = ReportChatResult::OptionRequired(asked);
                self.report_goes_on(chat, messages, story, asked, window, cx);
            } else {
                self.close_dialog(window, cx);
                self.notify_user("В примере жалоба никуда не уходит".into(), cx);
            }
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let sent = messages.clone();
            let answer = if story == 0 {
                functions::report_chat(chat, option, sent, words, client).await
            } else {
                functions::report_story(chat, story, option, words, client).await.map(same_question)
            };
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(answer) => this.report_goes_on(chat, messages, story, answer, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.close_dialog(window, cx);
                    this.notify_user(format!("Жалоба не отправлена: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    fn report_goes_on(
        &mut self,
        chat: i64,
        messages: Vec<i64>,
        story: i32,
        answer: ReportChatResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut report =
            Report { chat, messages, story, title: "Жалоба".into(), options: Vec::new(), words: None };
        match answer {
            ReportChatResult::Ok => {
                self.close_dialog(window, cx);
                self.notify_user("Жалоба отправлена, спасибо".into(), cx);
            }
            ReportChatResult::MessagesRequired => {
                self.close_dialog(window, cx);
                self.notify_user("Пожалуйтесь на конкретное сообщение".into(), cx);
            }
            ReportChatResult::OptionRequired(asked) => {
                report.title = asked.title;
                report.options =
                    asked.options.into_iter().map(|option| (option.id, option.text)).collect();
                self.ask(Dialog::Report(report), window, cx);
            }
            ReportChatResult::TextRequired(asked) => {
                let hint = if asked.is_optional { "Комментарий, если нужно" } else { "Комментарий" };
                let field = self.box_field(hint, "", window, cx);
                let focus = field.focus_handle(cx);
                report.words = Some((asked.option_id, field, asked.is_optional));
                self.ask(Dialog::Report(report), window, cx);
                window.focus(&focus, cx);
            }
        }
    }

    pub fn submit_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Report(report)) = self.dialog.clone() else { return };
        let Some((option, field, optional)) = report.words else { return };
        let words = field.read(cx).text().trim().to_string();
        if words.is_empty() && !optional {
            self.notify_user("Напишите пару слов".into(), cx);
            return;
        }
        self.report(report.chat, report.messages, report.story, option, words, window, cx);
    }

    /// The question, the answers or a field, and the button if there is one.
    pub fn report_box(&self, report: &Report, cx: &mut Context<Self>) -> (Div, &'static str) {
        let title = div().text_color(c("windowSubTextFg")).child(report.title.clone());
        if let Some((_, field, _)) = &report.words {
            let field = div()
                .mt(px(12.))
                .pb(px(6.))
                .border_b_2()
                .border_color(c("activeLineFg"))
                .child(field.clone());
            return (div().child(title).child(field), "Отправить");
        }
        let rows = report.options.iter().enumerate().map(|(at, (option, text))| {
            let (chat, messages, option) = (report.chat, report.messages.clone(), option.clone());
            let story = report.story;
            div()
                .id(("report", at))
                .px(px(24.))
                .py(px(10.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(text.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let (messages, option) = (messages.clone(), option.clone());
                    this.report(chat, messages, story, option, String::new(), window, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("report-options")
            .mt(px(8.))
            .mx(px(-24.))
            .max_h(px(380.))
            .overflow_y_scroll()
            .children(rows);
        (div().child(title).child(list), "")
    }
}

/// The file of a sticker message and whether it is a favourite.
pub async fn favorite(content: &tdlib_rs::enums::MessageContent, client: i32) -> Option<(i32, bool)> {
    let tdlib_rs::enums::MessageContent::MessageSticker(m) = content else { return None };
    let file = m.sticker.sticker.id;
    let Ok(Stickers::Stickers(found)) = functions::get_favorite_stickers(client).await else {
        return None;
    };
    Some((file, found.stickers.iter().any(|sticker| sticker.sticker.id == file)))
}

/// The same in the made-up chats
pub fn demo_favorite(message: &Message) -> Option<(i32, bool)> {
    let media = message.media.as_ref()?;
    (media.kind == crate::telegram::model::MediaKind::Sticker && message.service.is_none())
        .then_some((media.file, false))
}