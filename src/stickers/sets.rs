//! The page of stickers and emoji in the settings: what is on and off, and the
//! sets, one's own, popular ones, the archive and those the user has made.

use super::{
    ask::{Ask, Change},
    options::{Offer, Options, options},
    set_box::Set,
};
use crate::{
    kit::{
        anim,
        boxes::Dialog,
        emoji,
        icons::icon,
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
    },
    settings::window::{Page, gap, head, note, plain_row, row, toggle},
    telegram::{
        td::{sticker_items, still_file},
        written::Written,
    },
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, DragMoveEvent, EmptyView, Entity, FontWeight, Hsla, MouseButton,
    ObjectFit, Pixels, Point, Stateful, Window, div, img, prelude::*, px,
};
use std::time::Duration;
use tdlib_rs::{
    enums::{StickerFormat, StickerSet, StickerSets, StickerType, TrendingStickerSets},
    functions, types,
};

/// kPage of settings_sticker_packs.cpp
const PAGE: i32 = 40;
/// The pause after which the typed words are looked for
const PAUSE: Duration = Duration::from_millis(300);
/// stickersRowItem
const ROW: f32 = 52.;
/// stickersRowDuration
const SHIFT: u64 = 200;

/// What a set is made of
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pack {
    #[default]
    Stickers,
    Emoji,
    Masks,
}

impl Pack {
    pub fn of(kind: &StickerType) -> Self {
        match kind {
            StickerType::Regular => Self::Stickers,
            StickerType::CustomEmoji => Self::Emoji,
            StickerType::Mask => Self::Masks,
        }
    }

    pub fn kind(self) -> StickerType {
        match self {
            Self::Stickers => StickerType::Regular,
            Self::Emoji => StickerType::CustomEmoji,
            Self::Masks => StickerType::Mask,
        }
    }

    pub fn count(self, size: i32) -> String {
        let words = match self {
            Self::Stickers => "lng_stickers_count",
            Self::Emoji => "lng_custom_emoji_count",
            Self::Masks => "lng_masks_count",
        };
        tn(words, size as i64, &[])
    }

    /// The link to a set of this name
    pub fn link(self, name: &str) -> String {
        let place = if self == Self::Emoji { "addemoji" } else { "addstickers" };
        format!("https://t.me/{place}/{name}")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Mine,
    Popular,
    Archive,
    /// Those the user has made
    Own,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: i64,
    title: String,
    /// The short name, as in links
    name: String,
    size: i32,
    /// A picture of it, or zero
    cover: i32,
    /// Whether it is among the user's own
    mine: bool,
    /// The user has made it.
    owned: bool,
    /// Telegram has made it: it cannot be removed.
    official: bool,
}

impl Row {
    fn new(info: &types::StickerSetInfo) -> Self {
        Self {
            id: info.id,
            title: info.title.clone(),
            name: info.name.clone(),
            size: info.size,
            cover: cover(info),
            mine: info.is_installed && !info.is_archived,
            owned: info.is_owned,
            official: info.is_official,
        }
    }

