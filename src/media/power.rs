//! What stands still to save power (ui/power_saving.h of Telegram Desktop),
//! and the box where it is chosen (settings_power_saving.cpp).

use crate::{
    kit::{
        anim::{self, STILL},
        icons::icon,
        lang::t,
        theme::c,
    },
    media::{boxes::About, cache::mark},
    settings::window::{gap, head, note, switch, toggle},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, FontWeight, Window, canvas, div, prelude::*, px};
use std::{
    cell::Cell,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

// PowerSaving::Flag. Two of them have nothing to stop here: pictures of
// people do not move, and neither does anything in calls.
pub const INTERFACE: u32 = 1 << 0;
pub const STICKERS_PANEL: u32 = 1 << 1;
pub const STICKERS_CHAT: u32 = 1 << 2;
pub const EMOJI_PANEL: u32 = 1 << 3;
pub const EMOJI_REACTIONS: u32 = 1 << 4;
pub const EMOJI_CHAT: u32 = 1 << 5;
pub const CHAT_BACKGROUND: u32 = 1 << 6;
pub const CHAT_SPOILER: u32 = 1 << 7;
pub const EMOJI_STATUS: u32 = 1 << 9;
pub const CHAT_EFFECTS: u32 = 1 << 10;
/// GIFs and round messages of a chat are no such flag: they have their own
/// switches, and only stand while nobody looks at them.
pub const GIFS_CHAT: u32 = 1 << 31;

type Group = (&'static str, &'static str, &'static [(u32, &'static str)]);

/// PowerSavingLabels
const GROUPS: [Group; 3] = [
    (
        "lng_settings_power_stickers",
        "menu_stickers",
        &[(STICKERS_PANEL, "lng_settings_power_stickers_panel"), (STICKERS_CHAT, "lng_settings_power_stickers_chat")],
    ),
    (
        "lng_settings_power_emoji",
        "menu_emoji",
        &[
            (EMOJI_PANEL, "lng_settings_power_emoji_panel"),
            (EMOJI_REACTIONS, "lng_settings_power_emoji_reactions"),
            (EMOJI_CHAT, "lng_settings_power_emoji_chat"),
            (EMOJI_STATUS, "lng_settings_power_emoji_status"),
        ],
    ),
    (
        "lng_settings_power_chat",
        "menu_chat_bubble",
        &[
            (CHAT_BACKGROUND, "lng_settings_power_chat_background"),
            (CHAT_SPOILER, "lng_settings_power_chat_spoiler"),
            (CHAT_EFFECTS, "lng_settings_power_chat_effects"),
        ],
    ),
];

/// How often Windows is asked whether it saves power.
/// ponytail: Telegram Desktop is told (WM_POWERBROADCAST); five seconds late
/// is soon enough.
const ASK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Default)]
struct Power {
    /// What the user has turned off, without `INTERFACE`: that is `animations_off`
    saved: u32,
    /// The interface stands still by the choice of the user.
    still: bool,
    /// ignoreBatterySaving
    alone: bool,
    /// Whether Windows saves power now; nothing where there is no battery
    battery: Option<bool>,
    asked: Option<Instant>,
    /// Nobody looks at the chat.
    held: bool,
}

impl Power {
    /// PowerSaving::ForceAll
    fn forced(self) -> bool {
        self.battery == Some(true) && !self.alone
    }

    /// Keeps it, and tells the animations of the interface.
    fn settle(self) {
        POWER.set(self);
        STILL.store(self.still || self.forced(), Ordering::Relaxed);
    }
}

thread_local! {
    static POWER: Cell<Power> = Cell::default();
}

/// Whether something of this kind has to stand still. Nothing without a kind does.
pub fn saves(kind: u32) -> bool {
    let power = POWER.get();
    match kind {
        0 => false,
        GIFS_CHAT => power.held,
        _ => power.forced() || power.saved & kind != 0,
    }
}

/// Whether somebody looks at the chat has been found out.
pub fn hold(held: bool) {
    POWER.set(Power { held, ..POWER.get() });
}

/// `layout.txt` has been read or changed.
pub fn apply(still: bool) {
    Power { still, ..POWER.get() }.settle();
}

/// Notices when Windows begins and ends to save power. Returns whether this
/// has just changed what stands still.
pub fn watch() -> bool {
    let was = POWER.get();
    if was.asked.is_some_and(|asked| asked.elapsed() < ASK) {
        return false;
    }
    let now = Power { battery: battery(), asked: Some(Instant::now()), ..was };
    POWER.set(now);
    if was.forced() == now.forced() {
        return false;
    }
    now.settle();
    true
}

fn battery() -> Option<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 128: there is no battery; 255: nobody knows.
    (status.BatteryFlag < 128).then_some(status.SystemStatusFlag == 1)
}

/// The lines of `layout.txt` about it
pub(super) fn lines() -> String {
    let Power { saved, alone, .. } = POWER.get();
    let mut lines = String::new();
    if saved != 0 {
        lines += &format!("power_saving = {saved}\n");
    }
    if alone {
        lines += "battery_saver_ignored = true\n";
    }
    lines
}

