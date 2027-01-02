//! Looking for emoji, stickers and GIFs in the panel, and the GIFs in it.

use crate::kit::lang::say;
use crate::{
    kit::emoji,
    kit::lang::{self, t},
    telegram::model::{Media, StickerItem},
    stickers::{
        ask::Ask,
        footer::{Kind, Part},
        moods::PREMIUM,
        panel::{EMOJI_COLUMNS, EmojiMenu, EmojiRow, INNER, StickerRow, Tab, add_rows, held},
        preview::Look,
        sets::{Pack, entry},
    },
    telegram::{td, written::Written},
    ui::{Files, Rustgram, popup},
};
use gpui::{AnyElement, ClipboardItem, Context, Div, Stateful, WeakEntity, div, img, prelude::*, px};
use std::{rc::Rc, time::Duration};
use tdlib_rs::{
    enums::{
        Animations, Chat, ChatType, EmojiKeywords, InlineQueryResult, InlineQueryResults,
        InputFile, InputMessageContent, OptionValue, StickerSet, StickerSets, StickerType, Stickers,
        TrendingStickerSets,
    },
    functions, types,
};
use windows::Win32::{
    Globalization::LCIDToLocaleName,
    UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL},
};

/// How many recent emoji are kept: five rows
const RECENT: usize = 5 * EMOJI_COLUMNS;
/// How many popular sets are offered: kFeaturedLimit
const OFFERED: i32 = 10;
/// Typing pauses this long before Telegram is asked.
const PAUSE: Duration = Duration::from_millis(400);
/// inlineMediaHeight
const GIF_HEIGHT: f32 = 96.;
const GAP: f32 = 3.;

/// Words for the made-up chats; otherwise Telegram knows them.
pub const WORDS: [(&str, &str); 8] = [
    ("кот", "🐱🐈😺😸"),
    ("сердце", "❤💙💚💛💜💔"),
    ("смех", "😂🤣😆😄"),
    ("огонь", "🔥"),
    ("еда", "🍕🍔🍟🍎"),
    ("грусть", "😢😭😔"),
    ("рука", "👍👎👋👏🙏"),
    ("праздник", "🎉🎂🎁🎄"),
];

/// Puts emoji that were used in front of the others.
pub fn remember(recent: &mut Vec<String>, used: &str) {
    recent.retain(|other| other != used);
    recent.insert(0, used.into());
    recent.truncate(RECENT);
}

fn index(emoji: &str) -> Option<u16> {
    emoji::isolated(emoji).filter(|found| found.len() == 1).map(|found| found[0])
}

/// The languages of the words that are looked for: that of the interface and
/// those of the keyboard, EmojiKeywords::languages
pub fn langs() -> Vec<String> {
    let mut layouts = [HKL::default(); 16];
    // SAFETY: Windows is told how long the list is.
    let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.clamp(0, 16) as usize;
    let typed = layouts[..count].iter().map(|layout| {
        let mut name = [0; 85]; // LOCALE_NAME_MAX_LENGTH
        // SAFETY: and here how long the name may be. The low word is the language.
        let long = unsafe { LCIDToLocaleName(layout.0 as usize as u32 & 0xffff, Some(&mut name), 0) };
        // The last letter is a zero.
        String::from_utf16_lossy(&name[..(long.max(1) - 1) as usize])
    });
    let mut all = vec!["ru".to_string(), "en".into()];
    for code in std::iter::once(lang::code().to_string()).chain(typed) {
        if let Some(code) = short(&code).filter(|code| !all.contains(code)) {
            all.push(code);
        }
    }
    all
}

/// `uk` for `uk-UA`; a language from a file of the user has no such code.
fn short(code: &str) -> Option<String> {
    let code = code.split('-').next()?.to_lowercase();
    (2..=3).contains(&code.len()).then_some(code).filter(|code| code.bytes().all(|b| b.is_ascii_lowercase()))
}

/// The custom emoji of the made-up chats
pub fn made_up_custom() -> Vec<StickerItem> {
    let custom = crate::telegram::model::DEMO_EMOJI;
    crate::telegram::model::demo_stickers().into_iter().map(|item| StickerItem { custom, set: 101, ..item }).collect()
}

