//! The page «Keyboard shortcuts»: every command with its key combinations. A
//! click on a row waits for new keys, the right button offers one more
//! combination or the usual one, and one row brings all usual keys back:
//! settings/sections/settings_shortcuts.cpp.
//! ponytail: no field that searches the commands, and keys that another
//! command has lost are not shown crossed out until the page is left.

use super::*;
use crate::{
    app::keys::{Command, Keys, Shortcuts, groups, place, show},
    kit::boxes::Dialog,
    kit::lang::t,
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, Context, Keystroke, MouseButton, MouseDownEvent, Pixels, Point, Window, div};

/// What a key means to a row that waits for its keys: the event filter of
/// SetupShortcutsContent.
#[derive(Debug, PartialEq)]
enum Pressed {
    /// Ctrl, Shift or Alt alone: the key itself is yet to come.
    Waiting,
    /// Esc, or a key that does nothing without a modifier
    Cancelled,
    /// Backspace or Delete: the row loses its keys.
    Cleared,
    Keys,
}

/// AllowWithoutModifiers: only the keys that write nothing and move nothing
/// may be a combination on their own. `strong` is Ctrl or Alt. Telegram
/// Desktop takes Shift for a modifier like them; here a key with Shift alone
/// is taken only if it may stand alone as well, or a capital letter could
/// become a combination and be lost to every text field.
fn pressed(key: &str, strong: bool, shift: bool, is_modifier: bool) -> Pressed {
    let function = key.len() > 1 && key.starts_with('f') && key[1..].bytes().all(|b| b.is_ascii_digit());
    let alone = function || matches!(key, "back" | "forward" | "menu");
    match key {
        _ if is_modifier => Pressed::Waiting,
        "backspace" | "delete" if !strong && !shift => Pressed::Cleared,
        _ if strong || alone => Pressed::Keys,
        _ => Pressed::Cancelled,
    }
}

impl Rustgram {
    /// A key while a row waits for its keys. Nothing else may see it.
    pub fn shortcut_key(&mut self, keystroke: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((command, at)) = cx.global::<Keys>().recording else { return false };
        // The page is gone, or a box lies over it.
        let page = self.settings.as_ref().map(|settings| settings.page());
        if page != Some(Page::Shortcuts) || self.dialog.is_some() {
            cx.global_mut::<Keys>().recording = None;
            return false;
        }
        let held = keystroke.modifiers;
        let strong = held.control || held.alt;
        let now = match pressed(&keystroke.key, strong, held.shift, keystroke.is_modifier_key()) {
            Pressed::Waiting => return true,
            Pressed::Cancelled => return self.record_shortcut(command, at, None, false, cx),
            Pressed::Cleared => None,
            // A key that the table cannot write down changes nothing, and
            // neither does one that a text field needs for itself.
            Pressed::Keys => match place(keystroke, cx).filter(|keys| !crate::app::keys::is_field_key(keys)) {
                Some(keys) => Some(keys),
                None => return self.record_shortcut(command, at, None, false, cx),
            },
        };
        self.record_shortcut(command, at, now, true, cx)
    }

    /// The row stops waiting, with new keys or with none: stopRecording.
    fn record_shortcut(
        &mut self,
        command: Command,
        at: usize,
        now: Option<String>,
        changed: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys = cx.global_mut::<Keys>();
        keys.recording = None;
        let was = keys.shortcuts.keys(command).get(at).cloned();
        if changed && was != now {
            keys.shortcuts.change(was.as_deref(), now.as_deref(), command);
            Keys::save(cx);
        }
        cx.notify();
        true
    }

    /// All keys are the usual ones again: ResetToDefaults.
    pub fn reset_shortcuts(&mut self, cx: &mut Context<Self>) {
        let keys = cx.global_mut::<Keys>();
        (keys.shortcuts, keys.recording, keys.shortcut_menu) = (Shortcuts::default(), None, None);
        Keys::save(cx);
        cx.notify();
    }

    /// deleteBinding
    fn delete_shortcut(&mut self, command: Command, at: usize, cx: &mut Context<Self>) {
        let keys = cx.global_mut::<Keys>();
        keys.shortcut_menu = None;
        let Some(was) = keys.shortcuts.keys(command).get(at).cloned() else { return };
        keys.shortcuts.change(Some(was.as_str()), None, command);
        Keys::save(cx);
        cx.notify();
    }

    /// restoreRowDefault: the row gets a usual combination of its command
    /// back, and whoever had taken it loses it.
    fn restore_shortcut(&mut self, command: Command, at: usize, cx: &mut Context<Self>) {
        let keys = cx.global_mut::<Keys>();
        keys.shortcut_menu = None;
        let (usual, now) = (Shortcuts::default(), keys.shortcuts.keys(command));
        let Some(back) = usual.keys(command).into_iter().find(|keys| !now.contains(keys)) else { return };
        for other in keys.shortcuts.commands(&back).to_vec() {
            if other != command && !usual.commands(&back).contains(&other) {
                keys.shortcuts.change(Some(back.as_str()), None, other);
            }
        }
        keys.shortcuts.restore(now.get(at).map(String::as_str), &back, command);
        Keys::save(cx);
        cx.notify();
    }

