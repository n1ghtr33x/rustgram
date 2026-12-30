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
    own: Own,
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

impl crate::ui::Rustgram {
    /// The microphone and the speakers of calls
    fn call_devices(&self) -> (Option<String>, Option<String>) {
        let (own, all) = (&self.calling.own, &self.layout);
        if own.apart {
            (own.microphone.clone(), own.speaker.clone())
        } else {
            (all.microphone.clone(), all.speaker.clone())
        }
    }

    /// Something that is set for calls has changed.
    fn keep_calls(&mut self, cx: &mut Context<Self>) {
        self.watch_talk_key(cx);
        cx.notify();
    }
}

struct Carried {
    muted: bool,
    showing: Option<String>,
    guests: Vec<i64>,
}