/// The emoji in a text of nothing but emoji and spaces, otherwise none
fn emoji_of(text: &str) -> Vec<u16> {
    text.split_whitespace().map(index).collect::<Option<_>>().unwrap_or_default()
}

fn rows(title: String, found: &[u16]) -> Vec<EmojiRow> {
    let cells = found.chunks(EMOJI_COLUMNS).map(|row| EmojiRow::Cells(row.to_vec()));
    std::iter::once(EmojiRow::Header(title)).chain(cells).collect()
}

/// GIFs side by side with their widths; each row fills the panel.
pub struct GifRow {
    height: f32,
    cells: Vec<(Media, f32)>,
}

pub fn gif_rows(gifs: &[Media]) -> Vec<GifRow> {
    let ratio = |gif: &Media| (gif.width / gif.height.max(1.)).clamp(0.5, 3.);
    let mut result = Vec::new();
    let mut row: Vec<&Media> = Vec::new();
    let mut close = |row: &mut Vec<&Media>, full: bool| {
        let sum: f32 = row.iter().map(|gif| ratio(gif)).sum();
        if sum == 0. {
            return;
        }
        let space = INNER - GAP * (row.len() - 1) as f32;
        let height = if full { space / sum } else { GIF_HEIGHT.min(space / sum) };
        let cells = row.drain(..).map(|gif| (gif.clone(), ratio(gif) * height)).collect();
        result.push(GifRow { height, cells });
    };
    for gif in gifs {
        row.push(gif);
        if row.iter().map(|gif| ratio(gif)).sum::<f32>() * GIF_HEIGHT >= INNER {
            close(&mut row, true);
        }
    }
    close(&mut row, false);
    result
}

pub fn gif_row(
    row: Option<&GifRow>,
    kept: bool,
    files: &Files,
    motions: &crate::media::motion::Motions,
    (wide, scale): (f32, f32),
    view: &WeakEntity<Rustgram>,
) -> Div {
    let Some(row) = row else { return div() };
    // They were laid out for the panel over the chat.
    let gaps = GAP * (row.cells.len() - 1) as f32;
    let by = (wide - gaps) / (INNER - gaps);
    let height = row.height * by;
    div().flex().gap(px(GAP)).pb(px(GAP)).children(row.cells.iter().map(|(gif, w)| {
        let w = w * by;
        let (view, sent) = (view.clone(), gif.clone());
        // Drawn in its own shape, large enough to fill the place
        let grow = (w / gif.width.max(1.)).max(height / gif.height.max(1.)) * scale;
        let size = (gif.width * grow, gif.height * grow);
        let frame = gif
            .motion
            .and_then(|file| motions.show(file, files.get(&file)?, size))
            .map(img)
            .or_else(|| files.get(&gif.file).map(|path| img(path.clone())))
            .or_else(|| gif.preview.clone().map(img));
        held(div().id(("gif", gif.motion.unwrap_or(0) as u64)), Look::gif(gif), &view)
            .w(px(w))
            .h(px(height))
            .flex_none()
            .rounded(px(4.))
            .overflow_hidden()
            .cursor_pointer()
            .bg(crate::kit::theme::c("windowBgOver"))
            .hover(|s| s.opacity(0.85))
            .children(frame.map(|el| {
                el.size_full().rounded(px(4.)).object_fit(gpui::ObjectFit::Cover)
            }))
            .when(kept, |el| {
                let (view, thing) = (view.clone(), crate::stories::shelf::Thing::Gif(sent.clone()));
                el.on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                    let _ = view
                        .update(cx, |this, cx| this.open_thing(thing.clone(), event.position, cx));
                })
            })
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    if !this.panel_looked() {
                        this.send_gif(&sent, cx);
                    }
                });
            })
    }))
}

/// GIFs that were found for some words
#[derive(Default)]
pub struct GifPages {
    found: Vec<Media>,
    /// Where the next page begins, empty if there is none
    next: String,
    loading: bool,
}

impl GifPages {
    fn add(&mut self, page: Vec<Media>, next: String) {
        for gif in page {
            if self.found.iter().all(|other| other.motion != gif.motion) {
                self.found.push(gif);
            }
        }
        (self.next, self.loading) = (next, false);
    }
}

