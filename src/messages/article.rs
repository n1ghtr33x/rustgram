//! Reading an article without a browser. Telegram takes the page apart, and
//! here its pieces are drawn one below the other.

use crate::kit::lang::t;
use crate::{
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    app::layout::is_single,
    search::finder::parts,
    telegram::model::{self, Media},
    messages::previews::{of_photo, of_video},
    messages::rich::Link,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, Focusable, FontStyle, FontWeight, Global, HighlightStyle, InteractiveText, MouseButton,
    ObjectFit, ScrollHandle, Stateful, StrikethroughStyle, StyledText, UnderlineStyle, Window, div, img,
    prelude::*, px,
};
use std::{collections::HashSet, ops::Range};
use tdlib_rs::{
    enums::{PageBlock, RichText, WebPageInstantView},
    functions, types,
};

/// How wide the text may be to stay readable
const WIDTH: f32 = 680.;
const SIDE: f32 = 28.;
/// So many numbers belong to the words of one block.
const BLOCK: usize = 100_000;
/// kZoomStep, and kMinIvZoom with kMaxIvZoom
const STEP: i32 = 10;
const ZOOMS: (i32, i32) = (25, 400);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    /// Code, or what somebody marked
    ground: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Words {
    text: String,
    /// They follow each other and never overlap
    marks: Vec<(Range<usize>, Marks)>,
    /// The address, and whether Telegram has an article of it too
    links: Vec<(Range<usize>, String, bool)>,
}

impl Words {
    fn new(text: &RichText) -> Self {
        let mut words = Self::default();
        words.add(text, Marks::default());
        words
    }

    fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn link(&mut self, from: usize, url: String, cached: bool) {
        if self.text.len() > from && !url.is_empty() {
            self.links.push((from..self.text.len(), url, cached));
        }
    }

    fn add(&mut self, text: &RichText, marks: Marks) {
        let from = self.text.len();
        match text {
            RichText::Plain(m) => {
                self.text.push_str(&m.text);
                if marks != Marks::default() && !m.text.is_empty() {
                    self.marks.push((from..self.text.len(), marks));
                }
            }
            RichText::Bold(m) => self.add(&m.text, Marks { bold: true, ..marks }),
            RichText::Italic(m) => self.add(&m.text, Marks { italic: true, ..marks }),
            RichText::Underline(m) => self.add(&m.text, Marks { underline: true, ..marks }),
            RichText::Strikethrough(m) => self.add(&m.text, Marks { strike: true, ..marks }),
            RichText::Fixed(m) => self.add(&m.text, Marks { ground: true, ..marks }),
            RichText::Marked(m) => self.add(&m.text, Marks { ground: true, ..marks }),
            RichText::Subscript(m) => self.add(&m.text, marks),
            RichText::Superscript(m) => self.add(&m.text, marks),
            RichText::PhoneNumber(m) => self.add(&m.text, marks),
            RichText::EmailAddress(m) => self.add(&m.text, marks),
            RichText::Reference(m) => self.add(&m.text, marks),
            RichText::AnchorLink(m) => self.add(&m.text, marks),
            RichText::Url(m) => {
                self.add(&m.text, marks);
                self.link(from, m.url.clone(), m.is_cached);
            }
            RichText::RichTexts(m) => m.texts.iter().for_each(|text| self.add(text, marks)),
            RichText::Icon(_) | RichText::Anchor(_) => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Title,
    Subtitle,
    Header,
    Text,
    Small,
    Quote,
    Code,
}

#[derive(Clone, Debug)]
enum Piece {
    Text(Look, Words),
    /// The address is of what cannot be shown here.
    Picture(Media, Option<String>),
    /// The cells, how many columns each takes, and whether it is a heading
    Table(Vec<Vec<(Words, f32, bool)>>),
    Rule,
    /// A heading that hides the pieces with this number
    Details(usize, Words),
    /// Another article, or a chat
    Card(String, String, String),
}

#[derive(Clone, Debug)]
struct Block {
    piece: Piece,
    /// How deep it is in lists
    depth: usize,
    /// The number or dot of a list
    label: Option<String>,
    /// The headings that must be open for it to be seen
    within: Vec<usize>,
}

/// Takes an article apart.
#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    /// Pictures to be downloaded
    files: Vec<i32>,
    open: HashSet<usize>,
    details: usize,
    depth: usize,
    label: Option<String>,
    within: Vec<usize>,
}

impl Reader {
    fn put(&mut self, piece: Piece) {
        let (depth, within) = (self.depth, self.within.clone());
        self.blocks.push(Block { piece, depth, label: self.label.take(), within });
    }