    fn fits(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.title.to_lowercase().contains(&query) || self.name.to_lowercase().contains(&query)
    }
}

/// What a menu of the page is about
#[derive(Clone, Copy)]
pub enum Menu {
    /// The set at this place of the list
    Set(usize),
    /// Whose stickers are offered
    Offer,
    /// The set in the box, and a sticker in it
    Box,
    Sticker(usize),
    /// A set in the panel by its number
    Part(i64),
    /// A custom emoji by its number: for how long it is the status
    Status(i64),
}

/// A row that is pulled to another place: VerticalLayoutReorder
#[derive(Clone, Copy)]
struct Pull {
    at: usize,
    /// Where in the row the mouse holds it
    held: Pixels,
    /// The top of the row in the list, once it moves
    top: Option<f32>,
}

/// The place that a row at `top` belongs to
fn place(top: f32, len: usize) -> usize {
    ((top / ROW).round().max(0.) as usize).min(len.saturating_sub(1))
}

impl Pull {
    /// Where the row `at` of `len` stands while another one is pulled over it
    fn row_top(&self, at: usize, len: usize) -> f32 {
        let own = at as f32 * ROW;
        let Some(top) = self.top else { return own };
        let to = place(top, len);
        if at == self.at {
            top
        } else if at > self.at && at <= to {
            own - ROW
        } else if at < self.at && at >= to {
            own + ROW
        } else {
            own
        }
    }
}

/// Marks what is dragged as a row of this list.
struct Pulled;

#[derive(Default)]
pub struct Sets {
    pack: Pack,
    tab: Tab,
    rows: Vec<Row>,
    loading: bool,
    /// There are more sets than those that were asked for.
    more: bool,
    /// How many sets have come and which was the last, with those that are not
    /// of the kind of the page
    come: (i32, i64),
    /// How many times the list was asked for anew: older answers are late.
    number: u64,
    find: Option<Entity<TextInput>>,
    query: String,
    /// The sets that are chosen to do something with all of them
    chosen: Vec<i64>,
    pull: Option<Pull>,
    /// The sets were changed while a row was being dragged
    stale: bool,
    /// A menu and where it is open
    pub menu: Option<(Menu, Point<Pixels>)>,
}

/// What can be drawn of a sticker without moving
fn picture(sticker: &types::Sticker) -> Option<&types::File> {
    let whole = Some(&sticker.sticker).filter(|_| sticker.format == StickerFormat::Webp);
    sticker.thumbnail.as_ref().and_then(still_file).or(whole)
}

pub fn cover(info: &types::StickerSetInfo) -> i32 {
    let own = info.thumbnail.as_ref().and_then(still_file);
    own.or_else(|| info.covers.iter().find_map(picture)).map_or(0, |file| file.id)
}

/// The installed sticker sets of the made-up chats: their numbers, titles and
/// sizes
pub const SETS: [(i64, &str, i32); 14] = [
    (1, "Котики", 24),
    (2, "Рыжие и грустные", 31),
    (3, "Праздники 🎄", 12),
    (4, "Собаки в очках", 18),
    (5, "Погода", 9),
    (6, "Чай и печенье", 40),
    (7, "Космос", 22),
    (8, "Великие умы", 15),
    (9, "Понедельник", 28),
    (10, "Овощи", 11),
    (11, "Дождливые дни", 33),
    (12, "Музыка", 26),
    (13, "Роботы", 20),
    (14, "До свидания", 8),
];

fn demo(pack: Pack, tab: Tab, page: i32) -> Vec<Row> {
    let row = |id, title: &str, size| Row {
        id,
        title: title.into(),
        name: format!("primer_{id}"),
        size,
        cover: 2,
        mine: matches!(tab, Tab::Mine | Tab::Own),
        owned: tab == Tab::Own || id == 3,
        official: id == 8,
    };
    let id = 100 * (pack as i64) + 10 * page as i64;
    match (pack, tab) {
        (Pack::Stickers, Tab::Mine) => SETS.map(|(id, title, size)| row(id, title, size)).to_vec(),
        (Pack::Emoji, Tab::Mine) => vec![row(id + 1, "Ракеты 🚀", 40), row(id + 2, "Котики", 16)],
        (Pack::Masks, Tab::Mine) => vec![row(id + 1, "Усы и шляпы", 20)],
        (_, Tab::Popular) => vec![row(id + 41, "Весёлые лисы", 40), row(id + 42, "Рабочие будни", 18), row(id + 43, "Зима", 25)],
        (_, Tab::Archive) => vec![row(id + 6, "Старые мемы", 55)],
        (_, Tab::Own) => vec![row(id + 7, "Мои рисунки", 5)],
    }
}

impl Sets {
    pub fn add_demo(&mut self, set: Option<(String, String)>, title: String, count: i32) {
        match set {
            Some((name, _)) => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.name == name) {
                    row.size += count;
                }
            }
            None => {
                let id = 100 + self.rows.len() as i64;
                let name = id.to_string();
                self.rows.insert(0, Row { id, title, name, size: count, cover: 2, mine: true, owned: true, official: false });
            }
        }
    }

    pub fn rename_demo(&mut self, name: &str, title: String) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.name == name) {
            row.title = title;
        }
    }

    pub fn titles(&self) -> impl Iterator<Item = (i64, String)> {
        let mine = self.rows.iter().filter(|_| self.tab == Tab::Mine && self.pack == Pack::Stickers);
        mine.map(|row| (row.id, row.title.clone()))
    }

    pub fn title_of(&self, set: i64) -> Option<String> {
        self.rows.iter().find(|row| row.id == set).map(|row| row.title.clone())
    }

    pub fn drop_demo(&mut self, name: &str) {
        self.rows.retain(|row| row.name != name);
    }

    /// The places of the rows that the words in the field leave. Popular sets
    /// are looked for by Telegram.
    fn seen(&self) -> Vec<usize> {
        let all = self.query.is_empty() || self.tab == Tab::Popular;
        let rows = self.rows.iter().enumerate();
        rows.filter(|(_, row)| all || row.fits(&self.query)).map(|(at, _)| at).collect()
    }

    /// The chosen sets in their order: their links, and whether all of them
    /// can be removed
    fn picked(&self) -> (Vec<i64>, Vec<String>, bool) {
        let rows: Vec<&Row> = self.rows.iter().filter(|row| self.chosen.contains(&row.id)).collect();
        let links = rows.iter().map(|row| self.pack.link(&row.name)).collect();
        let removable = self.pack == Pack::Emoji || rows.iter().all(|row| !row.official);
        (rows.iter().map(|row| row.id).collect(), links, removable)
    }
}

/// An icon that finds out the scale of the window by itself
#[derive(IntoElement)]
pub struct Sign(pub &'static str, pub Hsla);

impl RenderOnce for Sign {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        icon(self.0, self.1, window.scale_factor())
    }
}

/// stickersTrendingAdd, and stickersTrendingInstalled for what is there
pub fn round_button(id: (&'static str, usize), words: &'static str, installed: bool) -> Stateful<Div> {
    let (fg, bg, over) = match installed {
        true => ("activeButtonBg", "lightButtonBgOver", "lightButtonBgOver"),
        false => ("activeButtonFg", "activeButtonBg", "activeButtonBgOver"),
    };
    div()
        .id(id)
        .relative()
        .flex_none()
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(fg))
        .bg(c(bg))
        .hover(move |s| s.bg(c(over)))
        .child(words)
}

