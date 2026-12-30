//! The panel with emoji and stickers above the composer.

use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::input::TextInput,
    telegram::model::{Media, StickerItem, fit},
    media::motion::Motions,
    stickers::panel_find::{self, GifRow},
    stories::shelf::Thing,
    kit::theme::c,
    ui::{Files, Rustgram},
};
use gpui::{
    Context, Div, Entity, Focusable, FontWeight, ListAlignment, ListOffset, ListState, MouseButton,
    WeakEntity, Window, div, img, list, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

const WIDTH: f32 = 345.; // emojiPanWidth
pub const INNER: f32 = WIDTH - 14. - 11.; // defaultEmojiPan margin and padding
pub const EMOJI_COLUMNS: usize = 8; // desiredSize 37
const STICKER_COLUMNS: usize = 5; // stickerPanWidthMin 64

const CATEGORIES: [(&str, &str); 8] = [
    ("emoji_emoji_recent", "Недавние"),
    ("emoji_emoji_smile", "Эмоции и люди"),
    ("emoji_emoji_nature", "Животные и природа"),
    ("emoji_emoji_food", "Еда и напитки"),
    ("emoji_emoji_activities", "Активность"),
    ("emoji_emoji_travel", "Путешествия и места"),
    ("emoji_emoji_objects", "Предметы"),
    ("emoji_emoji_love", "Символы и флаги"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Emoji,
    Stickers,
    Gifs,
}

pub enum EmojiRow {
    Header(String),
    Cells(Vec<u16>),
}

#[derive(Clone)]
pub enum StickerRow {
    Header(String),
    Cells(Vec<StickerItem>),
}

pub struct Panel {
    pub open: bool,
    /// Whether it stays without the mouse: it was opened with a click
    kept: bool,
    /// Whether the mouse is over the button and over the panel
    over: [bool; 2],
    /// How many times it has left them: only the last one hides the panel
    left: usize,
    pub tab: Tab,
    tabs: anim::Tabs,
    emoji: ListState,
    emoji_rows: Rc<Vec<EmojiRow>>,
    /// Where the recent ones and each category start
    starts: [usize; 8],
    stickers: ListState,
    sticker_rows: Rc<Vec<StickerRow>>,
    /// How many rows at the top are the set of the open group
    group_rows: usize,
    gifs: ListState,
    gif_rows: Rc<Vec<GifRow>>,
    pub find: Entity<TextInput>,
    /// What has been looked for, and the number of that search
    pub query: String,
    pub number: u64,
    pub waiting: bool,
    pub found_stickers: Option<Rc<Vec<StickerRow>>>,
    pub found_gifs: Option<Rc<Vec<GifRow>>>,
}

/// Adds a set to the rows.
pub fn add_rows(rows: &mut Vec<StickerRow>, title: String, stickers: &[StickerItem]) {
    if !stickers.is_empty() {
        rows.push(StickerRow::Header(title));
        rows.extend(stickers.chunks(STICKER_COLUMNS).map(|r| StickerRow::Cells(r.to_vec())));
    }
}

/// Puts a set in the place of the first rows, and returns how many it takes.
pub fn swap_top(rows: &mut Vec<StickerRow>, old: usize, title: &str, set: &[StickerItem]) -> usize {
    let mut new = Vec::new();
    add_rows(&mut new, title.into(), set);
    let count = new.len();
    rows.splice(..old, new);
    count
}

fn header(text: &str) -> Div {
    // header 33, headerLeft 14, headerTop 10
    div()
        .h(px(33.))
        .pl(px(7.))
        .pt(px(10.))
        .truncate()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("emojiPanHeaderFg"))
        .child(emoji::text(text))
}

impl Panel {
    pub fn new(find: Entity<TextInput>) -> Self {
        let state = || ListState::new(0, ListAlignment::Top, px(200.));
        let mut panel = Self {
            open: false,
            kept: false,
            over: [false; 2],
            left: 0,
            tab: Tab::Emoji,
            tabs: anim::Tabs::default(),
            emoji: state(),
            emoji_rows: Rc::default(),
            starts: [0; 8],
            stickers: state(),
            sticker_rows: Rc::default(),
            group_rows: 0,
            gifs: state(),
            gif_rows: Rc::default(),
            find,
            query: String::new(),
            number: 0,
            waiting: false,
            found_stickers: None,
            found_gifs: None,
        };
        panel.show_all_emoji(&[]);
        panel
    }

    pub fn show_all_emoji(&mut self, recent: &[u16]) {
        let (rows, starts) = panel_find::all_emoji(recent, &CATEGORIES);
        self.set_emoji(rows, starts);
    }

    pub fn set_emoji(&mut self, rows: Vec<EmojiRow>, starts: [usize; 8]) {
        self.emoji.reset(rows.len());
        self.emoji_rows = Rc::new(rows);
        self.starts = starts;
    }

    pub fn set_gifs(&mut self, gifs: &[Media]) {
        self.gif_rows = Rc::new(panel_find::gif_rows(gifs));
        self.reset_lists();
    }

    fn shown_stickers(&self) -> &Rc<Vec<StickerRow>> {
        self.found_stickers.as_ref().unwrap_or(&self.sticker_rows)
    }

    fn shown_gifs(&self) -> &Rc<Vec<GifRow>> {
        self.found_gifs.as_ref().unwrap_or(&self.gif_rows)
    }

    /// After other stickers or GIFs are shown
    pub fn reset_lists(&mut self) {
        self.stickers.reset(self.shown_stickers().len());
        self.gifs.reset(self.shown_gifs().len());
    }

    pub fn clear_stickers(&mut self) {
        self.sticker_rows = Rc::default();
        self.group_rows = 0;
        self.reset_lists();
    }

    /// Shows the set of a group above the others, or none.
    pub fn set_group(&mut self, title: &str, stickers: &[StickerItem]) {
        let old = self.group_rows;
        if old == 0 && stickers.is_empty() {
            return;
        }
        self.group_rows = swap_top(Rc::make_mut(&mut self.sticker_rows), old, title, stickers);
        if self.found_stickers.is_none() {
            self.stickers.splice(0..old, self.group_rows);
        }
    }

    /// Adds a set at the end, keeping the scroll position.
    pub fn add_stickers(&mut self, title: String, stickers: &[StickerItem]) {
        let before = self.sticker_rows.len();
        // The old rows are only shared while a frame is being drawn.
        add_rows(Rc::make_mut(&mut self.sticker_rows), title, stickers);
        if self.found_stickers.is_none() {
            self.stickers.splice(before..before, self.sticker_rows.len() - before);
        }
    }
}

fn emoji_row(row: Option<&EmojiRow>, scale: f32, view: &WeakEntity<Rustgram>) -> Div {
    let Some(row) = row else { return div() };
    match row {
        EmojiRow::Header(name) => header(name),
        EmojiRow::Cells(cells) => div().flex().children(cells.iter().map(|&index| {
            let view = view.clone();
            div()
                .id(("emoji", index as u64))
                .w(px(INNER / EMOJI_COLUMNS as f32))
                .h(px(36.)) // desiredSize - verticalSizeSub
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.)) // emojiPanRadius
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(emoji::picture(index, 24., scale))
                .on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.insert_emoji(emoji::symbol(index), window, cx);
                    });
                })
        })),
    }
}

