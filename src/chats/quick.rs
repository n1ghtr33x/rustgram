//! The quick action of a chat, for the middle button and for a swipe over its
//! row: what it does, how the row shows it, and the choice in the settings.
//! dialogs_quick_action.cpp and settings_chat.cpp of Telegram Desktop.

use crate::{
    chats::chat_menu::SERVICE,
    kit::{anim, boxes::Dialog, icons::icon, lang::t, theme::c},
    settings::window::{choice, gap, head, note, page_row},
    telegram::model::{ALL, ARCHIVE, Chat},
    ui::Rustgram,
};
use gpui::{AnyElement, App, Context, Div, Font, FontWeight, Window, div, font, prelude::*, px};
use std::time::Instant;

/// dialogsQuickActionSize: the picture
const SIZE: f32 = 20.;
/// dialogsQuickActionRippleSize: how wide the middle button colours a row
const RIPPLE: f32 = 80.;
/// defaultRippleAnimation: showDuration and hideDuration
const SHOW: u64 = 650;
const HIDE: u64 = 200;

/// QuickDialogAction: what the user has chosen
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Quick {
    Mute,
    Pin,
    Read,
    Archive,
    Delete,
    /// A swipe leads to the next folder instead.
    #[default]
    Off,
}

impl Quick {
    pub const ALL: [Self; 6] = [Self::Mute, Self::Pin, Self::Read, Self::Archive, Self::Delete, Self::Off];

    /// Its name in layout.txt
    pub fn name(self) -> &'static str {
        match self {
            Self::Mute => "mute",
            Self::Pin => "pin",
            Self::Read => "read",
            Self::Archive => "archive",
            Self::Delete => "delete",
            Self::Off => "off",
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::ALL.into_iter().find(|quick| quick.name() == name).unwrap_or_default()
    }

    /// What it is called where no chat is meant
    fn label(self) -> Label {
        match self {
            Self::Mute => Label::Mute,
            Self::Pin => Label::Pin,
            Self::Read => Label::Read,
            Self::Archive => Label::Archive,
            Self::Delete => Label::Delete,
            Self::Off => Label::Folder,
        }
    }
}

/// QuickDialogActionLabel: what the action does to one chat
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Label {
    Mute,
    Unmute,
    Pin,
    Unpin,
    Read,
    Unread,
    Archive,
    Unarchive,
    Delete,
    /// No action: the folder changes
    Folder,
}

impl Label {
    fn words(self) -> &'static str {
        t(match self {
            Self::Mute => "lng_settings_quick_dialog_action_mute",
            Self::Unmute => "lng_settings_quick_dialog_action_unmute",
            Self::Pin => "lng_settings_quick_dialog_action_pin",
            Self::Unpin => "lng_settings_quick_dialog_action_unpin",
            Self::Read => "lng_settings_quick_dialog_action_read",
            Self::Unread => "lng_settings_quick_dialog_action_unread",
            Self::Archive => "lng_settings_quick_dialog_action_archive",
            Self::Unarchive => "lng_settings_quick_dialog_action_unarchive",
            Self::Delete => "lng_settings_quick_dialog_action_delete",
            Self::Folder => "lng_settings_quick_dialog_action_disabled",
        })
    }

    fn picture(self) -> &'static str {
        match self {
            Self::Mute => "menu_mute",
            Self::Unmute => "menu_unmute",
            Self::Pin => "menu_pin",
            Self::Unpin => "menu_unpin",
            Self::Read => "menu_read",
            Self::Unread => "menu_unread",
            Self::Archive => "menu_archive",
            Self::Unarchive => "menu_unarchive",
            Self::Delete => "menu_delete",
            Self::Folder => "menu_show_in_folder",
        }
    }

    /// ResolveQuickActionBg
    fn ground(self) -> &'static str {
        match self {
            Self::Delete => "attentionButtonFg",
            Self::Folder => "windowSubTextFgOver",
            _ => "windowBgActive",
        }
    }

    /// What is said when it is done. A deletion asks in a box of its own.
    fn done(self) -> Option<&'static str> {
        Some(t(match self {
            Self::Mute => "lng_quick_dialog_action_toast_mute_success",
            Self::Unmute => "lng_quick_dialog_action_toast_unmute_success",
            Self::Pin => "lng_quick_dialog_action_toast_pin_success",
            Self::Unpin => "lng_quick_dialog_action_toast_unpin_success",
            Self::Read => "lng_quick_dialog_action_toast_read_success",
            Self::Unread => "lng_quick_dialog_action_toast_unread_success",
            Self::Archive => "lng_quick_dialog_action_toast_archive_success",
            Self::Unarchive => "lng_quick_dialog_action_toast_unarchive_success",
            Self::Delete | Self::Folder => return None,
        }))
    }
}

