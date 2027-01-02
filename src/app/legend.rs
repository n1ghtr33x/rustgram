//! The window with all the keys, which the sign «?» shows and hides:
//! boxes/keys_legend.cpp, with the sizes of keys_legend.style. It lists the
//! keys that work here, with the combinations that the user has given them.

use crate::{
    app::keys::{Command, Keys, Shortcuts, caps},
    kit::anim,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    ui::{LINE, Rustgram, title_height, measure},
};
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Window, div, prelude::*, px};

/// keysLegendPanelPadding, keysLegendColumnGap, keysLegendColumnMin and Max
const PADDING: f32 = 24.;
const GAP: f32 = 32.;
const COLUMN: (f32, f32) = (320., 440.);
/// keysLegendHeaderHeight
const HEADER: f32 = 56.;
/// keysLegendCapHeight, CapMinWidth, CapMaxWidth, CapPadding and CapSkip
const CAP: f32 = 20.;
const CAP_WIDTH: (f32, f32) = (22., 120.);
const CAP_PADDING: f32 = 6.;
const CAP_SKIP: f32 = 4.;
/// keysLegendTextSkip, keysLegendTextMinWidth and TextWidth
const TEXT_SKIP: f32 = 12.;
const TEXT_WIDTH: (f32, f32) = (100., 360.);
/// keysLegendTitleSkip, keysLegendRowSkip and keysLegendSectionSkip
const TITLE_SKIP: f32 = 6.;
const ROW_SKIP: f32 = 6.;
const SECTION_SKIP: f32 = 18.;
/// The height of a line of 12px, as the titles and the keys are written
const SMALL: f32 = 16.;

/// Keys and what they do
struct Row {
    keys: Vec<String>,
    text: &'static str,
}

struct Section {
    title: &'static str,
    rows: Vec<Row>,
    /// It stands below the section before it, whatever the columns are.
    stick: bool,
}

/// The keys of several commands in one row: what they share, and then their
/// own keys, with a run of digits written as `1…8`. GroupCaps.
fn group_caps(shortcuts: &Shortcuts, commands: impl IntoIterator<Item = Command>) -> Vec<String> {
    let first_keys = |command| Some(caps(shortcuts.keys(command).first()?));
    let parts: Vec<Vec<String>> = commands.into_iter().filter_map(first_keys).collect();
    let Some(first) = parts.first() else { return Vec::new() };
    // What all of them begin with; the last key is always their own.
    let mut shared = 0;
    while parts.iter().all(|part| shared + 1 < part.len() && part[shared] == first[shared]) {
        shared += 1;
    }
    let mut tails: Vec<String> = Vec::new();
    for part in &parts {
        let tail = part[shared..].join("+");
        if !tails.contains(&tail) {
            tails.push(tail);
        }
    }
    let digit = |tail: &String| tail.bytes().next().filter(|byte| tail.len() == 1 && byte.is_ascii_digit());
    let mut result = first[..shared].to_vec();
    let mut from = 0;
    while from < tails.len() {
        let mut to = from + 1;
        while to < tails.len() && digit(&tails[to - 1]).is_some_and(|before| digit(&tails[to]) == Some(before + 1)) {
            to += 1;
        }
        match to - from {
            3.. => result.push(format!("{}…{}", tails[from], tails[to - 1])),
            _ => result.extend(tails[from..to].iter().cloned()),
        }
        from = to;
    }
    result
}

