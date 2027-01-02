//! Calls of two people, of groups and by link.

pub mod call;
pub mod call_clean;
pub mod call_helper;
pub mod call_log;
pub mod call_seal;
pub mod call_sound;
pub mod call_video;
pub mod call_view;
pub mod computer_sound;
pub mod group_call;
pub mod group_view;
pub mod join_as;
pub mod link_call;
pub mod loudness;
pub mod planned;
pub mod room_chat;
pub mod stream;
pub mod talk_key;
pub mod window;

use gpui::{Context, FocusHandle, RenderImage};
use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

/// What the calls keep beside the call itself
#[derive(Default)]
pub struct Extra {
    /// Small pictures of the screens and windows that can be shown
    stills: HashMap<String, Arc<RenderImage>>,
    /// The call of two becomes one of many: whether the user is muted, what
    /// they show and who is asked in once it goes on
    carried: Option<Carried>,
    /// The call of two that people are chosen for
    grows: u64,
    /// The video chat that a link led to, and what the link has with it
    hash: (i32, String),
    /// The picture of the chosen camera, for the settings
    camera: Option<Arc<RenderImage>>,
    /// Whether the time that is left until a video chat is drawn once more soon
    ticks: Rc<Cell<bool>>,
    /// Whether the key for speaking is looked at
    listens: bool,
    /// The row that waits for a new key has the focus.
    records: Option<FocusHandle>,
}

/// What is set for calls alone
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    /// Calls have devices of their own: lng_settings_devices_calls_same is off.
    apart: bool,
    microphone: Option<String>,
    speaker: Option<String>,
    talk: talk_key::Talk,
}

impl Own {
    /// Takes one line of the settings, if it is about calls.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        match name {
            "call_devices" => self.apart = value == "own",
            "call_microphone" => self.microphone = Some(value.into()),
            "call_speaker" => self.speaker = Some(value.into()),
            "talk_key" => {
                let mut numbers = value.split_whitespace().map(|number| number.parse::<u16>().unwrap_or(0));
                self.talk.on = numbers.next() == Some(1);
                self.talk.delay = numbers.next().map_or(20, |delay| delay.min(2000).into());
                self.talk.keys = numbers.filter(|key| (1..255).contains(key)).collect();
            }
            _ => return false,
        }
        true
    }

    pub fn text(&self) -> String {
        let device = |name: &str, id: &Option<String>| id.as_ref().map(|id| format!("{name} = {id}\n")).unwrap_or_default();
        let apart = if self.apart { "call_devices = own\n" } else { "" };
        let talk = &self.talk;
        let keys: String = talk.keys.iter().map(|key| format!(" {key}")).collect();
        let talk = match *talk == Default::default() {
            true => String::new(),
            false => format!("talk_key = {} {}{keys}\n", talk.on as u8, talk.delay),
        };
        device("call_microphone", &self.microphone) + &device("call_speaker", &self.speaker) + apart + &talk
    }
}

impl crate::ui::Rustgram {
    /// The microphone and the speakers of calls
    fn call_devices(&self) -> (Option<String>, Option<String>) {
        let (own, all) = (&self.layout.calls, &self.layout);
        if own.apart {
            (own.microphone.clone(), own.speaker.clone())
        } else {
            (all.microphone.clone(), all.speaker.clone())
        }
    }

    /// Something that is set for calls has changed.
    fn keep_calls(&mut self, cx: &mut Context<Self>) {
        self.watch_talk_key(cx);
        self.layout.save();
        cx.notify();
    }
}

struct Carried {
    muted: bool,
    showing: Option<String>,
    guests: Vec<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_for_calls_is_remembered() {
        let talk = talk_key::Talk { on: true, keys: vec![0x11, 0x77], delay: 250 };
        let own = Own { apart: true, microphone: Some("{0}.{a b}".into()), speaker: None, talk };
        for own in [own, Own::default()] {
            let mut read = Own::default();
            let text = own.text();
            let lines = text.lines().filter_map(|line| line.split_once('='));
            assert!(lines.into_iter().all(|(name, value)| read.read(name.trim(), value.trim())));
            assert_eq!(read, own);
        }
        assert!(!Own::default().read("speaker", "x"));
    }
}