impl Rustgram {
    pub fn show_own_sets(&mut self, cx: &mut Context<Self>) {
        self.turn_sets(Pack::Stickers, Tab::Mine, cx);
    }

    /// Shows another list of sets.
    fn turn_sets(&mut self, pack: Pack, tab: Tab, cx: &mut Context<Self>) {
        if (self.sets.pack, self.sets.tab) != (pack, tab) {
            self.sets = Sets { pack, tab, number: self.sets.number, ..Sets::default() };
        }
        self.load_sets(cx);
    }

    /// The page comes, or another list on it: nothing is looked for or chosen yet.
    pub fn load_sets(&mut self, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
        cx.subscribe(&find, |this, _, _, cx| this.find_sets(cx)).detach();
        self.sets.find = Some(find);
        self.sets.query.clear();
        self.sets.chosen.clear();
        self.load_sets_again(cx);
    }

    fn load_sets_again(&mut self, cx: &mut Context<Self>) {
        self.sets.menu = None;
        self.sets.number += 1;
        self.more_sets(true, cx);
    }

    /// The field above the sets has changed.
    fn find_sets(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.sets.find.as_ref().map(|find| find.read(cx).text().trim().to_string()) else { return };
        if self.sets.query == query {
            return;
        }
        self.sets.query = query;
        cx.notify();
        if self.sets.tab != Tab::Popular {
            return;
        }
        self.sets.rows.clear();
        self.sets.loading = true;
        self.sets.number += 1;
        let number = self.sets.number;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.sets.number == number {
                    this.more_sets(true, cx);
                }
            });
        })
        .detach();
    }

    /// Asks for the first sets of the list or for those that follow.
    fn more_sets(&mut self, first: bool, cx: &mut Context<Self>) {
        let sets = &mut self.sets;
        let (pack, tab, number, query) = (sets.pack, sets.tab, sets.number, sets.query.clone());
        let searched = tab == Tab::Popular && !query.is_empty();
        let (count, last) = if first { (0, 0) } else { sets.come };
        sets.loading = true;
        cx.notify();
        let Some(client) = self.client() else {
            let page = if first { 0 } else { 1 };
            let rows = demo(pack, tab, page).into_iter().filter(|row| !searched || row.fits(&query));
            return self.put_sets(first, rows.collect(), tab == Tab::Popular && first && !searched, cx);
        };
        cx.spawn(async move |this, cx| {
            let kind = pack.kind();
            let sets = |StickerSets::StickerSets(found)| (found.sets, found.total_count);
            let found = match tab {
                Tab::Mine => functions::get_installed_sticker_sets(kind, client).await.map(sets),
                Tab::Popular if searched => functions::search_sticker_sets(kind, query, client).await.map(sets),
                Tab::Popular => functions::get_trending_sticker_sets(kind, count, PAGE, client)
                    .await
                    .map(|TrendingStickerSets::TrendingStickerSets(found)| (found.sets, found.total_count)),
                Tab::Own => functions::get_owned_sticker_sets(last, PAGE, client).await.map(sets),
                Tab::Archive => functions::get_archived_sticker_sets(kind, last, PAGE, client).await.map(sets),
            };
            let bare = this.update(cx, |this, cx| {
                if this.sets.number != number {
                    return Vec::new();
                }
                let (found, total) = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        // "Show more" stays there for another try.
                        this.sets.loading = false;
                        this.sets.more = !matches!(tab, Tab::Mine);
                        this.notify_user(t("own_sets_failed").into(), cx);
                        return Vec::new();
                    }
                };
                let paged = !searched && tab != Tab::Mine;
                let come = count + found.len() as i32;
                let more = paged && !found.is_empty() && come < total;
                this.sets.come = (come, found.last().map_or(last, |info| info.id));
                // One's own sets come all together.
                let rows: Vec<Row> =
                    found.iter().filter(|info| Pack::of(&info.sticker_type) == pack).map(Row::new).collect();
                let covers: Vec<i32> = rows.iter().map(|row| row.cover).filter(|file| *file != 0).collect();
                this.want_files(&covers, cx);
                let bare = rows.iter().filter(|row| row.cover == 0).map(|row| row.id).collect();
                let none = rows.is_empty();
                this.put_sets(first, rows, more, cx);
                if none && more {
                    // One's own ones of all kinds come together.
                    this.more_sets(false, cx);
                }
                bare
            });
            // Some have no picture of their own, so their first sticker is taken.
            for id in bare.unwrap_or_default() {
                let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(id, client).await
                else {
                    continue;
                };
                let Some(file) = set.stickers.iter().find_map(picture).map(|file| file.id) else {
                    continue;
                };
                let goes_on = this.update(cx, |this, cx| {
                    if this.sets.number == number
                        && let Some(row) = this.sets.rows.iter_mut().find(|row| row.id == id)
                    {
                        row.cover = file;
                        this.want_files(&[file], cx);
                        cx.notify();
                    }
                    this.sets.number == number
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn put_sets(&mut self, first: bool, rows: Vec<Row>, more: bool, cx: &mut Context<Self>) {
        let sets = &mut self.sets;
        if first {
            sets.rows.clear();
            sets.pull = None;
        }
        for row in rows {
            if sets.rows.iter().all(|other| other.id != row.id) {
                sets.rows.push(row);
            }
        }
        (sets.loading, sets.more) = (false, more);
        let rows = &sets.rows;
        sets.chosen.retain(|id| rows.iter().any(|row| row.id == *id));
        cx.notify();
    }

    /// Shows a set in a box.
    pub fn present_set(&mut self, set: types::StickerSet, window: &mut Window, cx: &mut Context<Self>) {
        for sticker in &set.stickers {
            if let Some(file) = picture(sticker) {
                self.fetch(file, cx);
            }
        }
        let items = sticker_items(&set.stickers);
        let installed = set.is_installed && !set.is_archived;
        let pack = Pack::of(&set.sticker_type);
        let set = Set { id: set.id, title: set.title, name: set.name, pack, installed, items, owned: set.is_owned, official: set.is_official, order: None };
        self.ask(Dialog::Stickers(set), window, cx);
    }

    fn open_set(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.sets.rows.get(at).cloned() else { return };
        if self.client().is_some() {
            return self.open_set_of(row.id, window, cx);
        }
        let set = Set::made_up(row.id, &row.title, self.sets.pack, row.mine, row.owned);
        self.ask(Dialog::Stickers(set), window, cx);
    }

    /// Shows a set in a box by its number.
    pub fn open_set_of(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let known = self.panel.set_of(id).map(|(pack, part)| (pack, part.title.clone(), part.mine));
            let (pack, title, mine) = known.unwrap_or((Pack::Stickers, "Котики".into(), true));
            let set = Set::made_up(id, &title, pack, mine, false);
            return self.ask(Dialog::Stickers(set), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_sticker_set(id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(StickerSet::StickerSet(set)) => this.present_set(set, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_open_the_set").into(), cx);
                }
            });
        })
        .detach();
    }

    /// Reads the list again if it is on the screen.
    pub fn refresh_sets(&mut self, cx: &mut Context<Self>) {
        if self.client().is_some()
            && self.settings.as_ref().is_some_and(|settings| settings.page() == Page::Stickers)
        {
            self.load_sets_again(cx);
        }
    }

    /// The sets were changed, perhaps on another device: the list on the
    /// screen is written back as a whole when a row is moved. A row that is
    /// being dragged is let go first.
    pub fn sets_moved(&mut self, kind: StickerType, cx: &mut Context<Self>) {
        if self.sets.pack.kind() != kind || self.sets.tab != Tab::Mine {
            return;
        }
        match self.sets.pull.is_some() {
            true => self.sets.stale = true,
            false => self.refresh_sets(cx),
        }
    }

    /// Puts a set at another place of one's own ones.
    fn move_set(&mut self, at: usize, to: usize, cx: &mut Context<Self>) {
        self.sets.menu = None;
        cx.notify();
        if at == to || at.max(to) >= self.sets.rows.len() {
            return;
        }
        let row = self.sets.rows.remove(at);
        self.sets.rows.insert(to, row);
        // The order that the user has made is not changed by what is sent.
        if self.sets.pack == Pack::Stickers && options().dynamic {
            self.change_sticker_options(|options| options.dynamic = false, cx);
            self.notify_user(t("lng_settings_dynamic_pack_order_off").into(), cx);
        }
        let Some(client) = self.client() else { return };
        let ids = self.sets.rows.iter().map(|row| row.id).collect();
        let kind = self.sets.pack.kind();
        cx.spawn(async move |this, cx| {
            let done = functions::reorder_installed_sticker_sets(kind, ids, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.reload_stickers(cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    this.refresh_sets(cx);
                }
            });
        })
        .detach();
    }

    /// Adds sets, puts them away or takes them out for good.
    pub fn change_sets(&mut self, ids: Vec<i64>, change: Change, cx: &mut Context<Self>) {
        self.sets.menu = None;
        self.sets.chosen.clear();
        cx.notify();
        let pack = ids.first().and_then(|id| self.panel.set_of(*id)).map_or(self.sets.pack, |(pack, _)| pack);
        let words = match (change, pack) {
            (Change::Archive, Pack::Masks) => "lng_masks_has_been_archived",
            (Change::Archive, _) => "lng_stickers_has_been_archived",
            (Change::Add, _) => "own_sets_added",
            (Change::Remove, _) => "own_sets_removed",
        };
        let Some(client) = self.client() else {
            match change {
                Change::Add if self.sets.tab == Tab::Popular => {
                    self.sets.rows.iter_mut().filter(|row| ids.contains(&row.id)).for_each(|row| row.mine = true);
                }
                _ => self.sets.rows.retain(|row| !ids.contains(&row.id)),
            }
            self.sets_changed(&ids, change);
            return self.notify_user(t(words).into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let (mut failed, mut done) = (None, Vec::new());
            for id in ids {
                let (keep, archive) = (change == Change::Add, change == Change::Archive);
                match functions::change_sticker_set(id, keep, archive, client).await {
                    Ok(()) => done.push(id),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        failed = Some(error.message);
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                let text = match failed {
                    None => t(words).to_string(),
                    Some(reason) => tf("own_did_not_work", &[("reason", &reason)]),
                };
                this.notify_user(text, cx);
                // The rest comes with UpdateInstalledStickerSets.
                this.sets_changed(&done, change);
                this.refresh_sets(cx);
            });
        })
        .detach();
    }

    fn sets_changed(&mut self, ids: &[i64], change: Change) {
        self.panel.sets_changed(ids, change);
        // The box that has asked for it is still there.
        if let Some(Dialog::Stickers(set)) = self.dialog.as_mut()
            && ids.contains(&set.id)
        {
            set.installed = change == Change::Add;
        }
        let listed = self.open_box(|dialog| match dialog {
            Dialog::AttachedSets(sets) => Some(sets),
            _ => None,
        });
        listed.into_iter().flatten().filter(|set| ids.contains(&set.id)).for_each(|set| set.mine = change == Change::Add);
    }

    /// The link of a set goes to the clipboard.
    pub fn copy_set_link(&mut self, pack: Pack, name: &str, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(pack.link(name)));
        let words = if pack == Pack::Emoji { "lng_stickers_copied_emoji" } else { "lng_stickers_copied" };
        self.notify_user(t(words).into(), cx);
    }

    /// Asks for the chats that a link is sent to: FastShareLink
    pub fn share_sets(&mut self, links: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.sets.menu = None;
        self.ask(Dialog::SendText(Written::new(links.join("\n"), &[])), window, cx);
    }

    /// The part of the page that is no list: FillStickers and FillEmoji
    fn sticker_choices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = options();
        let switch = |id, words, on, change: fn(&mut Options)| {
            toggle(id, t(words), on)
                .on_click(cx.listener(move |this, _, _, cx| this.change_sticker_options(change, cx)))
                .into_any_element()
        };
        let offered = match now.offer {
            Offer::All => "lng_settings_sticker_suggestions_all",
            Offer::Mine => "lng_settings_sticker_suggestions_my",
            Offer::Nobodys => "lng_settings_sticker_suggestions_none",
        };
        vec![
            head(t("lng_switch_stickers")).into_any_element(),
            row("sticker-suggestions", t("lng_settings_sticker_suggestions"), t(offered).into())
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                    this.sets.menu = Some((Menu::Offer, event.position()));
                    cx.notify();
                }))
                .into_any_element(),
            switch("stickers-loop", "lng_settings_loop_stickers", now.loops, |all| all.loops = !all.loops),
            switch("stickers-dynamic", "lng_settings_dynamic_pack_order", now.dynamic, |all| all.dynamic = !all.dynamic),
            note(t("lng_settings_dynamic_pack_order_about")).into_any_element(),
            gap().into_any_element(),
            head(t("lng_switch_emoji")).into_any_element(),
            switch("emoji-large", "lng_settings_large_emoji", now.large, |all| all.large = !all.large),
            switch("emoji-replace", "lng_settings_replace_emojis", now.replace, |all| all.replace = !all.replace),
            switch("emoji-suggest", "lng_settings_suggest_emoji", now.suggest, |all| all.suggest = !all.suggest),
            gap().into_any_element(),
        ]
    }

    pub fn stickers_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sets = &self.sets;
        let mut body = self.sticker_choices(cx);
        let tab = |id: &'static str, words: &'static str, on: bool, pack: Pack, tab: Tab| {
            let fg = c(if on { "windowActiveTextFg" } else { "windowSubTextFg" });
            div()
                .id(id)
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(43.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(div().truncate().child(t(words)))
                .when(on, |el| el.child(div().absolute().left_0().right_0().bottom_0().h(px(2.)).bg(fg)))
                .on_click(cx.listener(move |this, _, _, cx| this.turn_sets(pack, tab, cx)))
        };
        let packs = [
            ("sets-stickers", "lng_switch_stickers", Pack::Stickers),
            ("sets-emoji", "lng_switch_emoji", Pack::Emoji),
            ("sets-masks", "lng_switch_masks", Pack::Masks),
        ];
        let packs = packs.map(|(id, words, pack)| tab(id, words, sets.pack == pack, pack, Tab::Mine));
        let tabs = [
            ("sets-mine", "own_sets_mine", Tab::Mine),
            ("sets-popular", "lng_stickers_featured_tab", Tab::Popular),
            ("sets-archive", "lng_stickers_archived_tab", Tab::Archive),
            ("sets-own", "own_sets_made", Tab::Own),
        ];
        let tabs = tabs
            .into_iter()
            // Telegram has no list of popular masks.
            .filter(|(.., tab)| (sets.pack, *tab) != (Pack::Masks, Tab::Popular))
            .map(|(id, words, to)| tab(id, words, sets.tab == to, sets.pack, to));
        let line = || div().flex_none().flex().px(px(12.)).border_b_1().border_color(c("shadowFg"));
        body.push(line().children(packs).into_any_element());
        body.push(match sets.chosen.is_empty() {
            true => line().children(tabs).into_any_element(),
            false => self.chosen_sets(cx).into_any_element(),
        });
        if matches!(sets.tab, Tab::Mine | Tab::Popular)
            && let Some(find) = &sets.find
            && (sets.tab == Tab::Popular || sets.rows.len() > 1)
        {
            let field = div().flex_1().min_w_0().child(find.clone());
            body.push(
                div()
                    .flex_none()
                    .mx(px(18.))
                    .mt(px(8.))
                    .h(px(33.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded_full()
                    .bg(c("filterInputInactiveBg"))
                    .child(Sign("menu_search", c("menuIconFg")))
                    .child(field)
                    .into_any_element(),
            );
        }
        // Sets are made of still pictures, which only stickers are.
        if sets.tab == Tab::Own && sets.pack == Pack::Stickers {
            body.push(
                plain_row("set-new".to_string())
                    .child(div().text_color(c("windowActiveTextFg")).child(t("lng_sticker_pack_create")))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_stickers(None, window, cx)))
                    .into_any_element(),
            );
        }
        let seen = sets.seen();
        if !seen.is_empty() {
            body.push(self.set_rows(&seen, cx).into_any_element());
        }
        let words = match (sets.loading, seen.is_empty(), sets.query.is_empty()) {
            (true, ..) => "lng_contacts_loading",
            (_, true, true) => "lng_settings_sticker_packs_empty",
            (_, true, false) => "lng_search_messages_none",
            _ if sets.more => {
                body.push(
                    plain_row("sets-more".to_string())
                        .child(div().text_color(c("windowActiveTextFg")).child(t("lng_stories_show_more")))
                        .on_click(cx.listener(|this, _, _, cx| this.more_sets(false, cx)))
                        .into_any_element(),
                );
                return body;
            }
            _ if sets.tab == Tab::Mine => "own_sets_about",
            _ => return body,
        };
        body.push(note(t(words)).pt(px(12.)).into_any_element());
        body
    }

    /// What takes the place of the tabs while sets are chosen: SelectedItems
    fn chosen_sets(&self, cx: &mut Context<Self>) -> Div {
        let (ids, links, removable) = self.sets.picked();
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple("ripple", Some(20.)))
                .child(Sign(name, c("menuIconFg")))
        };
        let count = tn("lng_settings_packs_selected", ids.len() as i64, &[]);
        let ask = |change| {
            let ids = ids.clone();
            cx.listener(move |this, _, window, cx| {
                this.ask_about_stickers(Ask::Change { ids: ids.clone(), title: None, change }, window, cx)
            })
        };
        div()
            .flex_none()
            .h(px(44.))
            .px(px(12.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c("shadowFg"))
            .child(button("sets-clear", "menu_cancel").on_click(cx.listener(|this, _, _, cx| {
                this.sets.chosen.clear();
                cx.notify();
            })))
            .child(div().flex_1().min_w_0().px(px(6.)).truncate().font_weight(FontWeight::SEMIBOLD).child(count))
            .child(button("sets-share", "menu_share").on_click(cx.listener(move |this, _, window, cx| {
                this.share_sets(links.clone(), window, cx)
            })))
            .child(button("sets-archive-all", "menu_archive").on_click(ask(Change::Archive)))
            .when(removable, |el| {
                el.child(button("sets-remove-all", "menu_delete").on_click(ask(Change::Remove)))
            })
    }

    /// The rows of sets, which one's own can be pulled from place to place in
    fn set_rows(&self, seen: &[usize], cx: &mut Context<Self>) -> Div {
        let sets = &self.sets;
        let len = seen.len();
        let movable = sets.tab == Tab::Mine && sets.query.is_empty() && sets.chosen.is_empty() && len > 1;
        let pull = sets.pull.filter(|_| movable);
        let mut rows: Vec<(bool, AnyElement)> = Vec::with_capacity(len);
        for (place, &at) in seen.iter().enumerate() {
            let row = &sets.rows[at];
            let pulled = pull.is_some_and(|pull| pull.at == at && pull.top.is_some());
            let top = pull.map_or(place as f32 * ROW, |pull| pull.row_top(place, len));
            let view = cx.weak_entity();
            let element = self
                .set_row(at, row, cx)
                .absolute()
                .left_0()
                .right_0()
                .when(pulled, |el| el.bg(c("windowBg")).shadow(crate::kit::shadow::layer()))
                .when(movable, |el| {
                    el.on_drag(Pulled, move |_, held, _, cx| {
                        let _ = view.update(cx, |this, _| this.sets.pull = Some(Pull { at, held: held.y, top: None }));
                        cx.new(|_| EmptyView)
                    })
                });
            // The one that is pulled goes with the mouse, and glides when it is let go.
            let ms = if pulled { 1 } else { SHIFT };
            let element = anim::follow(("set-place", row.id as u64), [top], ms, element, |el, [top]| el.top(px(top)));
            rows.push((pulled, element.into_any_element()));
        }
        // It lies over the others.
        rows.sort_by_key(|(pulled, _)| *pulled);
        div()
            .flex_none()
            .relative()
            .mt(px(8.))
            .h(px(len as f32 * ROW))
            .children(rows.into_iter().map(|(_, row)| row))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<Pulled>, _, cx| {
                if let Some(pull) = &mut this.sets.pull {
                    let top = event.event.position.y - event.bounds.top() - pull.held;
                    pull.top = Some(top.as_f32().clamp(-ROW / 2., len as f32 * ROW - ROW / 2.));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_set_row(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_set_row(cx)))
    }

    fn drop_set_row(&mut self, cx: &mut Context<Self>) {
        let Some(pull) = self.sets.pull.take() else { return };
        cx.notify();
        if let Some(top) = pull.top {
            self.move_set(pull.at, place(top, self.sets.rows.len()), cx);
        }
        if std::mem::take(&mut self.sets.stale) {
            self.refresh_sets(cx);
        }
    }

    /// PackRow
    fn set_row(&self, at: usize, row: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let sets = &self.sets;
        let (id, selecting) = (row.id, !sets.chosen.is_empty());
        let chosen = sets.chosen.contains(&id);
        let cover = match self.files.get(&row.cover) {
            Some(path) => img(path.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            None => {
                let name = if sets.pack == Pack::Emoji { "menu_emoji" } else { "menu_stickers" };
                Sign(name, c("menuIconFg")).into_any_element()
            }
        };
        let status = match sets.tab {
            Tab::Own => sets.pack.link(&row.name).replace("https://", ""),
            _ => sets.pack.count(row.size),
        };
        let edit = (sets.tab == Tab::Mine && row.owned && !selecting).then(|| {
            // stickersRowEdit
            div()
                .flex_none()
                .h(px(15.))
                .px(px(6.))
                .rounded_full()
                .bg(c("windowBgRipple"))
                .text_color(c("windowSubTextFg"))
                .text_size(px(11.))
                .line_height(px(15.))
                .child(t("lng_stickers_creator_badge"))
        });
        let action = match sets.tab {
            _ if selecting => None,
            Tab::Mine | Tab::Own => Some(
                div()
                    .id(("set-menu", at))
                    .flex_none()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Sign("title_menu_dots", c("menuIconFg")))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.sets.menu = Some((Menu::Set(at), event.position()));
                        cx.notify();
                    })),
            ),
            Tab::Popular | Tab::Archive => {
                let words = if row.mine { "lng_box_remove" } else { "lng_stickers_featured_add" };
                let change = if row.mine { Change::Remove } else { Change::Add };
                Some(round_button(("set-add", at), t(words), row.mine).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.change_sets(vec![id], change, cx)
                })))
            }
        };
        plain_row(format!("sticker-set-{id}"))
            .h(px(ROW))
            .py_0()
            .pl(px(18.))
            .pr(px(if sets.tab == Tab::Mine || sets.tab == Tab::Own { 12. } else { 22. }))
            .child(
                div()
                    .flex_none()
                    .relative()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(cover)
                    .when(selecting, |el| el.child(div().absolute().left(px(20.)).top(px(18.)).child(tick(chosen)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&row.title)),
                            )
                            .children(edit),
                    )
                    .child(div().truncate().text_color(c("windowSubTextFg")).child(status)),
            )
            .children(action)
            .on_click(cx.listener(move |this, _, window, cx| match selecting {
                true => this.pick_set(id, cx),
                false => this.open_set(at, window, cx),
            }))
            .when(matches!(sets.tab, Tab::Mine | Tab::Own) && !selecting, |el| {
                el.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        this.sets.menu = Some((Menu::Set(at), event.position));
                        cx.notify();
                    }),
                )
            })
    }

    fn pick_set(&mut self, id: i64, cx: &mut Context<Self>) {
        let chosen = &mut self.sets.chosen;
        match chosen.iter().position(|other| *other == id) {
            Some(at) => drop(chosen.remove(at)),
            None => chosen.push(id),
        }
        self.sets.menu = None;
        cx.notify();
    }

    pub fn render_set_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (menu, place) = self.sets.menu?;
        let items = match menu {
            Menu::Set(at) => self.set_menu(at, scale, cx)?,
            Menu::Box => self.set_box_menu(None, scale, cx)?,
            Menu::Sticker(at) => self.set_box_menu(Some(at), scale, cx)?,
            Menu::Part(id) => self.set_part_menu(id, scale, cx)?,
            Menu::Status(id) => self.status_menu(id, scale, cx),
            Menu::Offer => {
                let offers = [
                    ("offer-all", "lng_settings_sticker_suggestions_all", Offer::All),
                    ("offer-mine", "lng_settings_sticker_suggestions_my", Offer::Mine),
                    ("offer-none", "lng_settings_sticker_suggestions_none", Offer::Nobodys),
                ];
                let now = options().offer;
                let item = |(id, words, offer)| {
                    let mark = icon("player_player_check", c("windowActiveTextFg"), scale);
                    let mark = (offer == now).then(|| mark.absolute().left(px(15.)).top(px(5.)));
                    div()
                        .id(id)
                        .relative()
                        .pl(px(54.))
                        .pr(px(17.))
                        .py(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .child(anim::ripple("ripple", None))
                        .children(mark)
                        .child(t(words))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sets.menu = None;
                            this.change_sticker_options(|options| options.offer = offer, cx)
                        }))
                };
                offers.map(item).into()
            }
        };
        let view = cx.weak_entity();
        Some(popup(place, items, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.sets.menu = None;
                cx.notify();
            });
        }))
    }

    /// PackList::showMenu
    fn set_menu(&self, at: usize, scale: f32, cx: &mut Context<Self>) -> Option<Vec<Stateful<Div>>> {
        let (sets, row) = (&self.sets, self.sets.rows.get(at)?);
        let (id, pack, count) = (row.id, sets.pack, sets.rows.len());
        let mut items: Vec<Stateful<Div>> = Vec::new();
        let own = sets.tab == Tab::Own;
        let set = (row.name.clone(), row.title.clone());
        if own && pack == Pack::Stickers {
            let set = set.clone();
            items.push(entry("set-grow", "menu_add", "lng_context_pack_add", scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.sets.menu = None;
                    this.pick_stickers(Some(set.clone()), window, cx);
                },
            )));
        }
        if own {
            let (name, title) = set.clone();
            items.push(entry("set-name", "menu_edit", "lng_stickers_context_edit_name", scale).on_click(
                cx.listener(move |this, _, window, cx| this.ask_set_name(name.clone(), title.clone(), window, cx)),
            ));
        }
        let (name, link) = (row.name.clone(), pack.link(&row.name));
        items.push(entry("set-link", "menu_copy", "lng_context_copy_link", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.sets.menu = None;
                this.copy_set_link(pack, &name, cx);
            },
        )));
        items.push(entry("set-share", "menu_share", "lng_chat_link_share", scale).on_click(cx.listener(
            move |this, _, window, cx| this.share_sets(vec![link.clone()], window, cx),
        )));
        if own {
            let (name, _) = set;
            items.push(
                entry("set-drop", "menu_delete", "lng_stickers_context_delete_pack_everyone", scale)
                    .text_color(c("attentionButtonFg"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_drop_set(name.clone(), window, cx)
                    })),
            );
            return Some(items);
        }
        items.push(
            entry("set-select", "menu_select", "lng_context_select_msg", scale)
                .on_click(cx.listener(move |this, _, _, cx| this.pick_set(id, cx))),
        );
        let moves = [
            ("set-up", "menu_move_up", "own_sets_up", at.checked_sub(1)),
            ("set-down", "menu_move_down", "own_sets_down", Some(at + 1).filter(|to| *to < count)),
        ];
        for (id, name, words, to) in moves {
            if let Some(to) = to {
                items.push(
                    menu_item(id, name, t(words), scale)
                        .on_click(cx.listener(move |this, _, _, cx| this.move_set(at, to, cx))),
                );
            }
        }
        items.push(
            entry("set-archive", "menu_archive", "lng_archived_add", scale)
                .on_click(cx.listener(move |this, _, _, cx| this.change_sets(vec![id], Change::Archive, cx))),
        );
        if !row.official {
            let title = Some(row.title.clone());
            items.push(
                entry("set-remove", "menu_delete", "lng_box_remove", scale)
                    .text_color(c("attentionButtonFg"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let ask = Ask::Change { ids: vec![id], title: title.clone(), change: Change::Remove };
                        this.ask_about_stickers(ask, window, cx)
                    })),
            );
        }
        Some(items)
    }
}

