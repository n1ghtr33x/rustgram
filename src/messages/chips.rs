//! Those who are chosen in a box with a list of chats, as the field above it
//! shows them. ui/widgets/multi_select.cpp

use crate::{
    app::keys::{Keys, typing},
    calls::link_call::Step,
    kit::{boxes::Dialog, emoji, icons::icon, input::TextInput, theme::c},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, Focusable, Window, div, prelude::*, px};

/// What a key does while the field is empty: at which of `count` chips the
/// keys are then, none for the field, and which of them goes. Nothing for a
/// key that is not theirs: MultiSelect::Inner::keyPressEvent.
fn stepped(key: &str, at: Option<usize>, count: usize) -> Option<(Option<usize>, Option<usize>)> {
    let next = |at: usize| Some(at + 1).filter(|next| *next < count);
    match (key, at.filter(|at| *at < count)) {
        ("left" | "backspace", None) => Some((Some(count.checked_sub(1)?), None)),
        ("left", Some(at)) => Some((Some(at.saturating_sub(1)), None)),
        ("right", Some(at)) => Some((next(at), None)),
        // The next one comes into its place.
        ("backspace" | "delete", Some(at)) => Some((next(at).map(|_| at), Some(at))),
        ("escape", Some(_)) => Some((None, None)),
        _ => None,
    }
}

impl Rustgram {
    /// Whom the open box has as chosen, and the field that looks for more
    fn chips_of(&mut self) -> Option<(&mut Vec<i64>, &Entity<TextInput>)> {
        match self.dialog.as_mut()? {
            Dialog::Forward { to, find, .. } | Dialog::LinkCall(Step::Invite { to, find, .. }) => Some((to, find)),
            Dialog::Hand(hand) => Some((&mut hand.to, &hand.find)),
            _ => None,
        }
    }

    pub fn chips_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = cx.global::<Keys>().picker.chip;
        let Some((chosen, find)) = self.chips_of() else { return false };
        if !typing(window) || !find.focus_handle(cx).is_focused(window) || !find.read(cx).text().is_empty() {
            return false;
        }
        let Some((at, gone)) = stepped(key, at, chosen.len()) else { return false };
        if let Some(gone) = gone {
            chosen.remove(gone);
        }
        cx.global_mut::<Keys>().picker.chip = at;
        cx.notify();
        true
    }

    /// The strip with them right below the field, once there are any
    pub fn chips(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chosen = match self.dialog.as_ref()? {
            Dialog::Forward { to, .. } | Dialog::LinkCall(Step::Invite { to, .. }) => to,
            Dialog::Hand(hand) => &hand.to,
            _ => return None,
        };
        if chosen.is_empty() {
            return None;
        }
        let at = cx.global::<Keys>().picker.chip;
        let chips = chosen.iter().enumerate().map(|(place, id)| {
            let (id, active) = (*id, at == Some(place));
            let name = self.chat_name(id);
            let photo = self.chat(id).and_then(|chat| chat.photo.as_ref());
            let photo = photo.or_else(|| self.files.get(&self.people.get(&id)?.photo));
            let (bg, fg) = if active { ("activeButtonBg", "activeButtonFg") } else { ("contactsBgOver", "windowFg") };
            // defaultMultiSelectItem: the cross comes over the photo.
            let group = gpui::SharedString::from(format!("chip-{id}"));
            let cross = div()
                .id(("chip-cross", id as u64))
                .absolute()
                .size(px(32.))
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .bg(c("activeButtonBg"))
                .opacity(if active { 1. } else { 0. })
                .group_hover(group.clone(), |s| s.opacity(1.))
                .child(icon("box_button_close", c("activeButtonFg"), 2.).size(px(20.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((chosen, _)) = this.chips_of() {
                        chosen.retain(|other| *other != id);
                    }
                    cx.global_mut::<Keys>().picker.chip = None;
                    cx.notify();
                }));
            div()
                .id(("chip", id as u64))
                .group(group)
                .relative()
                .h(px(32.))
                .max_w(px(128.))
                .rounded(px(16.))
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(c(bg))
                .text_color(c(fg))
                .child(avatar(id, &name, photo, 32.))
                .child(cross)
                .child(div().min_w_0().pl(px(6.)).pr(px(12.)).truncate().child(emoji::text(&name)))
                // The keys stay with the field, which has the chips.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.global_mut::<Keys>().picker.chip = Some(place);
                    cx.notify();
                }))
        });
        let chips: Vec<_> = chips.collect();
        let strip = div()
            .id("chips")
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .px(px(8.))
            .pb(px(6.))
            .max_h(px(104.))
            .overflow_y_scroll()
            .children(chips);
        // It is a part of the field, which stands 8 above the list.
        let place = div().mx(px(-24.)).mt(px(-8.)).mb(px(8.)).bg(c("boxSearchBg"));
        Some(place.child(crate::kit::scroll::scrolled("chips-scroll", strip, |bar| bar.solid())))
    }
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn the_keys_go_through_the_chips_and_back_to_the_field() {
        assert_eq!(stepped("backspace", None, 0), None);
        assert_eq!(stepped("delete", None, 3), None);
        assert_eq!(stepped("right", None, 3), None);
        // The first press only comes to the last one, the second removes it.
        assert_eq!(stepped("backspace", None, 3), Some((Some(2), None)));
        assert_eq!(stepped("backspace", Some(2), 3), Some((None, Some(2))));
        assert_eq!(stepped("delete", Some(0), 3), Some((Some(0), Some(0))));
        assert_eq!(stepped("left", Some(0), 3), Some((Some(0), None)));
        assert_eq!(stepped("right", Some(2), 3), Some((None, None)));
        // One that is not there any more
        assert_eq!(stepped("left", Some(7), 3), Some((Some(2), None)));
    }
}
