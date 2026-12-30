//! Stickers, emoji and pictures from the clipboard on a photo.
//! stickers_panel_controller.cpp, scene_item_sticker.cpp and
//! scene_item_image.cpp of Telegram Desktop.

use super::{Editor, draw, scene::Body};
use crate::{
    kit::{anim, emoji, icons::icon, input::{InputEvent, TextInput}, lang::t, theme::c},
    media::motion,
    stickers::{
        panel::{EMOJI_COLUMNS, INNER, StickerRow},
        panel_find::{Row, langs, made_up_custom, nothing, want},
        sets::cover,
    },
    telegram::{
        model::{StickerItem, demo_stickers, fit},
        td::sticker_items,
    },
};
use anyhow::{Result, anyhow, ensure};
use gpui::{
    ClipboardEntry, Context, Div, Entity, Focusable, FontWeight, ListAlignment, ListOffset, ListState, ObjectFit, RenderImage,
    ScrollHandle, Stateful, Subscription, Window, div, img, list, prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::{cell::Cell, io::Cursor, path::PathBuf, rc::Rc, sync::Arc, time::Duration};
use tdlib_rs::{
    enums::{EmojiKeywords, StickerSet, StickerSets, StickerType, Stickers},
    functions,
};

pub const WIDTH: f32 = 345.; // emojiPanWidth
const HEIGHT: f32 = 278.; // emojiPanMinHeight
const TABS: f32 = 43.; // defaultTabsSlider
const COLUMNS: usize = 5; // stickerPanWidthMin 64
/// kStickerSideSize
const SIDE: f32 = 512.;
/// kSearchRequestDelay
const PAUSE: Duration = Duration::from_millis(400);
/// footer, iconWidth and iconArea
const FOOTER: f32 = 36.;
const STEP: f32 = 30.;
const AREA: f32 = 28.;
/// The signs and the names of the categories of emoji
const CATEGORIES: [(&str, &str); 8] = [
    ("emoji_emoji_recent", "lng_recent_stickers"),
    ("emoji_emoji_smile", "lng_emoji_category1"),
    ("emoji_emoji_nature", "lng_emoji_category2"),
    ("emoji_emoji_food", "lng_emoji_category3"),
    ("emoji_emoji_activities", "lng_emoji_category4"),
    ("emoji_emoji_travel", "lng_emoji_category5"),
    ("emoji_emoji_objects", "lng_emoji_category6"),
    ("emoji_emoji_love", "lng_emoji_category7"),
];
/// ponytail: a pasted picture is written into the drawing anew with every
/// change of the scene, so it is kept no larger than this.
const LARGEST: u32 = 1280;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Stickers,
    Masks,
    Emoji,
}

impl Tab {
    fn kind(self) -> StickerType {
        match self {
            Self::Stickers => StickerType::Regular,
            Self::Masks => StickerType::Mask,
            Self::Emoji => StickerType::CustomEmoji,
        }
    }
}

