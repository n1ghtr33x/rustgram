//! Checklists: tasks in a message that can be ticked off.

use crate::kit::lang::say;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    telegram::model::Message,
    kit::theme::c,
    ui::{RowContext, Rustgram},
};
use gpui::{Context, Div, FontWeight, Hsla, Window, div, prelude::*, px};
use tdlib_rs::{functions, types};

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: i32,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tasks {
    pub title: String,
    pub list: Vec<Task>,
    /// Whether the user may tick them, and whether others may
    pub mine: bool,
    pub shared: bool,
    /// Whether the user may add tasks, and whether others may
    pub grows: bool,
    pub open: bool,
}

impl Tasks {
    pub fn new(list: &types::Checklist) -> Self {
        let task = |task: &types::ChecklistTask| Task {
            id: task.id,
            text: task.text.text.clone(),
            done: task.completed_by.is_some(),
        };
        Self {
            title: list.title.text.clone(),
            list: list.tasks.iter().map(task).collect(),
            mine: list.can_mark_tasks_as_done,
            shared: list.others_can_mark_tasks_as_done,
            grows: list.can_add_tasks,
            open: list.others_can_add_tasks,
        }
    }

    fn progress(&self) -> String {
        let done = self.list.iter().filter(|task| task.done).count();
        say("own_of_done", &[("done", &done), ("value", &self.list.len())])
    }

    pub fn finished(&self) -> bool {
        self.list.iter().all(|task| task.done)
    }

    /// The number of a new task
    fn next(&self) -> i32 {
        self.list.iter().map(|task| task.id).max().unwrap_or(0) + 1
    }

    /// Ticks a task or takes the tick away; returns whether it is done now.
    fn turn(&mut self, id: i32) -> Option<bool> {
        let task = self.list.iter_mut().find(|task| task.id == id)?;
        task.done = !task.done;
        Some(task.done)
    }
}

/// The tasks in a bubble. The time goes into the last line.
pub fn view(message: &Message, tasks: &Tasks, accent: Hsla, dim: Hsla, context: &RowContext) -> Div {
    let (chat, id, scale) = (context.chat, message.id, context.scale);
    let may = context.chosen.is_none();
    let rows = tasks.list.iter().map(|task| {
        let (view, number, done) = (context.view.clone(), task.id, task.done);
        div()
            .id(("task", (id as u64).wrapping_mul(1000) + number as u64))
            .relative()
            .pl(px(38.))
            .pt(px(8.))
            .pb(px(10.))
            .child(
                // historyPollRadio, as for polls
                div()
                    .absolute()
                    .left(px(2.))
                    .top(px(8.))
                    .size(px(18.))
                    .rounded(px(9.))
                    .border_2()
                    .border_color(if done { accent } else { dim })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(done, |el| {
                        el.bg(accent)
                            .child(icon("poll_select_check", c("historyFileInIconFg"), scale))
                    }),
            )
            .child(
                div()
                    .when(done, |el| el.line_through().text_color(dim))
                    .child(emoji::text(&task.text)),
            )
            .when(may, |el| {
                el.cursor_pointer().on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |this, cx| this.tick(chat, id, number, cx));
                })
            })
    });
    let kind = if tasks.shared { t("own_shared_checklist") } else { t("own_checklist") };
    div()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&tasks.title)))
        .child(div().mt(px(2.)).text_color(dim).child(kind))
        .children(rows)
        .child(div().mt(px(4.)).text_color(dim).child(tasks.progress()))
}

impl Rustgram {
    pub fn ask_task(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let field = self.box_field(t("own_new_task"), "", window, cx);
        self.ask(Dialog::Task { chat, message, field }, window, cx);
    }

    pub fn add_task(&mut self, chat: i64, message: i64, text: String, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(tasks) = self.message_mut(chat, message).and_then(|m| m.tasks.as_mut()) else {
            return;
        };
        let id = tasks.next();
        if let Some(client) = client {
            let text = types::FormattedText { text, entities: Vec::new() };
            let new = vec![types::InputChecklistTask { id, text }];
            let request = functions::add_checklist_tasks(chat, message, new, client);
            self.attempt(t("own_the_task_was_not"), cx, request);
        } else {
            tasks.list.push(Task { id, text, done: false });
            self.refresh();
        }
        cx.notify();
    }

    /// TodoList::toggleCompletion: why the user may not tick the tasks
    fn tick_refused(&self, chat: i64, message: i64) -> Option<String> {
        let message = self.message(chat, message)?;
        let tasks = message.tasks.as_ref().filter(|tasks| !tasks.mine)?;
        Some(match message.origin {
            Some(_) => t("lng_todo_mark_forwarded").into(),
            None if !tasks.shared && !message.out => {
                tf("lng_todo_mark_restricted", &[("user", &self.chat_name(message.sender_id))])
            }
            None => tf("lng_todo_mark_premium", &[("link", t("lng_todo_premium_link"))]),
        })
    }

    /// maybeStartFireworks: a list of the open chat is not as it was, whoever
    /// has ticked it.
    pub fn tasks_changed(&mut self, chat: i64, message: i64, was: Option<Tasks>) {
        let done = self.message_mut(chat, message).and_then(|m| m.tasks.as_ref()).is_some_and(Tasks::finished);
        if done && was.is_some_and(|was| !was.finished()) {
            self.bar.shown.counts.borrow_mut().entry(message).or_default().celebrate();
        }
    }

    fn tick(&mut self, chat: i64, message: i64, task: i32, cx: &mut Context<Self>) {
        if let Some(why) = self.tick_refused(chat, message) {
            if why.contains(t("lng_todo_premium_link")) {
                return self.premium_needed("todo_lists", why, cx);
            }
            return self.notify_user(why, cx);
        }
        let client = self.td.as_ref().map(|td| td.client);
        let Some(tasks) = self.message_mut(chat, message).and_then(|m| m.tasks.as_mut()) else {
            return;
        };
        let mut turned = tasks.clone();
        let Some(done) = turned.turn(task) else { return };
        if let Some(client) = client {
            // The new state comes back as an update.
            let (done, undone) = if done { (vec![task], vec![]) } else { (vec![], vec![task]) };
            let request =
                functions::mark_checklist_tasks_as_done(chat, message, done, undone, client);
            self.attempt(t("own_the_mark_was_not"), cx, request);
        } else {
            let was = std::mem::replace(tasks, turned);
            self.tasks_changed(chat, message, Some(was));
            self.refresh();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_are_ticked_and_counted() {
        let task = |id, done| Task { id, text: "a".into(), done };
        let list = vec![task(1, true), task(4, false)];
        let mut tasks = Tasks { title: "b".into(), list, mine: true, shared: false, grows: true, open: true };
        assert_eq!(tasks.progress(), "Выполнено 1 из 2");
        assert_eq!(tasks.turn(4), Some(true));
        assert_eq!(tasks.progress(), "Выполнено 2 из 2");
        assert_eq!(tasks.turn(1), Some(false));
        assert_eq!(tasks.turn(9), None);
        assert_eq!(tasks.next(), 5);
    }
}