    fn text(&mut self, look: Look, text: &RichText) {
        let words = Words::new(text);
        if !words.is_empty() {
            self.put(Piece::Text(look, words));
        }
    }

    fn caption(&mut self, caption: &types::PageBlockCaption) {
        self.text(Look::Small, &caption.text);
        self.text(Look::Small, &caption.credit);
    }

    fn picture(&mut self, found: Option<(Media, &types::File)>, elsewhere: Option<String>) {
        if let Some((media, _)) = found {
            self.files.push(media.file);
            self.put(Piece::Picture(media, elsewhere.filter(|url| !url.is_empty())));
        }
    }

    fn all(&mut self, blocks: &[PageBlock], url: &str) {
        blocks.iter().for_each(|block| self.read(block, url));
    }

    /// `url` is where the article itself is.
    fn read(&mut self, block: &PageBlock, url: &str) {
        match block {
            PageBlock::Title(m) => self.text(Look::Title, &m.title),
            PageBlock::Subtitle(m) => self.text(Look::Subtitle, &m.subtitle),
            PageBlock::Header(m) => self.text(Look::Header, &m.header),
            PageBlock::Subheader(m) => self.text(Look::Subtitle, &m.subheader),
            PageBlock::Kicker(m) => self.text(Look::Small, &m.kicker),
            PageBlock::Paragraph(m) => self.text(Look::Text, &m.text),
            PageBlock::Footer(m) => self.text(Look::Small, &m.footer),
            PageBlock::Preformatted(m) => self.text(Look::Code, &m.text),
            PageBlock::AuthorDate(m) => {
                let author = Words::new(&m.author).text;
                let date = (m.publish_date > 0).then(|| model::date_time(m.publish_date as i64));
                let parts = Some(author).filter(|author| !author.is_empty()).into_iter().chain(date);
                let line = parts.collect::<Vec<_>>().join(" · ");
                if !line.is_empty() {
                    self.put(Piece::Text(Look::Small, Words::plain(line)));
                }
            }
            PageBlock::BlockQuote(m) => {
                self.text(Look::Quote, &m.text);
                self.text(Look::Small, &m.credit);
            }
            PageBlock::PullQuote(m) => {
                self.text(Look::Quote, &m.text);
                self.text(Look::Small, &m.credit);
            }
            PageBlock::Divider => self.put(Piece::Rule),
            PageBlock::Anchor(_) => {}
            PageBlock::List(m) => {
                self.depth += 1;
                for item in &m.items {
                    self.label = Some(match item.label.trim() {
                        "" => "•".into(),
                        label => label.into(),
                    });
                    self.all(&item.page_blocks, url);
                }
                self.label = None;
                self.depth -= 1;
            }
            PageBlock::Photo(m) => {
                self.picture(m.photo.as_ref().and_then(of_photo), None);
                self.caption(&m.caption);
            }
            PageBlock::Video(m) => {
                let found = m.video.as_ref().and_then(|video| of_video(video, &None));
                self.picture(found, Some(url.into()));
                self.caption(&m.caption);
            }
            PageBlock::Animation(m) => self.elsewhere(t("own_animation"), url, &m.caption),
            PageBlock::Audio(m) => {
                let title = m.audio.as_ref().map(|audio| audio.title.as_str());
                let title = title.filter(|title| !title.is_empty()).unwrap_or(t("own_audio"));
                self.elsewhere(title, url, &m.caption);
            }
            PageBlock::VoiceNote(m) => self.elsewhere(t("own_voice_recording"), url, &m.caption),
            PageBlock::Map(m) => {
                let (lat, lon) = (m.location.latitude, m.location.longitude);
                let place = format!("https://www.google.com/maps?q={lat:.6},{lon:.6}");
                self.elsewhere(t("own_place_on_the_map"), &place, &m.caption);
            }
            PageBlock::Embedded(m) => {
                let from = if m.url.is_empty() { url } else { &m.url };
                match m.poster_photo.as_ref().and_then(of_photo) {
                    Some(poster) => {
                        self.picture(Some(poster), Some(from.into()));
                        self.caption(&m.caption);
                    }
                    None => self.elsewhere(t("own_embedded_page"), from, &m.caption),
                }
            }
            PageBlock::EmbeddedPost(m) => {
                self.put(Piece::Text(Look::Subtitle, Words::plain(m.author.clone())));
                self.all(&m.page_blocks, url);
                self.caption(&m.caption);
            }
            PageBlock::Cover(m) => self.read(&m.cover, url),
            PageBlock::Collage(m) => {
                self.all(&m.page_blocks, url);
                self.caption(&m.caption);
            }
            PageBlock::Slideshow(m) => {
                self.all(&m.page_blocks, url);
                self.caption(&m.caption);
            }
            PageBlock::ChatLink(m) => {
                let about = format!("@{}", m.username);
                self.put(Piece::Card(m.title.clone(), about, format!("https://t.me/{}", m.username)));
            }
            PageBlock::Table(m) => {
                self.text(Look::Subtitle, &m.caption);
                let cell = |cell: &types::PageBlockTableCell| {
                    let words = cell.text.as_ref().map(Words::new).unwrap_or_default();
                    (words, cell.colspan.max(1) as f32, cell.is_header)
                };
                let rows = m.cells.iter().map(|row| row.iter().map(cell).collect()).collect();
                self.put(Piece::Table(rows));
            }
            PageBlock::Details(m) => {
                self.details += 1;
                let number = self.details;
                self.put(Piece::Details(number, Words::new(&m.header)));
                if m.is_open {
                    self.open.insert(number);
                }
                self.within.push(number);
                self.all(&m.page_blocks, url);
                self.within.pop();
            }
            PageBlock::RelatedArticles(m) => {
                self.text(Look::Header, &m.header);
                for article in &m.articles {
                    let title = match article.title.as_str() {
                        "" => article.url.clone(),
                        title => title.into(),
                    };
                    let about = article.description.clone();
                    self.put(Piece::Card(title, about, article.url.clone()));
                }
            }
        }
    }