/// Takes one of those lines. Returns whether it was one.
pub(super) fn read(name: &str, value: &str) -> bool {
    let mut power = POWER.get();
    match name {
        "power_saving" => {
            let all = GROUPS.iter().flat_map(|(_, _, kinds)| *kinds).fold(0, |all, (kind, _)| all | kind);
            power.saved = value.parse::<u32>().unwrap_or_default() & all;
        }
        "battery_saver_ignored" => power.alone = value == "true",
        _ => return false,
    }
    POWER.set(power);
    true
}

/// What the open box says; nothing of it is kept before it is saved.
#[derive(Clone, Copy)]
pub struct Choice {
    saved: u32,
    /// The battery saver of Windows turns everything off.
    heeds: bool,
    /// The groups that are unfolded, a bit for each
    open: u32,
    /// Of the window, for the icons
    scale: f32,
}

impl Choice {
    /// A press on the switch of a group: all of it, or nothing if anything
    /// of it was on (AddInnerToggle).
    fn turn(&mut self, kinds: u32) {
        let any = self.saved & kinds != kinds;
        self.saved = if any { self.saved | kinds } else { self.saved & !kinds };
    }
}

/// permissionsExpandIcon, which turns around while its group unfolds
fn arrow(open: bool) -> impl IntoElement {
    let place = div().flex_none().size(px(24.));
    anim::follow("arrow", [f32::from(u8::from(open))], anim::SLIDE_WRAP_DURATION, place, |el, [t]| {
        let draw = move |bounds: gpui::Bounds<gpui::Pixels>, _, window: &mut Window, _: &mut gpui::App| {
            let center = bounds.center();
            let (sin, cos) = (t * std::f32::consts::PI).sin_cos();
            let points = [(-3.4, -1.2), (0., 1.6), (3.4, -1.2)].map(|(x, y): (f32, f32)| {
                (center.x.as_f32() + x * cos - y * sin, center.y.as_f32() + x * sin + y * cos)
            });
            anim::paint_line(&points, 1.6, c("windowBoldFg"), window)
        };
        el.child(canvas(|_, _, _| (), draw).size_full())
    })
}

/// powerSavingButton
fn line(id: impl Into<gpui::ElementId>) -> gpui::Stateful<Div> {
    let row = crate::ui::key_stop(div().id(id), "windowBgOver");
    let row = row.relative().flex_none().h(px(36.)).pl(px(57.)).flex().items_center().cursor_pointer();
    row.hover(|s| s.bg(c("windowBgOver"))).child(anim::ripple("ripple", None))
}

