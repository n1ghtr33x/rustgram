//! Stories on their way to Telegram: how far they are, another try and
//! stopping them. api/api_stories.cpp

use crate::{
    stories::{hidden::Tales, menu::Which, post::{Draft, Task}},
    ui::Rustgram,
};
use gpui::Context;
use std::{collections::HashMap, rc::Rc, time::Duration};
use tdlib_rs::functions;

/// A story that is not on Telegram yet
#[derive(Clone)]
pub struct Upload {
    pub id: u64,
    pub draft: Draft,
    state: State,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    /// The number it has until it is there, and the file that is uploaded;
    /// nothing as long as TDLib has not answered
    Going(Option<(i32, Option<i32>)>),
    Failed,
}

impl Tales {
    pub fn begin(&mut self, draft: Draft) -> u64 {
        self.count += 1;
        self.uploads.push(Upload { id: self.count, draft, state: State::Going(None) });
        self.count
    }

    /// TDLib has taken it. False if the user has stopped it meanwhile.
    pub fn goes(&mut self, id: u64, story: i32, file: Option<i32>) -> bool {
        let upload = self.uploads.iter_mut().find(|upload| upload.id == id);
        upload.map(|upload| upload.state = State::Going(Some((story, file)))).is_some()
    }

    /// One could not be uploaded: that one, or the first of the chat that
    /// goes. False if none of them is from here.
    pub fn failed(&mut self, id: Option<u64>, chat: i64) -> bool {
        let is = |upload: &&mut Upload| match id {
            Some(id) => upload.id == id,
            None => upload.draft.chat == chat && upload.state != State::Failed,
        };
        self.uploads.iter_mut().find(is).map(|upload| upload.state = State::Failed).is_some()
    }

    /// The first of the chat that goes is on Telegram.
    // ponytail: two stories of a chat at a time may change places; the update has the
    // number of the story if that is ever seen.
    pub fn done(&mut self, chat: i64) -> bool {
        let at = self.uploads.iter().position(|upload| upload.draft.chat == chat && upload.state != State::Failed);
        at.map(|at| self.uploads.remove(at)).is_some()
    }

    fn take(&mut self, id: u64) -> Option<Upload> {
        let at = self.uploads.iter().position(|upload| upload.id == id)?;
        Some(self.uploads.remove(at))
    }

    /// The number of the story of a chat that goes, for the menu of the chat
    pub fn going(&self, chat: i64) -> Option<u64> {
        let mut last = self.uploads.iter().rev();
        last.find(|upload| upload.draft.chat == chat && upload.state != State::Failed).map(|upload| upload.id)
    }

    pub fn broken(&self, chat: i64) -> Vec<u64> {
        let all = self.uploads.iter().filter(|upload| upload.draft.chat == chat && upload.state == State::Failed);
        all.map(|upload| upload.id).collect()
    }

    /// How much of the story of a chat is uploaded, or that it has failed.
    /// What goes is more important.
    pub fn sent(&self, chat: i64, files: &HashMap<i32, (i64, i64)>) -> Option<Result<f32, ()>> {
        let mut all = self.uploads.iter().rev().filter(|upload| upload.draft.chat == chat);
        let last = all.clone().find(|upload| upload.state != State::Failed).or_else(|| all.next())?;
        Some(match &last.state {
            State::Failed => Err(()),
            State::Going(Some((_, Some(file)))) => {
                Ok(files.get(file).map_or(0., |(done, whole)| *done as f32 / (*whole).max(1) as f32))
            }
            State::Going(_) => Ok(0.),
        })
    }
}

impl Rustgram {
    /// The user has agreed to stop an upload, or takes one that has failed away.
    pub fn story_upload_stop(&mut self, id: u64, cx: &mut Context<Self>) {
        cx.notify();
        let Some(upload) = self.tales.take(id) else { return };
        if let (State::Going(Some((story, _))), Some(client)) = (upload.state, self.client()) {
            let request = functions::delete_story(upload.draft.chat, story, client);
            self.attempt(crate::kit::lang::t("own_settings_failed"), cx, request);
        }
    }

    pub fn story_upload_again(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(upload) = self.tales.take(id) {
            self.story_upload(upload.draft, cx);
        }
    }

    /// A made-up upload takes some seconds. The first one of a channel fails.
    pub fn story_upload_demo(&mut self, id: u64, cx: &mut Context<Self>) {
        let file = -(id as i32);
        self.tales.goes(id, 0, Some(file));
        let chat = self.tales.uploads.iter().find(|upload| upload.id == id).map_or(0, |upload| upload.draft.chat);
        let fails = chat != self.me && !std::mem::replace(&mut self.tales.failed_once, true);
        cx.spawn(async move |this, cx| {
            for part in 0..=100 {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let goes_on = this.update(cx, |this, cx| {
                    Rc::make_mut(&mut this.progress).insert(file, (part, 100));
                    cx.notify();
                    if fails && part == 40 {
                        this.on_story_posted(chat, Some("BOOSTS_REQUIRED".into()), cx);
                        return false;
                    }
                    this.tales.uploads.iter().any(|upload| upload.id == id)
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                Rc::make_mut(&mut this.progress).remove(&file);
                if let Some(upload) = this.tales.take(id) {
                    this.story_published_demo(upload, cx);
                }
            });
        })
        .detach();
    }

    /// Asks before an upload is stopped, from the menu of its author.
    pub fn story_ask_stop(&mut self, id: i64, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.story_ask_plain(Task::Stop(id as u64), window, cx);
    }

    /// The author whose menu the button for a new story has: somebody whose
    /// story goes or waits, but who is not in the strip yet
    pub fn story_uploader(&self) -> Option<Which> {
        let waits = (!self.tales.drafts.is_empty()).then_some(self.me);
        let mut chats = self.tales.uploads.iter().map(|upload| upload.draft.chat).chain(waits);
        chats.find(|chat| self.story_state(*chat).is_none()).map(Which::Author)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{stories::post::Made, telegram::model::{MediaKind, demo_media}};

    #[test]
    fn an_upload_goes_fails_and_goes_again() {
        let draft = |chat| Draft::new(Made::Repost { from: (5, 1), media: demo_media(MediaKind::Photo) }, chat);
        let mut tales = Tales::default();
        let (first, second) = (tales.begin(draft(1)), tales.begin(draft(2)));
        let mut files = HashMap::from([(7, (50, 200))]);
        assert_eq!(tales.sent(1, &files), Some(Ok(0.)));
        assert!(tales.goes(first, 30, Some(7)));
        assert_eq!((tales.sent(1, &files), tales.going(1)), (Some(Ok(0.25)), Some(first)));
        assert!(tales.failed(None, 1) && !tales.failed(None, 5));
        assert_eq!((tales.sent(1, &files), tales.broken(1), tales.going(1)), (Some(Err(())), vec![first], None));
        // One that has failed is not done by the success of another.
        assert!(!tales.done(1) && tales.done(2));
        files.clear();
        assert!(tales.take(first).is_some() && !tales.goes(second, 31, None));
    }
}