/// What the window tells. A command without keys has no row.
/// ponytail: only what works here is listed. Telegram Desktop also tells of
/// more keys of the list of chats, of the messages and of the page of an
/// article; their rows belong here once those keys are there.
fn sections(shortcuts: &Shortcuts) -> Vec<Section> {
    use Command::*;
    let keys = |keys: &[&str]| keys.iter().map(|key| key.to_string()).collect::<Vec<_>>();
    let of = |command| shortcuts.keys(command).first().map(|keys| caps(keys)).unwrap_or_default();
    let row = |keys: Vec<String>, text| Row { keys, text };
    let space = t("lng_keys_legend_space");
    let folders = [ShowAllChats, ShowFolder(1), ShowFolder(2), ShowFolder(3), ShowFolder(4)];
    let folders = folders.into_iter().chain([ShowFolder(5), ShowFolder(6), ShowFolderLast]);
    let mut sections = vec![
        Section {
            title: "",
            rows: vec![row(keys(&["Shift", "?"]), t("lng_keys_legend_open"))],
            stick: true,
        },
        Section {
            title: t("lng_keys_legend_section_general"),
            rows: vec![
                row(of(Close), t("lng_shortcuts_close")),
                row(of(Lock), t("lng_shortcuts_lock")),
                row(of(Minimize), t("lng_shortcuts_minimize")),
                row(of(Quit), t("lng_shortcuts_quit")),
                row(of(Search), t("lng_shortcuts_search")),
                row(of(ShowContacts), t("lng_shortcuts_contacts")),
            ],
            stick: false,
        },
        Section {
            title: t("lng_keys_legend_section_chats"),
            rows: vec![
                row(of(ChatPrevious), t("lng_shortcuts_chat_previous")),
                row(of(ChatNext), t("lng_shortcuts_chat_next")),
                row(group_caps(shortcuts, (1..=8).map(ChatPinned)), t("lng_keys_legend_pinned_chats")),
                row(of(FolderPrevious), t("lng_shortcuts_folder_previous")),
                row(of(FolderNext), t("lng_shortcuts_folder_next")),
                row(group_caps(shortcuts, folders), t("lng_keys_legend_folder_numbers")),
                row(of(ShowArchive), t("lng_shortcuts_archive")),
                row(of(ChatSelf), t("lng_shortcuts_chat_self")),
                row(keys(&["Shift", space]), t("lng_dialogs_select")),
                row(of(ShowChatMenu), t("lng_shortcuts_show_chat_menu")),
                row(of(ReadChat), t("lng_shortcuts_read_chat")),
                row(keys(&["Ctrl", "Tab"]), t("lng_keys_legend_chat_switcher")),
                row(keys(&["Ctrl", t("lng_keys_legend_click")]), t("lng_keys_legend_new_window")),
                row(keys(&["Alt", t("lng_keys_legend_click")]), t("lng_keys_legend_quick_preview")),
            ],
            stick: false,
        },
        Section {
            title: t("lng_keys_legend_section_media"),
            rows: vec![
                row(keys(&[space]), t("lng_keys_legend_media_play")),
                row(keys(&[space]), t("lng_keys_legend_media_2x_hold")),
                row(keys(&["←", "→"]), t("lng_keys_legend_media_nav")),
                row(keys(&["Esc"]), t("lng_keys_legend_media_escape")),
                row(keys(&["Ctrl", "F"]), t("lng_keys_legend_media_fullscreen")),
                row(keys(&["J", "L"]), t("lng_keys_legend_media_seek")),
                row(keys(&["K"]), t("lng_keys_legend_media_pause")),
                row(keys(&[",", "."]), t("lng_keys_legend_media_frame")),
                row(keys(&["H", "V"]), t("lng_keys_legend_media_flip")),
                row(keys(&["Ctrl", t("lng_keys_legend_wheel")]), t("lng_keys_legend_media_zoom")),
                row(keys(&["Ctrl", "0"]), t("lng_keys_legend_media_zoom_reset")),
                row(keys(&["Ctrl", "S"]), t("lng_keys_legend_media_save")),
                row(keys(&[t("lng_photo_editor_keys_middle_click")]), t("lng_keys_legend_media_fit")),
                row(keys(&[t("lng_photo_editor_keys_double_click")]), t("lng_keys_legend_media_double")),
                row(keys(&[t("lng_keys_legend_click")]), t("lng_keys_legend_media_speed_scrub")),
                row(keys(&["Alt", "←"]), t("lng_keys_legend_media_chapter_prev")),
                row(keys(&["Alt", "→"]), t("lng_keys_legend_media_chapter_next")),
            ],
            stick: false,
        },
        Section {
            title: t("lng_keys_legend_section_fullscreen"),
            rows: vec![
                row(keys(&["←", "→"]), t("lng_keys_legend_media_seek")),
                row(keys(&["0…9"]), t("lng_keys_legend_media_percent")),
                row(keys(&["Esc"]), t("lng_keys_legend_media_fullscreen_escape")),
            ],
            stick: true,
        },
        Section {
            title: t("lng_keys_legend_section_compose"),
            rows: vec![
                row(keys(&["↑"]), t("lng_keys_legend_edit_last")),
                row(keys(&["Ctrl", "↑"]), t("lng_keys_legend_reply_prev")),
                row(keys(&["Ctrl", "↓"]), t("lng_keys_legend_reply_next")),
                row(keys(&["Ctrl", "O"]), t("lng_keys_legend_attach")),
                row(keys(&["Ctrl", "Shift", "V"]), t("lng_keys_legend_paste_plain")),
                row(of(StashMessage), t("lng_shortcuts_stash_message")),
                row(of(RecordVoice), t("lng_shortcuts_record_voice_message")),
            ],
            stick: false,
        },
        Section {
            title: t("lng_keys_legend_section_iv"),
            rows: vec![
                row(keys(&["Ctrl", "+/\u{2212}"]), t("lng_keys_legend_iv_zoom")),
                row(keys(&["Ctrl", "0"]), t("lng_keys_legend_iv_zoom_reset")),
                row(keys(&["Ctrl", "F"]), t("lng_keys_legend_iv_search")),
                row(keys(&["Esc"]), t("lng_keys_legend_iv_close")),
            ],
            stick: false,
        },
    ];
    for section in &mut sections {
        section.rows.retain(|row| !row.keys.is_empty());
    }
    sections
}

