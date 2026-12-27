//! The font of the interface: the family that the user has chosen in place of
//! Open Sans, and the box where it is chosen, which is ChooseFontBox of
//! Telegram Desktop (ui/boxes/choose_font_box.cpp).

use crate::{
    kit::backdrop::{self, Lines},
    kit::boxes::Dialog,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::t,
    kit::theme::c,
    kit::toggles::radio,
    ui::Rustgram,
};
use gpui::{
    Context, Div, Entity, FontWeight, ScrollStrategy, SharedString, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};
use std::{rc::Rc, sync::RwLock};

/// The family that everything is written in while nothing else is chosen
const USUAL: &str = "Open Sans";
/// style::SystemFontTag: the font of Windows itself, by the name that GPUI has for it
pub const SYSTEM: &str = ".SystemUIFont";
/// boxWidth, half of it for the sample, the search of defaultMultiSelect,
/// and what boxMaxListHeight leaves for the rows of settingsButton
const WIDTH: f32 = 320.;
const SAMPLE: f32 = WIDTH / 2.;
const SEARCH: f32 = 44.;
const LIST: f32 = 492. - SAMPLE - SEARCH;
const ROW: f32 = 40.;

static CHOSEN: RwLock<Option<SharedString>> = RwLock::new(None);
/// The families that Windows has: `main` tells them before the settings are
/// read, and the box tells them again when it opens.
static FAMILIES: RwLock<Vec<String>> = RwLock::new(Vec::new());

pub fn learn(families: Vec<String>) {
    *FAMILIES.write().unwrap() = families;
}

/// The family that a choice is written in. One that Windows does not have
/// is none: GPUI would write it in a font of its own without a semibold, and
/// Open Sans has one. The choice itself stays as it is.
pub fn real(family: Option<&str>) -> Option<&str> {
    let known = FAMILIES.read().unwrap();
    family.filter(|family| *family == SYSTEM || known.is_empty() || known.iter().any(|name| name.eq_ignore_ascii_case(family)))
}

/// What `ui::FONT` is: the family, looked up whenever something is drawn
#[derive(Clone, Copy)]
pub struct Family;

pub const FONT: Family = Family;

impl From<Family> for SharedString {
    fn from(_: Family) -> Self {
        CHOSEN.read().unwrap().clone().unwrap_or(SharedString::new_static(USUAL))
    }
}

/// Everything that is drawn from now on is written in this family.
pub fn set(family: Option<&str>) {
    *CHOSEN.write().unwrap() = real(family).map(|family| family.to_string().into());
}

/// How a family is called: «Default», «System font», or its name
pub fn label(family: Option<&str>) -> SharedString {
    match family {
        None => t("lng_font_default").into(),
        Some(SYSTEM) => t("lng_font_system").into(),
        Some(family) => family.to_string().into(),
    }
}

/// FullList: the usual font, that of Windows, the one that is on, and then
/// every family by its name
fn full_list(mut families: Vec<String>, now: Option<&str>) -> Vec<Option<String>> {
    let named = now.filter(|now| *now != SYSTEM);
    families.retain(|family| Some(family.as_str()) != named && family != crate::kit::emoji::FAMILY);
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup();
    let first = [None, Some(SYSTEM.to_string())].into_iter().chain(named.map(|now| Some(now.to_string())));
    first.chain(families.into_iter().map(Some)).collect()
}

/// PrepareSearchWords
fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    lower.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
}

/// applyFilter: the rows in which every word of the search begins some word
/// of theirs
fn found(rows: &[Vec<String>], query: &str) -> Vec<usize> {
    let wanted = words(query);
    let has = |words: &Vec<String>| wanted.iter().all(|wanted| words.iter().any(|word| word.starts_with(wanted)));
    (0..rows.len()).filter(|at| has(&rows[*at])).collect()
}

/// selectSkip: where the arrows and the page keys take the row that is
/// marked, among `count` rows of which `page` are seen at a time
fn stepped(at: Option<usize>, key: &str, count: usize, page: usize) -> Option<Option<usize>> {
    let next = at.map_or(0, |at| at + 1);
    Some(match (key, at) {
        ("down", _) if next < count => Some(next),
        ("pagedown", _) if next < count => Some((next + page - 1).min(count - 1)),
        ("up", Some(at)) => at.checked_sub(1),
        ("pageup", Some(0)) => None,
        ("pageup", Some(at)) => Some(at.saturating_sub(page)),
        ("down" | "up" | "pagedown" | "pageup", _) => at,
        _ => return None,
    })
}

