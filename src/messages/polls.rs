//! Making polls and quizzes, ending them and taking a vote back.

use crate::{
    kit::anim,
    kit::boxes::{Dialog, checkbox},
    kit::field::field,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tn},
    messages::{fireworks::Fireworks, shake::Shake, tasks},
    telegram::model::{Poll, PollChoice},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::atomic::Ordering, time::Instant};
use tdlib_rs::{
    enums::{self, InputMessageContent, PollType},
    functions, types,
};

/// Telegram's limits
const OPTIONS: usize = 12;
const QUESTION: usize = 255;
const OPTION: usize = 100;
const EXPLANATION: usize = 200;
/// todoListItemsLimit, todoListTitleLimit and todoListItemTextLimit
const TASKS: usize = 30;
const TITLE: usize = 32;
const TASK: usize = 64;

/// A poll that is being written.
#[derive(Clone)]
pub struct Making {
    chat: i64,
    pub question: Entity<TextInput>,
    /// The last one stays empty until there are enough
    options: Vec<Entity<TextInput>>,
    explanation: Entity<TextInput>,
    anonymous: bool,
    multiple: bool,
    pub quiz: bool,
    /// The right answer of a quiz
    right: Option<usize>,
    /// A checklist and not a poll: whether others may add tasks to it, and
    /// tick them. EditTodoListBox
    pub list: Option<(bool, bool)>,
    /// The message whose checklist is changed, and the numbers of its tasks
    pub edits: Option<(i64, Vec<i32>)>,
}

/// How an answer of a poll is drawn: its number, how much of its line is
/// filled, and how far the results have come in instead of the circles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answer {
    pub percent: f32,
    pub line: f32,
    pub shown: f32,
}

/// The answers of a poll on their way to new results:
/// Poll::Options::startAnswersAnimation.
#[derive(Default)]
pub struct Count {
    from: Vec<Answer>,
    now: Vec<Answer>,
    to: Vec<Answer>,
    start: Option<Instant>,
    /// Whether the user has just answered here: _votedFromHere
    pub mine: bool,
    /// What flies over the message
    pub fireworks: Option<Fireworks>,
    /// A wrong answer shakes it.
    pub shake: Option<Shake>,
}

/// The polls of a chat by their messages
pub type Counts = Rc<RefCell<HashMap<i64, Count>>>;

impl Count {
    pub fn celebrate(&mut self) {
        if !anim::STILL.load(Ordering::Relaxed) {
            self.fireworks.get_or_insert_with(Fireworks::new);
        }
    }

    /// The answers as they are now, and whether they still move. A poll that
    /// is seen for the first time is at rest.
    pub fn step(&mut self, poll: &Poll) -> (Vec<Answer>, bool) {
        let shows = poll.shows_results();
        let result = |option: &PollChoice| Answer {
            percent: option.percent as f32,
            line: option.percent as f32 / 100.,
            shown: 1.,
        };
        let to = poll.options.iter().map(|option| if shows { result(option) } else { Answer::default() });
        let to: Vec<_> = to.collect();
        if self.to != to {
            let runs = self.to.len() == to.len() && !anim::STILL.load(Ordering::Relaxed);
            self.from = if runs { self.now.clone() } else { to.clone() };
            (self.to, self.start) = (to, runs.then(Instant::now));
            // checkQuizAnswered
            let right = poll.quiz.and_then(|right| poll.options.get(usize::try_from(right).ok()?));
            if let Some(right) = right.filter(|_| shows && std::mem::take(&mut self.mine)) {
                match right.chosen {
                    true => self.celebrate(),
                    false => self.shake = Shake::new(),
                }
            }
        }
        let t = self.start.map_or(1., |start| anim::progress(start, 300)); // historyPollDuration
        let line = if shows { anim::ease_out_circ(t) } else { t };
        let mix = |from: f32, to: f32, t: f32| from + (to - from) * t;
        self.now = std::iter::zip(&self.from, &self.to)
            .map(|(from, to)| Answer {
                percent: mix(from.percent, to.percent, t),
                line: mix(from.line, to.line, line),
                shown: mix(from.shown, to.shown, t),
            })
            .collect();
        (self.now.clone(), t < 1.)
    }
}

#[derive(Debug, PartialEq)]
struct Ready {
    question: String,
    options: Vec<String>,
    explanation: String,
    right: Option<usize>,
}