/// What stands for a part of a list in the strip below it
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sign {
    Icon(&'static str),
    /// The file of the picture of a set
    Cover(i32),
}

/// A row of any of the lists
#[derive(Clone)]
enum Line {
    Header(String),
    Stickers(Vec<StickerItem>),
    Faces(Vec<u16>),
    Custom(Vec<StickerItem>),
}

impl Row for Line {
    fn files(&self) -> Vec<i32> {
        match self {
            Self::Stickers(cells) | Self::Custom(cells) => StickerRow::Cells(cells.clone()).files(),
            _ => Vec::new(),
        }
    }
}

/// A list with its parts: where each begins, and the sign of it
struct Shelf {
    rows: Rc<Vec<Line>>,
    list: ListState,
    heads: Vec<(usize, Sign)>,
}

impl Default for Shelf {
    fn default() -> Self {
        Self { rows: Rc::default(), list: ListState::new(0, ListAlignment::Top, px(200.)), heads: Vec::new() }
    }
}

impl Shelf {
    fn add(&mut self, sign: Sign, rows: Vec<Line>) {
        let before = self.rows.len();
        if rows.is_empty() {
            return;
        }
        self.heads.push((before, sign));
        self.list.splice(before..before, rows.len());
        Rc::make_mut(&mut self.rows).extend(rows);
    }

    /// The part that the row at the top belongs to
    fn at(&self) -> usize {
        let top = self.list.logical_scroll_top().item_ix;
        self.heads.iter().rposition(|(row, _)| *row <= top).unwrap_or(0)
    }
}

/// The rows of a set
fn lines(tab: Tab, title: String, items: &[StickerItem]) -> Vec<Line> {
    if items.is_empty() {
        return Vec::new();
    }
    let rows: Vec<Line> = match tab {
        Tab::Emoji => items.chunks(EMOJI_COLUMNS).map(|row| Line::Custom(row.to_vec())).collect(),
        _ => items.chunks(COLUMNS).map(|row| Line::Stickers(row.to_vec())).collect(),
    };
    std::iter::once(Line::Header(title)).chain(rows).collect()
}

/// The usual emoji of a part
fn faces(title: String, found: &[u16]) -> Vec<Line> {
    if found.is_empty() {
        return Vec::new();
    }
    let rows = found.chunks(EMOJI_COLUMNS).map(|row| Line::Faces(row.to_vec()));
    std::iter::once(Line::Header(title)).chain(rows).collect()
}

/// What can be put on the photo
pub struct Picker {
    asked: bool,
    tab: Tab,
    /// The stickers, the masks and the emoji
    shelves: [Shelf; 3],
    /// The field of the search, what was looked for last and what was found
    find: Option<(Entity<TextInput>, Subscription)>,
    number: u64,
    waits: bool,
    found: Option<Shelf>,
    strip: ScrollHandle,
    /// The part whose sign the strip has been scrolled to
    shown: Cell<Option<(Tab, usize)>>,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            asked: false,
            tab: Tab::Stickers,
            shelves: Default::default(),
            find: None,
            number: 0,
            waits: false,
            found: None,
            strip: ScrollHandle::new(),
            shown: Cell::new(None),
        }
    }
}

/// Looks for words or for an emoji among the stickers, the masks or the emoji.
async fn look(tab: Tab, query: String, client: i32) -> Shelf {
    let mut shelf = Shelf::default();
    let signs = emoji::isolated(&query).is_some();
    if !signs && tab != Tab::Emoji {
        // A word also finds the sets by their names.
        let sets = functions::search_installed_sticker_sets(tab.kind(), query.clone(), 5, client).await;
        for info in sets.map_or(Vec::new(), |StickerSets::StickerSets(found)| found.sets) {
            if let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(info.id, client).await {
                shelf.add(Sign::Cover(0), lines(tab, set.title, &sticker_items(&set.stickers)));
            }
        }
    }
    if !signs && tab == Tab::Emoji {
        let words = functions::search_emojis(query.clone(), langs(), client).await;
        let mut all: Vec<u16> = Vec::new();
        for word in words.map_or(Vec::new(), |EmojiKeywords::EmojiKeywords(found)| found.emoji_keywords) {
            if let Some([index]) = emoji::isolated(&word.emoji).as_deref()
                && !all.contains(index)
            {
                all.push(*index);
            }
        }
        shelf.add(Sign::Cover(0), faces(t("own_found").into(), &all));
    }
    let (sign, words) = if signs { (query, String::new()) } else { (String::new(), query) };
    let mut found = Vec::new();
    if signs {
        // The user's own ones come first.
        found.push(functions::get_stickers(tab.kind(), sign.clone(), 100, 0, client).await);
    }
    found.push(functions::search_stickers(tab.kind(), sign, words, langs(), 0, 100, client).await);
    let mut all: Vec<StickerItem> = Vec::new();
    for Stickers::Stickers(some) in found.into_iter().flatten() {
        let new = sticker_items(&some.stickers).into_iter().filter(|new| all.iter().all(|old| old.file != new.file));
        all.extend(new.collect::<Vec<_>>());
    }
    shelf.add(Sign::Cover(0), lines(tab, t("own_found").into(), &all));
    shelf
}