#[derive(Clone)]
pub struct Fonts {
    /// The family that is chosen in the box; nothing is the usual one
    family: Option<String>,
    find: Entity<TextInput>,
    rows: Rc<Vec<Option<String>>>,
    /// The words of every row, which the search goes through
    words: Rc<Vec<Vec<String>>>,
    /// The row that the arrows are at, among those that the search leaves
    at: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl Fonts {
    /// The field that has the focus: the box searches as the user types.
    pub fn find(&self) -> &Entity<TextInput> {
        &self.find
    }

    pub fn family(&self) -> Option<String> {
        self.family.clone()
    }
}

impl Rustgram {
    fn font_choice(&mut self) -> Option<&mut Fonts> {
        self.open_box(|dialog| match dialog {
            Dialog::Font(fonts) => Some(fonts),
            _ => None,
        })
    }

    /// The row «Font family» of the settings: the box opens at the family that is on.
    pub fn font_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let families = cx.text_system().all_font_names();
        learn(families.clone());
        let family = real(self.layout.font.as_deref()).map(String::from);
        let rows = Rc::new(full_list(families, family.as_deref()));
        let words = Rc::new(rows.iter().map(|row| words(&label(row.as_deref()))).collect());
        let find = cx.new(|cx| TextInput::new(t("lng_participant_filter"), cx));
        cx.subscribe_in(&find, window, |this, _, event, _, cx| match event {
            // Another search has other rows.
            InputEvent::Changed => {
                if let Some(fonts) = this.font_choice() {
                    fonts.at = None;
                }
                cx.notify();
            }
            InputEvent::Submitted => this.font_enter(cx),
            _ => {}
        })
        .detach();
        let scroll = UniformListScrollHandle::new();
        // initScroll
        let now = rows.iter().position(|row| *row == family).unwrap_or(0);
        scroll.scroll_to_item(now, ScrollStrategy::Center);
        self.ask(Dialog::Font(Fonts { family, find, rows, words, at: None, scroll }), window, cx);
    }

    /// A row of the box: its family is chosen there, the search ends, and the
    /// list comes to that row.
    fn font_pick(&mut self, family: Option<String>, cx: &mut Context<Self>) {
        let Some(fonts) = self.font_choice() else { return };
        let now = fonts.rows.iter().position(|row| *row == family).unwrap_or(0);
        (fonts.family, fonts.at) = (family, None);
        let (find, scroll) = (fonts.find.clone(), fonts.scroll.clone());
        find.update(cx, |find, cx| find.set("", cx));
        scroll.scroll_to_item(now, ScrollStrategy::Center);
        cx.notify();
    }

    /// Enter in the search takes the row that the arrows are at, or the first
    /// one that was found.
    fn font_enter(&mut self, cx: &mut Context<Self>) {
        let Some(fonts) = self.font_choice() else { return };
        let query = fonts.find.read(cx).text().to_string();
        let shown = found(&fonts.words, &query);
        let first = (!words(&query).is_empty()).then_some(0);
        if let Some(row) = fonts.at.or(first).and_then(|at| shown.get(at)) {
            let family = fonts.rows[*row].clone();
            self.font_pick(family, cx);
        }
    }