/// ResolveQuickDialogLabel: what `quick` does to a chat in a folder, or
/// nothing where it has no sense. `goes` tells whether it can be deleted.
fn label(quick: Quick, chat: &Chat, own: bool, folder: i32, goes: bool) -> Option<Label> {
    let pick = |is: bool, yes: Label, no: Label| if is { yes } else { no };
    match quick {
        Quick::Off => None,
        Quick::Mute if own => None,
        Quick::Mute => Some(pick(chat.muted, Label::Unmute, Label::Mute)),
        // What stands on top by Telegram's will has no place of its own.
        Quick::Pin => {
            chat.lists.get(&folder).map(|(_, pinned)| pick(*pinned, Label::Unpin, Label::Pin))
        }
        Quick::Read if chat.forum && !chat.is_unread() => None,
        Quick::Read => Some(pick(chat.is_unread(), Label::Read, Label::Unread)),
        Quick::Archive if chat.lists.contains_key(&ARCHIVE) => Some(Label::Unarchive),
        // CanArchive
        Quick::Archive => (chat.lists.contains_key(&ALL) && !own && chat.id != SERVICE).then_some(Label::Archive),
        Quick::Delete => goes.then_some(Label::Delete),
    }
}

/// The middle button on a row
pub struct Press {
    chat: i64,
    label: Label,
    start: Instant,
    released: Option<Instant>,
}

/// A font size from 13 down to 5 in which the words fit: FitSwipeActionFont
fn fit(widths_at_13: f32, room: f32) -> f32 {
    (5..=13).rev().map(|size| size as f32).find(|size| widths_at_13 * size / 13. <= room).unwrap_or(5.)
}

/// The strips of a place of this size that lie in a circle around its middle:
/// left, top, width and height of each
fn bands(radius: f32, (wide, high): (f32, f32)) -> Vec<(f32, f32, f32, f32)> {
    const BAND: f32 = 4.;
    if radius >= (wide / 2.).hypot(high / 2.) - 0.5 {
        return vec![(0., 0., wide, high)];
    }
    let strips = (0..(high / BAND).ceil() as usize).filter_map(|at| {
        let top = at as f32 * BAND;
        let tall = BAND.min(high - top);
        // Its edge that is further from the middle is the narrower one.
        let far = (top - high / 2.).abs().max((top + tall - high / 2.).abs());
        let half = (radius * radius - far * far).max(0.).sqrt().min(wide / 2.);
        (half > 0.).then_some((wide / 2. - half, top, half * 2., tall))
    });
    strips.collect()
}

/// How wide some words are
pub fn width(words: &str, weight: FontWeight, size: f32, cx: &App) -> f32 {
    let texts = cx.text_system();
    let id = texts.resolve_font(&Font { weight, ..font(crate::ui::FONT) });
    words.chars().map(|ch| texts.advance(id, px(size), ch).map_or(size / 2., |size| size.width.as_f32())).sum()
}