/// Drops the empty options and looks for mistakes.
fn check(
    question: &str,
    options: &[String],
    quiz: Option<Option<usize>>,
    explanation: &str,
) -> Result<Ready, &'static str> {
    let long = |text: &str, limit| text.chars().count() > limit;
    let question = question.trim().to_string();
    if question.is_empty() {
        return Err(t("own_write_a_question"));
    }
    let filled: Vec<(usize, String)> = options
        .iter()
        .map(|text| text.trim().to_string())
        .enumerate()
        .filter(|(_, text)| !text.is_empty())
        .collect();
    if filled.len() < 2 {
        return Err(t("own_at_least_two_options"));
    }
    if long(&question, QUESTION) {
        return Err(t("own_the_question_is_too"));
    }
    if filled.iter().any(|(_, text)| long(text, OPTION)) {
        return Err(t("own_an_option_is_too"));
    }
    let right = match quiz {
        None => None,
        Some(right) => {
            let place = right.and_then(|right| filled.iter().position(|(at, _)| *at == right));
            Some(place.ok_or(t("own_mark_the_right_answer"))?)
        }
    };
    let explanation = if quiz.is_some() { explanation.trim() } else { "" }.to_string();
    if long(&explanation, EXPLANATION) {
        return Err(t("own_the_explanation_is_too"));
    }
    Ok(Ready {
        question,
        options: filled.into_iter().map(|(_, text)| text).collect(),
        explanation,
        right,
    })
}

/// The title and the tasks of a checklist, or what is wrong with them.
fn check_list(title: &str, tasks: &[String]) -> Result<(String, Vec<String>), &'static str> {
    let long = |text: &str, limit| text.chars().count() > limit;
    let title = title.trim().to_string();
    let tasks: Vec<String> = tasks.iter().map(|text| text.trim().to_string()).filter(|text| !text.is_empty()).collect();
    match () {
        _ if title.is_empty() => Err("lng_todo_choose_title"),
        _ if tasks.is_empty() => Err("lng_todo_choose_tasks"),
        _ if long(&title, TITLE) => Err("own_todo_title_long"),
        _ if tasks.iter().any(|task| long(task, TASK)) => Err("own_todo_task_long"),
        _ => Ok((title, tasks)),
    }
}

fn checklist((title, list): (String, Vec<(i32, String)>), (add, mark): (bool, bool)) -> types::InputChecklist {
    let plain = |text| types::FormattedText { text, entities: Vec::new() };
    types::InputChecklist {
        title: plain(title),
        tasks: list.into_iter().map(|(id, text)| types::InputChecklistTask { id, text: plain(text) }).collect(),
        others_can_add_tasks: add,
        others_can_mark_tasks_as_done: mark,
    }
}

/// The numbers of the tasks that are not empty: a task that was there keeps
/// its own, and with it the tick, and a new one gets the next.
fn numbers(old: &[i32], tasks: &[String]) -> Vec<i32> {
    let mut last = old.iter().copied().max().unwrap_or(0);
    let mut number = |at: usize| {
        old.get(at).copied().unwrap_or_else(|| {
            last += 1;
            last
        })
    };
    let filled = tasks.iter().enumerate().filter(|(_, text)| !text.trim().is_empty());
    filled.map(|(at, _)| number(at)).collect()
}

/// EditMessage of checklists: what was not changed keeps its look and its
/// custom emoji.
fn keep_look(checklist: &mut types::InputChecklist, old: types::Checklist) {
    if checklist.title.text == old.title.text {
        checklist.title = old.title;
    }
    for task in old.tasks {
        let same = |new: &&mut types::InputChecklistTask| new.id == task.id && new.text.text == task.text.text;
        if let Some(new) = checklist.tasks.iter_mut().find(same) {
            new.text = task.text;
        }
    }
}

impl Rustgram {
    fn making(&mut self) -> Option<&mut Making> {
        match &mut self.dialog {
            Some(Dialog::Poll(making)) => Some(making),
            _ => None,
        }
    }