/// An entry of a menu by the key of its words
pub fn entry(id: &'static str, name: &'static str, key: &'static str, scale: f32) -> Stateful<Div> {
    menu_item(id, name, t(key), scale)
}

/// sendBoxFileSelectCheck: a round mark on the picture of a set
fn tick(on: bool) -> Div {
    let circle = div().size(px(18.)).rounded_full().border_2().border_color(c("windowBg"));
    let circle = circle.flex().items_center().justify_center();
    match on {
        true => circle.bg(c("boxTextFgGood")).child(Sign("default_checkbox_check", c("windowBg"))),
        false => circle.bg(c("windowBgRipple")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pulled_row_makes_the_others_give_way() {
        // The second of four is pulled over the third.
        let pull = Pull { at: 1, held: px(5.), top: Some(1.6 * ROW) };
        assert_eq!([0, 1, 2, 3].map(|at| (pull.row_top(at, 4) / ROW * 10.).round()), [0., 16., 10., 30.]);
        // Above the first one it takes its place, and not one before it.
        let pull = Pull { at: 2, held: px(5.), top: Some(-20.) };
        assert_eq!([0, 1, 3].map(|at| pull.row_top(at, 4) / ROW), [1., 2., 3.]);
        assert_eq!((place(-20., 4), place(9. * ROW, 4), place(10., 0)), (0, 3, 0));
        // Until it moves everything stays.
        assert_eq!(Pull { at: 1, held: px(0.), top: None }.row_top(2, 4), 2. * ROW);
    }

    #[test]
    fn sets_are_looked_for_by_title_and_name() {
        let mut sets = Sets { rows: demo(Pack::Stickers, Tab::Mine, 0), ..Sets::default() };
        assert_eq!(sets.seen().len(), sets.rows.len());
        sets.query = "КОТ".into();
        assert_eq!(sets.seen(), [0]);
        sets.query = "primer_2".into();
        assert_eq!(sets.rows[sets.seen()[0]].id, 2);
        // Telegram looks for popular ones by itself.
        sets.tab = Tab::Popular;
        assert_eq!(sets.seen().len(), sets.rows.len());
        assert_eq!(Pack::Emoji.link("a"), "https://t.me/addemoji/a");
        // An official set goes to the archive but is not removed.
        sets.chosen = vec![8, 1];
        assert_eq!(sets.picked(), (vec![1, 8], vec![Pack::Masks.link("primer_1"), Pack::Masks.link("primer_8")], false));
    }
}
