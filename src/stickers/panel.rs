//! The panel with emoji and stickers above the composer.

use crate::{
    chats::swipe::Goal,
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::input::{TextInput, replaces::name_of},
    kit::lang::t,
    telegram::model::{Media, StickerItem},
    media::motion::Motions,
    stickers::{
        custom::{custom_cell, part_head, thing_picture},
        footer::{Kind, Part, Strip},
        moods::Moods,
        options::{options, skinned},
        panel_find::{self, GifPages, GifRow},
        preview::{Holding, Look},
        skins::{self, Skins},
    },
    stories::shelf::Thing,
    kit::theme::c,
    kit::tooltip::tip_where,
    ui::{BESIDE, Files, Rustgram},
};
use gpui::{
    AnyElement, Context, Div, Entity, Focusable, FontWeight, ListAlignment, ListOffset, ListState, MouseButton,
    Pixels, Point, Stateful, WeakEntity, Window, div, list, prelude::*, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

const WIDTH: f32 = 345.; // emojiPanWidth
const MARGINS: f32 = 14. + 11.; // defaultEmojiPan margin and padding
pub const INNER: f32 = WIDTH - MARGINS;
pub const EMOJI_COLUMNS: usize = 8; // desiredSize 37
pub const EMOJI_HEIGHT: f32 = 36.; // desiredSize - verticalSizeSub
pub(super) const STICKER_COLUMNS: usize = 5; // stickerPanWidthMin 64

pub const CATEGORIES: [(&str, &str); 8] = [
    ("emoji_emoji_recent", "lng_recent_stickers"),
    ("emoji_emoji_smile", "lng_emoji_category1"),
    ("emoji_emoji_nature", "lng_emoji_category2"),
    ("emoji_emoji_food", "lng_emoji_category3"),
    ("emoji_emoji_activities", "lng_emoji_category4"),
    ("emoji_emoji_travel", "lng_emoji_category5"),
    ("emoji_emoji_objects", "lng_emoji_category6"),
    ("emoji_emoji_love", "lng_emoji_category7"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Emoji,
    Stickers,
    Gifs,
}

#[derive(Clone)]
pub enum EmojiRow {
    Header(String),
    Cells(Vec<u16>),
    /// The head of a set of custom emoji, by its place among them
    Set(usize),
    Custom(Vec<StickerItem>),
}

#[derive(Clone)]
pub enum StickerRow {
    Header(String),
    Cells(Vec<StickerItem>),
}

/// The emoji that a menu is about: a recent one or a custom one
#[derive(Clone)]
pub enum EmojiMenu {
    Recent(u16),
    Custom(StickerItem),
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
    pub(super) emoji: ListState,
    pub(super) emoji_rows: Rc<Vec<EmojiRow>>,
    /// The sets of custom emoji, which follow the usual ones
    pub(super) packs: Rc<Vec<(Part, Vec<StickerItem>)>>,
    /// The cell that the arrows have come to: its row and column
    pub picked: Option<(usize, usize)>,
    /// Where the recent ones and each category start
    starts: [usize; 8],
    /// The emoji whose tone is being chosen
    pub(super) skins: Option<Skins>,
    skins_ghost: RefCell<anim::Ghost<Skins>>,
    /// An emoji and where its menu is open
    pub(super) menu: Option<(EmojiMenu, Point<Pixels>)>,
    pub(super) stickers: ListState,
    pub(super) sticker_rows: Rc<Vec<StickerRow>>,
    /// What each head among them begins
    pub(super) parts: Rc<Vec<Part>>,
    /// How many times they were thrown away: what is still being loaded for an
    /// older list does not come into the new one.
    pub(super) thrown: u64,
    pub(super) strip: Strip,
    pub(super) holding: Holding,
    pub(super) moods: Moods,
    /// Whether the sets are not what they were when they were loaded
    pub(super) stale: bool,
    /// Whether the column beside the chat shows the panel in this frame
    beside: Cell<bool>,
    /// How many rows at the top are the set of the open group
    group_rows: usize,
    pub(super) gifs: ListState,
    gif_rows: Rc<Vec<GifRow>>,
    pub find: Entity<TextInput>,
    /// What has been looked for, and the number of that search
    pub query: String,
    pub number: u64,
    pub waiting: bool,
    pub found_stickers: Option<Rc<Vec<StickerRow>>>,
    pub found_gifs: Option<Rc<Vec<GifRow>>>,
    /// The GIFs that were found by their words
    pub(super) gif_pages: HashMap<String, GifPages>,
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

pub(super) fn header(text: &str) -> Div {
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
            packs: Rc::default(),
            picked: None,
            starts: [0; 8],
            skins: None,
            skins_ghost: RefCell::default(),
            menu: None,
            stickers: state(),
            sticker_rows: Rc::default(),
            parts: Rc::default(),
            thrown: 0,
            strip: Strip::default(),
            holding: Holding::default(),
            moods: Moods::default(),
            stale: false,
            beside: Cell::new(false),
            group_rows: 0,
            gifs: state(),
            gif_rows: Rc::default(),
            find,
            query: String::new(),
            number: 0,
            waiting: false,
            found_stickers: None,
            found_gifs: None,
            gif_pages: HashMap::new(),
        };
        panel.show_all_emoji(&[]);
        panel
    }

    /// For another client of TDLib: the numbers of files are its own. What was
    /// asked for before comes too late.
    pub fn renew(&mut self) {
        let (thrown, number) = (self.thrown + 1, self.number + 1);
        *self = Self { thrown, number, ..Self::new(self.find.clone()) };
    }

    pub fn show_all_emoji(&mut self, recent: &[u16]) {
        let (mut rows, starts) = panel_find::all_emoji(recent, &CATEGORIES);
        rows.extend(self.custom_rows(false));
        self.set_emoji(rows, starts);
    }

    pub fn set_emoji(&mut self, rows: Vec<EmojiRow>, starts: [usize; 8]) {
        self.emoji.reset(rows.len());
        self.emoji_rows = Rc::new(rows);
        self.starts = starts;
        (self.skins, self.picked) = (None, None);
    }

    /// An emoji of a row as it is there, with its tone. What was used stays as
    /// it was.
    pub(super) fn shown_emoji(&self, row: usize, index: u16) -> u16 {
        if row < self.starts[1] { index } else { skinned(index) }
    }

    /// Shows other recent emoji, and leaves the rest where it is.
    pub fn set_recent(&mut self, recent: &[u16]) {
        let old = self.starts[1];
        let (mut rows, starts) = panel_find::all_emoji(recent, &CATEGORIES);
        rows.extend(self.custom_rows(false));
        self.emoji.splice(0..old, starts[1]);
        self.picked = None;
        (self.emoji_rows, self.starts) = (Rc::new(rows), starts);
    }

    /// The rows where the parts of the open list begin
    pub(super) fn heads(&self) -> Vec<usize> {
        let at = |(at, head): (usize, bool)| head.then_some(at);
        match self.tab {
            Tab::Emoji => {
                let head = |row: &EmojiRow| matches!(row, EmojiRow::Header(_) | EmojiRow::Set(_));
                self.emoji_rows.iter().map(head).enumerate().filter_map(at).collect()
            }
            _ => {
                let head = |row: &StickerRow| matches!(row, StickerRow::Header(_));
                self.sticker_rows.iter().map(head).enumerate().filter_map(at).collect()
            }
        }
    }

    /// What those parts are, and the files of their pictures
    pub(super) fn marks(&self) -> Vec<(Kind, i32)> {
        let mark = |part: &Part| (part.kind, part.cover);
        match self.tab {
            Tab::Emoji => {
                let usual = (0..CATEGORIES.len()).filter(|at| *at > 0 || self.starts[1] > 0);
                let usual = usual.map(|at| (Kind::Category(CATEGORIES[at].0), 0));
                usual.chain(self.packs.iter().map(|(part, _)| mark(part))).collect()
            }
            _ => self.parts.iter().map(mark).collect(),
        }
    }

    /// The list of the open tab
    pub(super) fn list(&self) -> &ListState {
        match self.tab {
            Tab::Emoji => &self.emoji,
            Tab::Stickers => &self.stickers,
            Tab::Gifs => &self.gifs,
        }
    }

    pub fn set_gifs(&mut self, gifs: &[Media]) {
        self.gif_rows = Rc::new(panel_find::gif_rows(gifs));
        self.reset_lists();
    }

    fn shown_stickers(&self) -> &Rc<Vec<StickerRow>> {
        self.found_stickers.as_ref().unwrap_or(&self.sticker_rows)
    }

    /// All of them, whatever is looked for in the panel
    pub fn stickers_known(&self) -> Rc<Vec<StickerRow>> {
        self.sticker_rows.clone()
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
        self.parts = Rc::default();
        if !self.packs.is_empty() {
            self.packs = Rc::default();
            let rows = Rc::make_mut(&mut self.emoji_rows);
            let (from, till) = (rows.iter().position(|row| matches!(row, EmojiRow::Set(_))), rows.len());
            if let Some(from) = from {
                rows.truncate(from);
                self.emoji.splice(from..till, 0);
            }
            self.picked = None;
        }
        self.thrown += 1;
        self.gif_pages.clear();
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
        let parts = Rc::make_mut(&mut self.parts);
        parts.retain(|part| part.kind != Kind::Group);
        if self.group_rows > 0 {
            parts.insert(0, Part::plain(Kind::Group, title));
        }
        if self.found_stickers.is_none() {
            self.stickers.splice(0..old, self.group_rows);
        }
    }

    /// Adds favourite or recent stickers.
    pub fn add_stickers(&mut self, title: String, stickers: &[StickerItem]) {
        self.add_part(Part::plain(Kind::Recent, &title), stickers);
    }

    /// Adds a set at the end, keeping the scroll position.
    pub fn add_part(&mut self, part: Part, stickers: &[StickerItem]) {
        let before = self.sticker_rows.len();
        // The old rows are only shared while a frame is being drawn.
        add_rows(Rc::make_mut(&mut self.sticker_rows), part.title.clone(), stickers);
        if self.sticker_rows.len() == before {
            return;
        }
        Rc::make_mut(&mut self.parts).push(part);
        if self.found_stickers.is_none() {
            self.stickers.splice(before..before, self.sticker_rows.len() - before);
        }
    }
}

/// What the rows of emoji have to know
#[derive(Clone)]
struct EmojiLook {
    /// The first row that is not a recent one, which is the head of people
    people: usize,
    /// The emoji whose tone is being chosen, and how much is still seen of
    /// the tones when they leave
    skins: Option<(Skins, Option<f32>)>,
    /// The width of a row
    wide: f32,
    scale: f32,
    picked: Option<(usize, usize)>,
    /// Custom emoji are locked without Premium.
    locked: bool,
    packs: Rc<Vec<(Part, Vec<StickerItem>)>>,
    files: Files,
    motions: Motions,
}

fn emoji_row(ix: usize, row: Option<&EmojiRow>, look: &EmojiLook, view: &WeakEntity<Rustgram>) -> Div {
    let Some(row) = row else { return div() };
    let recent = ix < look.people;
    let picker = |column: usize| {
        let (skins, seen) = look.skins.as_ref().filter(|(skins, _)| skins.at == (ix, column))?;
        Some(skins::picker(skins, *seen, look.wide, look.scale, view))
    };
    match row {
        EmojiRow::Header(name) if name == t(CATEGORIES[1].1) => {
            let picker = picker(0);
            let button = skins::all_button(ix, picker.is_some(), look.scale, view);
            header(name).relative().child(button).children(picker)
        }
        EmojiRow::Header(name) => header(name),
        EmojiRow::Set(at) => {
            let part = look.packs.get(*at).map(|(part, _)| part);
            let title = part.map_or("", |part| part.title.as_str());
            div().child(part_head(("pack", ix), title, part, look.locked, view))
        }
        EmojiRow::Custom(items) => div().flex().children(items.iter().enumerate().map(|(column, item)| {
            let (id, side) = (ix * EMOJI_COLUMNS + column, (look.wide / EMOJI_COLUMNS as f32, EMOJI_HEIGHT));
            let ([view, asked], item) = ([(); 2].map(|_| view.clone()), item.clone());
            let menu = EmojiMenu::Custom(item.clone());
            custom_cell(("custom", id), &item, side, look.scale, (&look.files, &look.motions), &view)
                .when(look.picked == Some((ix, column)), |el| el.bg(c("windowBgOver")))
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    let _ = asked.update(cx, |this, cx| {
                        this.panel.menu = Some((menu.clone(), event.position));
                        cx.notify();
                    });
                })
                .on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if !this.panel_looked() {
                            this.emoji_put_custom(&item, window, cx);
                        }
                    });
                })
        })),
        EmojiRow::Cells(cells) => div().flex().children(cells.iter().enumerate().map(|(column, &index)| {
            // What was used stays as it was.
            let index = if recent { index } else { skinned(index) };
            let [view, pressed, asked] = [(); 3].map(|_| view.clone());
            let cell = div().id(("emoji", ix * EMOJI_COLUMNS + column));
            tip_where(cell, move |_, _, _, _| Some(name_of(emoji::symbol(emoji::plain(index)))?.into()))
                .relative()
                .w(px(look.wide / EMOJI_COLUMNS as f32))
                .h(px(EMOJI_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.)) // emojiPanRadius
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(look.picked == Some((ix, column)), |el| el.bg(c("windowBgOver")))
                .child(emoji::picture(index, 24., look.scale))
                .children(picker(column))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = pressed.update(cx, |this, cx| this.skin_press(index, (ix, column), cx));
                })
                .when(recent, |el| {
                    el.on_mouse_down(MouseButton::Right, move |event, _, cx| {
                        let _ = asked.update(cx, |this, cx| {
                            this.panel.menu = Some((EmojiMenu::Recent(index), event.position));
                            cx.notify();
                        });
                    })
                })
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
    (wide, scale, locked): (f32, f32, bool),
    view: &WeakEntity<Rustgram>,
) -> Div {
    let Some(StickerRow::Cells(cells)) = row else { return div() };
    div().flex().children(cells.iter().map(|item| {
        let side = wide / STICKER_COLUMNS as f32;
        let picture = thing_picture(item, side - 8., scale, files, motions);
        // StickerPremiumMark
        let lock = (locked && item.effect != 0).then(|| {
            div()
                .absolute()
                .right(px(3.))
                .bottom(px(3.))
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(c("emojiPanCategories"))
                .child(icon("emoji_premium_lock", c("windowSubTextFg"), scale))
        });
        let (view, item) = (view.clone(), item.clone());
        let (asked, thing) = (view.clone(), Thing::Sticker(item.clone(), title.to_string()));
        held(div().id(("sticker", item.file as u64)), Look::sticker(&item), &view)
            .relative()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .children(picture)
            .children(lock)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    if !this.panel_looked() {
                        this.send_sticker(&item, cx);
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                let _ = asked.update(cx, |this, cx| {
                    this.open_thing(thing.clone(), event.position, cx)
                });
            })
    }))
}

