//! More about a message from its menu: its link, who voted or reacted,
//! favourite stickers and complaints.

use crate::kit::lang::{say, t, tf};
use crate::{
    ads::Which,
    kit::boxes::Dialog,
    kit::emoji,
    kit::field::field,
    kit::input::TextInput,
    telegram::{model::{Card, CardKind, Message}, td::CHANNELS},
    kit::theme::c,
    ui::{Menu, Rustgram, avatar, menu_item},
};
use gpui::{
    Context, Div, Entity, Focusable, FontWeight, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{
    enums::{
        Chats, InputFile, MessageLink, MessageSender, MessageSenders, ReportChatResult,
        ReportReason, ReportSponsoredResult, ReportStoryResult,
        Stickers,
    },
    functions, types,
};

const HIDDEN: &str = "own_telegram_does_not_show";

/// The link of a message that says no username: exportDirectMessageLink with
/// forceNonPublicLink. The thread is that of a topic, which has a number of
/// its own, or that of the comments below a message.
fn private_link(chat: i64, message: i64, thread: Option<(i64, Option<i32>)>) -> String {
    let (channel, post) = (CHANNELS - chat, message >> 20);
    match thread {
        None => format!("https://t.me/c/{channel}/{post}"),
        Some((_, Some(topic))) => format!("https://t.me/c/{channel}/{topic}/{post}"),
        Some((root, None)) => format!("https://t.me/c/{channel}/{post}?thread={}", root >> 20),
    }
}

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
    /// Whether it is the list of `messages/reacted.rs`
    reacted: bool,
}

