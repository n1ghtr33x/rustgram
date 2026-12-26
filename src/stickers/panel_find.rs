//! Looking for emoji, stickers and GIFs in the panel, and the GIFs in it.

use crate::{
    kit::emoji,
    telegram::model::Media,
    stickers::panel::{EMOJI_COLUMNS, EmojiRow, INNER, StickerRow, Tab, add_rows},
    telegram::td,
    ui::{Files, Rustgram},
};
use gpui::{Context, Div, WeakEntity, div, img, prelude::*, px};
use std::{rc::Rc, time::Duration};
use tdlib_rs::{
    enums::{
        Animations, Chat, ChatType, EmojiKeywords, InlineQueryResult, InlineQueryResults,
        InputFile, InputMessageContent, OptionValue, StickerSet, StickerSets, StickerType, Stickers,
    },
    functions, types,
};

/// How many recent emoji are kept: five rows
const RECENT: usize = 5 * EMOJI_COLUMNS;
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
    scale: f32,
    view: &WeakEntity<Rustgram>,
) -> Div {
    let Some(row) = row else { return div() };
    div().flex().gap(px(GAP)).pb(px(GAP)).children(row.cells.iter().map(|(gif, w)| {
        let (view, sent) = (view.clone(), gif.clone());
        // Drawn in its own shape, large enough to fill the place
        let grow = (w / gif.width.max(1.)).max(row.height / gif.height.max(1.)) * scale;
        let size = (gif.width * grow, gif.height * grow);
        let frame = gif
            .motion
            .and_then(|file| motions.show(file, files.get(&file)?, size))
            .map(img)
            .or_else(|| files.get(&gif.file).map(|path| img(path.clone())))
            .or_else(|| gif.preview.clone().map(img));
        div()
            .id(("gif", gif.motion.unwrap_or(0) as u64))
            .w(px(*w))
            .h(px(row.height))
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
                let _ = view.update(cx, |this, cx| this.send_gif(&sent, cx));
            })
    }))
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

    /// Called when the search field of the panel changes.
    pub fn find_in_panel(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let query = self.panel.find.read(cx).text().trim().to_lowercase();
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
        let tab = self.panel.tab;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let fresh = this.update(cx, |this, _| this.panel.number == number);
            if !fresh.unwrap_or(false) {
                return;
            }
            match tab {
                Tab::Emoji => {
                    let langs = vec!["ru".to_string(), "en".to_string()];
                    let found = match functions::search_emojis(query, langs, client).await {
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
                            this.show_emoji(&all);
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

    fn show_emoji(&mut self, found: &[u16]) {
        let rows = if found.is_empty() { Vec::new() } else { rows("Найдено".into(), found) };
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
        match self.panel.tab {
            Tab::Emoji => {
                use unicode_segmentation::UnicodeSegmentation;
                let words = WORDS.iter().filter(|(word, _)| word.starts_with(query));
                let found: Vec<u16> =
                    words.flat_map(|(_, all)| all.graphemes(true)).filter_map(index).collect();
                self.show_emoji(&found);
            }
            Tab::Stickers => {
                let mut rows = Vec::new();
                if "кот".starts_with(query) {
                    add_rows(&mut rows, "Найдено".into(), &crate::telegram::model::demo_stickers());
                }
                self.panel.found_stickers = Some(Rc::new(rows));
            }
            Tab::Gifs => {
                let gif = crate::telegram::model::demo_media(crate::telegram::model::MediaKind::Gif);
                self.panel.found_gifs = Some(Rc::new(gif_rows(&[gif])));
            }
        }
        self.panel.reset_lists();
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

    pub fn send_gif(&mut self, gif: &Media, cx: &mut Context<Self>) {
        let Some(id) = self.selected.filter(|_| self.can_write()) else { return };
        let Some(file) = gif.motion else { return };
        let reply_to = self.reply_to.take();
        if self.td.is_none() {
            self.add_demo_message(id, String::new(), Some(gif.clone()), None, reply_to);
        } else {
            let content =
                InputMessageContent::InputMessageAnimation(types::InputMessageAnimation {
                    animation: InputFile::Id(types::InputFileId { id: file }),
                    thumbnail: None,
                    added_sticker_file_ids: Vec::new(),
                    duration: gif.clip.map_or(0, |clip| clip.seconds),
                    width: gif.width as i32,
                    height: gif.height as i32,
                    caption: None,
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
            return self.notify_user("GIF сохранён".into(), cx);
        };
        let file = InputFile::Id(types::InputFileId { id: file });
        cx.spawn(async move |this, cx| {
            let done = functions::add_saved_animation(file, client).await;
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(_) => "GIF сохранён".into(),
                    Err(error) => format!("Не удалось сохранить: {}", error.message),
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
    // An emoji finds the stickers for it, a word also finds sets by their name.
    let emoji = if index(&query).is_some() { query.clone() } else { String::new() };
    let words = if emoji.is_empty() { query.clone() } else { String::new() };
    if emoji.is_empty()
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
    let langs = vec!["ru".to_string(), "en".to_string()];
    let kind = StickerType::Regular;
    if let Ok(Stickers::Stickers(found)) =
        functions::search_stickers(kind, emoji, words, langs, 0, 60, client).await
    {
        add_rows(&mut rows, "Найдено".into(), &td::sticker_items(&found.stickers));
    }
    let _ = this.update(cx, |this, cx| {
        if this.panel.number == number {
            this.panel.found_stickers = Some(Rc::new(rows));
            this.panel.reset_lists();
            cx.notify();
        }
    });
}

/// GIFs are found by a bot that Telegram names.
async fn find_gifs(
    this: &WeakEntity<Rustgram>,
    cx: &mut gpui::AsyncApp,
    query: String,
    number: u64,
    client: i32,
) {
    let name = match functions::get_option("animation_search_bot_username".into(), client).await {
        Ok(OptionValue::String(name)) if !name.value.is_empty() => name.value,
        _ => "gif".into(),
    };
    let bot = match functions::search_public_chat(name, client).await {
        Ok(Chat::Chat(chat)) => match chat.r#type {
            ChatType::Private(private) => private.user_id,
            _ => 0,
        },
        Err(_) => 0,
    };
    let chat = this.update(cx, |this, _| this.selected.unwrap_or(0)).unwrap_or(0);
    let answer =
        functions::get_inline_query_results(bot, chat, None, query, String::new(), client).await;
    let gifs: Vec<Media> = match answer {
        Ok(InlineQueryResults::InlineQueryResults(found)) => found
            .results
            .iter()
            .filter_map(|result| match result {
                InlineQueryResult::Animation(found) => Some(td::gif_media(&found.animation)),
                _ => None,
            })
            .collect(),
        Err(error) => {
            eprintln!("GIF: {} {}", error.code, error.message);
            Vec::new()
        }
    };
    let _ = this.update(cx, |this, cx| {
        if this.panel.number == number {
            this.panel.found_gifs = Some(Rc::new(gif_rows(&gifs)));
            this.panel.reset_lists();
            cx.notify();
        }
    });
}

/// The rows of the emoji tab and where the recent ones and each category start.
pub fn all_emoji(recent: &[u16], names: &[(&str, &str); 8]) -> (Vec<EmojiRow>, [usize; 8]) {
    let (mut all, mut starts) = (Vec::new(), [0; 8]);
    if !recent.is_empty() {
        all = rows(names[0].1.into(), recent);
    }
    for (i, found) in emoji::categories().iter().enumerate() {
        starts[i + 1] = all.len();
        all.extend(rows(names[i + 1].1.into(), found));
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
    fn known_words_have_emoji() {
        use unicode_segmentation::UnicodeSegmentation;
        for (word, all) in WORDS {
            assert!(all.graphemes(true).all(|emoji| index(emoji).is_some()), "{word}");
        }
    }
}