/// The same without an account
fn look_made_up(tab: Tab, query: &str) -> Shelf {
    let mut shelf = Shelf::default();
    if "кот".starts_with(query) {
        let items = if tab == Tab::Emoji { made_up_custom() } else { demo_stickers() };
        shelf.add(Sign::Cover(0), lines(tab, t("own_found").into(), &items));
    }
    shelf
}

/// A picture as it is to be seen, with its transparency
fn read_picture(bytes: Vec<u8>) -> Result<RgbaImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    if picture.width().max(picture.height()) > LARGEST {
        picture = picture.thumbnail(LARGEST, LARGEST);
    }
    Ok(picture.to_rgba8())
}

/// A frame of a moving sticker, or an emoji
fn read_frame(frame: &RenderImage) -> Result<RgbaImage> {
    motion::rgba(frame).ok_or_else(|| anyhow!("no pixels"))
}

/// A sticker that has been downloaded
enum Found {
    File(PathBuf),
    Frame(Arc<RenderImage>),
}

impl Editor {
    /// Asks for the stickers when they are looked at for the first time.
    pub(super) fn stickers_ask(&mut self, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade().filter(|_| !self.picker.asked) else { return };
        self.picker.asked = true;
        let recent = owner.read(cx).recent_emoji();
        let parts = std::iter::once(&recent[..]).chain(emoji::categories().iter().map(|all| &all[..]));
        for ((sign, title), found) in CATEGORIES.iter().zip(parts) {
            self.picker.shelves[Tab::Emoji as usize].add(Sign::Icon(sign), faces(t(title).into(), found));
        }
        let find = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
        let heard = cx.subscribe(&find, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                this.picker_find(cx);
            }
        });
        self.picker.find = Some((find, heard));
        let Some(client) = owner.read(cx).client() else {
            let mut add = |tab: Tab, sign, title: &str, items: &[StickerItem]| {
                self.picker.shelves[tab as usize].add(sign, lines(tab, title.into(), items));
            };
            add(Tab::Masks, Sign::Cover(2), "Котики", &demo_stickers()[..2]);
            add(Tab::Emoji, Sign::Cover(2), "Котики", &made_up_custom());
            add(Tab::Stickers, Sign::Icon("emoji_emoji_recent"), t("lng_recent_stickers"), &demo_stickers());
            for number in 1..=14 {
                add(Tab::Stickers, Sign::Cover(2), &format!("Набор {number}"), &vec![demo_stickers(); 5].concat());
            }
            return;
        };
        // ponytail: the same as `Rustgram::panel_load`, because the rows of
        // the panel in the chat are closed to other modules.
        cx.spawn(async move |this, cx| {
            let mut add = |tab: Tab, sign: Sign, title: String, stickers: &[_]| {
                let items = sticker_items(stickers);
                this.update(cx, |this, cx| {
                    let sign = match (sign, items.first()) {
                        (Sign::Cover(0), Some(first)) => Sign::Cover(first.thumbnail),
                        (sign, _) => sign,
                    };
                    this.picker.shelves[tab as usize].add(sign, lines(tab, title, &items));
                    cx.notify();
                })
            };
            let own = Sign::Icon("emoji_emoji_recent");
            if let Ok(Stickers::Stickers(kept)) = functions::get_favorite_stickers(client).await {
                add(Tab::Stickers, own, t("lng_mac_touchbar_favorite_stickers").into(), &kept.stickers)?;
            }
            for tab in [Tab::Stickers, Tab::Masks, Tab::Emoji] {
                if tab != Tab::Emoji
                    && let Ok(Stickers::Stickers(recent)) = functions::get_recent_stickers(tab == Tab::Masks, client).await
                {
                    add(tab, own, t("lng_recent_stickers").into(), &recent.stickers)?;
                }
                let sets = functions::get_installed_sticker_sets(tab.kind(), client).await;
                let Ok(StickerSets::StickerSets(sets)) = sets else {
                    return this.update(cx, |this, _| this.picker = Picker::default());
                };
                for info in sets.sets {
                    if let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(info.id, client).await {
                        add(tab, Sign::Cover(cover(&info)), set.title.clone(), &set.stickers)?;
                    }
                }
            }
            Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Whether the keys go to the field of the search
    pub(super) fn picker_typed(&self, window: &Window, cx: &gpui::App) -> bool {
        self.picker.find.as_ref().is_some_and(|(find, _)| find.focus_handle(cx).contains_focused(window, cx))
    }

    /// Esc in the field: the words go first, and the panel after them.
    pub(super) fn picker_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.picker.find.as_ref().map(|(find, _)| find).filter(|find| !find.read(cx).text().is_empty()) {
            Some(find) => find.clone().update(cx, |find, cx| find.set("", cx)),
            None => {
                self.menu = None;
                window.focus(&self.focus, cx);
            }
        }
        cx.notify();
    }

    /// Looks for what the field says in the open tab.
    fn picker_find(&mut self, cx: &mut Context<Self>) {
        let Some((find, _)) = &self.picker.find else { return };
        let query = find.read(cx).text().trim().to_lowercase();
        self.picker.number += 1;
        self.picker.waits = !query.is_empty();
        cx.notify();
        if query.is_empty() {
            self.picker.found = None;
            return;
        }
        let (tab, number) = (self.picker.tab, self.picker.number);
        let Some(client) = self.owner.read_with(cx, |app, _| app.client()).ok().flatten() else {
            (self.picker.found, self.picker.waits) = (Some(look_made_up(tab, &query)), false);
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            if !this.read_with(cx, |this, _| this.picker.number == number).unwrap_or(false) {
                return;
            }
            let found = look(tab, query, client).await;
            let _ = this.update(cx, |this, cx| {
                if this.picker.number == number {
                    (this.picker.found, this.picker.waits) = (Some(found), false);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The signs of the parts of a list, which bring one to them
    fn picker_strip(&self, shelf: &Shelf, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (at, tab) = (shelf.at(), self.picker.tab);
        if self.picker.shown.replace(Some((tab, at))) != Some((tab, at)) {
            self.picker.strip.scroll_to_item(at);
        }
        let files = self.owner.read_with(cx, |app, _| app.files.clone()).unwrap_or_default();
        let covers = shelf.heads.iter().filter_map(|(_, sign)| match sign {
            Sign::Cover(file) if *file != 0 && !files.contains_key(file) => Some(*file),
            _ => None,
        });
        let missing: Vec<i32> = covers.collect();
        if !missing.is_empty() {
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |app, cx| app.want_files(&missing, cx));
            });
        }
        let cells = shelf.heads.iter().enumerate().map(|(number, &(row, sign))| {
            let color = c(if number == at { "mediaviewTextLinkFg" } else { "groupCallMemberNotJoinedStatus" });
            let picture = match sign {
                Sign::Icon(name) => icon(name, color, scale).into_any_element(),
                Sign::Cover(file) => match files.get(&file) {
                    Some(path) => img(path.clone()).size(px(AREA)).object_fit(ObjectFit::Contain).into_any_element(),
                    None => icon("menu_stickers", color, scale).into_any_element(),
                },
            };
            let list = shelf.list.clone();
            let place = div().size(px(AREA)).rounded(px(8.)).flex().items_center().justify_center();
            div()
                .id(("editor-part", number))
                .flex_none()
                .w(px(STEP))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(place.when(number == at, |el| el.bg(c("groupCallMenuBgOver"))).child(picture))
                .on_click(cx.listener(move |_, _, _, cx| {
                    list.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
                    cx.notify();
                }))
        });
        let strip = div().id("editor-strip").flex_none().h(px(FOOTER)).px(px(3.)).flex();
        strip.overflow_x_scroll().track_scroll(&self.picker.strip).children(cells)
    }

    /// The field over the lists: storiesEmojiTabbedSearch
    fn picker_field(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (find, _) = self.picker.find.as_ref()?;
        let focus = find.focus_handle(cx);
        let sign = icon("emoji_emoji_search_input", c("groupCallMemberNotJoinedStatus"), scale);
        let cancel = (!find.read(cx).text().is_empty()).then(|| {
            let cross = icon("dialogs_cancel_search", c("groupCallMemberNotJoinedStatus"), scale);
            let find = find.clone();
            div().id("editor-find-clear").flex_none().cursor_pointer().child(cross).on_click(move |_, _, cx| {
                find.update(cx, |find, cx| find.set("", cx));
            })
        });
        let field = div().id("editor-find").flex_none().h(px(33.)).mx(px(12.)).mt(px(8.)).px(px(6.)).rounded_full();
        let field = field.flex().items_center().gap(px(4.)).bg(c("groupCallMenuBgOver")).cursor_text();
        let field = field.text_size(px(13.)).line_height(px(18.)).text_color(c("groupCallMembersFg"));
        let field = field.on_click(move |_, window, cx| window.focus(&focus, cx));
        Some(field.child(sign).child(div().flex_1().min_w_0().child(find.clone())).children(cancel))
    }

    /// Puts a picture in the middle of the photo once it has been read. Its
    /// width is a part of the shorter side: itemBaseData.
    fn picture_put(&mut self, part: f32, read: impl FnOnce() -> Result<RgbaImage> + Send + 'static, cx: &mut Context<Self>) {
        let work = cx.background_executor().spawn(async move {
            let picture = read()?;
            let (w, h) = picture.dimensions();
            ensure!(w > 0 && h > 0, "an empty picture");
            Ok((h as f32 / w as f32, draw::png(&picture)))
        });
        let ticket = self.coming.clone();
        cx.spawn(async move |this, cx| {
            let ready = work.await;
            let _ = this.update(cx, |this, cx| {
                // The painting has been cancelled.
                if !Rc::ptr_eq(&this.coming, &ticket) {
                    return;
                }
                drop(ticket);
                cx.notify();
                match ready {
                    Ok((ratio, png)) if this.paints => {
                        this.words_done(true, cx);
                        let width = this.size.0.min(this.size.1) * part;
                        this.put((width, width * ratio), Body::Picture(png.into()));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        eprintln!("photo editor: {error:#}");
                        let _ = this.owner.update(cx, |app, cx| app.notify_user(t("own_editor_failed").into(), cx));
                    }
                }
            });
        })
        .detach();
    }

    fn emoji_put(&mut self, index: u16, cx: &mut Context<Self>) {
        self.menu = None;
        self.picture_put(0.25, move || read_frame(&emoji::sprite(index, 72., 1.)), cx);
        cx.notify();
    }

    fn sticker_put(&mut self, item: StickerItem, cx: &mut Context<Self>) {
        self.menu = None;
        let ticket = self.coming.clone();
        cx.notify();
        let owner = self.owner.clone();
        cx.spawn(async move |this, cx| {
            // It may still be on its way: about ten seconds for that.
            for _ in 0..200 {
                let found = owner.update(cx, |app, cx| {
                    app.want_files(&[item.file], cx);
                    let path = app.files.get(&item.file)?;
                    match item.animated {
                        // The first frame that comes: a photo does not move.
                        true => app.motions.show(item.file, path, fit(item.width, item.height, SIDE, SIDE)).map(Found::Frame),
                        false => Some(Found::File(path.clone())),
                    }
                });
                match found {
                    Err(_) => return,
                    Ok(None) => cx.background_executor().timer(Duration::from_millis(50)).await,
                    Ok(Some(found)) => {
                        let read = move || match found {
                            Found::File(path) => read_picture(std::fs::read(path)?),
                            Found::Frame(frame) => read_frame(&frame),
                        };
                        let _ = this.update(cx, |this, cx| {
                            if Rc::ptr_eq(&this.coming, &ticket) {
                                this.picture_put(0.5, read, cx);
                            }
                        });
                        return;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                if Rc::ptr_eq(&this.coming, &ticket) {
                    drop(ticket);
                    let _ = this.owner.update(cx, |app, cx| app.notify_user(t("own_could_not_download_the").into(), cx));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// handleMimeData: a picture, or one file with a picture
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let entries = cx.read_from_clipboard().map(|item| item.into_entries().collect::<Vec<_>>()).unwrap_or_default();
        for entry in entries {
            match entry {
                ClipboardEntry::Image(image) => return self.picture_put(0.5, move || read_picture(image.bytes), cx),
                ClipboardEntry::ExternalPaths(paths) => {
                    if let [path] = paths.paths() {
                        let path = path.clone();
                        return self.picture_put(0.5, move || read_picture(std::fs::read(path)?), cx);
                    }
                }
                ClipboardEntry::String(_) => {}
            }
        }
    }

    /// The panel with stickers and emoji: mediaviewEmojiPan
    pub(super) fn picker_rows(&self, scale: f32, room: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let picker = &self.picker;
        let tab = |tab: Tab, id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let (own, active) = (tab, picker.tab == tab);
            let line = anim::tab_line("editor-picker", own as u64, active, "mediaviewTextLinkFg");
            let line = line.absolute().left_0().right_0().bottom_0().h(px(3.));
            let tab = div().id(id).flex_1().h(px(TABS)).flex().justify_center().pt(px(12.)).cursor_pointer();
            let tab = tab.font_weight(FontWeight::SEMIBOLD);
            let tab = tab.text_color(c(if active { "mediaviewTextLinkFg" } else { "groupCallMemberNotJoinedStatus" }));
            tab.child(div().relative().h_full().child(label).child(line)).on_click(cx.listener(move |this, _, _, cx| {
                this.picker.tab = own;
                this.picker.found = None;
                this.picker_find(cx);
            }))
        };
        let shelf = picker.found.as_ref().unwrap_or(&picker.shelves[picker.tab as usize]);
        let (this, owner, lines) = (cx.weak_entity(), self.owner.clone(), shelf.rows.clone());
        let rows = list(shelf.list.clone(), move |at, _, cx| {
            let Some(app) = owner.upgrade() else { return div().into_any_element() };
            let (files, motions) = (app.read(cx).files.clone(), app.read(cx).motions.clone());
            want(lines.get(at), &files, &owner, cx);
            // A sticker or an emoji of a set, in a cell and with the room for it
            let one = |id: &'static str, number: usize, item: &StickerItem, (wide, high): (f32, f32), inside: f32| {
                let (w, h) = fit(item.width, item.height, inside, inside);
                let moving = files.get(&item.file).filter(|_| item.animated);
                let frame = moving.and_then(|path| motions.show(item.file, path, (w * scale, h * scale)));
                let picture = match frame {
                    Some(frame) => Some(img(frame)),
                    None => files.get(&item.thumbnail).map(|path| img(path.clone())),
                };
                let (this, item) = (this.clone(), item.clone());
                let cell = cell((id, (at * EMOJI_COLUMNS + number) as u64), wide, high);
                cell.children(picture.map(|picture| picture.w(px(w)).h(px(h)))).on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.sticker_put(item.clone(), cx));
                })
            };
            let row = div().flex();
            let (side, small) = (INNER / COLUMNS as f32, (INNER / EMOJI_COLUMNS as f32, 36.));
            match lines.get(at) {
                None => row.into_any_element(),
                Some(Line::Header(name)) => header(name).into_any_element(),
                Some(Line::Stickers(cells)) => {
                    let cells = cells.iter().enumerate();
                    row.children(cells.map(|(n, item)| one("editor-sticker", n, item, (side, side), side - 8.))).into_any_element()
                }
                Some(Line::Custom(cells)) => {
                    let cells = cells.iter().enumerate();
                    row.children(cells.map(|(n, item)| one("editor-custom", n, item, small, 24.))).into_any_element()
                }
                Some(Line::Faces(cells)) => {
                    let cells = cells.iter().enumerate().map(|(n, &index)| {
                        let this = this.clone();
                        let cell = cell(("editor-emoji", (at * EMOJI_COLUMNS + n) as u64), small.0, small.1);
                        cell.child(emoji::picture(index, 24., scale)).on_click(move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| this.emoji_put(index, cx));
                        })
                    });
                    row.children(cells).into_any_element()
                }
            }
        });
        let bar = crate::kit::scroll::list_bar(&shelf.list).emoji().outside(11.);
        let empty = shelf.rows.is_empty().then(|| match (picker.waits, picker.found.is_some(), picker.tab) {
            (true, ..) => "lng_contacts_loading",
            (_, true, Tab::Emoji) => "lng_emoji_nothing_found",
            (_, true, _) => "lng_stickers_nothing_found",
            _ => "lng_contacts_loading",
        });
        let rows = match empty {
            Some(words) => nothing(t(words)).text_color(c("groupCallMemberNotJoinedStatus")),
            None => div().size_full().child(rows.size_full()).child(bar),
        };
        let strip = (picker.found.is_none() && !shelf.heads.is_empty()).then(|| self.picker_strip(shelf, scale, cx));
        let tabs = div().flex_none().flex().border_b_1().border_color(c("groupCallMenuBgOver"));
        let tabs = tabs.child(tab(Tab::Stickers, "editor-tab-stickers", t("lng_switch_stickers"), cx));
        let tabs = tabs.child(tab(Tab::Masks, "editor-tab-masks", t("lng_switch_masks"), cx));
        let tabs = tabs.child(tab(Tab::Emoji, "editor-tab-emoji", t("lng_switch_emoji"), cx));
        let body = div().id("editor-picker").w(px(WIDTH)).h(px(room.clamp(HEIGHT / 2., HEIGHT))).flex().flex_col();
        let body = body.on_scroll(|_, _, cx| cx.stop_propagation());
        let field = self.picker_field(scale, cx);
        let rows = div().flex_1().min_h_0().pl(px(14.)).pr(px(11.)).child(rows);
        vec![body.child(tabs).children(field).child(rows).children(strip)]
    }
}

fn header(name: &str) -> Div {
    let header = div().h(px(33.)).pl(px(7.)).pt(px(10.)).truncate().font_weight(FontWeight::SEMIBOLD);
    header.text_color(c("groupCallMemberNotJoinedStatus")).child(emoji::text(name))
}

fn cell(id: (&'static str, u64), w: f32, h: f32) -> Stateful<Div> {
    let cell = div().id(id).w(px(w)).h(px(h)).flex().items_center().justify_center().rounded(px(8.));
    cell.cursor_pointer().hover(|s| s.bg(c("groupCallMenuBgOver")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_begins_with_its_head() {
        let mut shelf = Shelf::default();
        shelf.add(Sign::Cover(1), lines(Tab::Stickers, "a".into(), &vec![demo_stickers(); 3].concat()));
        // A set without anything has no part.
        shelf.add(Sign::Cover(2), lines(Tab::Stickers, "b".into(), &[]));
        shelf.add(Sign::Cover(3), faces("c".into(), &[1, 2, 3]));
        assert_eq!(shelf.heads[0], (0, Sign::Cover(1)));
        let (row, sign) = shelf.heads[1];
        assert!(sign == Sign::Cover(3) && matches!(&shelf.rows[row], Line::Header(name) if name == "c"));
        assert_eq!((shelf.rows.len(), shelf.list.item_count()), (row + 2, row + 2));
        shelf.list.scroll_to(ListOffset { item_ix: row + 1, offset_in_item: px(0.) });
        assert_eq!(shelf.at(), 1);
    }
}