/// MakeCap: how wide a key is drawn.
fn cap_width(key: &str, window: &Window) -> f32 {
    // `measure` writes with 13px, the keys with 12.
    let text = (measure(key, 1000., FontWeight::SEMIBOLD, window).0 * 12. / 13.).ceil();
    (text + 2. * CAP_PADDING).clamp(CAP_WIDTH.0, CAP_WIDTH.1)
}

fn caps_width(keys: &[String], window: &Window) -> f32 {
    let caps: f32 = keys.iter().map(|key| cap_width(key, window) + CAP_SKIP).sum();
    caps - CAP_SKIP
}

/// PaintCap
fn cap(key: &str, window: &Window) -> Div {
    div()
        .flex_none()
        .w(px(cap_width(key, window)))
        .h(px(CAP))
        .rounded(px(4.)) // keysLegendCapRadius
        .border_1()
        .border_color(c("windowSubTextFg"))
        .bg(c("windowBgOver"))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(12.))
        .line_height(px(SMALL))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("windowFg"))
        .child(key.to_string())
}

impl Rustgram {
    /// The sign «?» shows the keys, or hides them again: ShowKeysLegend.
    pub fn toggle_legend(&mut self, cx: &mut Context<Self>) {
        let keys = cx.global_mut::<Keys>();
        keys.legend = !keys.legend;
        cx.notify();
    }

    /// Whether the window with the keys was open.
    pub fn close_legend(&mut self, cx: &mut Context<Self>) -> bool {
        let open = cx.global::<Keys>().legend;
        if open {
            cx.global_mut::<Keys>().legend = false;
            cx.notify();
        }
        open
    }