/// What looking for GIFs finds in the made-up chats: three pages
fn made_up_gifs(from: &str) -> (Vec<Media>, String) {
    let page: i32 = from.parse().unwrap_or(0);
    let gif = crate::telegram::model::demo_media(crate::telegram::model::MediaKind::Gif);
    let sizes = [(480., 270.), (300., 300.), (270., 360.), (480., 200.), (320., 240.), (400., 300.), (200., 200.)];
    let gifs = sizes.iter().zip(1..).map(|((width, height), at)| Media {
        // Only the first one has a film; the rest are told apart by their numbers.
        motion: if (page, at) == (0, 1) { gif.motion } else { Some(-(page * 10 + at)) },
        width: *width,
        height: *height,
        ..gif.clone()
    });
    (gifs.collect(), if page < 2 { (page + 1).to_string() } else { String::new() })
}

impl Row for GifRow {
    fn files(&self) -> Vec<i32> {
        self.cells.iter().flat_map(|(gif, _)| [gif.file, gif.motion.unwrap_or(0)]).collect()
    }
}

impl Row for StickerRow {
    fn files(&self) -> Vec<i32> {
        match self {
            Self::Header(_) => Vec::new(),
            Self::Cells(cells) => cells
                .iter()
                .flat_map(|item| [item.thumbnail, if item.animated { item.file } else { 0 }])
                .collect(),
        }
    }
}

impl Row for EmojiRow {
    fn files(&self) -> Vec<i32> {
        match self {
            Self::Custom(cells) => StickerRow::Cells(cells.clone()).files(),
            _ => Vec::new(),
        }
    }
}

/// Something with pictures that are downloaded once they are on the screen.
pub trait Row {
    fn files(&self) -> Vec<i32>;
}

pub fn want(row: Option<&impl Row>, files: &Files, view: &WeakEntity<Rustgram>, cx: &mut gpui::App) {
    let missing: Vec<i32> = row
        .map(Row::files)
        .unwrap_or_default()
        .into_iter()
        .filter(|id| *id != 0 && !files.contains_key(id))
        .collect();
    if !missing.is_empty() {
        let view = view.clone();
        cx.defer(move |cx| {
            let _ = view.update(cx, |this, cx| this.want_files(&missing, cx));
        });
    }
}

impl Rustgram {
    pub fn recent_emoji(&self) -> Vec<u16> {
        self.layout.recent.iter().filter_map(|emoji| index(emoji)).collect()
    }