    fn poll_field(
        &self,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        let field = cx.new(|cx| TextInput::new(hint, cx));
        cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
            InputEvent::Changed => {
                this.grow_poll(window, cx);
                cx.notify();
            }
            InputEvent::Submitted => {
                // Enter goes to the next line; only the button sends.
                let next = this.making().and_then(|making| {
                    let mut all = vec![making.question.clone()];
                    all.extend(making.options.iter().cloned());
                    let at = all.iter().position(|other| other == field)?;
                    all.get(at + 1).cloned()
                });
                if let Some(next) = next {
                    window.focus(&next.focus_handle(cx), cx);
                }
            }
            _ => {}
        })
        .detach();
        field
    }

    /// Keeps an empty line for one more option.
    fn grow_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(making) = self.making() else { return };
        let (most, hint) = match making.list {
            Some(_) => (TASKS, t("lng_todo_create_list_add")),
            None => (OPTIONS, t("own_add_an_option")),
        };
        let full = making.options.len() >= most;
        let last = making.options.last().cloned();
        if !full && last.is_some_and(|last| !last.read(cx).text().is_empty()) {
            let field = self.poll_field(hint, window, cx);
            if let Some(making) = self.making() {
                making.options.push(field);
            }
        }
    }

    pub fn ask_poll(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.poll_field(t("lng_polls_create_question"), window, cx);
        let options =
            (0..2).map(|_| self.poll_field(t("own_add_an_option"), window, cx)).collect();
        let explanation = self.poll_field(t("own_explanation_of_the_answer"), window, cx);
        let making = Making {
            chat,
            question,
            options,
            explanation,
            anonymous: true,
            multiple: false,
            quiz: false,
            right: None,
            list: None,
            edits: None,
        };
        self.ask(Dialog::Poll(making), window, cx);
    }

    /// The box for a new checklist, which is the one of a poll with other words.
    pub fn ask_tasks(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let making = Making {
            chat,
            question: self.poll_field(t("lng_todo_create_title_placeholder"), window, cx),
            options: vec![self.poll_field(t("lng_todo_create_list_add"), window, cx)],
            explanation: self.poll_field("", window, cx),
            anonymous: true,
            multiple: false,
            quiz: false,
            right: None,
            list: Some((true, true)),
            edits: None,
        };
        self.ask(Dialog::Poll(making), window, cx);
    }

    /// PeerMenuEditTodoList: the same box with a checklist that is sent
    pub fn edit_tasks(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(tasks) = self.message(chat, message).and_then(|m| m.tasks.clone()) else { return };
        self.ask_tasks(chat, window, cx);
        let mut options = Vec::new();
        for task in &tasks.list {
            let field = self.poll_field(t("lng_todo_create_list_add"), window, cx);
            field.update(cx, |field, cx| field.set(&task.text, cx));
            options.push(field);
        }
        let Some(making) = self.making() else { return };
        making.question.clone().update(cx, |field, cx| field.set(&tasks.title, cx));
        // The empty line for one more stays the last.
        let Some(making) = self.making() else { return };
        options.append(&mut making.options);
        options.truncate(TASKS);
        making.options = options;
        making.list = Some((tasks.open, tasks.shared));
        making.edits = Some((message, tasks.list.iter().map(|task| task.id).collect()));
        cx.notify();
    }

    pub fn poll_box(&self, making: &Making, scale: f32, cx: &mut Context<Self>) -> Div {
        let line = |input: &Entity<TextInput>| {
            div()
                .flex_1()
                .min_w_0()
                .pb(px(6.))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(input.clone())
        };
        let quiz = making.quiz;
        let options = making.options.iter().enumerate().map(|(i, option)| {
            let right = making.right == Some(i);
            div()
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .when(quiz, |el| {
                    el.child(
                        div()
                            .id(("poll-right", i))
                            .flex_none()
                            .size(px(18.))
                            .rounded_full()
                            .border_2()
                            .border_color(c(if right { "windowBgActive" } else { "checkboxFg" }))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(right, |el| {
                                el.child(
                                    div().size(px(8.)).rounded_full().bg(c("windowBgActive")),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(making) = this.making() {
                                    making.right = Some(i);
                                }
                                cx.notify();
                            })),
                    )
                })
                .child(line(option))
        });
        let options: Vec<_> = options.collect();
        let channel = self
            .chat(making.chat)
            .is_some_and(|chat| chat.kind == crate::telegram::model::ChatKind::Channel);
        let choice = |id, label: &str, on: bool, turn: fn(&mut Making)| {
            checkbox(id, label.into(), on, scale).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(making) = this.making() {
                    turn(making);
                }
                cx.notify();
            }))
        };
        // Votes in channels are always secret.
        let secret = (!channel).then(|| {
            choice("poll-secret", t("own_anonymous_voting"), making.anonymous, |making| {
                making.anonymous = !making.anonymous
            })
        });
        let many = (!quiz).then(|| {
            choice("poll-many", t("own_multiple_answers"), making.multiple, |making| {
                making.multiple = !making.multiple
            })
        });
        let test = choice("poll-quiz", t("own_quiz_mode"), quiz, |making| {
            making.quiz = !making.quiz;
            making.multiple = false;
        });
        let head = |text: &'static str| {
            div()
                .mt(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg"))
                .child(text)
        };
        let settings = match making.list {
            Some((add, mark)) => {
                let count = making.options.iter().filter(|option| !option.read(cx).text().trim().is_empty()).count();
                let left = match TASKS.saturating_sub(count) {
                    0 => t("lng_todo_create_maximum").into(),
                    left => tn("lng_todo_create_limit", left as i64, &[]),
                };
                div()
                    .child(div().mt(px(12.)).text_color(c("windowSubTextFg")).child(left))
                    .child(head(t("lng_todo_create_settings")))
                    .child(choice("tasks-add", t("lng_todo_create_allow_add"), add, |making| {
                        making.list = making.list.map(|(add, mark)| (!add, mark))
                    }))
                    .child(choice("tasks-mark", t("lng_todo_create_allow_mark"), mark, |making| {
                        making.list = making.list.map(|(add, mark)| (add, !mark))
                    }))
            }
            None => div()
                .child(head(t("lng_bot_settings")))
                .children(secret)
                .children(many)
                .child(test)
                .when(quiz, |el| el.child(div().mt(px(16.)).child(field(&making.explanation).low()))),
        };
        let all = div()
            .id("poll-box")
            // The bar is at the edge of the box.
            .mx(px(-24.))
            .px(px(24.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .child(line(&making.question))
            .child(head(match making.list {
                Some(_) => t("lng_todo_create_list"),
                None if quiz => t("own_the_answers_mark_the"),
                None => t("lng_polls_create_options"),
            }))
            .children(options)
            .child(settings);
        div().child(crate::kit::scroll::scrolled("poll-scroll", all, |bar| bar.solid().edges()))
    }

    pub fn send_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Poll(making)) = self.dialog.clone() else { return };
        let text = |field: &Entity<TextInput>| field.read(cx).text().to_string();
        let options: Vec<String> = making.options.iter().map(text).collect();
        if let Some(rights) = making.list {
            return match check_list(&text(&making.question), &options) {
                Ok((title, list)) => {
                    self.close_dialog(window, cx);
                    let old = making.edits.as_ref().map_or(&[][..], |(_, old)| old);
                    let list = std::iter::zip(numbers(old, &options), list).collect();
                    match making.edits {
                        Some((message, _)) => self.save_tasks(making.chat, message, (title, list), rights, cx),
                        None => self.send_tasks(making.chat, (title, list), rights, cx),
                    }
                }
                Err(mistake) => self.notify_user(t(mistake).into(), cx),
            };
        }
        let quiz = making.quiz.then_some(making.right);
        let ready =
            match check(&text(&making.question), &options, quiz, &text(&making.explanation)) {
                Ok(ready) => ready,
                Err(mistake) => return self.notify_user(mistake.into(), cx),
            };
        self.close_dialog(window, cx);
        let chat = making.chat;
        if self.selected != Some(chat) {
            return;
        }
        let channel =
            self.chat(chat).is_some_and(|chat| chat.kind == crate::telegram::model::ChatKind::Channel);
        let anonymous = making.anonymous || channel;
        if self.td.is_none() {
            let choice =
                |text| PollChoice { text, votes: 0, percent: 0, chosen: false };
            let poll = Poll {
                question: ready.question,
                options: ready.options.into_iter().map(choice).collect(),
                total: 0,
                anonymous,
                closed: false,
                multiple: making.multiple,
                quiz: ready.right.map(|right| right as i32),
            };
            self.add_demo_message(chat, String::new(), None, None, None);
            if let Some(chat) = self.chat_mut(chat)
                && let Some(last) = chat.messages.last_mut()
            {
                last.poll = Some(poll);
                chat.last = Some(last.clone());
            }
            self.rebuild();
            cx.notify();
            return;
        }
        let plain = |text| types::FormattedText { text, entities: Vec::new() };
        let r#type = match ready.right {
            Some(right) => PollType::Quiz(types::PollTypeQuiz {
                correct_option_id: right as i32,
                explanation: plain(ready.explanation),
            }),
            None => PollType::Regular(types::PollTypeRegular {
                allow_multiple_answers: making.multiple,
            }),
        };
        let content = InputMessageContent::InputMessagePoll(types::InputMessagePoll {
            question: plain(ready.question),
            options: ready.options.into_iter().map(plain).collect(),
            is_anonymous: anonymous,
            r#type,
        });
        self.post(chat, vec![content], None, cx);
    }

    fn send_tasks(
        &mut self,
        chat: i64,
        (title, list): (String, Vec<(i32, String)>),
        (add, mark): (bool, bool),
        cx: &mut Context<Self>,
    ) {
        if self.selected != Some(chat) || !self.can_write() {
            return;
        }
        if self.td.is_none() {
            let list = list.into_iter().map(|(id, text)| tasks::Task { id, text, done: false }).collect();
            self.add_demo_message(chat, String::new(), None, None, None);
            if let Some(chat) = self.chat_mut(chat)
                && let Some(last) = chat.messages.last_mut()
            {
                last.tasks = Some(tasks::Tasks { title, list, mine: true, shared: mark, grows: true, open: add });
                chat.last = Some(last.clone());
            }
            self.rebuild();
            return cx.notify();
        }
        let checklist = checklist((title, list), (add, mark));
        let content = InputMessageContent::InputMessageChecklist(types::InputMessageChecklist { checklist });
        self.post(chat, vec![content], None, cx);
    }

    fn save_tasks(
        &mut self,
        chat: i64,
        message: i64,
        (title, list): (String, Vec<(i32, String)>),
        (add, mark): (bool, bool),
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else {
            if let Some(tasks) = self.message_mut(chat, message).and_then(|m| m.tasks.as_mut()) {
                let done = |id| tasks.list.iter().any(|task| task.id == id && task.done);
                tasks.list = list.into_iter().map(|(id, text)| tasks::Task { id, text, done: done(id) }).collect();
                (tasks.title, tasks.open, tasks.shared) = (title, add, mark);
            }
            self.refresh();
            return cx.notify();
        };
        let mut checklist = checklist((title, list), (add, mark));
        let request = async move {
            let enums::Message::Message(full) = functions::get_message(chat, message, client).await?;
            if let enums::MessageContent::MessageChecklist(old) = full.content {
                keep_look(&mut checklist, old.list);
            }
            functions::edit_message_checklist(chat, message, checklist, client).await.map(drop)
        };
        self.attempt(t("lng_edit_error"), cx, request);
    }

    pub fn end_poll(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::stop_poll(chat, message, client);
            self.attempt(t("own_could_not_stop_the"), cx, request);
        } else if let Some(poll) = self.message_mut(chat, message).and_then(|m| m.poll.as_mut()) {
            poll.closed = true;
            self.refresh();
        }
        cx.notify();
    }

    pub fn take_vote_back(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::set_poll_answer(chat, message, Vec::new(), client);
            self.attempt(t("own_could_not_retract_the"), cx, request);
        } else if let Some(poll) = self.message_mut(chat, message).and_then(|m| m.poll.as_mut()) {
            poll.unvote();
            self.refresh();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checklist_needs_a_title_and_a_task() {
        let tasks = ["", " Купить хлеб "].map(String::from);
        assert_eq!(check_list(" Дом ", &tasks), Ok(("Дом".into(), vec!["Купить хлеб".into()])));
        assert_eq!(check_list(" ", &tasks), Err("lng_todo_choose_title"));
        assert_eq!(check_list("Дом", &tasks[..1]), Err("lng_todo_choose_tasks"));
        assert_eq!(check_list(&"а".repeat(33), &tasks), Err("own_todo_title_long"));
        assert_eq!(check_list("Дом", &["а".repeat(65)]), Err("own_todo_task_long"));
    }

    #[test]
    fn tasks_keep_their_numbers_and_their_look() {
        let tasks = ["Хлеб", " ", "Сыр", "Чай", ""].map(String::from);
        assert_eq!(numbers(&[], &tasks), [1, 2, 3]);
        // The second one is gone, and the last one is new.
        assert_eq!(numbers(&[4, 7, 5], &tasks), [4, 5, 8]);
        let bold = |text: &str| {
            let r#type = enums::TextEntityType::Bold;
            types::FormattedText { text: text.into(), entities: vec![types::TextEntity { offset: 0, length: 1, r#type }] }
        };
        let old = |id, text| types::ChecklistTask { id, text: bold(text), ..Default::default() };
        let old = types::Checklist { title: bold("Дом"), tasks: vec![old(4, "Хлеб"), old(5, "Соль")], ..Default::default() };
        let mut new = checklist(("Дом".into(), vec![(4, "Хлеб".into()), (5, "Сыр".into())]), (true, false));
        keep_look(&mut new, old);
        assert_eq!((new.title, &new.tasks[0].text), (bold("Дом"), &bold("Хлеб")));
        assert!(new.tasks[1].text.entities.is_empty());
    }

    #[test]
    fn empty_options_do_not_move_the_right_answer() {
        let options = ["", " да ", "", "нет"].map(String::from);
        let ready = check(" Идём? ", &options, Some(Some(3)), "").unwrap();
        assert_eq!(ready.options, ["да", "нет"]);
        assert_eq!((ready.question.as_str(), ready.right), ("Идём?", Some(1)));
        // An empty line cannot be right.
        assert!(check("Идём?", &options, Some(Some(0)), "").is_err());
        assert!(check("Идём?", &options, Some(None), "").is_err());
        assert_eq!(check("Идём?", &options, None, "x").unwrap().explanation, "");
    }

    #[test]
    fn results_run_from_nothing_to_their_percents() {
        let choice = |votes| PollChoice { votes, percent: 0, chosen: false, text: String::new() };
        let mut poll = Poll {
            question: String::new(),
            options: vec![choice(3), choice(0)],
            total: 3,
            anonymous: true,
            closed: false,
            multiple: false,
            quiz: None,
        };
        let mut count = Count::default();
        assert_eq!(count.step(&poll), (vec![Answer::default(); 2], false));
        poll.vote(&[1]);
        let (now, moves) = count.step(&poll);
        assert!(moves && now[0].percent < 40. && now[0].shown < 0.5);
        count.start = Instant::now().checked_sub(std::time::Duration::from_secs(9));
        let (now, moves) = count.step(&poll);
        assert_eq!((now[0].percent, now[1].percent, now[0].shown, moves), (75., 25., 1., false));
        // Only the right answer of a quiz is celebrated, and only when it was given here.
        let quiz = |right, mine| {
            let mut poll = Poll { quiz: Some(right), ..poll.clone() };
            poll.options.iter_mut().for_each(|option| option.chosen = false);
            let mut count = Count { mine, ..Count::default() };
            count.step(&poll);
            poll.vote(&[1]);
            count.step(&poll);
            (count.fireworks.is_some(), count.shake.is_some())
        };
        // The wrong one shakes the bubble.
        assert_eq!([quiz(1, true), quiz(0, true), quiz(1, false)], [(true, false), (false, true), (false, false)]);
    }

    #[test]
    fn mistakes_in_polls_are_seen() {
        let options = ["да", "нет"].map(String::from);
        assert!(check(" ", &options, None, "").is_err());
        assert!(check("?", &options[..1], None, "").is_err());
        assert!(check(&"я".repeat(256), &options, None, "").is_err());
        let long = ["да".to_string(), "я".repeat(101)];
        assert!(check("?", &long, None, "").is_err());
    }

    #[test]
    fn a_vote_can_be_taken_back() {
        let choice = |votes| PollChoice { text: "x".into(), votes, percent: 0, chosen: false };
        let mut poll = Poll {
            question: "?".into(),
            options: vec![choice(1), choice(0)],
            total: 1,
            anonymous: true,
            closed: false,
            multiple: false,
            quiz: None,
        };
        poll.vote(&[1]);
        assert_eq!((poll.total, poll.options[1].percent), (2, 50));
        poll.unvote();
        assert_eq!((poll.total, poll.options[0].percent, poll.options[1].votes), (1, 100, 0));
        assert!(!poll.shows_results());
    }
}