    /// KeysLegendLayer: a plate in the middle of the window with the sections
    /// in up to three columns, under a header with the cross.
    pub fn render_legend(&self, window: &Window, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cx.global::<Keys>().legend {
            return None;
        }
        let sections = sections(&cx.global::<Keys>().shortcuts);
        let view = window.viewport_size();
        let (wide, high) = (view.width.as_f32(), view.height.as_f32() - title_height());
        // parentResized: a narrow window is filled whole.
        let margin = if wide < 520. { 0. } else { 32. }; // keysLegendCompactWidth, keysLegendOuterMargin
        let most = |columns: f32| 2. * PADDING + columns * COLUMN.1 + (columns - 1.) * GAP;
        let width = (wide - 2. * margin).min(most(3.));
        let count = (((width - 2. * PADDING + GAP) / (COLUMN.0 + GAP)) as usize).clamp(1, 3);
        let width = width.min(most(count as f32));
        // Columns::resizeGetHeight: the texts begin after the widest keys.
        let column = (width - 2. * PADDING - (count - 1) as f32 * GAP) / count as f32;
        let rows = || sections.iter().flat_map(|section| &section.rows);
        let keys_width = rows().map(|row| caps_width(&row.keys, window)).fold(0., f32::max);
        let text_width = (column - keys_width - TEXT_SKIP).clamp(TEXT_WIDTH.0, TEXT_WIDTH.1);
        let row_height = |row: &Row| {
            let lines = measure(row.text, text_width, FontWeight::NORMAL, window).2.max(1);
            (lines as f32 * LINE).max(CAP)
        };
        // A section goes to the column that is the shortest so far.
        let mut columns: Vec<(f32, Vec<Div>)> = (0..count).map(|_| (0., Vec::new())).collect();
        let mut last = 0;
        for section in &sections {
            let shortest = (0..count).min_by(|a, b| columns[*a].0.total_cmp(&columns[*b].0)).unwrap_or(0);
            let at = if section.stick { last } else { shortest };
            last = at;
            let titled = !section.title.is_empty();
            let rows_height: f32 = section.rows.iter().map(|row| row_height(row) + ROW_SKIP).sum();
            let height = if titled { SMALL + TITLE_SKIP } else { 0. } + rows_height - ROW_SKIP;
            let drawn = div()
                .flex()
                .flex_col()
                .gap(px(ROW_SKIP))
                .when(titled, |el| {
                    el.child(
                        div()
                            .h(px(SMALL + TITLE_SKIP - ROW_SKIP))
                            .text_size(px(12.))
                            .line_height(px(SMALL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowActiveTextFg")) // keysLegendTitleFg
                            .child(section.title),
                    )
                })
                .children(section.rows.iter().map(|row| {
                    let caps = div().flex_none().w(px(keys_width)).flex().gap(px(CAP_SKIP));
                    div()
                        .flex()
                        .items_center()
                        .gap(px(TEXT_SKIP))
                        .child(caps.children(row.keys.iter().map(|key| cap(key, window))))
                        .child(div().w(px(text_width)).text_color(c("boxTextFg")).child(row.text))
                }));
            let (filled, drawn_before) = &mut columns[at];
            *filled += if *filled > 0. { SECTION_SKIP } else { 0. } + height;
            drawn_before.push(drawn);
        }
        let tallest = columns.iter().map(|(height, _)| *height).fold(0., f32::max);
        let height = (high - 2. * margin).min(HEADER + tallest + PADDING);
        let columns = columns.into_iter().map(|(_, sections)| {
            div().flex_none().w(px(column)).flex().flex_col().gap(px(SECTION_SKIP)).children(sections)
        });
        let close = div()
            .id("legend-close")
            .flex_none()
            .size(px(48.)) // boxTitleClose
            .mr(px(12.)) // keysLegendCloseSkip
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(icon("box_button_close", c("boxTitleCloseFg"), scale))
            .on_click(cx.listener(|this, _, _, cx| _ = this.close_legend(cx)));
        let plate = div()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(8.)) // boxRadius
            .bg(c("windowBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .h(px(HEADER))
                    .pl(px(PADDING))
                    .flex()
                    .items_center()
                    .child(
                        // keysLegendHeaderStyle
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowFg"))
                            .child(t("lng_keys_legend_title")),
                    )
                    .child(close),
            )
            .child(crate::kit::scroll::scrolled(
                "legend-scroll",
                div()
                    .id("legend")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().px(px(PADDING)).pb(px(PADDING)).flex().gap(px(GAP)).children(columns)),
                |bar| bar.solid().edges(),
            ));
        let whole = div()
            .absolute()
            .inset_0()
            .occlude()
            .pt(px(title_height()))
            .flex()
            .items_center()
            .justify_center()
            .bg(c("layerBg"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| _ = this.close_legend(cx)))
            .child(plate);
        Some(anim::show("legend-in", anim::QUICK, whole, |el, t| el.opacity(t)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_a_group_stand_in_one_row() {
        let usual = Shortcuts::default();
        assert_eq!(group_caps(&usual, (1..=8).map(Command::ChatPinned)), ["Ctrl", "1…8"]);
        assert_eq!(group_caps(&usual, [Command::ChatPinned(1), Command::ChatPinned(2)]), ["Ctrl", "1", "2"]);
        assert_eq!(group_caps(&usual, [Command::Close, Command::Quit]), ["Ctrl", "W", "Q"]);
        assert_eq!(group_caps(&usual, [Command::ChatNext, Command::ChatFirst]), ["Ctrl", "PgDown", "Alt+Home"]);
        // A command without keys has no part in it.
        assert_eq!(group_caps(&usual, [Command::ArchiveChat, Command::Lock]), ["Ctrl", "L"]);
        assert!(group_caps(&usual, [Command::ArchiveChat]).is_empty());
        let mut own = usual.clone();
        own.change(Some("ctrl-4"), Some("alt-4"), Command::ChatPinned(4));
        let pinned = group_caps(&own, (1..=8).map(Command::ChatPinned));
        assert_eq!(pinned, ["Ctrl+1", "Ctrl+2", "Ctrl+3", "Alt+4", "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8"]);
    }

    #[test]
    fn every_section_has_rows() {
        let usual = Shortcuts::default();
        let sections = sections(&usual);
        assert!(sections.iter().all(|section| !section.rows.is_empty()));
        assert_eq!(sections[0].rows[0].keys, ["Shift", "?"]);
        // The command has two combinations, and the first one is told.
        assert_eq!(sections[1].rows[0].keys, ["Ctrl", "W"]);
    }
}