    /// What this program does not play is left to the browser.
    fn elsewhere(&mut self, title: &str, url: &str, caption: &types::PageBlockCaption) {
        self.put(Piece::Card(title.into(), t("lng_iv_open_in_browser").into(), url.into()));
        self.caption(caption);
    }
}

pub struct Article {
    url: String,
    /// Nothing while it is loading
    blocks: Option<Vec<Block>>,
    open: HashSet<usize>,
    scroll: ScrollHandle,
    find: Option<Find>,
}

/// The search on the page: Iv::SearchController
struct Find {
    field: Entity<TextInput>,
    /// The words of the page that have it, by the number that they are drawn
    /// with, and where in them
    found: Vec<(usize, Range<usize>)>,
    at: usize,
}

/// How large the articles are drawn, in percent: Settings::ivZoom
/// ponytail: it is forgotten with the program, `layout.txt` does not keep it.
struct Zoom(i32);

impl Default for Zoom {
    fn default() -> Self {
        Self(100)
    }
}

impl Global for Zoom {}

/// The words of a block, with the number that they are drawn with
fn words_in(at: usize, piece: &Piece) -> Vec<(usize, &str)> {
    let id = at * BLOCK;
    match piece {
        Piece::Text(_, words) | Piece::Details(_, words) => vec![(id, words.text.as_str())],
        Piece::Table(rows) => {
            let rows = rows.iter().enumerate();
            let cells = rows.flat_map(|(y, row)| row.iter().enumerate().map(move |(x, cell)| (y, x, &cell.0)));
            cells.map(|(y, x, words)| (id + y * 100 + x + 1, words.text.as_str())).collect()
        }
        Piece::Picture(..) | Piece::Rule | Piece::Card(..) => Vec::new(),
    }
}

impl Article {
    fn new(url: String) -> Self {
        let (blocks, open, scroll) = (None, HashSet::new(), ScrollHandle::new());
        Self { url, blocks, open, scroll, find: None }
    }

    /// SearchController::ScanSearchEntries
    fn look_for(&self, query: &str) -> Vec<(usize, Range<usize>)> {
        if query.is_empty() {
            return Vec::new();
        }
        let words = self.blocks.iter().flatten().enumerate().flat_map(|(at, block)| words_in(at, &block.piece));
        words.flat_map(|(id, text)| parts(text, query).into_iter().map(move |part| (id, part))).collect()
    }