    /// The arrows and the page keys go through the rows while the search
    /// keeps the focus: Selector::selectSkip.
    pub fn font_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(fonts) = self.font_choice() else { return false };
        let count = found(&fonts.words, fonts.find.read(cx).text()).len();
        let Some(at) = stepped(fonts.at, key, count, (LIST / ROW) as usize) else { return false };
        let Some(fonts) = self.font_choice() else { return false };
        fonts.at = at;
        fonts.scroll.scroll_to_item(at.unwrap_or(0), ScrollStrategy::Top);
        cx.notify();
        true
    }

    /// «Save»: the whole program is written in the family at once. A choice
    /// that Windows has no font for stays until another one is made.
    pub fn font_save(&mut self, family: Option<String>, cx: &mut Context<Self>) {
        if family.as_deref() != real(self.layout.font.as_deref()) {
            self.change_layout(|layout| layout.font = family, cx);
            cx.refresh_windows();
        }
    }

    /// The row of the settings that opens the box
    pub fn font_row(&self, scale: f32, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let (name, now) = (t("lng_settings_font_family"), label(real(self.layout.font.as_deref())).to_string());
        crate::settings::window::page_row("font-family", "menu_fonts", name, now, scale)
            .on_click(cx.listener(|this, _, window, cx| this.font_ask(window, cx)))
    }

    /// PreviewPainter: a received message that answers another one, over what
    /// is behind the chats, written in the family.
    fn font_sample(&self, family: SharedString, scale: f32) -> Div {
        let paper = backdrop::common(&self.layout);
        // historyReplyPadding, and the bar, the filling and the name as the
        // quote of a received message has them here
        let bar = c("windowActiveTextFg");
        let quote = div()
            .relative()
            .ml(px(1.))
            .mt(px(2.))
            .mb(px(2.))
            .h(px(40.))
            .rounded(px(5.))
            .overflow_hidden()
            .bg(bar.opacity(0.12))
            .pl(px(11.))
            .pr(px(6.))
            .py(px(2.))
            .child(div().absolute().left_0().top_0().h_full().w(px(3.)).bg(bar.opacity(0.9)))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(bar)
                    .child(t("lng_settings_chat_message_reply_from")),
            )
            .child(div().truncate().child(t("lng_background_text2")));
        // msgPadding, and no wider than the box leaves beside boxRowPadding
        let bubble = div()
            .relative()
            .min_w(px(120. + 22.))
            .max_w(px(WIDTH - 48.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(16.))
            .rounded_bl(px(0.))
            .bg(c("msgInBg"))
            .text_color(c("historyTextInFg"))
            .font_family(family)
            .text_size(px(13.))
            .line_height(px(18.))
            .child(quote)
            .child(t("lng_background_text1"))
            .child(icon("bubble_tail", c("msgInBg"), scale).absolute().bottom_0().left(px(-6.)));
        div()
            .relative()
            .h(px(SAMPLE))
            .overflow_hidden()
            .child(backdrop::layer("font-sample", 0, paper.as_ref(), 0, false, Lines::Tall(SAMPLE as u32 * 6)))
            .child(div().relative().size_full().pl(px(24.)).flex().items_center().child(bubble))
    }

    /// ChooseFontBox: the sample, the search, and a row with a radio button
    /// for every family, written in that family.
    pub fn font_box(&self, fonts: &Fonts, scale: f32, cx: &mut Context<Self>) -> Div {
        let query = fonts.find.read(cx).text().to_string();
        let shown = Rc::new(found(&fonts.words, &query));
        let chosen = fonts.family.clone();
        let sample: SharedString = chosen.clone().map_or(SharedString::new_static(USUAL), Into::into);
        // defaultMultiSelect: the icon, the field 36 from the left, and a cross while something is typed
        let clear = div()
            .id("font-clear")
            .absolute()
            .right_0()
            .top_0()
            .size(px(SEARCH))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon("box_button_close", c("boxTitleCloseFg"), scale))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(find) = this.font_choice().map(|fonts| fonts.find.clone()) {
                    find.update(cx, |find, cx| find.set("", cx));
                }
            }));
        let search = div()
            .relative()
            .h(px(SEARCH))
            .bg(c("boxSearchBg"))
            .child(icon("box_search", c("menuIconFg"), scale).absolute().left(px(10.)).top(px(9.)))
            .child(div().absolute().left(px(38.)).right(px(40.)).top(px(13.)).child(fonts.find.clone()))
            .when(!query.is_empty(), |el| el.child(clear));
        let (rows, at, view) = (fonts.rows.clone(), fonts.at, cx.weak_entity());
        let seen = shown.clone();
        let list = uniform_list("fonts", shown.len(), move |range, _, _| {
            let row = |place: usize| {
                let family = rows[seen[place]].clone();
                let (name, view) = (label(family.as_deref()), view.clone());
                let written: SharedString = family.clone().map_or(SharedString::new_static(USUAL), Into::into);
                // settingsButton: the radio button at iconLeft, the name after the padding
                div()
                    .id(("font", seen[place]))
                    .relative()
                    .w_full()
                    .h(px(ROW))
                    .pl(px(60.))
                    .pr(px(22.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .when(at == Some(place), |el| el.bg(c("windowBgOver")))
                    .child(crate::kit::anim::ripple("ripple", None))
                    .child(div().absolute().left(px(20.)).top(px(9.)).child(radio(("font-radio", seen[place]), family == chosen)))
                    .child(div().min_w_0().truncate().text_size(px(14.)).line_height(px(20.)).font_family(written).child(name))
                    .on_click(move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| this.font_pick(family.clone(), cx));
                    })
            };
            range.map(row).collect()
        })
        .track_scroll(&fonts.scroll)
        // settingsInfoPhotoSkip above the first row and below the last one
        .py(px(7.))
        .h(px(LIST));
        let none = div()
            .h(px(LIST * 2. / 3.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(c("windowSubTextFg"))
            .child(t("lng_font_not_found"));
        let bar = crate::kit::scroll::bar(&fonts.scroll.0.borrow().base_handle).solid().edges();
        // The box has no room around what it shows.
        div()
            .mx(px(-24.))
            .mb(px(-8.))
            .child(self.font_sample(sample, scale))
            .child(search)
            .child(
                div()
                    .relative()
                    .h(px(LIST))
                    .border_t_1()
                    .border_color(c("shadowFg"))
                    .map(|el| if shown.is_empty() { el.child(none) } else { el.child(list).child(bar) }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_begins_with_what_is_on() {
        let families = || ["Verdana", "arial", "Segoe UI", "Arial", "Rustgram Emoji", "Segoe UI"].map(String::from).to_vec();
        let names = |now: Option<&str>| {
            let list = full_list(families(), now);
            list.into_iter().map(|row| label(row.as_deref()).to_string()).collect::<Vec<_>>()
        };
        let (usual, system) = (t("lng_font_default"), t("lng_font_system"));
        assert_eq!(names(None), [usual, system, "arial", "Arial", "Segoe UI", "Verdana"]);
        assert_eq!(names(Some(SYSTEM)), names(None));
        assert_eq!(names(Some("Segoe UI")), [usual, system, "Segoe UI", "arial", "Arial", "Verdana"]);
        // A family that Windows has no longer stays in the list while it is chosen.
        assert_eq!(names(Some("Gone"))[2], "Gone");
        // Every word of the search begins a word of the name.
        let list = full_list(families(), None);
        let names: Vec<_> = list.iter().map(|row| label(row.as_deref()).to_string()).collect();
        let spelled: Vec<_> = names.iter().map(|name| words(name)).collect();
        let search = |query: &str| found(&spelled, query).into_iter().map(|at| names[at].clone()).collect::<Vec<_>>();
        assert_eq!(search("se u"), ["Segoe UI"]);
        assert_eq!(search("ARI"), ["arial", "Arial"]);
        assert_eq!(search("goe"), [""; 0]);
        assert_eq!(search(" ").len(), list.len());
    }

    #[test]
    fn the_keys_go_through_the_rows() {
        assert_eq!(stepped(None, "down", 5, 3), Some(Some(0)));
        assert_eq!(stepped(Some(4), "down", 5, 3), Some(Some(4)));
        assert_eq!(stepped(Some(0), "up", 5, 3), Some(None));
        assert_eq!(stepped(None, "up", 5, 3), Some(None));
        assert_eq!(stepped(None, "pagedown", 5, 3), Some(Some(2)));
        assert_eq!(stepped(Some(3), "pagedown", 5, 3), Some(Some(4)));
        assert_eq!(stepped(Some(4), "pageup", 5, 3), Some(Some(1)));
        assert_eq!(stepped(Some(0), "pageup", 5, 3), Some(None));
        assert_eq!(stepped(None, "down", 0, 3), Some(None));
        assert_eq!(stepped(Some(1), "enter", 5, 3), None);
    }

    #[test]
    fn the_family_is_looked_up_when_something_is_drawn() {
        // No other test chooses a family or tells those of Windows.
        assert_eq!(SharedString::from(FONT).as_ref(), USUAL);
        set(Some("Segoe UI"));
        assert_eq!(SharedString::from(FONT).as_ref(), "Segoe UI");
        // A family that Windows does not have leaves the usual one, with its semibold.
        learn(vec!["Arial".into(), "Segoe UI".into()]);
        for (family, written) in [("NoSuchFont Qwerty", USUAL), ("segoe ui", "segoe ui"), (SYSTEM, SYSTEM)] {
            set(Some(family));
            assert_eq!(SharedString::from(FONT).as_ref(), written);
        }
        assert_eq!((real(Some("Gone")), real(Some("Arial")), real(None)), (None, Some("Arial"), None));
        learn(Vec::new());
        set(None);
        assert_eq!(SharedString::from(FONT).as_ref(), USUAL);
    }
}