fn sticker_row(
    row: Option<&StickerRow>,
    title: &str,
    files: &Files,
    motions: &Motions,
    scale: f32,
    view: &WeakEntity<Rustgram>,
) -> Div {
    match row {
        None => div(),
        Some(StickerRow::Header(title)) => header(title),
        Some(StickerRow::Cells(cells)) => div().flex().children(cells.iter().map(|item| {
            let side = INNER / STICKER_COLUMNS as f32;
            let (w, h) = fit(item.width, item.height, side - 8., side - 8.);
            let (view, item) = (view.clone(), item.clone());
            let (asked, thing) = (view.clone(), Thing::Sticker(item.clone(), title.to_string()));
            let frame = files
                .get(&item.file)
                .filter(|_| item.animated)
                .and_then(|path| motions.show(item.file, path, (w * scale, h * scale)));
            let picture = match frame {
                Some(frame) => Some(img(frame)),
                None => files.get(&item.thumbnail).map(|path| img(path.clone())),
            };
            div()
                .id(("sticker", item.file as u64))
                .size(px(side))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .children(picture.map(|picture| picture.w(px(w)).h(px(h))))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.send_sticker(&item, cx));
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    let _ = asked.update(cx, |this, cx| {
                        this.open_thing(thing.clone(), event.position, cx)
                    });
                })
        })),
    }
}