/// DrawQuickAction: the picture over its words, in the middle of a place of
/// this size. `two` puts every word in its own line.
fn drawing(label: Label, (wide, high): (f32, f32), two: bool, scale: f32, cx: &App) -> Div {
    let words = label.words();
    let lines: Vec<&str> = if two { words.splitn(2, ' ').collect() } else { vec![words] };
    let size = fit(width(words, FontWeight::SEMIBOLD, 13., cx), wide);
    let top = (high - SIZE * 2.) / 2.;
    // The words stand on the lower edge of a place that is two pictures high.
    let text = div()
        .absolute()
        .left_0()
        .w(px(wide))
        .bottom(px(high - top - SIZE * 2.))
        .flex()
        .flex_col()
        .items_center()
        .whitespace_nowrap()
        .text_size(px(size))
        .line_height(px((size * 18. / 13.).round()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("premiumButtonFg"))
        .children(lines);
    // The menu has pictures of 24 with their sign in the middle.
    let picture = icon(label.picture(), c("premiumButtonFg"), scale)
        .absolute()
        .left(px((wide - 24.) / 2.))
        .top(px(top - 2.));
    div().absolute().top_0().w(px(wide)).h(px(high)).child(picture).child(text)
}

impl Rustgram {
    /// What the chosen action does to a chat, or nothing
    pub fn quick_label(&self, id: i64) -> Option<Label> {
        let quick = self.layout.quick_action;
        let goes = quick == Quick::Delete && self.deletion(id).is_some();
        label(quick, self.chat(id)?, id == self.me, self.folder, goes)
    }

    /// PerformQuickDialogAction. What is done is what the chat needs now:
    /// it may have changed since its row was touched.
    pub fn quick_perform(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.quick_label(id) else { return };
        match label {
            Label::Mute | Label::Unmute => self.set_muted(id, label == Label::Mute, cx),
            Label::Pin | Label::Unpin => self.pin_chat(id, label == Label::Pin, cx),
            Label::Read => self.read_chat(id, cx),
            Label::Unread => self.mark_chat(id, true, cx),
            Label::Archive | Label::Unarchive => self.archive_chat(id, label == Label::Archive, cx),
            Label::Delete => {
                if let Some(dialog) = self.deletion(id) {
                    self.ask(dialog, window, cx);
                }
            }
            Label::Folder => {}
        }
        if let Some(words) = label.done() {
            self.notify_user(words.into(), cx);
        }
        cx.notify();
    }

    // The middle button

    /// addQuickActionRipple
    pub fn quick_press(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(label) = self.quick_label(id) else { return };
        self.chat_list.press = Some(Press { chat: id, label, start: Instant::now(), released: None });
        self.chat_list.pressed = Some(id);
        cx.notify();
    }

    /// The button is let go over a row: mousePressReleased does the action if
    /// it went down there.
    pub fn quick_release(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_list.pressed.take() == Some(id) {
            self.quick_perform(id, window, cx);
        }
    }

    /// The button is let go anywhere: the colour fades.
    pub fn quick_fade(&mut self, cx: &mut Context<Self>) {
        if let Some(press) = &mut self.chat_list.press {
            press.released.get_or_insert_with(Instant::now);
            cx.notify();
        }
    }

    /// Whether the colour of the middle button still moves. Called with every frame.
    pub fn quick_step(&mut self) -> bool {
        let Some(press) = &self.chat_list.press else { return false };
        match press.released {
            Some(at) if anim::progress(at, HIDE) >= 1. => {
                self.chat_list.press = None;
                false
            }
            Some(_) => true,
            None => anim::progress(press.start, SHOW) < 1.,
        }
    }

    /// The ripple at the end of the row that the middle button is on. It
    /// uncovers the picture and the words as it spreads.
    pub fn quick_ripple(&self, chat: i64, (width, height): (f32, f32), scale: f32, cx: &App) -> Option<Div> {
        let press = self.chat_list.press.as_ref().filter(|press| press.chat == chat)?;
        // The narrow list has not that much room.
        let wide = RIPPLE.min(width);
        let far = (wide / 2.).hypot(height / 2.);
        let radius = far * anim::ease_out_quint(anim::progress(press.start, SHOW));
        let seen = press.released.map_or(1., |at| 1. - anim::progress(at, HIDE));
        let (left, top) = (wide / 2. - radius, height / 2. - radius);
        let round = div().absolute().left(px(left)).top(px(top)).size(px(radius * 2.));
        // A mask has no round edges: the drawing is cut in strips as wide as
        // the circle is there, until the circle covers it all.
        let strips = bands(radius, (wide, height)).into_iter().map(|(left, top, wide_here, high)| {
            let strip = div().absolute().left(px(left)).top(px(top)).w(px(wide_here)).h(px(high));
            let drawing = drawing(press.label, (wide, height), false, scale, cx);
            strip.overflow_hidden().child(drawing.left(px(-left)).top(px(-top)))
        });
        Some(
            div()
                .absolute()
                .right_0()
                .top_0()
                .w(px(wide))
                .h(px(height))
                .overflow_hidden()
                .opacity(seen)
                .child(round.rounded_full().bg(c(press.label.ground())))
                .children(strips),
        )
    }

    // The swipe

    /// What a swiped row uncovers at its end, `wide` pixels of it: the ground
    /// of the action, another one that spreads when it is far enough, and
    /// the drawing.
    pub fn quick_swiped(&self, label: Label, wide: f32, reach: f32, height: f32, scale: f32, cx: &App) -> Div {
        let (radius, middle) = (wide * reach, SIZE * 1.5);
        let spread = div()
            .absolute()
            .right(px(middle - radius))
            .top(px(middle - radius))
            .size(px(radius * 2.))
            .rounded_full()
            // ResolveQuickActionBgActive
            .bg(c("windowSubTextFgOver"));
        div()
            .absolute()
            .right_0()
            .top_0()
            .w(px(wide))
            .h(px(height))
            .overflow_hidden()
            .bg(c(label.ground()))
            .when(radius > 0., |el| el.child(spread))
            .child(drawing(label, (SIZE * 3., height), false, scale, cx).right_0())
    }

    // The settings

    /// SetupChatListQuickAction: the section of the page about chats
    pub fn quick_action_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let label = self.layout.quick_action.label();
        let row = page_row("quick-dialog-action", label.picture(), label.words(), String::new(), scale)
            .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::QuickAction, window, cx)));
        vec![
            gap().into_any_element(),
            head(t("lng_settings_quick_dialog_action_title")).into_any_element(),
            row.into_any_element(),
            note(t("lng_settings_quick_dialog_action_about")).into_any_element(),
        ]
    }

    /// The box where the action is chosen, with a row that shows it
    pub fn quick_action_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let now = self.layout.quick_action;
        let choices = Quick::ALL.map(|quick| {
            choice(quick.name(), quick.label().words(), quick == now)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(|layout| layout.quick_action = quick, cx)
                }))
        });
        // The rows reach the edges of the box.
        div()
            .mx(px(-24.))
            .child(self.quick_action_sample(now, scale, cx))
            .child(div().h(px(16.)))
            .children(choices)
    }

    /// addPreview: half of a chat, and the action at its end
    fn quick_action_sample(&self, quick: Quick, scale: f32, cx: &App) -> Div {
        let (height, wide) = (62., RIPPLE * 0.75);
        let shape = |left: f32, top: f32, wide: f32, high: f32| {
            div().absolute().left(px(left)).top(px(top)).w(px(wide)).h(px(high)).rounded_full().bg(c("windowBgOver"))
        };
        let (photo, line) = (height * 2. / 3., 9.);
        let row = div()
            .relative()
            .flex_1()
            .h(px(height))
            .rounded_tr(px(6.)) // roundRadiusLarge
            .rounded_br(px(6.))
            .overflow_hidden()
            .border_t_1()
            .border_b_1()
            .border_color(c("windowBgOver"))
            .child(shape(-photo / 2., height / 6. - 1., photo, photo))
            .child(shape(height / 2., height / 2. - line * 1.5, RIPPLE * 0.6, line))
            .child(shape(height / 2., height / 2. + line, RIPPLE, line));
        let label = quick.label();
        let action = div()
            .absolute()
            .right_0()
            .top(px(-1.))
            .w(px(wide))
            .h(px(height))
            .rounded_tr(px(6.))
            .rounded_br(px(6.))
            .bg(c(label.ground()))
            .child(drawing(label, (wide, height), quick == Quick::Off, scale, cx).left_0());
        let words = match quick {
            Quick::Off => t("lng_settings_quick_dialog_action_swipe"),
            _ => t("lng_settings_quick_dialog_action_both"),
        };
        div().flex().items_center().child(row.child(action)).child(
            div()
                .flex_none()
                .ml(px(SIZE))
                .mr(px(24.)) // boxRowPadding
                .w(px(RIPPLE))
                .text_center()
                .text_size(px(11.)) // settingsQuickDialogActionsTriggerFont
                .line_height(px(14.))
                .text_color(c("windowSubTextFg"))
                .child(words),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::ChatKind;

    #[test]
    fn a_choice_has_a_name() {
        for quick in Quick::ALL {
            assert_eq!(Quick::parse(quick.name()), quick);
        }
        assert_eq!(Quick::parse("explode"), Quick::Off);
    }

    #[test]
    fn the_action_is_what_the_chat_needs() {
        let mut chat = Chat::new(5, ChatKind::Private, "Аня");
        chat.place(ALL, 10, false);
        let of = |quick, chat: &Chat| label(quick, chat, false, ALL, true);
        assert_eq!(of(Quick::Off, &chat), None);
        assert_eq!(of(Quick::Mute, &chat), Some(Label::Mute));
        assert_eq!(of(Quick::Pin, &chat), Some(Label::Pin));
        assert_eq!(of(Quick::Read, &chat), Some(Label::Unread));
        assert_eq!(of(Quick::Archive, &chat), Some(Label::Archive));
        (chat.muted, chat.unread) = (true, 3);
        chat.place(ALL, 10, true);
        assert_eq!(of(Quick::Mute, &chat), Some(Label::Unmute));
        assert_eq!(of(Quick::Pin, &chat), Some(Label::Unpin));
        assert_eq!(of(Quick::Read, &chat), Some(Label::Read));
        chat.lists.clear();
        chat.place(ARCHIVE, 10, false);
        assert_eq!(of(Quick::Archive, &chat), Some(Label::Unarchive));
        // It is in no list any more.
        chat.lists.clear();
        assert_eq!((of(Quick::Pin, &chat), of(Quick::Archive, &chat)), (None, None));
    }

    #[test]
    fn some_chats_have_no_action() {
        let mut own = Chat::new(1, ChatKind::Private, "Избранное");
        own.place(ALL, 10, false);
        assert_eq!(label(Quick::Mute, &own, true, ALL, true), None);
        assert_eq!(label(Quick::Archive, &own, true, ALL, true), None);
        let mut service = Chat::new(SERVICE, ChatKind::Private, "Telegram");
        service.place(ALL, 10, false);
        assert_eq!(label(Quick::Archive, &service, false, ALL, true), None);
        // A group with topics that are all read cannot be marked.
        let mut forum = Chat::new(-7, ChatKind::Group, "Форум");
        forum.forum = true;
        assert_eq!(label(Quick::Read, &forum, false, ALL, true), None);
        assert_eq!(label(Quick::Delete, &forum, false, ALL, false), None);
    }

    #[test]
    fn a_drawing_is_cut_by_its_circle() {
        assert!(bands(0., (80., 62.)).is_empty());
        let strips = bands(20., (80., 62.));
        assert!(strips.len() >= 8);
        for (left, top, wide, high) in strips {
            for (x, y) in [(left, top), (left + wide, top + high)] {
                assert!((x - 40.).hypot(y - 31.) <= 20.01);
            }
        }
        assert_eq!(bands(60., (80., 62.)), [(0., 0., 80., 62.)]);
    }

    #[test]
    fn long_words_are_written_smaller() {
        assert_eq!((fit(50., 60.), fit(65., 60.), fit(900., 60.)), (13., 12., 5.));
    }
}