    /// What can be done with a custom emoji
    fn custom_menu(&self, item: StickerItem, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let set = item.set;
        let now = self.badges.get(&self.me).and_then(|badge| badge.emoji) == Some(item.custom);
        // AddSetAsStatusAction
        let words = if now { "lng_emoji_status_remove" } else { "lng_emoji_status_for_submit" };
        let status = self.may_have_status().then(|| {
            let id = (!now).then_some(item.custom);
            entry("custom-status", "menu_star", words, scale).on_click(cx.listener(move |this, _, _, cx| {
                this.panel.menu = None;
                this.put_status(id, 0, cx);
            }))
        });
        let copy = entry("custom-copy", "menu_copy", "lng_emoji_copy", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.panel.menu = None;
                crate::kit::input::copy_written(&Written::custom(&item.emoji, item.custom), cx);
                cx.notify();
            },
        ));
        let open = (set != 0).then(|| {
            entry("custom-set", "menu_stickers", "lng_emoji_view_pack", scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.panel.menu = None;
                    this.open_set_of(set, window, cx);
                },
            ))
        });
        status.into_iter().chain([copy]).chain(open).collect()
    }

    /// What can be done with a recent emoji: fillRecentMenu
    fn recent_items(&self, index: u16, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let symbol = emoji::symbol(index);
        vec![
            entry("recent-copy", "menu_copy", "lng_emoji_copy", scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.panel.menu = None;
                    crate::app::hidden::copy(cx, ClipboardItem::new_string(symbol.to_string()));
                    cx.notify();
                },
            )),
            entry("recent-remove", "menu_cancel", "lng_emoji_remove_recent", scale).on_click(cx.listener(
                move |this, _, _, cx| this.set_recent_emoji(|recent| recent.retain(|other| other != symbol), cx),
            )),
            entry("recent-reset", "menu_delete", "lng_emoji_reset_recent", scale)
                .text_color(crate::kit::theme::c("attentionButtonFg"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.panel.menu = None;
                    this.ask_about_stickers(Ask::ResetRecent, window, cx);
                })),
        ]
    }

    /// The menu of an emoji in the panel
    pub fn emoji_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (menu, at) = self.panel.menu.clone()?;
        let items = match menu {
            EmojiMenu::Recent(index) => self.recent_items(index, scale, cx),
            EmojiMenu::Custom(item) => self.custom_menu(item, scale, cx),
        };
        let view = cx.weak_entity();
        Some(popup(at, items, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.panel.menu = None;
                cx.notify();
            });
        }))
    }

    /// hideRecentEmoji and resetRecentEmoji
    pub fn set_recent_emoji(&mut self, change: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        self.panel.menu = None;
        self.change_layout(|layout| change(&mut layout.recent), cx);
        let recent = self.recent_emoji();
        self.panel.set_recent(&recent);
    }

    /// Called when the search field of the panel changes.
    pub fn find_in_panel(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let mut query = self.panel.find.read(cx).text().trim().to_lowercase();
        if !query.is_empty() {
            self.panel.moods.forget();
        } else if let Some(mood) = self.panel.moods.chosen(self.panel.tab) {
            query = mood.query.clone();
        }
        if query == self.panel.query {
            return;
        }
        self.panel.query = query.clone();
        self.panel.number += 1;
        let number = self.panel.number;
        self.panel.waiting = !query.is_empty();
        if query.is_empty() {
            self.show_all();
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.find_made_up(&query);
            return;
        };
        let (tab, mood) = (self.panel.tab, self.panel.moods.chosen(self.panel.tab).is_some());
        if mood && tab == Tab::Emoji {
            self.panel.waiting = false;
            self.show_emoji(&emoji_of(&query), &[]);
        }
        cx.spawn(async move |this, cx| {
            // kSearchRequestDelay
            if !mood {
                cx.background_executor().timer(PAUSE).await;
            }
            let fresh = this.update(cx, |this, _| this.panel.number == number);
            if !fresh.unwrap_or(false) {
                return;
            }
            match tab {
                Tab::Emoji => {
                    // The custom ones that mean the same
                    let kind = StickerType::CustomEmoji;
                    let (signs, words) = if mood { (query.clone(), String::new()) } else { (String::new(), query.clone()) };
                    let custom = functions::search_stickers(kind, signs, words, langs(), 0, 100, client).await;
                    let custom = custom.map_or(Vec::new(), |Stickers::Stickers(found)| td::sticker_items(&found.stickers));
                    if mood {
                        let _ = this.update(cx, |this, cx| {
                            if this.panel.number == number {
                                this.show_emoji(&emoji_of(&query), &custom);
                                cx.notify();
                            }
                        });
                        return;
                    }
                    let found = match functions::search_emojis(query, langs(), client).await {
                        Ok(EmojiKeywords::EmojiKeywords(found)) => found.emoji_keywords,
                        Err(_) => Vec::new(),
                    };
                    let mut all: Vec<u16> = Vec::new();
                    for index in found.iter().filter_map(|found| index(&found.emoji)) {
                        if !all.contains(&index) {
                            all.push(index);
                        }
                    }
                    let _ = this.update(cx, |this, cx| {
                        if this.panel.number == number {
                            this.show_emoji(&all, &custom);
                            cx.notify();
                        }
                    });
                }
                Tab::Stickers => find_stickers(&this, cx, query, number, client).await,
                Tab::Gifs => find_gifs(&this, cx, query, number, client).await,
            }
            let _ = this.update(cx, |this, cx| {
                if this.panel.number == number {
                    this.panel.waiting = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_emoji(&mut self, found: &[u16], custom: &[StickerItem]) {
        let head = !found.is_empty() || !custom.is_empty();
        let mut rows = if head { rows(t("own_found").into(), found) } else { Vec::new() };
        rows.extend(custom.chunks(EMOJI_COLUMNS).map(|row| EmojiRow::Custom(row.to_vec())));
        self.panel.set_emoji(rows, [0; 8]);
    }

    /// Back to what is shown without a search.
    pub fn show_all(&mut self) {
        let recent = self.recent_emoji();
        self.panel.show_all_emoji(&recent);
        self.panel.found_stickers = None;
        self.panel.found_gifs = None;
        self.panel.reset_lists();
    }

    fn find_made_up(&mut self, query: &str) {
        self.panel.waiting = false;
        let mood = self.panel.moods.chosen(self.panel.tab).is_some();
        match self.panel.tab {
            Tab::Emoji if mood => self.show_emoji(&emoji_of(query), &made_up_custom()),
            Tab::Emoji => {
                use unicode_segmentation::UnicodeSegmentation;
                let words = WORDS.iter().filter(|(word, _)| word.starts_with(query));
                let found: Vec<u16> =
                    words.flat_map(|(_, all)| all.graphemes(true)).filter_map(index).collect();
                let custom = if found.is_empty() { Vec::new() } else { made_up_custom() };
                self.show_emoji(&found, &custom);
            }
            Tab::Stickers => {
                let mut rows = Vec::new();
                if "кот".starts_with(query) || mood {
                    add_rows(&mut rows, t("own_found").into(), &crate::telegram::model::demo_stickers());
                }
                self.panel.found_stickers = Some(Rc::new(rows));
            }
            Tab::Gifs => {
                let (gifs, next) = made_up_gifs("");
                self.panel.gif_pages.entry(query.to_string()).or_default().add(gifs, next);
                self.show_found_gifs();
            }
        }
        self.panel.reset_lists();
    }

    /// Loads the stickers of the panel, once: the favourite and the recent
    /// ones, and the installed sets.
    pub fn panel_load(&mut self, cx: &mut Context<Self>) {
        let Some(td) = &mut self.td else { return };
        if std::mem::replace(&mut td.stickers_asked, true) {
            return;
        }
        let (client, thrown) = (td.client, self.panel.thrown);
        cx.spawn(async move |this, cx| {
            // False when the list was thrown away by now
            let add = |this: &WeakEntity<Self>, cx: &mut gpui::AsyncApp, pack, part: Part, found: &[types::Sticker]| {
                let items = td::sticker_items(found);
                let added = this.update(cx, |this, cx| {
                    let here = this.panel.thrown == thrown;
                    if here {
                        match pack {
                            Pack::Emoji => this.panel.add_pack(part, items),
                            _ => this.panel.add_part(part, &items),
                        }
                        cx.notify();
                    }
                    here
                });
                added.unwrap_or(false)
            };
            let kept = functions::get_favorite_stickers(client).await;
            let recent = functions::get_recent_stickers(false, client).await;
            for (title, found) in [(t("own_favorites"), kept), (t("lng_recent_title"), recent)] {
                if let Ok(Stickers::Stickers(found)) = found
                    && !add(&this, cx, Pack::Stickers, Part::plain(Kind::Recent, title), &found.stickers)
                {
                    return;
                }
            }
            let mut sets = Vec::new();
            for pack in [Pack::Stickers, Pack::Emoji] {
                let (kind, before) = (pack.kind(), sets.len());
                let found = functions::get_installed_sticker_sets(kind.clone(), client).await;
                let failed = match found {
                    Ok(StickerSets::StickerSets(found)) => {
                        sets.extend(found.sets.into_iter().map(|info| (pack, info)));
                        None
                    }
                    Err(error) => Some(error),
                };
                // Popular sets of emoji come after one's own ones, and those of
                // stickers when there are none of one's own: Section::Featured.
                if failed.is_none()
                    && (pack == Pack::Emoji || sets.len() == before)
                    && let Ok(TrendingStickerSets::TrendingStickerSets(found)) =
                        functions::get_trending_sticker_sets(kind, 0, OFFERED, client).await
                {
                    let new = found.sets.into_iter().filter(|info| !info.is_installed);
                    sets.extend(new.map(|info| (pack, info)));
                }
                if let Some(error) = failed {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    // Try again the next time the panel opens.
                    let _ = this.update(cx, |this, _| {
                        if this.panel.thrown == thrown {
                            this.panel.clear_stickers();
                            if let Some(td) = &mut this.td {
                                td.stickers_asked = false;
                            }
                        }
                    });
                    return;
                }
            }
            for (pack, info) in sets {
                let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(info.id, client).await else {
                    continue;
                };
                let first = td::sticker_items(&set.stickers[..set.stickers.len().min(1)]);
                let cover = match super::sets::cover(&info) {
                    0 => first.first().map_or(0, |item| item.thumbnail),
                    cover => cover,
                };
                let mine = info.is_installed && !info.is_archived;
                let part = Part { kind: Kind::Set(info.id), name: info.name, title: info.title, cover, mine };
                if !add(&this, cx, pack, part, &set.stickers) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The sets have changed, here or on another device. An open panel does not
    /// jump: it shows them the next time, and the one in the column with
    /// another chat.
    pub fn panel_stale(&mut self, cx: &mut Context<Self>) {
        if !self.td.as_ref().is_some_and(|td| td.stickers_asked) {
            return;
        }
        match self.panel.open || self.panel_wanted() {
            true => self.panel.stale = true,
            false => self.reload_stickers(cx),
        }
    }

    pub fn load_gifs(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Animations::Animations(saved)) = functions::get_saved_animations(client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let gifs: Vec<Media> = saved.animations.iter().map(td::gif_media).collect();
                this.panel.set_gifs(&gifs);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows what is known for the words in the field.
    fn show_found_gifs(&mut self) {
        let found = self.panel.gif_pages.get(&self.panel.query).map_or(&[][..], |pages| &pages.found);
        self.panel.found_gifs = Some(Rc::new(gif_rows(found)));
    }

    /// The end of what was found is near: asks for the next page.
    pub fn more_gifs(&mut self, cx: &mut Context<Self>) {
        let (query, client) = (self.panel.query.clone(), self.client());
        let chat = self.selected.unwrap_or(0);
        let Some(pages) = self.panel.gif_pages.get_mut(&query) else { return };
        if pages.next.is_empty() || std::mem::replace(&mut pages.loading, true) {
            return;
        }
        let from = pages.next.clone();
        cx.spawn(async move |this, cx| {
            let page = match client {
                Some(client) => gif_page(chat, query.clone(), from, client).await,
                None => Ok(made_up_gifs(&from)),
            };
            let _ = this.update(cx, |this, cx| {
                let Some(pages) = this.panel.gif_pages.get_mut(&query) else { return };
                match page {
                    Ok((gifs, next)) => pages.add(gifs, next),
                    Err(error) => {
                        eprintln!("GIF: {} {}", error.code, error.message);
                        // It is asked for again with the next words.
                        pages.next.clear();
                        pages.loading = false;
                    }
                }
                if this.panel.query == query && this.panel.found_gifs.is_some() {
                    // The last row may have got more in it; those before it stay.
                    let before = this.panel.gifs.item_count();
                    this.show_found_gifs();
                    let now = this.panel.found_gifs.as_ref().map_or(0, |rows| rows.len());
                    let from = before.saturating_sub(1).min(now);
                    this.panel.gifs.splice(from..before, now - from);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn send_gif(&mut self, gif: &Media, cx: &mut Context<Self>) {
        self.send_gif_with(gif, Written::default(), cx);
    }

    pub fn send_gif_with(&mut self, gif: &Media, caption: Written, cx: &mut Context<Self>) {
        if self.story.is_some() {
            return self.story_gif(gif, caption, cx);
        }
        let Some(id) = self.selected.filter(|_| self.can_write()) else { return };
        let Some(file) = gif.motion else { return };
        if self.suggest_refuses(id, 1, cx) {
            return;
        }
        let again = (gif.clone(), caption.clone());
        if !self.star_may_send(&[id], 1, cx, move |this, _, cx| {
            if this.selected == Some(id) {
                this.send_gif_with(&again.0, again.1.clone(), cx);
            }
        }) {
            return;
        }
        let reply_to = self.take_reply();
        if self.td.is_none() {
            self.add_demo_message(id, caption, Some(gif.clone()), None, reply_to);
        } else {
            let content =
                InputMessageContent::InputMessageAnimation(types::InputMessageAnimation {
                    animation: InputFile::Id(types::InputFileId { id: file }),
                    thumbnail: None,
                    added_sticker_file_ids: Vec::new(),
                    duration: gif.clip.map_or(0, |clip| clip.seconds),
                    width: gif.width as i32,
                    height: gif.height as i32,
                    caption: Some(caption.write()),
                    show_caption_above_media: false,
                    has_spoiler: false,
                });
            self.post(id, vec![content], reply_to.map(|reply| reply.id), cx);
        }
        cx.notify();
    }

    pub fn save_gif(&mut self, gif: &Media, cx: &mut Context<Self>) {
        let Some(file) = gif.motion else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            return self.notify_user(t("own_the_gif_is_saved").into(), cx);
        };
        let file = InputFile::Id(types::InputFileId { id: file });
        cx.spawn(async move |this, cx| {
            let done = functions::add_saved_animation(file, client).await;
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(_) => t("own_the_gif_is_saved").into(),
                    Err(error) => say("own_could_not_save", &[("message", &error.message)]),
                };
                this.notify_user(text, cx);
                this.load_gifs(cx);
            });
        })
        .detach();
    }
}

async fn find_stickers(
    this: &WeakEntity<Rustgram>,
    cx: &mut gpui::AsyncApp,
    query: String,
    number: u64,
    client: i32,
) {
    let mut rows = Vec::new();
    // Emoji find the stickers for them, a word also finds sets by their name.
    let emoji = if query == PREMIUM || emoji_of(&query).is_empty() { String::new() } else { query.clone() };
    let words = if emoji.is_empty() { query.clone() } else { String::new() };
    if emoji.is_empty()
        && query != PREMIUM
        && let Ok(StickerSets::StickerSets(sets)) =
            functions::search_installed_sticker_sets(StickerType::Regular, query, 5, client).await
    {
        for info in sets.sets {
            if let Ok(StickerSet::StickerSet(set)) =
                functions::get_sticker_set(info.id, client).await
            {
                add_rows(&mut rows, set.title, &td::sticker_items(&set.stickers));
            }
        }
    }
    let kind = StickerType::Regular;
    let mut found: Vec<types::Sticker> = Vec::new();
    let mut add = |more: Result<Stickers, types::Error>| {
        if let Ok(Stickers::Stickers(more)) = more {
            let new = more.stickers.into_iter().filter(|new| found.iter().all(|old| old.id != new.id));
            found.extend(new.collect::<Vec<_>>());
        }
    };
    if words == PREMIUM {
        add(functions::get_premium_stickers(100, client).await);
    } else {
        if !emoji.is_empty() {
            // The user's own ones come first.
            add(functions::get_stickers(kind.clone(), emoji.clone(), 100, 0, client).await);
        }
        add(functions::search_stickers(kind, emoji, words, langs(), 0, 60, client).await);
    }
    add_rows(&mut rows, t("own_found").into(), &td::sticker_items(&found));
    let _ = this.update(cx, |this, cx| {
        if this.panel.number == number {
            this.panel.found_stickers = Some(Rc::new(rows));
            this.panel.reset_lists();
            cx.notify();
        }
    });
}

/// A page of GIFs and where the next one begins. They are found by a bot that
/// Telegram names.
async fn gif_page(chat: i64, query: String, from: String, client: i32) -> Result<(Vec<Media>, String), types::Error> {
    let name = match functions::get_option("animation_search_bot_username".into(), client).await {
        Ok(OptionValue::String(name)) if !name.value.is_empty() => name.value,
        _ => "gif".into(),
    };
    let Chat::Chat(bot) = functions::search_public_chat(name, client).await?;
    let bot = match bot.r#type {
        ChatType::Private(private) => private.user_id,
        _ => 0,
    };
    let answer = functions::get_inline_query_results(bot, chat, None, query, from, client).await?;
    let InlineQueryResults::InlineQueryResults(found) = answer;
    let gifs = found.results.iter().filter_map(|result| match result {
        InlineQueryResult::Animation(found) => Some(td::gif_media(&found.animation)),
        _ => None,
    });
    Ok((gifs.collect(), found.next_offset))
}

async fn find_gifs(this: &WeakEntity<Rustgram>, cx: &mut gpui::AsyncApp, query: String, number: u64, client: i32) {
    let known = this.update(cx, |this, _| {
        (this.panel.gif_pages.contains_key(&query), this.selected.unwrap_or(0))
    });
    let Ok((known, chat)) = known else { return };
    if !known {
        let page = gif_page(chat, query.clone(), String::new(), client).await;
        let _ = this.update(cx, |this, _| match page {
            Ok((gifs, next)) => this.panel.gif_pages.entry(query.clone()).or_default().add(gifs, next),
            Err(error) => eprintln!("GIF: {} {}", error.code, error.message),
        });
    }
    let _ = this.update(cx, |this, cx| {
        if this.panel.number == number {
            this.show_found_gifs();
            this.panel.reset_lists();
            cx.notify();
        }
    });
}

/// The rows of the emoji tab and where the recent ones and each category start.
pub fn all_emoji(recent: &[u16], names: &[(&str, &'static str); 8]) -> (Vec<EmojiRow>, [usize; 8]) {
    let (mut all, mut starts) = (Vec::new(), [0; 8]);
    if !recent.is_empty() {
        all = rows(t(names[0].1).into(), recent);
    }
    for (i, found) in emoji::categories().iter().enumerate() {
        starts[i + 1] = all.len();
        all.extend(rows(t(names[i + 1].1).into(), found));
    }
    (all, starts)
}

/// What a tab says when it has nothing to show.
pub fn nothing(text: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .text_color(crate::kit::theme::c("windowSubTextFg"))
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::{MediaKind, demo_media};

    #[test]
    fn words_are_looked_for_in_the_languages_of_the_user() {
        assert_eq!(["uk-UA", "pt-br", "ru", "#custom", ""].map(short), ["uk", "pt", "ru", "", ""].map(|code| {
            (!code.is_empty()).then(|| code.to_string())
        }));
        assert_eq!(langs()[..2], ["ru", "en"]);
    }

    #[test]
    fn recent_emoji_do_not_repeat() {
        let mut recent = Vec::new();
        for emoji in ["😀", "🔥", "😀"] {
            remember(&mut recent, emoji);
        }
        assert_eq!(recent, ["😀", "🔥"]);
        (0..100).for_each(|i| remember(&mut recent, &i.to_string()));
        assert_eq!((recent.len(), recent[0].as_str()), (RECENT, "99"));
    }

    #[test]
    fn gifs_fill_their_rows() {
        let gif = |width, height| Media { width, height, ..demo_media(MediaKind::Gif) };
        let gifs = [gif(640., 360.), gif(300., 300.), gif(200., 600.), gif(900., 200.), gif(1., 1.)];
        let rows = gif_rows(&gifs);
        assert_eq!(rows.iter().map(|row| row.cells.len()).sum::<usize>(), gifs.len());
        for row in &rows {
            let width = row.cells.iter().map(|(_, w)| w).sum::<f32>()
                + GAP * (row.cells.len() - 1) as f32;
            assert!(width <= INNER + 0.1 && row.height > 40.);
        }
        assert!(gif_rows(&[]).is_empty());
    }

    #[test]
    fn pages_of_gifs_follow_each_other() {
        let (mut pages, mut from, mut count) = (GifPages::default(), String::new(), 0);
        loop {
            let (gifs, next) = made_up_gifs(&from);
            count += gifs.len();
            pages.add(gifs.clone(), next);
            // The same page twice adds nothing.
            pages.add(gifs, pages.next.clone());
            assert_eq!(pages.found.len(), count);
            if pages.next.is_empty() {
                break;
            }
            from = pages.next.clone();
        }
        assert_eq!(count, 21);
        // Rows that are full stay as they are when more comes.
        let (some, all) = (gif_rows(&pages.found[..14]), gif_rows(&pages.found));
        let files = |rows: &[GifRow]| rows.iter().map(Row::files).collect::<Vec<_>>();
        let full = some.len() - 1;
        assert_eq!(files(&some[..full]), files(&all[..full]));
    }

    #[test]
    fn a_mood_is_a_list_of_emoji() {
        assert_eq!(emoji_of("😀 😃").len(), 2);
        assert!([PREMIUM, "кот", "😀 кот", ""].iter().all(|text| emoji_of(text).is_empty()));
    }

    #[test]
    fn known_words_have_emoji() {
        use unicode_segmentation::UnicodeSegmentation;
        for (word, all) in WORDS {
            assert!(all.graphemes(true).all(|emoji| index(emoji).is_some()), "{word}");
        }
    }
}