/// A list of the panel with the bar of emojiScroll, which stands at the edge of the
/// panel: the list has 11 to its right.
fn with_bar(rows: gpui::List, state: &ListState) -> gpui::AnyElement {
    let bar = crate::kit::scroll::list_bar(state).emoji().outside(11.);
    div().size_full().child(rows).child(bar).into_any_element()
}

impl Rustgram {
    /// The mouse comes to the button of the panel or to the panel itself, or
    /// leaves them: TabbedPanel::otherEnter and leaveEventHook.
    pub fn panel_under(&mut self, panel: bool, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been closed under the mouse.
        self.panel.over[1] &= self.panel.open;
        self.panel.over[usize::from(panel)] = over;
        self.panel.left += 1;
        if over && !panel && !self.panel.open {
            self.toggle_panel(cx);
            self.panel.kept = false;
        }
        if over || self.panel.kept || !self.panel.open {
            return;
        }
        let left = self.panel.left;
        cx.spawn_in(window, async move |this, cx| {
            // kHideTimeoutMs
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // preventAutoHide: what was opened from the panel is in the way of the mouse.
                let busy = this.thing_menu.is_some() || this.dialog.is_some();
                if !this.panel.kept && this.panel.left == left && this.panel.over == [false; 2] && !busy {
                    this.panel.open = false;
                    // The keys do not stay in a field that nobody sees.
                    if this.panel.find.focus_handle(cx).is_focused(window) {
                        window.focus(&this.composer.focus_handle(cx), cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The button is pressed. A panel that the mouse has opened by passing
    /// stays then, as the third column of Telegram does.
    pub fn press_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel.open && !std::mem::replace(&mut self.panel.kept, true) {
            return;
        }
        self.toggle_panel(cx);
    }

    fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        self.panel.open = !self.panel.open;
        self.panel.kept = self.panel.open;
        if self.panel.open {
            self.panel.tabs.forget();
            self.load_stickers(cx);
            self.show_group_set(cx);
            self.load_gifs(cx);
            self.panel.query.clear();
            self.panel.find.clone().update(cx, |field, cx| field.set("", cx));
            // Otherwise they would jump under the pointer after every click.
            self.show_all();
        }
        cx.notify();
    }

    pub fn render_panel(&self, height: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let panel = &self.panel;
        let tab = |tab: Tab, id: &'static str, label: &'static str| {
            let active = panel.tab == tab;
            div()
                .id(id)
                .relative()
                .flex_1()
                .h(px(43.)) // defaultTabsSlider
                .flex()
                .justify_center()
                .pt(px(12.)) // labelTop
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active { c("lightButtonFg") } else { c("windowSubTextFg") })
                .child(
                    div().relative().h_full().child(label).child(
                        crate::kit::anim::tab_line("panel-tabs", tab as u64, active, "lightButtonFg")
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(px(3.)),
                    ),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.panel.tab = tab;
                    // The same words are looked for in the other tab.
                    this.panel.query.clear();
                    this.show_all();
                    this.find_in_panel(cx);
                }))
        };
        let view = cx.weak_entity();
        let body = match panel.tab {
            Tab::Emoji if !panel.emoji_rows.is_empty() => {
                let rows = panel.emoji_rows.clone();
                let rows = list(panel.emoji.clone(), move |ix, _, _| {
                    emoji_row(rows.get(ix), scale, &view).into_any_element()
                });
                with_bar(rows.size_full(), &panel.emoji)
            }
            Tab::Gifs if !panel.shown_gifs().is_empty() => {
                let (rows, files) = (panel.shown_gifs().clone(), self.files.clone());
                let kept = panel.found_gifs.is_none();
                let motions = self.motions.clone();
                let rows = list(panel.gifs.clone(), move |ix, _, cx| {
                    panel_find::want(rows.get(ix), &files, &view, cx);
                    panel_find::gif_row(rows.get(ix), kept, &files, &motions, scale, &view)
                        .into_any_element()
                });
                with_bar(rows.size_full().pt(px(8.)), &panel.gifs)
            }
            _ if panel.waiting => panel_find::nothing("Поиск...").into_any_element(),
            _ if !panel.query.is_empty() && !matches!(panel.tab, Tab::Stickers if !panel.shown_stickers().is_empty()) => {
                panel_find::nothing("Ничего не найдено").into_any_element()
            }
            Tab::Emoji => div().into_any_element(),
            Tab::Gifs => panel_find::nothing(
                "Здесь появятся сохранённые GIF. Чтобы найти другие, введите слово",
            )
            .into_any_element(),
            Tab::Stickers if panel.shown_stickers().is_empty() => {
                panel_find::nothing("Здесь появятся ваши стикеры").into_any_element()
            }
            Tab::Stickers => {
                let (rows, files) = (panel.shown_stickers().clone(), self.files.clone());
                let motions = self.motions.of(crate::media::power::STICKERS_PANEL);
                let rows = list(panel.stickers.clone(), move |ix, _, cx| {
                    // Only what has been scrolled to is downloaded.
                    panel_find::want(rows.get(ix), &files, &view, cx);
                    let title = rows[..=ix.min(rows.len() - 1)].iter().rev().find_map(|row| match row {
                        StickerRow::Header(title) => Some(title.as_str()),
                        _ => None,
                    });
                    sticker_row(rows.get(ix), title.unwrap_or_default(), &files, &motions, scale, &view).into_any_element()
                });
                with_bar(rows.size_full(), &panel.stickers)
            }
        };
        let top = panel.emoji.logical_scroll_top().item_ix;
        let current = panel.starts.iter().rposition(|start| *start <= top).unwrap_or(0);
        let has_recent = panel.starts[1] > 0;
        let categories = (panel.tab == Tab::Emoji && panel.query.is_empty()).then(|| {
            div()
                .flex_none()
                .h(px(36.)) // footer
                .flex()
                .bg(c("emojiPanCategories"))
                .children(CATEGORIES.iter().enumerate().filter(|(i, _)| *i > 0 || has_recent).map(|(i, (name, _))| {
                    let color = if i == current { c("emojiSubIconFgActive") } else { c("emojiIconFg") };
                    div()
                        .id(("category", i))
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon(name, color, scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.panel.emoji.scroll_to(ListOffset {
                                item_ix: this.panel.starts[i],
                                offset_in_item: px(0.),
                            });
                            cx.notify();
                        }))
                }))
        });
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().pl(px(14.)).pr(px(11.)).child(body))
            .children(categories);
        let whole = div()
            .id("emoji-pan")
            .on_hover(cx.listener(|this, over, window, cx| this.panel_under(true, *over, window, cx)))
            .w(px(WIDTH))
            .h(px(height))
            .flex()
            .flex_col()
            .occlude()
            .rounded(px(8.)) // emojiPanRadius
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(tab(Tab::Emoji, "tab-emoji", "Эмодзи"))
                    .child(tab(Tab::Stickers, "tab-stickers", "Стикеры"))
                    .child(tab(Tab::Gifs, "tab-gifs", "GIF")),
            )
            .child(
                div()
                    .flex_none()
                    .mx(px(12.))
                    .mt(px(8.))
                    .h(px(33.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded_full()
                    .bg(c("filterInputInactiveBg"))
                    .child(icon("menu_search", c("menuIconFg"), scale))
                    .child(div().flex_1().min_w_0().child(panel.find.clone())),
            )
            .child(div().flex_1().min_h_0().child(panel.tabs.draw(panel.tab as usize, body, window)))
            .children(anim::shield());
        // It unfolds from the corner at the button in emojiPanShowDuration, and
        // fades as a picture in emojiPanDuration.
        let (leaving, seen) = (anim::shield().is_some(), Rc::new(Cell::new((1., 1.))));
        let shown = anim::show_as("panel-in", anim::FADE_WRAP_DURATION, anim::linear, whole, {
            let seen = seen.clone();
            move |el, t| {
                let (time, fade) = if leaving { (1., t) } else { (t, 1.) };
                seen.set((time, fade));
                el.opacity(anim::unfolded_alpha(time) * fade)
            }
        });
        let corner = gpui::point(px(f32::MAX), px(f32::MAX));
        div().absolute().right(px(2.)).bottom(px(2.)).child(anim::unfold(shown, corner, seen, c("emojiPanBg")))
    }
}