    /// Opens what hides the match that is shown and brings it into sight.
    fn show_match(&mut self) {
        let Some(find) = &self.find else { return };
        let Some(at) = find.found.get(find.at).map(|(id, _)| id / BLOCK) else { return };
        let blocks = self.blocks.as_deref().unwrap_or_default();
        self.open.extend(blocks[at].within.iter().copied());
        let seen = |block: &Block| block.within.iter().all(|number| self.open.contains(number));
        // ponytail: the whole block comes into sight and not the line in it.
        self.scroll.scroll_to_item(blocks[..at].iter().filter(|block| seen(block)).count());
    }
}

impl Rustgram {
    /// Opens an article on top of those that are open already.
    pub fn open_article(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.articles.push(Article::new(url.clone()));
        // Otherwise Enter would send what is in the composer.
        window.focus(&self.root_focus, cx);
        cx.notify();
        let Some(client) = self.client() else {
            self.show_article(&url, &demo(), cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_web_page_instant_view(url.clone(), false, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(WebPageInstantView::WebPageInstantView(view)) if !view.page_blocks.is_empty() => {
                    this.show_article(&url, &view.page_blocks, cx)
                }
                found => {
                    if let Err(error) = found {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                    }
                    let count = this.articles.len();
                    this.articles.retain(|article| article.url != url || article.blocks.is_some());
                    // The page itself is still there.
                    if this.articles.len() < count {
                        this.follow(Link::Hidden(url), window, cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_article(&mut self, url: &str, blocks: &[PageBlock], cx: &mut Context<Self>) {
        let waiting = |article: &&mut Article| article.url == url && article.blocks.is_none();
        let Some(article) = self.articles.iter_mut().find(waiting) else { return };
        let mut reader = Reader::default();
        reader.all(blocks, url);
        (article.blocks, article.open) = (Some(reader.blocks), reader.open);
        self.want_files(&reader.files, cx);
        cx.notify();
    }

    /// Ctrl+F on the page, and again to put it away: SearchController::toggle
    pub fn article_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.article_found_shut(window, cx) || self.articles.is_empty() {
            return;
        }
        let field = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
        cx.subscribe(&field, |this, field, event, cx| {
            match event {
                InputEvent::Changed => {
                    let Some(article) = this.articles.last_mut() else { return };
                    let found = article.look_for(field.read(cx).text());
                    let Some(find) = &mut article.find else { return };
                    (find.found, find.at) = (found, 0);
                    article.show_match();
                    cx.notify();
                }
                // Enter alone is a key of the window: `article_key`.
                InputEvent::Submitted => this.article_step(true, cx),
                _ => {}
            }
        })
        .detach();
        window.focus(&field.focus_handle(cx), cx);
        if let Some(article) = self.articles.last_mut() {
            article.find = Some(Find { field, found: Vec::new(), at: 0 });
        }
        cx.notify();
    }

    /// Whether there was a search to put away.
    pub fn article_found_shut(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shut = self.articles.last_mut().is_some_and(|article| article.find.take().is_some());
        if shut {
            window.focus(&self.root_focus, cx);
            cx.notify();
        }
        shut
    }

    /// The next match or the one before, round and round.
    fn article_step(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(article) = self.articles.last_mut() else { return };
        let Some(find) = article.find.as_mut().filter(|find| !find.found.is_empty()) else { return };
        let count = find.found.len();
        find.at = (find.at + if back { count - 1 } else { 1 }) % count;
        article.show_match();
        cx.notify();
    }

    /// Makes the page a step larger or smaller, or as it was: ivSetZoom
    pub fn article_zoom(&mut self, larger: Option<bool>, cx: &mut Context<Self>) {
        let zoom = cx.default_global::<Zoom>();
        zoom.0 = match larger {
            Some(larger) => (zoom.0 + if larger { STEP } else { -STEP }).clamp(ZOOMS.0, ZOOMS.1),
            None => 100,
        };
        cx.notify();
    }

    /// Enter in the search, and the keys that scroll the page
    pub fn article_key(&mut self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(article) = self.articles.last() else { return false };
        let finds = article.find.as_ref().is_some_and(|find| find.field.focus_handle(cx).is_focused(window));
        if key == "enter" && finds {
            self.article_step(false, cx);
            return true;
        }
        !shift && crate::kit::scroll::scroll_this(key, &article.scroll, window)
    }

    /// Back to the article before, or to the chats.
    pub fn leave_article(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.articles.pop();
        if self.articles.is_empty() {
            window.focus(&self.composer.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// The words of a piece with its links.
    fn words(&self, id: usize, words: &Words, cx: &mut Context<Self>) -> Stateful<Div> {
        let link = c("windowActiveTextFg");
        let styled = |marks: &Marks| HighlightStyle {
            font_weight: marks.bold.then_some(FontWeight::BOLD),
            font_style: marks.italic.then_some(FontStyle::Italic),
            underline: marks
                .underline
                .then(|| UnderlineStyle { thickness: px(1.), ..Default::default() }),
            strikethrough: marks
                .strike
                .then(|| StrikethroughStyle { thickness: px(1.), ..Default::default() }),
            background_color: marks.ground.then(|| c("windowBgOver")),
            ..Default::default()
        };
        let marks = words.marks.iter().map(|(range, marks)| (range.clone(), styled(marks)));
        let links = words.links.iter().map(|(range, ..)| {
            (range.clone(), HighlightStyle { color: Some(link), ..Default::default() })
        });
        let runs = gpui::combine_highlights(marks.collect::<Vec<_>>(), links.collect::<Vec<_>>());
        let find = self.articles.last().and_then(|article| article.find.as_ref());
        let found = find.iter().flat_map(|find| find.found.iter().enumerate().map(|(at, found)| (at == find.at, found)));
        let found = found.filter(|(_, (of, _))| *of == id).map(|(now, (_, part))| {
            let (ground, letters) = match now {
                true => ("searchedTextCurrentMatchBg", "searchedTextCurrentMatchFg"),
                false => ("searchedTextMatchBg", "searchedTextMatchFg"),
            };
            let look = HighlightStyle { background_color: Some(c(ground)), color: Some(c(letters)), ..Default::default() };
            (part.clone(), look)
        });
        let runs: Vec<_> = gpui::combine_highlights(runs.collect::<Vec<_>>(), found.collect::<Vec<_>>()).collect();
        let text = StyledText::new(words.text.clone()).with_highlights(runs);
        let ranges: Vec<_> = words.links.iter().map(|(range, ..)| range.clone()).collect();
        let links = words.links.clone();
        let layout = text.layout().clone();
        // It only shows the hand: it would miss a click that is over within a frame.
        let text = InteractiveText::new(("article-text", id), text).on_click(ranges, |_, _, _| {});
        div().id(("article-words", id)).child(text).on_click(cx.listener(
            move |this, event: &ClickEvent, window, cx| {
                let Ok(at) = layout.index_for_position(event.position()) else { return };
                let Some((_, url, cached)) = links.iter().find(|(range, ..)| range.contains(&at)) else {
                    return;
                };
                match cached {
                    true => this.open_article(url.clone(), window, cx),
                    false => this.follow(Link::Hidden(url.clone()), window, cx),
                }
            },
        ))
    }

    fn piece(&self, id: usize, article: &Article, piece: &Piece, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let dim = c("windowSubTextFg");
        let zoom = cx.default_global::<Zoom>().0 as f32 / 100.;
        let px = |size: f32| gpui::px(size * zoom);
        match piece {
            Piece::Text(look, words) => {
                let text = self.words(id, words, cx);
                let bold = |size, line| {
                    div().text_size(px(size)).line_height(px(line)).font_weight(FontWeight::BOLD)
                };
                match look {
                    Look::Title => bold(24., 32.).child(text),
                    Look::Header => bold(19., 26.).pt(px(8.)).child(text),
                    Look::Subtitle => bold(16., 23.).child(text),
                    Look::Text => div().child(text),
                    Look::Small => {
                        div().text_size(px(13.)).line_height(px(19.)).text_color(dim).child(text)
                    }
                    Look::Quote => div()
                        .pl(px(14.))
                        .border_l_2()
                        .border_color(c("windowActiveTextFg"))
                        .child(text),
                    Look::Code => div()
                        .p(px(12.))
                        .rounded(px(6.))
                        .bg(c("windowBgOver"))
                        .font_family("Consolas")
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .child(text),
                }
                .into_any_element()
            }
            Piece::Picture(media, elsewhere) => {
                let ratio = media.width.max(1.) / media.height.max(1.);
                let whole = |image: gpui::Img| {
                    image.size_full().rounded(px(6.)).object_fit(ObjectFit::Cover)
                };
                let image = match (self.files.get(&media.file), &media.preview) {
                    (Some(path), _) => Some(whole(img(path.clone()))),
                    (None, Some(blurry)) => Some(whole(img(blurry.clone()))),
                    _ => None,
                };
                let (url, file) = (elsewhere.clone(), media.full);
                div()
                    .id(("article-picture", id))
                    .relative()
                    .w_full()
                    .max_h(px(600.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(c("windowBgOver"))
                    .map(|mut el| {
                        el.style().aspect_ratio = Some(ratio.clamp(0.4, 4.));
                        el
                    })
                    .children(image)
                    .when(url.is_none(), |el| {
                        el.cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| this.view_article_picture(file, window, cx)))
                    })
                    .when_some(url, |el, url| {
                        let sign = div()
                            .size(px(48.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c("msgDateImgBg"))
                            .child(icon("history_file_play", c("msgDateImgFg"), scale));
                        let middle =
                            div().absolute().inset_0().flex().items_center().justify_center();
                        el.cursor_pointer().child(middle.child(sign)).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.follow(Link::Hidden(url.clone()), window, cx)
                            },
                        ))
                    })
                    .into_any_element()
            }
            Piece::Table(rows) => {
                let line = c("shadowFg");
                let mut table = div().border_1().border_color(line).rounded(px(4.));
                for (y, row) in rows.iter().enumerate() {
                    let mut cells = div().flex().when(y > 0, |el| el.border_t_1().border_color(line));
                    for (x, (words, span, heading)) in row.iter().enumerate() {
                        let mut cell = div()
                            .min_w_0()
                            .p(px(8.))
                            .when(x > 0, |el| el.border_l_1().border_color(line))
                            .when(*heading, |el| {
                                el.bg(c("windowBgOver")).font_weight(FontWeight::SEMIBOLD)
                            });
                        cell.style().flex_grow = Some(*span);
                        cell.style().flex_shrink = Some(1.);
                        cell.style().flex_basis = Some(px(0.).into());
                        cells = cells.child(cell.child(self.words(id + y * 100 + x + 1, words, cx)));
                    }
                    table = table.child(cells);
                }
                table.text_size(px(13.)).line_height(px(19.)).into_any_element()
            }
            Piece::Rule => {
                div().h(px(1.)).w(px(120.)).mx_auto().my(px(8.)).bg(dim).into_any_element()
            }
            Piece::Details(number, words) => {
                let number = *number;
                let sign = if article.open.contains(&number) { "−" } else { "+" };
                div()
                    .id(("article-details", number))
                    .py(px(8.))
                    .border_t_1()
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .flex()
                    .gap(px(10.))
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().w(px(12.)).flex_none().text_color(c("windowActiveTextFg")).child(sign))
                    .child(div().flex_1().min_w_0().child(self.words(id, words, cx)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(article) = this.articles.last_mut()
                            && !article.open.remove(&number)
                        {
                            article.open.insert(number);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Piece::Card(title, about, url) => {
                let url = url.clone();
                div()
                    .id(("article-card", id))
                    .p(px(12.))
                    .rounded(px(6.))
                    .bg(c("windowBgOver"))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgRipple")))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .when(!about.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .line_clamp(3)
                                .text_color(dim)
                                .child(about.clone()),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.follow(Link::Hidden(url.clone()), window, cx)
                    }))
                    .into_any_element()
            }
        }
    }

    pub fn render_article(&self, window: &Window, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let article = self.articles.last()?;
        let whole = is_single(window);
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(40.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(icon(name, c("menuIconFg"), scale))
        };
        let percent = cx.default_global::<Zoom>().0;
        let zoomed = |size: f32| px(size * percent as f32 / 100.);
        let mut pieces = Vec::new();
        for (at, block) in article.blocks.iter().flatten().enumerate() {
            if !block.within.iter().all(|number| article.open.contains(number)) {
                continue;
            }
            let piece = self.piece(at * BLOCK, article, &block.piece, scale, cx);
            let label = block.label.clone();
            pieces.push(
                div()
                    .relative()
                    .flex_none()
                    .pl(zoomed(block.depth as f32 * 26.))
                    .children(label.map(|label| {
                        div()
                            .absolute()
                            .left(zoomed(block.depth as f32 * 26. - 22.))
                            .top_0()
                            .text_color(c("windowSubTextFg"))
                            .child(label)
                    }))
                    .child(piece),
            );
        }
        // Iv::SearchBar
        let search = article.find.as_ref().map(|find| {
            let count = find.found.len();
            let step = |id: &'static str, name: &'static str, back: bool| {
                button(id, name)
                    .when(count == 0, |el| el.opacity(0.35))
                    .on_click(cx.listener(move |this, _, _, cx| this.article_step(back, cx)))
            };
            div()
                .flex_none()
                .h(px(48.)) // ivSearchBarHeight
                .pl(px(12.))
                .pr(px(8.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(35.))
                        .rounded(px(17.5))
                        .bg(c("filterInputInactiveBg"))
                        .px(px(17.))
                        .pt(px(8.))
                        .child(find.field.clone()),
                )
                .when(count > 0, |el| {
                    el.child(div().flex_none().px(px(10.)).child(format!("{} / {count}", find.at + 1)))
                })
                .child(step("article-older", "history_up_arrow", true))
                .child(step("article-newer", "history_down_arrow", false))
                .child(button("article-shut", "box_button_close").on_click(cx.listener(|this, _, window, cx| {
                    this.article_found_shut(window, cx);
                })))
        });
        let loading = article.blocks.is_none();
        let site = article.url.split("://").last().and_then(|rest| rest.split('/').next());
        let site = site.unwrap_or_default().trim_start_matches("www.").to_string();
        let url = article.url.clone();
        let panel = div()
            .map(|el| match whole {
                true => el.size_full(),
                false => el.w_full().max_w(zoomed(WIDTH)).h_full().rounded(px(8.)),
            })
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(c("windowBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .h(px(54.)) // infoTopBarHeight
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(
                        button("article-back", "info_back")
                            .on_click(cx.listener(|this, _, window, cx| this.leave_article(window, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(site),
                    )
                    .when(percent != 100, |el| {
                        el.child(
                            div()
                                .id("article-zoom")
                                .flex_none()
                                .px(px(6.))
                                .cursor_pointer()
                                .text_color(c("windowSubTextFg"))
                                .child(format!("{percent}%"))
                                .on_click(cx.listener(|this, _, _, cx| this.article_zoom(None, cx))),
                        )
                    })
                    .child(
                        div()
                            .id("article-browser")
                            .flex_none()
                            .px(px(12.))
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowActiveTextFg"))
                            .child(t("own_in_the_browser"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.follow(Link::Hidden(url.clone()), window, cx)
                            })),
                    ),
            )
            .children(search)
            .child(
                div()
                    .id(("article", self.articles.len()))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&article.scroll)
                    .px(zoomed(SIDE))
                    .py(zoomed(22.))
                    .flex()
                    .flex_col()
                    .gap(zoomed(14.))
                    .text_size(zoomed(15.))
                    .line_height(zoomed(23.))
                    .text_color(c("windowFg"))
                    .when(loading, |el| {
                        el.child(div().text_color(c("windowSubTextFg")).child(t("lng_community_chat_loading")))
                    })
                    .children(pieces)
                    .child(crate::kit::scroll::bar(&article.scroll).auto()),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .when(!whole, |el| el.p(px(24.)))
                .bg(c("layerBg"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.articles.clear();
                        this.leave_article(window, cx);
                    }),
                )
                .child(panel),
        )
    }
}

impl Article {
    /// The pictures of it that can be looked at, in their order
    pub fn pictures(&self) -> impl Iterator<Item = &Media> {
        self.blocks.iter().flatten().filter_map(|block| match &block.piece {
            Piece::Picture(media, None) => Some(media),
            _ => None,
        })
    }
}

/// An article for the made-up chats
fn demo() -> Vec<PageBlock> {
    let plain = |text: &str| RichText::Plain(types::RichTextPlain { text: text.into() });
    let bold = |text: &str| RichText::Bold(Box::new(types::RichTextBold { text: plain(text) }));
    let link = |text: &str| {
        let url = "https://www.rust-lang.org/learn".into();
        RichText::Url(Box::new(types::RichTextUrl { text: plain(text), url, is_cached: true }))
    };
    let texts = |texts| RichText::RichTexts(types::RichTexts { texts });
    let photo = |id, (width, height)| {
        let file = types::File { id, ..types::File::default() };
        let size = types::PhotoSize { photo: file, width, height, ..types::PhotoSize::default() };
        let caption = types::PageBlockCaption { text: plain("Снимок к статье"), credit: plain("") };
        let photo = Some(types::Photo { sizes: vec![size], ..types::Photo::default() });
        PageBlock::Photo(types::PageBlockPhoto { photo, caption, url: String::new() })
    };
    let paragraph = |text| PageBlock::Paragraph(types::PageBlockParagraph { text });
    let item = |label: &str, text: &str| types::PageBlockListItem {
        label: label.into(),
        page_blocks: vec![paragraph(plain(text))],
    };
    let cell = |text: &str, is_header| types::PageBlockTableCell {
        text: Some(plain(text)),
        is_header,
        colspan: 1,
        rowspan: 1,
        align: tdlib_rs::enums::PageBlockHorizontalAlignment::Left,
        valign: tdlib_rs::enums::PageBlockVerticalAlignment::Top,
    };
    vec![
        PageBlock::Title(types::PageBlockTitle { title: plain("Почему стоит попробовать Rust") }),
        PageBlock::AuthorDate(types::PageBlockAuthorDate {
            author: plain("Редакция"),
            publish_date: 1_760_000_000,
        }),
        paragraph(texts(vec![
            plain("Язык помогает писать "),
            bold("надёжные и быстрые"),
            plain(" программы. Начать можно "),
            link("с учебника"),
            plain(", он бесплатный."),
        ])),
        photo(1, (800, 534)),
        photo(5, (640, 360)),
        PageBlock::Header(types::PageBlockHeader { header: plain("Что внутри") }),
        PageBlock::List(types::PageBlockList {
            items: vec![
                item("1.", "Компилятор находит ошибки до запуска"),
                item("2.", "Нет сборщика мусора, поэтому нет и внезапных пауз"),
            ],
        }),
        PageBlock::BlockQuote(types::PageBlockBlockQuote {
            text: plain("Если программа собралась, она обычно работает."),
            credit: plain("Народная мудрость"),
        }),
        PageBlock::Preformatted(types::PageBlockPreformatted {
            text: plain("fn main() {\n    println!(\"Привет!\");\n}"),
            language: "rust".into(),
        }),
        PageBlock::Table(types::PageBlockTable {
            caption: plain("Сравнение"),
            cells: vec![
                vec![cell("Язык", true), cell("Память", true)],
                vec![cell("Rust", false), cell("Проверяет компилятор", false)],
            ],
            is_bordered: true,
            is_striped: false,
        }),
        PageBlock::Details(types::PageBlockDetails {
            header: plain("Подробности"),
            page_blocks: vec![paragraph(plain("Этот текст виден, только если раскрыть раздел."))],
            is_open: false,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_article_is_taken_apart() {
        let mut reader = Reader::default();
        reader.all(&demo(), "https://example.com/");
        let words = |at: usize| match &reader.blocks[at].piece {
            Piece::Text(_, words) => words.clone(),
            other => panic!("{other:?}"),
        };
        let first = words(2);
        let (bold, link) = (&first.marks[0], &first.links[0]);
        assert_eq!(&first.text[bold.0.clone()], "надёжные и быстрые");
        assert!(bold.1.bold && !bold.1.italic);
        assert_eq!((&first.text[link.0.clone()], link.2), ("с учебника", true));
        let labels: Vec<_> = reader.blocks.iter().filter_map(|b| b.label.as_deref()).collect();
        assert_eq!(labels, ["1.", "2."]);
        assert!(reader.blocks.iter().all(|block| block.depth <= 1));
        assert_eq!(reader.blocks.last().unwrap().within, [1]);
        assert!(reader.open.is_empty());
        let article = Article { blocks: Some(reader.blocks), ..Article::new(String::new()) };
        assert_eq!(article.pictures().map(|media| media.full).collect::<Vec<_>>(), [1, 5]);
    }

    #[test]
    fn a_word_is_found_everywhere_on_the_page() {
        let mut reader = Reader::default();
        reader.all(&demo(), "https://example.com");
        let mut article = Article::new(String::new());
        article.blocks = Some(reader.blocks);
        // In the title, in a table, and in the part that is folded
        let text = |(id, part): (usize, std::ops::Range<usize>)| {
            let blocks = article.blocks.as_ref().unwrap();
            let words = super::words_in(id / super::BLOCK, &blocks[id / super::BLOCK].piece);
            let (_, text) = words.into_iter().find(|(own, _)| *own == id).unwrap();
            text[part].to_string()
        };
        let found: Vec<_> = article.look_for("rust").into_iter().map(text).collect();
        assert!(found.len() > 1 && found.iter().all(|word| word == "Rust"), "{found:?}");
        assert_eq!([article.look_for("ПАМЯТЬ").len(), article.look_for("раскрыть").len()], [1, 1]);
        assert!(article.look_for("").is_empty());
    }
}