    /// Esc closes the menu of a row.
    pub fn close_shortcut_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = cx.global::<Keys>().shortcut_menu.is_some();
        if open {
            cx.global_mut::<Keys>().shortcut_menu = None;
        }
        open
    }

    /// showMenuFor: one more combination, and the way back for a row that is
    /// not as usual.
    fn shortcut_menu(
        &self,
        menu: Option<(Command, usize, Point<Pixels>)>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (command, at, place) = menu?;
        let now = cx.global::<Keys>().shortcuts.keys(command);
        let usual = Shortcuts::default().keys(command);
        let own = now.get(at).is_some_and(|keys| !usual.contains(keys));
        let kept = usual.iter().all(|keys| now.contains(keys));
        // The words stand apart from the calls: a test takes every name in
        // such a call for the name of an icon.
        let (add, delete, restore) =
            (t("lng_shortcuts_add_another"), t("lng_box_delete"), t("lng_shortcuts_reset"));
        let mut items = vec![
            menu_item("shortcut-add", "menu_topics", add, scale).on_click(
                cx.listener(move |_, _, _, cx| {
                    let keys = cx.global_mut::<Keys>();
                    // A command without keys has an empty row for them already.
                    let count = keys.shortcuts.keys(command).len();
                    (keys.recording, keys.shortcut_menu) = (Some((command, count)), None);
                    cx.notify();
                }),
            ),
        ];
        if kept && own {
            items.push(menu_item("shortcut-delete", "menu_delete", delete, scale).on_click(
                cx.listener(move |this, _, _, cx| this.delete_shortcut(command, at, cx)),
            ));
        } else if !kept && (own || now.get(at).is_none()) {
            items.push(menu_item("shortcut-restore", "menu_restore", restore, scale).on_click(
                cx.listener(move |this, _, _, cx| this.restore_shortcut(command, at, cx)),
            ));
        }
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.close_shortcut_menu(cx);
            cx.notify();
        });
        Some(popup(place, items, close))
    }

    pub fn shortcuts_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let keys = cx.global::<Keys>();
        let (shortcuts, recording, menu) = (keys.shortcuts.clone(), keys.recording, keys.shortcut_menu);
        // The window with all the keys is told of here: Telegram Desktop has
        // its button in the row of the questions and answers.
        let mut body = vec![
            row("keys-legend", t("lng_keys_legend_title"), String::new())
                .on_click(cx.listener(|this, _, _, cx| this.toggle_legend(cx)))
                .into_any_element(),
        ];
        if !shortcuts.is_usual() {
            body.push(gap().into_any_element());
            body.push(
                plain_row("shortcuts-reset")
                    .child(t("lng_shortcuts_reset"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.global_mut::<Keys>().recording = None;
                        this.ask(Dialog::ResetKeys, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        for group in groups() {
            body.push(gap().into_any_element());
            for command in group {
                let now = shortcuts.keys(command);
                // A row for every combination, an empty one for a command
                // without keys, and one more for a combination that is added.
                let adding = !now.is_empty() && recording == Some((command, now.len()));
                for at in 0..now.len().max(1) + usize::from(adding) {
                    let id = format!("shortcut-{}-{at}", command.name().unwrap_or_default());
                    let line = match recording == Some((command, at)) {
                        true => plain_row(id).child(div().min_w_0().truncate().child(command.label())).child(
                            div().flex_none().italic().text_color(c("boxTextFgGood")).child(t("lng_shortcuts_recording")),
                        ),
                        false => row(id, command.label(), now.get(at).map(|keys| show(keys)).unwrap_or_default()),
                    };
                    let line = line
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let keys = cx.global_mut::<Keys>();
                            (keys.recording, keys.shortcut_menu) = (Some((command, at)), None);
                            cx.notify();
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                                let keys = cx.global_mut::<Keys>();
                                (keys.recording, keys.shortcut_menu) = (None, Some((command, at, event.position)));
                                cx.notify();
                            }),
                        );
                    body.push(line.into_any_element());
                }
            }
        }
        body.extend(self.shortcut_menu(menu, scale, cx));
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_takes_only_keys_that_may_be_a_combination() {
        assert_eq!(pressed("control", true, false, true), Pressed::Waiting);
        assert_eq!(pressed("l", true, false, false), Pressed::Keys);
        assert_eq!(pressed("l", true, true, false), Pressed::Keys);
        assert_eq!(pressed("backspace", true, false, false), Pressed::Keys);
        assert_eq!(pressed("f5", false, false, false), Pressed::Keys);
        assert_eq!(pressed("f12", false, true, false), Pressed::Keys);
        assert_eq!(pressed("back", false, false, false), Pressed::Keys);
        assert_eq!(pressed("backspace", false, false, false), Pressed::Cleared);
        assert_eq!(pressed("delete", false, false, false), Pressed::Cleared);
        // A letter would be lost to every text field, and so would an arrow,
        // with Shift as without it.
        for key in ["escape", "f", "a", "1", "space", "enter", "up", "forwards", "home", "tab"] {
            assert_eq!(pressed(key, false, false, false), Pressed::Cancelled, "{key}");
            assert_eq!(pressed(key, false, true, false), Pressed::Cancelled, "{key}");
        }
        assert_eq!(pressed("backspace", false, true, false), Pressed::Cancelled);
    }
}