/// Lets a sticker or a GIF be shown large while the mouse holds it.
pub fn held(cell: Stateful<Div>, look: Look, view: &WeakEntity<Rustgram>) -> Stateful<Div> {
    let (pressed, over) = (view.clone(), view.clone());
    let look = Rc::new(look);
    let next = look.clone();
    cell.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        let look = look.clone();
        let _ = pressed.update(cx, |this, cx| {
            this.panel_hold(cx, move |this, cx| this.panel_look((*look).clone(), cx))
        });
    })
    .on_mouse_move(move |event, _, cx| {
        if event.pressed_button == Some(MouseButton::Left) {
            let _ = over.update(cx, |this, cx| this.panel_look_at(&next, cx));
        }
    })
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
        if over && !panel && !self.panel.open && !(self.panel_wanted() && self.columns(window).1 >= BESIDE) {
            self.toggle_panel(cx);
            self.panel.kept = false;
        }
        if over || self.panel.kept || !self.panel.open {
            return;
        }
        let left = self.panel.left;
        cx.spawn(async move |this, cx| {
            // kHideTimeoutMs
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, cx| {
                // preventAutoHide: what was opened from the panel is in the way of the mouse.
                let busy = this.thing_menu.is_some()
                    || this.dialog.is_some()
                    || this.panel.menu.is_some()
                    || this.sets.menu.is_some()
                    || this.panel.skins.is_some();
                if !this.panel.kept && this.panel.left == left && this.panel.over == [false; 2] && !busy {
                    this.panel.open = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The button is pressed. A panel that the mouse has opened by passing
    /// stays then, as the third column of Telegram does.
    ///
    /// With enough room it goes into the column beside the chat, and leaves it
    /// again: toggleTabbedSelectorMode.
    pub fn press_panel(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.columns_for(true, window).1 >= BESIDE {
            let beside = !self.panel_wanted();
            self.panel.open = false;
            if beside {
                self.profile = None;
                // It begins as if it had not been there.
                self.panel.beside.set(false);
            }
            return self.change_sticker_options(|options| options.beside = beside, cx);
        }
        if self.panel.open && !std::mem::replace(&mut self.panel.kept, true) {
            return;
        }
        self.toggle_panel(cx);
    }

    fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        self.panel.open = !self.panel.open;
        self.panel.kept = self.panel.open;
        if self.panel.open {
            self.panel_shown(cx);
        }
        cx.notify();
    }

    /// Another account comes in front, or the lock: nothing waits for the panel to come back.
    pub fn panel_away(&mut self, cx: &mut Context<Self>) {
        self.panel.open = false;
        // The column begins anew.
        self.panel.beside.set(false);
        self.panel_release(cx);
    }

    /// The panel appears with everything as it is now.
    fn panel_shown(&mut self, cx: &mut Context<Self>) {
        self.panel.tabs.forget();
        (self.panel.skins, self.panel.menu, self.panel.picked) = (None, None, None);
        match std::mem::take(&mut self.panel.stale) {
            true => self.reload_stickers(cx),
            false => self.panel_load(cx),
        }
        self.show_group_set(cx);
        self.load_gifs(cx);
        self.load_moods(cx);
        self.panel.moods.forget();
        self.panel.query.clear();
        // What was still being looked for is not wanted any more.
        self.panel.number += 1;
        self.panel.waiting = false;
        self.panel.find.clone().update(cx, |field, cx| field.set("", cx));
        // Otherwise they would jump under the pointer after every click.
        self.show_all();
        cx.notify();
    }

    /// Esc closes what is open over the panel, and leads from the emoji back to
    /// the field.
    pub fn panel_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.panel.picked.take().is_some() {
            window.focus(&self.panel.find.focus_handle(cx), cx);
            return true;
        }
        self.panel.menu.take().is_some() || self.panel.skins.take().is_some()
    }

    fn panel_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.panel.tab = tab;
        self.panel.strip = Strip::default();
        // The same words are looked for in the other tab, which may have
        // other moods.
        self.panel.moods.forget();
        self.panel.query.clear();
        self.show_all();
        self.find_in_panel(cx);
    }

    /// The tab after the one that is shown, or before it, while there are any
    fn panel_beside(&self, next: bool) -> Option<Tab> {
        match (self.panel.tab, next) {
            (Tab::Emoji, true) | (Tab::Gifs, false) => Some(Tab::Stickers),
            (Tab::Stickers, true) => Some(Tab::Gifs),
            (Tab::Stickers, false) => Some(Tab::Emoji),
            _ => None,
        }
    }

    pub fn panel_tab_beside(&mut self, next: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.panel_beside(next) {
            self.panel_tab(tab, cx);
        }
    }

    /// reinstallSwipe: over the lists and not over the strips with sets
    fn panel_swipes(&self, width: f32, cx: &Context<Self>) -> Div {
        let goal = |next: bool| self.panel_beside(next).map(|_| Goal::Tab { next });
        self.swipe_ways("panel", [goal(true), goal(false)], width, cx)
    }

    /// The tabs, the field and the lists: TabbedSelector
    fn panel_inside(&self, width: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let panel = &self.panel;
        let wide = width - MARGINS;
        let footer = match panel.tab {
            Tab::Stickers => self.panel_footer(scale, window, cx),
            Tab::Emoji if !panel.packs.is_empty() => self.panel_footer(scale, window, cx),
            _ => None,
        };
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
                .on_click(cx.listener(move |this, _, _, cx| this.panel_tab(tab, cx)))
        };
        let view = cx.weak_entity();
        let body = match panel.tab {
            Tab::Emoji if !panel.emoji_rows.is_empty() => {
                let rows = panel.emoji_rows.clone();
                let last = panel.skins_ghost.borrow_mut().step_for(
                    panel.skins.as_ref(),
                    Instant::now(),
                    anim::FADE_WRAP_DURATION,
                );
                if last.is_some() {
                    window.request_animation_frame();
                }
                let skins = last.map(|(skins, seen)| (skins, Some(seen)));
                let skins = skins.or_else(|| Some((panel.skins.clone()?, None)));
                let look = EmojiLook {
                    people: panel.starts[1],
                    skins,
                    wide,
                    scale,
                    picked: panel.picked,
                    locked: !self.may_have_status(),
                    packs: panel.packs.clone(),
                    files: self.files.clone(),
                    motions: self.motions.of(crate::media::power::EMOJI_PANEL),
                };
                let rows = list(panel.emoji.clone(), move |ix, _, cx| {
                    panel_find::want(rows.get(ix), &look.files, &view, cx);
                    emoji_row(ix, rows.get(ix), &look, &view).into_any_element()
                });
                // disableScroll: nothing below the tones hears the mouse.
                let shield = panel.skins.is_some().then(|| {
                    div().absolute().inset_0().occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.skin_close(cx)),
                    )
                });
                div()
                    .relative()
                    .size_full()
                    .child(with_bar(rows.size_full(), &panel.emoji))
                    .children(shield)
                    .into_any_element()
            }
            Tab::Gifs if !panel.shown_gifs().is_empty() => {
                let (rows, files) = (panel.shown_gifs().clone(), self.files.clone());
                let kept = panel.found_gifs.is_none();
                let motions = self.motions.clone();
                let rows = list(panel.gifs.clone(), move |ix, _, cx| {
                    panel_find::want(rows.get(ix), &files, &view, cx);
                    if !kept && ix + 3 > rows.len() {
                        let view = view.clone();
                        cx.defer(move |cx| {
                            let _ = view.update(cx, |this, cx| this.more_gifs(cx));
                        });
                    }
                    panel_find::gif_row(rows.get(ix), kept, &files, &motions, (wide, scale), &view)
                        .into_any_element()
                });
                with_bar(rows.size_full().pt(px(8.)), &panel.gifs)
            }
            _ if panel.waiting => panel_find::nothing(t("lng_contacts_loading")).into_any_element(),
            _ if !panel.query.is_empty() && !matches!(panel.tab, Tab::Stickers if !panel.shown_stickers().is_empty()) => {
                let words = match panel.tab {
                    Tab::Emoji => "lng_emoji_nothing_found",
                    Tab::Stickers => "lng_stickers_nothing_found",
                    Tab::Gifs => "lng_inline_bot_no_results",
                };
                panel_find::nothing(t(words)).into_any_element()
            }
            Tab::Emoji => div().into_any_element(),
            Tab::Gifs => panel_find::nothing(t("lng_gifs_no_saved")).into_any_element(),
            Tab::Stickers if panel.shown_stickers().is_empty() => {
                panel_find::nothing(t("lng_stickers_nothing_found")).into_any_element()
            }
            Tab::Stickers => {
                let (rows, files) = (panel.shown_stickers().clone(), self.files.clone());
                let motions = self.motions.of(crate::media::power::STICKERS_PANEL);
                let look = (wide, scale, !self.may_have_status());
                // What was found has heads that are no parts.
                let parts = if panel.found_stickers.is_none() { panel.parts.clone() } else { Rc::default() };
                let rows = list(panel.stickers.clone(), move |ix, _, cx| {
                    // Only what has been scrolled to is downloaded.
                    panel_find::want(rows.get(ix), &files, &view, cx);
                    let mut heads = rows[..=ix.min(rows.len() - 1)].iter().rev().filter_map(|row| match row {
                        StickerRow::Header(title) => Some(title.as_str()),
                        _ => None,
                    });
                    let title = heads.next().unwrap_or_default();
                    match rows.get(ix) {
                        Some(StickerRow::Header(title)) => {
                            part_head(("part", ix), title, parts.get(heads.count()), false, &view)
                        }
                        row => sticker_row(row, title, &files, &motions, look, &view).into_any_element(),
                    }
                });
                with_bar(rows.size_full(), &panel.stickers)
            }
        };
        let top = panel.emoji.logical_scroll_top().item_ix;
        let current = panel.starts.iter().rposition(|start| *start <= top).unwrap_or(0);
        let has_recent = panel.starts[1] > 0;
        let categories = (panel.tab == Tab::Emoji && panel.query.is_empty() && footer.is_none()).then(|| {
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
            .child(div().relative().flex_1().min_h_0().pl(px(14.)).pr(px(11.)).child(body).child(self.panel_swipes(width, cx)))
            .children(categories)
            .children(footer);
        let tabs = [
            tab(Tab::Emoji, "tab-emoji", t("lng_switch_emoji")),
            tab(Tab::Stickers, "tab-stickers", t("lng_switch_stickers")),
            tab(Tab::Gifs, "tab-gifs", t("lng_switch_gifs")),
        ];
        let field = self.mood_field(width - 24., scale, window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.panel_release(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.panel_release(cx)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .children(tabs),
            )
            .child(div().flex_none().mx(px(12.)).mt(px(8.)).child(field))
            .child(div().flex_1().min_h_0().child(panel.tabs.draw(panel.tab as usize, body, window)))
    }

    /// What lies over the panel and goes past its edges
    fn panel_above(&self, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> impl Iterator<Item = AnyElement> {
        // A set in a box shows its own look.
        let look = self.dialog.is_none().then(|| self.panel_look_layer(window)).flatten();
        self.emoji_menu(scale, cx).into_iter().chain(look)
    }

    pub fn render_panel(&self, height: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let whole = div()
            .id("emoji-pan")
            .on_hover(cx.listener(|this, over, window, cx| this.panel_under(true, *over, window, cx)))
            .w(px(WIDTH))
            .h(px(height))
            .rounded(px(8.)) // emojiPanRadius
            .overflow_hidden()
            .child(self.panel_inside(WIDTH, scale, window, cx))
            .children(anim::shield());
        // It unfolds from the corner at the button in emojiPanShowDuration, and
        // fades as a picture in emojiPanDuration.
        let corner = gpui::point(px(f32::MAX), px(f32::MAX));
        div()
            .absolute()
            .right(px(2.))
            .bottom(px(2.))
            .child(anim::unfold("panel-in", whole, corner, c("emojiPanBg")))
            .children(self.panel_above(scale, window, cx))
    }

    /// Whether the panel has to stand beside the chat if there is room
    pub fn panel_wanted(&self) -> bool {
        options().beside && self.profile.is_none() && self.can_write()
    }

    /// The same for so much room. A profile takes the place for good:
    /// setThirdSectionInfoEnabled.
    pub fn panel_step(&mut self, room: f32, window: &Window, cx: &mut Context<Self>) -> bool {
        if options().beside && self.profile.is_some() && room >= BESIDE {
            cx.defer_in(window, |this, _, cx| this.change_sticker_options(|options| options.beside = false, cx));
        }
        let there = self.panel_wanted() && room >= BESIDE;
        // A story has the panel for itself, over the chat and its column.
        let seen = match &self.story {
            Some(watching) => watching.layer == crate::stories::story::Layer::Panel,
            None => there || self.panel.open,
        };
        // The keys do not stay in what nobody sees.
        if !seen && (self.panel.picked.take().is_some() || self.panel.find.focus_handle(cx).is_focused(window)) {
            cx.defer_in(window, |this, window, cx| {
                let focus = if this.story.is_some() { this.viewer_focus.clone() } else { this.composer.focus_handle(cx) };
                window.focus(&focus, cx)
            });
        }
        there
    }

    /// Another chat has opened beside the panel.
    pub fn panel_follows(&mut self, cx: &mut Context<Self>) {
        if !self.panel.open && !self.panel_wanted() {
            return;
        }
        self.panel.picked = None;
        if std::mem::take(&mut self.panel.stale) {
            self.reload_stickers(cx);
        }
        self.show_group_set(cx);
    }

    /// The panel in the column beside the chat, also while it closes:
    /// TabbedSection
    pub fn panel_column(
        &self,
        there: bool,
        width: f32,
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // What closes with nothing in its place keeps the panel.
        let was = self.panel.beside.replace(there || self.profile.is_none() && self.panel.beside.get());
        if there && !was {
            cx.defer_in(window, |this, _, cx| this.panel_shown(cx));
        }
        self.panel.beside.get().then(|| {
            div()
                .relative()
                .w(px(width))
                .h_full()
                .bg(c("emojiPanBg"))
                .border_l_1()
                .border_color(c("shadowFg"))
                .child(self.panel_inside(width - 1., scale, window, cx))
                .children(self.panel_above(scale, window, cx))
        })
    }
}