impl Rustgram {
    pub fn open_power_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Power { saved, still, alone, .. } = POWER.get();
        let saved = saved | if still { INTERFACE } else { 0 };
        self.open_media_box(About::Power(Choice { saved, heeds: !alone, open: 0, scale: window.scale_factor() }), window, cx);
    }

    pub(super) fn set_power(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let mut power = Power { alone: !choice.heeds, ..POWER.get() };
        let mut still = power.still;
        // What was behind the shade could not be chosen.
        if !power.forced() {
            power.saved = choice.saved & !INTERFACE;
            still = choice.saved & INTERFACE != 0;
        }
        POWER.set(power);
        self.change_layout(|layout| layout.still = still, cx);
    }

    fn choose_power(&mut self, change: impl FnOnce(&mut Choice), cx: &mut Context<Self>) {
        self.media_box_choose(
            |about| {
                if let About::Power(choice) = about {
                    change(choice)
                }
            },
            cx,
        )
    }

    /// PowerSavingBox
    pub(super) fn power_box(&self, choice: Choice, cx: &mut Context<Self>) -> Div {
        // The demonstration has a battery.
        let battery = POWER.get().battery.or(self.client().is_none().then_some(false));
        let forced = battery == Some(true) && choice.heeds;
        // While Windows saves power nothing is on, whatever was chosen.
        let saved = if forced { u32::MAX } else { choice.saved };
        let mut list = div().relative().flex_none().child(head(t("lng_settings_power_subtitle")));
        for (at, group) in GROUPS.iter().enumerate() {
            list = list.child(self.power_group(at, group, Choice { saved, ..choice }, cx));
        }
        let moves = saved & INTERFACE == 0;
        let picture = |name| icon(name, c("menuIconFg"), choice.scale).absolute().left(px(20.)).top(px(6.));
        list = list.child(
            line("power-ui")
                .pr(px(22.))
                .justify_between()
                .child(picture("menu_start_stream"))
                .child(t("lng_settings_power_ui"))
                .child(switch("power-ui-switch", moves))
                .on_click(cx.listener(|this, _, _, cx| this.choose_power(|choice| choice.saved ^= INTERFACE, cx))),
        );
        if forced {
            let shade = div().id("power-shade").absolute().inset_0().occlude().bg(c("boxBg").opacity(96. / 255.));
            list = list.child(shade.on_click(cx.listener(|this, _, _, cx| {
                this.notify_user(t("lng_settings_power_turn_off").into(), cx)
            })));
        }
        let body = div().text_size(px(14.)).child(list);
        body.when(battery.is_some(), |el| {
            el.child(gap())
                .child(toggle("power-battery", t("lng_settings_power_auto"), choice.heeds).on_click(cx.listener(
                    |this, _, _, cx| this.choose_power(|choice| choice.heeds = !choice.heeds, cx),
                )))
                .child(note(t("lng_settings_power_auto_about")))
        })
    }

    /// AddInnerToggle: how much of a group is on, a switch for all of it, and
    /// under it, when it is unfolded, one for each of its kinds
    fn power_group(
        &self,
        at: usize,
        (name, picture, kinds): &Group,
        Choice { saved, open, scale, .. }: Choice,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = open & (1 << at) != 0;
        const ROW: f32 = 38.; // defaultCheck with the padding of powerSavingButton
        let all = kinds.iter().fold(0, |all, (kind, _)| all | kind);
        let on = kinds.iter().filter(|(kind, _)| saved & kind == 0).count();
        let whole = div()
            .id("whole")
            .relative()
            .flex_none()
            .w(px(70.)) // rightsButtonToggleWidth
            .h_full()
            .flex()
            .items_center()
            .justify_end()
            .pr(px(22.))
            .hover(|s| s.bg(c("windowBgOver")))
            .child(anim::ripple("ripple", None))
            .child(div().absolute().left_0().top(px(8.)).w(px(1.)).h(px(20.)).bg(c("windowBgOver")))
            .child(switch("switch", on > 0))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.choose_power(|choice| choice.turn(all), cx)
            }));
        let title = line("title")
            .child(icon(picture, c("menuIconFg"), scale).absolute().left(px(20.)).top(px(6.)))
            .child(div().min_w_0().truncate().child(t(name)))
            .child(div().flex_none().ml(px(8.)).font_weight(FontWeight::SEMIBOLD).child(format!("{on}/{}", kinds.len())))
            .child(arrow(open))
            .child(div().flex_1())
            .child(whole)
            .on_click(cx.listener(move |this, _, _, cx| this.choose_power(|choice| choice.open ^= 1 << at, cx)));
        let rows: Vec<_> = kinds
            .iter()
            .map(|(kind, name)| {
                let kind = *kind;
                line(*name)
                    .h(px(ROW))
                    .pr(px(22.))
                    .gap(px(15.))
                    .child(mark(saved & kind == 0, 22., "windowBgActive"))
                    .child(div().min_w_0().truncate().child(t(name)))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_power(|choice| choice.saved ^= kind, cx)))
            })
            .collect();
        let height = ROW * rows.len() as f32;
        let inside = div().overflow_hidden();
        let inside = anim::follow(
            "inside",
            [f32::from(u8::from(open))],
            anim::SLIDE_WRAP_DURATION,
            inside,
            move |el, [t]| el.h(px(height * t)).when(t > 0., |el| el.children(rows)),
        );
        div().id(*name).flex_none().child(title).child(inside).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_saver_stops_all_that_has_a_kind() {
        let look = |power: Power| {
            POWER.set(power);
            [0, STICKERS_CHAT, EMOJI_CHAT].map(saves)
        };
        let some = Power { saved: STICKERS_CHAT, ..Power::default() };
        assert_eq!(look(some), [false, true, false]);
        assert_eq!(look(Power { battery: Some(false), ..some }), [false, true, false]);
        assert_eq!(look(Power { battery: Some(true), ..some }), [false, true, true]);
        assert_eq!(look(Power { battery: Some(true), alone: true, ..some }), [false, true, false]);
    }

    #[test]
    fn the_choice_is_written_and_read() {
        POWER.set(Power { saved: EMOJI_CHAT | CHAT_SPOILER, alone: true, ..Power::default() });
        let written = lines();
        POWER.set(Power::default());
        assert_eq!(lines(), "");
        for (name, value) in written.lines().filter_map(|line| line.split_once(" = ")) {
            assert!(read(name, value));
        }
        assert_eq!(lines(), written);
        // What no switch stands for would never be turned on again.
        assert!(read("power_saving", "4294967295"));
        assert!(!saves(INTERFACE) && !saves(1 << 11) && saves(STICKERS_PANEL));
        assert!(!read("power", "1"));
    }

    #[test]
    fn a_group_is_turned_as_a_whole() {
        let kinds = STICKERS_PANEL | STICKERS_CHAT;
        let mut choice = Choice { saved: STICKERS_PANEL | EMOJI_CHAT, heeds: true, open: 0, scale: 1. };
        // One of the two was on: both go off.
        choice.turn(kinds);
        assert_eq!(choice.saved, kinds | EMOJI_CHAT);
        choice.turn(kinds);
        assert_eq!(choice.saved, EMOJI_CHAT);
    }
}
