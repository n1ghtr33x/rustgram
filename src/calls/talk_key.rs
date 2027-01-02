//! The key that is held to speak in a video chat while another program is in
//! front: GroupCall::applyGlobalShortcutChanges and the part of
//! calls_group_settings.cpp for it. Telegram Desktop hears every key of the
//! keyboard for it; here Windows is asked about the chosen ones only, whether
//! they are down. They still reach the program that is in front.

use crate::{
    app::{hidden, lock},
    calls::group_call::Group,
    kit::{
        lang::{t, tf},
        theme::c,
    },
    settings::window::{row, slider, toggle},
    ui::Rustgram,
};
use gpui::{Context, Div, KeyDownEvent, Keystroke, div, prelude::*, px};
use serde_json::json;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, VkKeyScanW,
};

/// kMaxDelay of the slider: DelayByIndex
const LONGEST: f32 = 2000.;

#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub on: bool,
    /// The numbers that Windows has for the keys, all of which are held
    pub keys: Vec<u16>,
    /// So many milliseconds the user is still heard: groupCallPushToTalkDelay
    pub delay: u32,
}

impl Default for Talk {
    fn default() -> Self {
        Self { on: false, keys: Vec::new(), delay: 20 }
    }
}

/// The key of an event. The names are those of GPUI.
fn code(key: &str) -> Option<u16> {
    let mut signs = key.chars();
    if let (Some(sign), None) = (signs.next(), signs.next()) {
        // SAFETY: a plain question about the layout of the keyboard.
        let found = unsafe { VkKeyScanW(u16::try_from(sign as u32).ok()?) };
        return (found != -1).then_some(found as u16 & 0xff);
    }
    if let Some(number) = key.strip_prefix('f').and_then(|number| number.parse::<u16>().ok()) {
        return (1..=24).contains(&number).then_some(0x6f + number);
    }
    let named = [
        ("backspace", 0x08), ("tab", 0x09), ("enter", 0x0d), ("space", 0x20), ("pageup", 0x21), ("pagedown", 0x22),
        ("end", 0x23), ("home", 0x24), ("left", 0x25), ("up", 0x26), ("right", 0x27), ("down", 0x28), ("insert", 0x2d),
        ("delete", 0x2e),
    ];
    named.into_iter().find(|(name, _)| *name == key).map(|(_, code)| code)
}

/// The modifiers first, as they are written: Ctrl, Alt, Shift
fn codes(stroke: &Keystroke) -> Option<Vec<u16>> {
    let held = stroke.modifiers;
    let held = [(held.control, 0x11), (held.alt, 0x12), (held.shift, 0x10)];
    let mut codes: Vec<u16> = held.into_iter().filter(|(on, _)| *on).map(|(_, code)| code).collect();
    codes.push(code(&stroke.key)?);
    Some(codes)
}

/// The names that Windows writes on its keys
fn named(codes: &[u16]) -> String {
    let name = |code: &u16| {
        let mut text = [0u16; 32];
        // SAFETY: the name has room for what is asked.
        let length = unsafe {
            let place = MapVirtualKeyW(*code as u32, MAPVK_VK_TO_VSC_EX);
            // The arrows and their neighbours have a place of their own: bit 24.
            let far = (place >> 8 != 0 || (0x21..=0x2e).contains(code)) as u32;
            GetKeyNameTextW(((place & 0xff) << 16 | far << 24) as i32, &mut text)
        };
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    };
    codes.iter().map(name).collect::<Vec<_>>().join(" + ")
}

/// Whether Windows may be asked about the keys: they are chosen and the switch
/// is on, the user is in a video chat, and the passcode is not asked for.
fn may_ask(talk: &Talk, in_room: bool, locked: bool) -> bool {
    talk.on && !talk.keys.is_empty() && in_room && !locked
}

/// Whether the keys are held to speak. They are once they were let go after
/// they had been chosen, be they the same as before.
fn heard(held: bool, chooses: bool, keys: &[u16], ready: &mut Vec<u16>) -> bool {
    if chooses {
        ready.clear();
    } else if !held {
        *ready = keys.to_vec();
    }
    held && ready == keys
}

/// Begins with the key, and ends so long after it was let go: pushToTalk
fn turn(held: bool, begun: &mut bool, last: &mut Instant, delay: Duration, now: Instant) -> Option<bool> {
    if held {
        *last = now;
        return (!std::mem::replace(begun, true)).then_some(true);
    }
    (*begun && now.duration_since(*last) >= delay).then(|| {
        *begun = false;
        false
    })
}

/// FormatDelay
fn delay_text(ms: u32) -> String {
    let time = if ms < 1000 {
        tf("lng_group_call_ptt_delay_ms", &[("amount", &ms.to_string())])
    } else {
        tf("lng_group_call_ptt_delay_s", &[("amount", &format!("{:.2}", ms as f32 / 1000.))])
    };
    tf("lng_group_call_ptt_delay", &[("delay", &time)])
}

