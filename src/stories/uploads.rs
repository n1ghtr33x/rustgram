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

impl Upload {
    /// Whether it is that story, by the number it has until it is there
    pub fn is(&self, (chat, story): (i64, i32)) -> bool {
        self.draft.chat == chat && matches!(self.state, State::Going(Some((number, _))) if number == story)
    }
}

impl Tales {
    pub fn begin(&mut self, draft: Draft) -> u64 {
        self.count += 1;
        // This is the other try.
        let again = |upload: &Upload| upload.draft.number == draft.number && upload.state == State::Failed;
        self.uploads.retain(|upload| draft.number == 0 || !again(upload));
        self.uploads.push(Upload { id: self.count, draft, state: State::Going(None) });
        self.count
    }

    /// TDLib has taken it. False if the user has stopped it meanwhile.
    pub fn goes(&mut self, id: u64, story: i32, file: Option<i32>) -> bool {
        let upload = self.uploads.iter_mut().find(|upload| upload.id == id);
        upload.map(|upload| upload.state = State::Going(Some((story, file)))).is_some()
    }

    /// The drafts that do not go to Telegram right now
    pub fn waiting(&self) -> impl Iterator<Item = &Draft> {
        let goes = |number| self.uploads.iter().any(|upload| upload.draft.number == number && upload.state != State::Failed);
        self.drafts.iter().filter(move |draft| !goes(draft.number))
    }

    /// A window of the account is closed: what is not published yet stays.
    pub fn inherit(&mut self, mut other: Tales) {
        // Each window has counted from one.
        let before = self.count;
        self.count += other.count;
        for upload in &mut other.uploads {
            upload.id += before;
            // Nobody is left there who makes it ready.
            if upload.state == State::Going(None) {
                upload.state = State::Failed;
            }
        }
        for draft in other.uploads.iter_mut().map(|upload| &mut upload.draft).chain(&mut other.drafts) {
            draft.number += if draft.number == 0 { 0 } else { before };
        }
        self.uploads.append(&mut other.uploads);
        self.drafts.splice(..0, other.drafts);
        self.replies.extend(other.replies);
    }

    pub fn has(&self, id: u64) -> bool {
        self.uploads.iter().any(|upload| upload.id == id)
    }

    /// One could not be uploaded. False if it is not from here, or was stopped.
    pub fn failed(&mut self, is: impl Fn(&Upload) -> bool) -> bool {
        self.uploads.iter_mut().find(|upload| is(upload)).map(|upload| upload.state = State::Failed).is_some()
    }

    /// One is on Telegram, and its draft is not needed any more.
    pub fn done(&mut self, story: (i64, i32)) -> bool {
        let Some(at) = self.uploads.iter().position(|upload| upload.is(story)) else { return false };
        let number = self.uploads.remove(at).draft.number;
        self.drafts.retain(|draft| draft.number != number);
        true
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
                        this.on_story_posted((chat, 0), Some("BOOSTS_REQUIRED".into()), cx);
                        return false;
                    }
                    this.tales.has(id)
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
        let waits = self.tales.waiting().next().map(|_| self.me);
        let mut chats = self.tales.uploads.iter().map(|upload| upload.draft.chat).chain(waits);
        chats.find(|chat| self.story_state(*chat).is_none()).map(Which::Author)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{stories::post::Made, telegram::model::{MediaKind, demo_media}};

    fn draft(chat: i64) -> Draft {
        Draft::new(Made::Repost { from: (5, 1), media: demo_media(MediaKind::Photo) }, chat)
    }

    #[test]
    fn an_upload_goes_fails_and_goes_again() {
        let mut tales = Tales::default();
        let (first, second) = (tales.begin(draft(1)), tales.begin(draft(2)));
        let mut files = HashMap::from([(7, (50, 200))]);
        assert_eq!(tales.sent(1, &files), Some(Ok(0.)));
        assert!(tales.goes(first, 30, Some(7)));
        assert_eq!((tales.sent(1, &files), tales.going(1)), (Some(Ok(0.25)), Some(first)));
        assert!(tales.failed(|upload| upload.is((1, 30))) && !tales.failed(|upload| upload.is((5, 30))));
        assert_eq!((tales.sent(1, &files), tales.broken(1), tales.going(1)), (Some(Err(())), vec![first], None));
        // Another one of the same author is on its way meanwhile: each hears of itself alone.
        let mut later = draft(2);
        later.number = 9;
        tales.drafts.push(later.clone());
        let third = tales.begin(later);
        assert!(tales.goes(third, 32, None) && !tales.done((2, 31)) && !tales.done((1, 30)));
        assert!(tales.done((2, 32)) && tales.has(second) && !tales.has(third) && tales.drafts.is_empty());
        assert!(tales.goes(second, 31, None) && tales.done((2, 31)));
        files.clear();
        assert!(tales.take(first).is_some() && !tales.goes(second, 31, None));
    }

    #[test]
    fn a_draft_that_goes_is_not_offered_again() {
        let kept = |number| {
            let mut draft = draft(1);
            draft.number = number;
            draft
        };
        let numbers = |tales: &Tales| tales.waiting().map(|draft| draft.number).collect::<Vec<_>>();
        let mut tales = Tales { drafts: vec![kept(2), kept(1)], count: 2, ..Tales::default() };
        let id = tales.begin(kept(1));
        assert_eq!(numbers(&tales), [2]);
        assert!(tales.failed(|upload| upload.id == id));
        assert_eq!(numbers(&tales), [2, 1]);
        // Another try takes the place of the one that has failed.
        tales.begin(kept(1));
        assert_eq!((tales.uploads.len(), numbers(&tales)), (1, vec![2]));
        // Another window has counted from one too.
        let mut other = Tales { drafts: vec![kept(1)], count: 1, ..Tales::default() };
        other.begin(kept(1));
        tales.inherit(other);
        assert_eq!(tales.drafts.iter().map(|draft| draft.number).collect::<Vec<_>>(), [5, 2, 1]);
        assert_eq!((tales.uploads[1].draft.number, tales.uploads[1].id, tales.count), (5, 6, 6));
        assert!(tales.uploads[1].state == State::Failed);
    }
}