impl Crowd {
    pub fn reacted() -> Self {
        Self { title: t("lng_chart_title_reactions_by_emotion"), reacted: true, ..Self::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Group {
    name: String,
    people: Vec<(i64, String)>,
    /// How many there are beyond these
    more: i32,
}

/// What can be wrong with a photo of a profile
const REASONS: [(&str, ReportReason); 6] = [
    ("lng_report_reason_spam", ReportReason::Spam),
    ("lng_report_reason_violence", ReportReason::Violence),
    ("lng_report_reason_child_abuse", ReportReason::ChildAbuse),
    ("lng_report_reason_pornography", ReportReason::Pornography),
    ("lng_report_reason_copyright", ReportReason::Copyright),
    ("lng_report_reason_other", ReportReason::Custom),
];

/// A complaint: Telegram asks one question after another.
#[derive(Clone)]
pub struct Report {
    chat: i64,
    messages: Vec<i64>,
    /// The story it is about, or zero
    story: i32,
    /// The file of the photo of the chat that it is about, or zero
    photo: i32,
    /// The ad that it is about, and whether this is the first question
    ad: Option<(Which, bool)>,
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

/// The person or the chat that something is from
pub fn who(sender: &MessageSender) -> i64 {
    match sender {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

/// The entries of the menu after copying.
pub fn entries(menu: &Menu, scale: f32, cx: &mut Context<Rustgram>) -> Vec<Stateful<Div>> {
    let message = &menu.message;
    let id = message.id;
    let mut items = Vec::new();
    if menu.may_offer {
        let label = t("lng_context_add_offer");
        let item = menu_item("add-offer", "menu_tag_sell", label, scale);
        items.push(item.on_click(cx.listener(move |this, _, window, cx| {
            this.menu = None;
            this.suggest_add(id, window, cx);
        })));
    }
    if menu.may_link {
        let words = t("lng_context_copy_message_link");
        let item = menu_item("message-link", "menu_link", words, scale);
        items.push(item.on_click(cx.listener(move |this, _, window, cx| {
            this.menu = None;
            this.copy_message_link(id, window.modifiers().control, cx);
        })));
    }
    if menu.may_embed {
        let album = message.album != 0;
        let words = t("own_code_to_embed_on");
        items.push(menu_item("embed", "menu_copy", words, scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.copy_embed(id, album, cx);
            }),
        ));
    }
    if message.sums {
        let text = message.text.clone();
        let words = t("own_summarize");
        items.push(menu_item("summary", "menu_info", words, scale).on_click(
            cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.summarize(id, text.clone(), window, cx);
            }),
        ));
    }
    if let Some((file, faved)) = menu.favorite {
        let (name, label) = match faved {
            true => ("menu_unfavorite", t("own_remove_from_favorites")),
            false => ("menu_favorite", t("own_add_to_favorite_stickers")),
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
        let words = t("own_add_to_profile");
        items.push(menu_item("tune-show", "menu_profile", words, scale).on_click(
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
        let words = t("own_stop_sharing");
        items.push(menu_item("live-stop", "menu_block", words, scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let (Some(chat), Some(client)) = (this.selected, this.client()) else { return };
                let request = async move {
                    let stop = functions::edit_message_live_location(chat, id, None, 0, 0, 0, client);
                    stop.await.map(|_| ())
                };
                this.attempt(t("own_could_not_stop"), cx, request);
            }),
        ));
    }
    if message.tasks.as_ref().is_some_and(|tasks| tasks.grows) {
        let words = t("own_add_a_task");
        items.push(menu_item("task-add", "menu_create_poll", words, scale).on_click(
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
        let words = t("own_who_voted");
        items.push(menu_item("voters", "menu_create_poll", words, scale).on_click(
            cx.listener(move |this, _, window, cx| this.ask_voters(id, window, cx)),
        ));
    }
    if menu.may_count {
        let words = t("lng_stats_title");
        items.push(menu_item("message-stats", "menu_stats", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(chat) = this.selected else { return };
                this.ask_stats(chat, Some(id), window, cx);
            },
        )));
    }
    if menu.may_report {
        let words = t("lng_context_report_msg");
        items.push(menu_item("report", "menu_report", words, scale).on_click(cx.listener(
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
            return self.notify_user(t("own_in_the_example_posts").into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_message_embedding_code(chat, message, album, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(tdlib_rs::enums::Text::Text(code)) => this.copy_text(code.text, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_get_the_code", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// With `private` it is the link that only the members can open: a public
    /// chat has both.
    fn copy_message_link(&mut self, message: i64, private: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        if private && chat < CHANNELS {
            let thread = self.thread.as_ref().filter(|thread| !thread.saved && !thread.direct);
            self.copy_text(private_link(chat, message, thread.map(|t| (t.root, t.topic))), cx);
            return self.notify_user(t("own_the_link_is_copied").into(), cx);
        }
        self.copy_link_of(chat, message, self.thread.is_some(), cx)
    }

    /// The link of a message of any chat; `inside` a topic or the comments
    pub fn copy_link_of(&mut self, chat: i64, message: i64, inside: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(t("own_in_the_example_messages").into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_message_link(chat, message, 0, false, inside, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(MessageLink::MessageLink(found)) => {
                    this.copy_text(found.link, cx);
                    if !found.is_public {
                        let text = t("own_the_link_is_copied");
                        this.notify_user(text.into(), cx);
                    } else {
                        let words = ["lng_channel_public_link_copied", "lng_public_post_private_hint_ctrl"].map(t);
                        this.notify_user(words.join("\n"), cx);
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_get_the_link").into(), cx);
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
        let mut crowd = Crowd { title: t("own_who_voted"), message, none: t(HIDDEN), groups: None, reacted: false };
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

    /// Channels that Telegram finds similar to one
    pub fn ask_similar(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let none = t("own_telegram_did_not_find");
        let mut crowd = Crowd { title: t("lng_channels_recommended"), none, message: chat, groups: None, reacted: false };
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
        if crowd.reacted {
            return (crowd.title, self.reacted_box(cx));
        }
        let dim = c("windowSubTextFg");
        let empty = match &crowd.groups {
            None => Some(t("lng_community_chat_loading")),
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
                let name = name.unwrap_or_else(|| t("own_a_member_2").into());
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
                            this.close_boxes(window, cx);
                            this.open_profile(id, cx);
                        }))
                        .into_any_element(),
                );
            }
            if group.more > 0 {
                let more = say("own_and_more", &[("more", &group.more)]);
                rows.push(
                    div().px(px(24.)).py(px(4.)).text_color(dim).child(more).into_any_element(),
                );
            }
        }
        let list = div().id("crowd-list").mx(px(-24.)).max_h(px(380.)).overflow_y_scroll();
        let list = crate::kit::scroll::scrolled("crowd-scroll", list.children(rows), |bar| bar.solid().edges());
        (crowd.title, div().child(list))
    }

    // Favourite stickers

    pub fn set_favorite(&mut self, file: i32, keep: bool, cx: &mut Context<Self>) {
        let text = if keep { t("own_the_sticker_is_in") } else { t("own_the_sticker_is_removed") };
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
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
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
        self.panel_load(cx);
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
                    option("1", t("lng_report_reason_spam")),
                    option("2", t("own_fraud")),
                    option("3", t("lng_report_reason_violence")),
                    option("4", t("lng_export_header_other")),
                ];
                let title = if story == 0 { t("own_report_the_message") } else { t("own_report_the_story") };
                let title = title.into();
                let asked = types::ReportChatResultOptionRequired { title, options };
                let asked = ReportChatResult::OptionRequired(asked);
                self.report_goes_on(chat, messages, story, asked, window, cx);
            } else {
                self.close_dialog(window, cx);
                self.notify_user(t("own_in_the_example_the_report").into(), cx);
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
                    this.notify_user(say("own_the_report_was_not", &[("message", &error.message)]), cx);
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
            Report { chat, messages, story, photo: 0, ad: None, title: t("lng_profile_action_short_report").into(), options: Vec::new(), words: None };
        match answer {
            ReportChatResult::Ok => {
                self.close_dialog(window, cx);
                self.notify_user(t("own_the_report_is_sent").into(), cx);
            }
            ReportChatResult::MessagesRequired => {
                self.close_dialog(window, cx);
                self.notify_user(t("own_report_a_certain_message").into(), cx);
            }
            ReportChatResult::OptionRequired(asked) => {
                report.title = asked.title;
                report.options =
                    asked.options.into_iter().map(|option| (option.id, option.text)).collect();
                self.ask(Dialog::Report(report), window, cx);
            }
            ReportChatResult::TextRequired(asked) => {
                let hint = if asked.is_optional { t("own_a_comment_if_needed") } else { t("lng_photos_comment") };
                let field = self.box_field(hint, "", window, cx);
                let focus = field.focus_handle(cx);
                report.words = Some((asked.option_id, field, asked.is_optional));
                self.ask(Dialog::Report(report), window, cx);
                window.focus(&focus, cx);
            }
        }
    }

    /// Asks what is wrong with the photo of a profile (ReportReasonBox). Its
    /// reasons are always the same, and so are the words about them.
    pub fn report_photo(&mut self, chat: i64, photo: i32, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let options = REASONS.iter().enumerate().map(|(at, (key, _))| (at.to_string(), t(key).to_string())).collect();
        let report = Report { chat, messages: Vec::new(), story: 0, photo, ad: None, title: title.into(), options, words: None };
        self.ask(Dialog::Report(report), window, cx);
    }

    /// Complains of an ad: an empty option begins (ShowReportSponsoredBox).
    pub fn report_ad(&mut self, ad: Which, option: String, window: &mut Window, cx: &mut Context<Self>) {
        let first = option.is_empty();
        let ask = move |title, options: Vec<types::ReportOption>| {
            let ad = Some((ad, first));
            let options = options.into_iter().map(|option| (option.id, option.text)).collect();
            Dialog::Report(Report { chat: 0, messages: Vec::new(), story: 0, photo: 0, ad, title, options, words: None })
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if first {
                let reason = |id: &str, key| types::ReportOption { id: id.into(), text: t(key).into() };
                let options = vec![reason("1", "lng_report_reason_spam"), reason("2", "lng_report_reason_violence")];
                return self.ask(ask(t("lng_sponsored_menu_revenued_report").into(), options), window, cx);
            }
            self.close_dialog(window, cx);
            self.ad_gone(ad, cx);
            return self.notify_user(t("own_in_the_example_the_report").into(), cx);
        };
        let asked_at = self.whereabouts();
        cx.spawn_in(window, async move |this, cx| {
            let answer = match ad {
                Which::Film(id) => functions::report_video_message_advertisement(id, option, client).await,
                Which::Post { chat, id } => functions::report_chat_sponsored_message(chat, id, option, client).await,
                Which::Found(id) => functions::report_sponsored_chat(id, option, client).await,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let text = match answer {
                    Ok(ReportSponsoredResult::OptionRequired(asked)) => {
                        // The user may have gone elsewhere by now.
                        if this.whereabouts() == asked_at {
                            this.ask(ask(asked.title, asked.options), window, cx);
                        }
                        return;
                    }
                    Ok(ReportSponsoredResult::Ok) => {
                        this.ad_gone(ad, cx);
                        tf("lng_report_sponsored_reported", &[("link", t("lng_report_sponsored_reported_link"))])
                    }
                    Ok(ReportSponsoredResult::AdsHidden) => {
                        this.ad_gone(ad, cx);
                        t("lng_report_sponsored_hidden").into()
                    }
                    Ok(ReportSponsoredResult::Failed) => say("own_the_report_was_not", &[("message", &"")]),
                    Ok(ReportSponsoredResult::PremiumRequired) => {
                        this.close_dialog(window, cx);
                        return this.premium_needed("no_ads", t("own_ads_are_hidden_with_premium").into(), cx);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        say("own_the_report_was_not", &[("message", &error.message)])
                    }
                };
                this.close_dialog(window, cx);
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    /// The reason is chosen: words about it may follow (ReportDetailsBox).
    fn report_photo_words(&mut self, option: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Report(mut report)) = self.dialog.clone() else { return };
        let field = self.box_field(t("lng_report_details"), "", window, cx);
        let focus = field.focus_handle(cx);
        report.title = t("lng_report_details_about").into();
        report.words = Some((option, field, true));
        self.ask(Dialog::Report(report), window, cx);
        window.focus(&focus, cx);
    }

    fn send_photo_report(&mut self, chat: i64, photo: i32, option: &str, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            return self.notify_user(t("own_in_the_example_the_report").into(), cx);
        };
        let reason = option.parse().ok().and_then(|at: usize| REASONS.get(at));
        let reason = reason.map_or(ReportReason::Custom, |(_, reason)| reason.clone());
        cx.spawn(async move |this, cx| {
            let done = functions::report_chat_photo(chat, photo, reason, words, client).await;
            let text = match done {
                Ok(()) => t("lng_report_thanks").into(),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    say("own_the_report_was_not", &[("message", &error.message)])
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    pub fn submit_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Report(report)) = self.dialog.clone() else { return };
        let Some((option, field, optional)) = report.words else { return };
        let words = field.read(cx).text().trim().to_string();
        if words.is_empty() && !optional {
            self.notify_user(t("own_write_a_few_words").into(), cx);
            return;
        }
        if report.photo != 0 {
            return self.send_photo_report(report.chat, report.photo, &option, words, window, cx);
        }
        self.report(report.chat, report.messages, report.story, option, words, window, cx);
    }

    /// The question, the answers or a field, and the button if there is one.
    pub fn report_box(&self, report: &Report, cx: &mut Context<Self>) -> (Div, &'static str) {
        let title = div().text_color(c("windowSubTextFg")).child(report.title.clone());
        if let Some((_, words, _)) = &report.words {
            return (div().child(title).child(field(words)), t("lng_about_random_send"));
        }
        let rows = report.options.iter().enumerate().map(|(at, (option, text))| {
            let (chat, messages, option) = (report.chat, report.messages.clone(), option.clone());
            let (story, photo, ad) = (report.story, report.photo, report.ad);
            div()
                .id(("report", at))
                .px(px(24.))
                .py(px(10.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(text.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let (messages, option) = (messages.clone(), option.clone());
                    match (photo, ad) {
                        (_, Some((ad, _))) => this.report_ad(ad, option, window, cx),
                        (0, None) => this.report(chat, messages, story, option, String::new(), window, cx),
                        _ => this.report_photo_words(option, window, cx),
                    }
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
        let list = crate::kit::scroll::scrolled("report-scroll", list, |bar| bar.solid().edges());
        // ShowReportSponsoredBox
        let rules = report.ad.filter(|(_, first)| *first).map(|_| self.ad_rules(cx));
        (div().child(title).child(list).children(rules), "")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_for_members_names_the_thread() {
        let (chat, message) = (CHANNELS - 1234, 77 << 20);
        assert_eq!(private_link(chat, message, None), "https://t.me/c/1234/77");
        assert_eq!(private_link(chat, message, Some((5, Some(5)))), "https://t.me/c/1234/5/77");
        assert_eq!(private_link(chat, message, Some((9 << 20, None))), "https://t.me/c/1234/77?thread=9");
    }
}