impl Rustgram {
    /// Looks at the chosen key as long as the video chat goes on and the
    /// switch is on, and then ends. A hidden check leaves the keyboard alone.
    pub fn watch_talk_key(&mut self, cx: &mut Context<Self>) {
        let wanted = may_ask(&self.layout.calls.talk, self.in_room(), false) && !hidden::on() && self.td.is_some();
        if !wanted || std::mem::replace(&mut self.calling.listens, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let (mut begun, mut last) = (false, Instant::now());
            // The keys that were seen let go: those that are being chosen are down.
            let mut ready = Vec::new();
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let goes = this.update(cx, |this, cx| {
                    let talk = &this.layout.calls.talk;
                    // SAFETY: a plain question about a key.
                    let down = |code: &u16| unsafe { GetAsyncKeyState(*code as i32) < 0 };
                    let held = may_ask(talk, this.in_room(), lock::on()) && talk.keys.iter().all(down);
                    let held = heard(held, this.calling.records.is_some(), &talk.keys, &mut ready);
                    // Nobody is heard from behind the passcode.
                    let delay = if lock::on() { Duration::ZERO } else { Duration::from_millis(talk.delay.into()) };
                    let speaks = turn(held, &mut begun, &mut last, delay, Instant::now());
                    let goes = may_ask(talk, this.in_room(), false);
                    if let Some(on) = speaks.or((begun && !goes).then_some(false)) {
                        this.talk_by_key(on, cx);
                    }
                    if !goes {
                        this.calling.listens = false;
                    }
                    goes
                });
                if !goes.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn talk_by_key(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        if on == group.talking || on && !group.may_talk() {
            return;
        }
        group.talking = on;
        if group.muted {
            group.tell(json!({ "mute": !on }));
        }
        if !on {
            group.own.borrow_mut().hear(0.);
        }
        cx.notify();
    }

    /// The switch, the key and the delay
    pub fn talk_rows(&self, cx: &Context<Self>) -> Div {
        let talk = &self.layout.calls.talk;
        let change = |to: fn(&mut Self)| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                to(this);
                this.keep_calls(cx);
            })
        };
        let switch = toggle("talk-key", t("lng_group_call_push_to_talk"), talk.on)
            .mx(px(-22.))
            .on_click(change(|this| this.layout.calls.talk.on ^= true));
        let records = self.calling.records.as_ref();
        let more = talk.on.then(|| {
            let key = match records {
                Some(focus) => row("talk-record", t("lng_group_call_ptt_recording"), named(&talk.keys))
                    .text_color(c("attentionButtonFg"))
                    .track_focus(focus)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        cx.stop_propagation();
                        let Some(keys) = codes(&event.keystroke) else { return };
                        this.layout.calls.talk.keys = keys;
                        this.calling.records = None;
                        this.keep_calls(cx);
                    }))
                    .on_click(change(|this| this.calling.records = None)),
                None => row("talk-record", t("lng_group_call_ptt_shortcut"), named(&talk.keys)).on_click(cx.listener(
                    |this, _, window, cx| {
                        let focus = cx.focus_handle();
                        window.focus(&focus, cx);
                        this.calling.records = Some(focus);
                        cx.notify();
                    },
                )),
            };
            let slide = slider(
                "talk-delay",
                talk.delay as f32 / LONGEST,
                cx.listener(|this, (part, done): &(f32, bool), _, cx| {
                    // In steps of ten
                    this.layout.calls.talk.delay = (part * LONGEST / 10.).round() as u32 * 10;
                    if *done { this.keep_calls(cx) } else { cx.notify() }
                }),
            );
            div()
                .child(key.mx(px(-22.)))
                .child(div().mt(px(6.)).child(delay_text(talk.delay)))
                .child(div().h(px(26.)).child(slide))
        });
        div().child(switch).children(more)
    }
}

impl Group {
    /// Whether holding a key makes the user heard
    pub fn may_talk(&self) -> bool {
        self.connected && !self.pieces && self.silent() && !self.forbidden()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_ends_later_than_it_is_let_go() {
        let (from, delay) = (Instant::now(), Duration::from_millis(100));
        let at = |ms| from + Duration::from_millis(ms);
        let (mut begun, mut last) = (false, from);
        let mut turn = |held, ms| turn(held, &mut begun, &mut last, delay, at(ms));
        assert_eq!(turn(false, 0), None);
        assert_eq!([turn(true, 10), turn(true, 40)], [Some(true), None]);
        assert_eq!([turn(false, 100), turn(true, 130), turn(false, 200)], [None; 3]);
        assert_eq!([turn(false, 230), turn(false, 260)], [Some(false), None]);
    }

    #[test]
    fn the_keyboard_is_left_alone_outside_of_a_call() {
        let talk = Talk { on: true, keys: vec![0x77], ..Talk::default() };
        assert!(may_ask(&talk, true, false));
        assert!(!may_ask(&talk, false, false) && !may_ask(&talk, true, true));
        assert!(!may_ask(&Talk { on: false, ..talk.clone() }, true, false));
        assert!(!may_ask(&Talk { keys: Vec::new(), ..talk }, true, false));
    }

    #[test]
    fn a_key_that_is_being_chosen_is_not_speaking() {
        let mut ready = Vec::new();
        let mut heard = |held, chooses, keys: &[u16]| heard(held, chooses, keys, &mut ready);
        assert!(!heard(true, false, &[0x77]) && !heard(true, false, &[0x77]));
        assert!(!heard(false, false, &[0x77]) && heard(true, false, &[0x77]));
        // Another one is chosen, and is still down.
        assert!(!heard(true, false, &[0x78]) && !heard(false, false, &[0x78]) && heard(true, false, &[0x78]));
        // The same one is chosen once more.
        assert!(!heard(false, true, &[0x78]) && !heard(true, false, &[0x78]));
        assert!(!heard(false, false, &[0x78]) && heard(true, false, &[0x78]));
    }

    #[test]
    fn keys_have_numbers_and_names() {
        let stroke = |text: &'static str| codes(&Keystroke::parse(text).unwrap());
        assert_eq!(stroke("f8"), Some(vec![0x77]));
        assert_eq!(stroke("ctrl-shift-space"), Some(vec![0x11, 0x10, 0x20]));
        assert_eq!(stroke("ctrl-5").map(|keys| keys[0]), Some(0x11));
        assert_eq!(code("something"), None);
        assert_eq!(named(&[0x77]), "F8");
        assert_eq!(named(&[]), "");
        assert_eq!(delay_text(1250), "Задержка при отпускании: 1.25 с");
    }
}
