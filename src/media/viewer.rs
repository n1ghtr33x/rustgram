//! Photos and videos on the whole screen: what is shown, the keys and the
//! mouse. Sizes are those of media_view.style.

use crate::{
    app::keys::{Keys, View},
    chats::swipe::Goal,
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf, tn},
    kit::theme::c,
    media::motion,
    media::playback::{Action, countdown, radial},
    media::viewer_film::{Boost, Film},
    media::viewer_list::{List, merged},
    media::viewer_menu::Shown,
    media::viewer_more::{More, cut_to},
    media::viewer_place::{Place, Room},
    media::viewer_thumbs::Strip,
    messages::rich,
    telegram::model::{self, CardKind, Media, MediaKind, Message},
    ui::{LINE, Rustgram, measure},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, Hsla, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PinchEvent, Pixels, Point,
    RenderImage, Rgba, ScrollDelta, ScrollEvent, Stateful, Window, WindowControlArea,
    WindowId, div, img, prelude::*, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{self, MessageProperties, MessageSelfDestructType},
    functions,
};

/// mediaviewWaitHide, mediaviewHideDuration, mediaviewShowDuration, mediaviewFadeDuration
const WAIT: u64 = 1100;
pub(super) const HIDE: u64 = 600;
pub(super) const SHOW: u64 = 200;
pub(super) const FADE: u64 = 150;
/// kFrameStepThrottleMs
const STEP: Duration = Duration::from_millis(150);
/// mediaviewDeltaFromLastAction
const DELTA: f32 = 5.;
/// QApplication::startDragDistance
const DRAG: f32 = 10.;
/// kPinchZoomStep
const PINCH: f32 = 0.25;
/// mediaviewTitleButton
const TITLE: (f32, f32) = (44., 32.);
/// mediaviewControllerSize, and mediaviewCaptionPadding.bottom around it
pub(super) const PANEL: (f32, f32) = (480., 72.);
pub(super) const SKIP: f32 = 6.;
/// mediaviewGroupPadding above and below mediaviewGroupHeight
pub(super) const STRIP: f32 = 14. + 80. + 14.;
/// mediaviewCaptionMargin
const MARGIN: f32 = 11.;
/// kMaximizedIconOpacity, kNormalIconOpacity and kOverBackgroundOpacity
const DIM: f32 = 0.6;
const DIM_APART: f32 = 0.9;
const OVER: f32 = 0.2775;
/// mediaviewSaveMsgShowing, mediaviewSaveMsgShown, mediaviewSaveMsgHiding
const SAVED: [u64; 3] = [200, 2000, 2500];
/// kMaxDisplayImageSize, and kReadMaxArea of pictures that came as files
const LARGEST: f32 = 4096.;
const MOST_POINTS: u64 = 12_032 * 9_024;

thread_local! {
    /// The windows that are kept out of screenshots now
    static KEPT: RefCell<HashSet<WindowId>> = RefCell::default();
    /// Quarter turns against the clock by chat and message. They last until
    /// the program ends, as in Telegram Desktop.
    static TURNS: RefCell<HashMap<(i64, i64), u8>> = RefCell::default();
    /// How many viewers have been opened. What was begun in one must not end
    /// in another: a picture that was being made, a timer, a saved file.
    static OPENED: Cell<u64> = const { Cell::new(0) };
}

/// What is leafed through together.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Sort {
    /// Photos and videos
    #[default]
    Films,
    Gifs,
    /// Pictures that were sent as files
    Files,
}

/// The chat, the message, the turns and the mirroring that a picture was made for.
type MadeKey = (i64, i64, u8, (bool, bool));

/// One picture or video among those that can be leafed through.
#[derive(Clone)]
pub struct Shot {
    pub chat: i64,
    /// Negative for profile photos, which belong to no message.
    pub message: i64,
    pub title: String,
    pub date: i64,
    pub caption: String,
    pub media: Media,
    pub vanishes: bool,
}

/// What the mouse can be over.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Over {
    Left,
    Right,
    Save,
    Turn,
    More,
    Close,
    Size,
    Minimize,
    Header,
    Name,
    Date,
}

/// A value that goes to another one in a straight line.
#[derive(Clone, Copy)]
pub(super) struct Fade {
    from: f32,
    to: f32,
    since: Instant,
    ms: u64,
}

impl Fade {
    pub fn at(value: f32) -> Self {
        Self { from: value, to: value, since: Instant::now(), ms: 1 }
    }

    pub fn now(&self) -> f32 {
        let part = self.since.elapsed().as_secs_f32() / anim::span(self.ms).as_secs_f32();
        self.from + (self.to - self.from) * part.min(1.)
    }

    pub fn go(&mut self, to: f32, ms: u64) {
        if self.to != to {
            *self = Self { from: self.now(), to, since: Instant::now(), ms };
        }
    }

    pub fn goal(&self) -> f32 {
        self.to
    }

    pub fn moving(&self) -> bool {
        self.from != self.to && self.since.elapsed() < anim::span(self.ms)
    }
}

/// What may be done with the message that is shown.
#[derive(Clone, Copy, Default)]
pub(super) struct Rights {
    pub forward: bool,
    /// Without the name of the author
    pub copy: bool,
    pub save: bool,
    pub for_self: bool,
    pub for_all: bool,
}

/// How a picture that disappears goes: once it was seen, or when its time is over.
#[derive(Clone, Copy)]
pub(super) enum Ttl {
    Once,
    Timer { until: Instant, total: f32 },
}

/// A press of the left button that has not been released.
#[derive(Clone, Copy)]
struct Press {
    from: Point<Pixels>,
    place: Place,
    moved: bool,
    /// It began on the picture, which can be dragged then
    inside: bool,
    /// It began on a video
    film: bool,
}

/// A photo as it looks turned or mirrored.
#[derive(Clone)]
pub(super) struct Made {
    key: MadeKey,
    image: Arc<RenderImage>,
}

/// The last frame of a GIF that was turned: as it was, how far, and turned
#[derive(Clone)]
pub(super) struct Spun {
    from: Arc<RenderImage>,
    turns: u8,
    image: Arc<RenderImage>,
}

/// The word that a file was saved, with the file.
#[derive(Clone)]
pub(super) struct Saved {
    path: PathBuf,
    film: bool,
    since: Instant,
}

#[derive(Clone)]
pub struct Viewer {
    /// Which of the opened viewers this is
    pub(super) born: u64,
    pub(super) shots: Rc<Vec<Shot>>,
    pub(super) at: usize,
    /// For each of them the album it was sent in, or zero
    pub(super) albums: Rc<Vec<i64>>,
    pub(super) sort: Sort,
    /// Where the picture lies once it was zoomed or moved. Until then it follows the window.
    place: Option<Place>,
    /// Where it glides from, and since when
    glide: Option<((f32, f32, f32, f32), Instant)>,
    press: Option<Press>,
    /// Where an arrow was pressed last: a click there does not close the viewer.
    leafed: Option<Point<Pixels>>,
    mouse: Point<Pixels>,
    /// Parts of a step of the wheel and of a pinch
    wheel: f32,
    pinch: f32,
    pub(super) flip: (bool, bool),
    pub(super) made: Option<Made>,
    spun: RefCell<Option<Spun>>,
    /// The GIF that vanishes of which a picture was seen last
    watched: Cell<i64>,
    /// What is being made
    making: Option<MadeKey>,
    /// A video takes the whole screen
    pub(super) full: bool,
    /// The window was not full screen before.
    restore: bool,
    /// How much is seen of the buttons and texts, and of the panel of a video
    pub(super) controls: Fade,
    pub(super) panel: Fade,
    /// Changes with everything the user does
    awake: u64,
    overs: [Fade; 11],
    pub(super) menu: Option<Shown>,
    pub(super) film: Film,
    pub(super) boost: Boost,
    saved: Option<Saved>,
    pub(super) rights: Option<(i64, Rights)>,
    /// How the shown message disappears, if it does
    ttl: Option<(i64, Ttl)>,
    pub(super) more: More,
    pub(super) list: List,
    pub(super) strip: Strip,
}

impl Viewer {
    pub fn shows(&self, chat: i64, message: i64) -> bool {
        self.shots.get(self.at).is_some_and(|s| s.chat == chat && s.message == message)
    }

    /// Whether it is one of those that are leafed through
    pub fn holds(&self, chat: i64, message: i64) -> bool {
        self.shots.iter().any(|shot| (shot.chat, shot.message) == (chat, message))
    }

    /// Whether there is something to leaf to, back and on
    pub(super) fn neighbours(&self) -> [bool; 2] {
        [self.at > 0, self.at + 1 < self.shots.len()]
    }

    pub(super) fn shot(&self) -> &Shot {
        &self.shots[self.at]
    }

    pub(super) fn turns(&self) -> u8 {
        turns_of(self.shot().chat, self.shot().message)
    }

    /// What a made picture of the shown one is made for now.
    fn made_key(&self) -> MadeKey {
        (self.shot().chat, self.shot().message, self.turns(), self.flip)
    }

    /// The made picture, if it is the shown one as it is turned and mirrored now.
    fn made_now(&self) -> Option<&Made> {
        self.made.as_ref().filter(|made| made.key == self.made_key())
    }

    /// The size of the picture as it is turned.
    fn size(&self) -> (f32, f32) {
        let media = &self.shot().media;
        let (w, h) = (media.width.max(1.), media.height.max(1.));
        if self.turns() % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// What may be done with the message that is shown, once it is known.
    pub(super) fn rights(&self) -> Rights {
        let known = self.rights.filter(|(message, _)| *message == self.shot().message);
        known.map(|(_, rights)| rights).unwrap_or_default()
    }

    pub(super) fn over(&self, over: Over) -> f32 {
        self.overs[over as usize].now()
    }

    /// Lets the pictures go that were made for it.
    fn forget(self, cx: &mut gpui::App) {
        let spun = self.spun.into_inner().map(|spun| spun.image);
        for image in self.made.map(|made| made.image).into_iter().chain(spun) {
            cx.drop_image(image, None);
        }
    }
}

/// What of one sort is among the messages.
pub(super) fn kinds(chat: i64, messages: &[Message], sort: Sort) -> Vec<Shot> {
    let shot = |m: &Message| {
        let media = if sort == Sort::Files { picture_file(m) } else { m.media.clone() }?;
        let seen = match media.kind {
            MediaKind::Photo => sort != Sort::Gifs,
            MediaKind::Video => sort == Sort::Films,
            MediaKind::Gif => sort == Sort::Gifs,
            _ => false,
        };
        (seen && m.story.is_none()).then(|| Shot {
            chat,
            message: m.id,
            title: m.sender.clone(),
            date: m.date,
            caption: m.text.clone(),
            media,
            vanishes: m.vanishes,
        })
    };
    messages.iter().filter_map(shot).collect()
}

/// Everything among the messages that can be looked at on the whole screen.
pub fn shots(chat: i64, messages: &[Message]) -> Vec<Shot> {
    kinds(chat, messages, Sort::Films)
}

/// Whether a file is a picture that can be looked at here, by its name.
fn pictured(name: &str) -> bool {
    let extension = Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    extension.is_some_and(|e| ["jpg", "jpeg", "png", "webp", "bmp"].contains(&e.as_str()))
}

/// A picture that was sent as a file, as it is shown until its file has come:
/// Telegram tells only the shape of it, by the small picture it has sent.
pub(super) fn picture_file(message: &Message) -> Option<Media> {
    /// The longer side of what is not here yet
    const LONG: f32 = 1280.;
    let card = message.card.as_ref().filter(|_| !message.vanishes)?;
    let CardKind::Document { name, thumb } = &card.kind else { return None };
    if !pictured(name) {
        return None;
    }
    let small = thumb.as_deref();
    let (width, height) = small.map_or((1., 1.), |small| (small.width.max(1.), small.height.max(1.)));
    let fit = LONG / width.max(height);
    Some(Media {
        kind: MediaKind::Photo,
        label: name.clone(),
        file: small.map_or(card.file, |small| small.file),
        full: card.file,
        thumb: small.map_or(card.file, |small| small.thumb),
        motion: None,
        clip: None,
        width: (width * fit).round(),
        height: (height * fit).round(),
        preview: small.and_then(|small| small.preview.clone()),
        veiled: false,
    })
}

/// How large a picture that came as a file is shown, if it can be:
/// larger ones are shown smaller, as they are made.
fn file_size(path: &Path) -> Option<(f32, f32)> {
    let (width, height) = image::image_dimensions(path).ok()?;
    if width as u64 * height as u64 > MOST_POINTS {
        return None;
    }
    let fit = (LARGEST / width.max(height) as f32).min(1.);
    Some(((width as f32 * fit).round(), (height as f32 * fit).round()))
}

/// langDateTimeFull
pub fn full_date(date: i64) -> String {
    let (year, month, day) = model::civil(model::day(date));
    let month = tf(&format!("lng_month_day{month}"), &[]);
    let (day, year) = (day.to_string(), year.to_string());
    let words = tf("lng_month_day_year", &[("day", &day), ("month", &month), ("year", &year)]);
    tf("lng_mediaview_date_time", &[("date", &words), ("time", &model::clock(date))])
}

/// A date with its time, as `today at 12:38` (Ui::FormatDateTime).
pub fn when(date: i64) -> String {
    let time = model::clock(date);
    match model::day(model::now()) - model::day(date) {
        0 => tf("lng_mediaview_today", &[("time", &time)]),
        1 => tf("lng_mediaview_yesterday", &[("time", &time)]),
        _ => full_date(date),
    }
}

/// What lights up behind a button under the mouse (OverBackgroundColor).
fn over_color() -> Hsla {
    let back = Rgba::from(c("mediaviewBg"));
    let mix = |part: f32| part * (0.15 * 0.85 / (1. - 0.85 * 0.85)) + 0.15 / (1. - 0.85 * 0.85);
    Rgba { r: mix(back.r), g: mix(back.g), b: mix(back.b), a: 1. }.into()
}

/// How many lines one step of the wheel scrolls, as Windows is set up.
pub fn wheel_lines() -> f32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut lines = 3u32;
    // SAFETY: Windows writes one number to where it is told.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some(&mut lines as *mut u32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    (lines as f32).clamp(1., 100.)
}

/// Takes the mouse pointer away until it moves, if it is over this window.
fn hide_pointer(window: &Window) {
    use windows::Win32::{
        Foundation::{HWND, POINT},
        UI::WindowsAndMessaging::{GetCursorPos, SetCursor, WindowFromPoint},
    };
    let Some(handle) = crate::app::hidden::handle(window) else { return };
    let mut at = POINT::default();
    // SAFETY: plain calls; the pointer is only changed while it is over this window.
    unsafe {
        if GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == HWND(handle as *mut _) {
            SetCursor(None);
        }
    }
}

/// How a picture is turned, by quarters against the clock
pub(super) fn turns_of(chat: i64, message: i64) -> u8 {
    TURNS.with_borrow(|turns| turns.get(&(chat, message)).copied().unwrap_or(0))
}

/// Whether a window is kept out of screenshots
pub(super) fn is_kept(window: &Window) -> bool {
    KEPT.with_borrow(|kept| kept.contains(&window.window_handle().window_id()))
}

/// Keeps the window out of screenshots and recordings, or lets it into them
/// again (applyScreenshotProtection). It is asked with every picture that is
/// drawn, so that nothing is seen before it is kept, or after it was let go.
pub(super) fn keep_from_capture(window: &Window, on: bool) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
    };
    let id = window.window_handle().window_id();
    if !KEPT.with_borrow_mut(|kept| if on { kept.insert(id) } else { kept.remove(&id) }) {
        return;
    }
    let Some(handle) = crate::app::hidden::handle(window) else { return };
    let affinity = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    // SAFETY: a plain call for the window's own handle.
    let _ = unsafe { SetWindowDisplayAffinity(HWND(handle as *mut _), affinity) };
}

/// What of a formatted text is left when only its first bytes are.
fn within(entities: &[rich::Entity], len: usize) -> Vec<rich::Entity> {
    let left = |entity: &rich::Entity| {
        let whole = entity.range.end <= len || !matches!(entity.kind, rich::Kind::Custom(_));
        let range = entity.range.start..entity.range.end.min(len);
        (whole && !range.is_empty()).then(|| rich::Entity { range, kind: entity.kind.clone() })
    };
    entities.iter().filter_map(left).collect()
}

/// The places of a window where there is nothing but its background, by which
/// it is dragged: above the picture, beside it and below it, but not where
/// the arrows, the words and the buttons are. Each has its left, top, width
/// and height; `bottom` is where what stands below the picture begins.
fn empty_places((vw, vh): (f32, f32), (left, top, w, h): (f32, f32, f32, f32), bottom: f32) -> Vec<[f32; 4]> {
    // mediaviewControlSize, mediaviewHeaderTop
    let (side, head) = (90., 47.);
    let bottom = bottom.min(vh - 54.);
    let (above, below) = (top.clamp(TITLE.1, bottom), (top + h).clamp(TITLE.1, bottom));
    let (from, to) = (left.clamp(side, vw - side), (left + w).clamp(side, vw - side));
    [
        // The title, up to its three buttons
        [0., 0., vw - 3. * TITLE.0, TITLE.1.min(top.max(TITLE.1))],
        [0., TITLE.1, vw, above.min(head) - TITLE.1],
        [side, head, vw - 2. * side, above - head],
        [side, above.max(head), from - side, below - above.max(head)],
        [to, above.max(head), vw - side - to, below - above.max(head)],
        [side, below, vw - 2. * side, bottom - below],
    ]
    .into_iter()
    .filter(|place| place[2] > 0. && place[3] > 0.)
    .collect()
}

/// The picture as PNG, for the clipboard.
fn png(image: &RenderImage) -> Option<Vec<u8>> {
    Some(crate::editor::draw::png(&motion::rgba(image)?)).filter(|bytes| !bytes.is_empty())
}

/// Reads a photo, mirrors and turns it, and makes it no larger than is shown.
fn make(path: &Path, turns: u8, flip: (bool, bool)) -> Option<Arc<RenderImage>> {
    let mut picture = looked(path, turns, flip)?;
    picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Some(crate::media::motion::opaque_bgra(picture))
}

/// A picture as it looks turned and mirrored, no larger than is shown.
pub fn looked(path: &Path, turns: u8, flip: (bool, bool)) -> Option<image::RgbaImage> {
    file_size(path)?;
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut picture = reader.decode().ok()?.to_rgba8();
    if flip.0 {
        image::imageops::flip_horizontal_in_place(&mut picture);
    }
    if flip.1 {
        image::imageops::flip_vertical_in_place(&mut picture);
    }
    let (w, h) = picture.dimensions();
    let fit = LARGEST / w.max(h) as f32;
    if fit < 1. {
        let side = |v: u32| ((v as f32 * fit).round() as u32).max(1);
        picture = image::imageops::resize(&picture, side(w), side(h), image::imageops::FilterType::Triangle);
    }
    Some(crate::media::player::turned(picture, turns))
}

impl Rustgram {
    /// Shows a message of a chat, with the others of the same chat beside it.
    pub fn view_message(
        &mut self,
        chat: i64,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(story) = self.message(chat, message).and_then(|m| m.story) {
            self.watch_shared(story, window, cx);
            return;
        }
        let kind = self.message(chat, message).and_then(|m| Some(m.media.as_ref()?.kind));
        let sort = if kind == Some(MediaKind::Gif) { Sort::Gifs } else { Sort::Films };
        let loaded = match self.log_message(message) {
            // The recent actions have it, and the chat has not.
            Some(message) => Some(kinds(chat, std::slice::from_ref(message), sort)),
            None => self.chat(chat).map(|chat| kinds(chat.id, &chat.messages, sort)),
        };
        let mut loaded = loaded.unwrap_or_default();
        // Pictures that disappear are only opened by a click on them.
        let alone = loaded.iter().any(|shot| shot.message == message && shot.vanishes);
        if alone {
            loaded.retain(|shot| shot.message == message);
        } else {
            loaded.retain(|shot| !shot.vanishes);
        }
        self.view(loaded, message, window, cx);
        if let Some(viewer) = &mut self.viewer {
            viewer.sort = sort;
            viewer.list.whole = !alone;
        }
        self.viewer_load(cx);
    }

    /// Shows a picture that was sent as a file, with the others of the chat
    /// or, from there, of its shared media. One that has not come yet comes
    /// while it is shown. Returns whether there was one to show.
    pub fn view_file(
        &mut self,
        chat: i64,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Whether the clicked file is a picture is told without reading any.
        let Some(media) = self.found_message(chat, message).and_then(picture_file) else { return false };
        match self.files.get(&media.full) {
            Some(path) if file_size(path).is_none() => return false,
            Some(_) => {}
            // A second click stops what the first one has begun.
            None if self.coming(chat, message, media.full, cx).is_some() => return false,
            None => self.view_file_comes((chat, message), media.full, cx),
        }
        let shared = self.profile.as_ref().filter(|profile| profile.peer == chat).map(|profile| &profile.shared);
        let lists = self.chat(chat).map(|chat| &chat.messages).into_iter().chain(shared);
        // The newest of the shared media is the first there.
        let mut lists = lists.map(|messages| merged(&[], kinds(chat, messages, Sort::Files)));
        let Some(shots) = lists.find(|shots| shots.iter().any(|shot| shot.message == message)) else { return false };
        self.view(shots, message, window, cx);
        if let Some(viewer) = &mut self.viewer {
            viewer.sort = Sort::Files;
            viewer.list.whole = true;
        }
        self.viewer_load(cx);
        true
    }

    pub fn view(
        &mut self,
        shots: Vec<Shot>,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = shots.iter().position(|shot| shot.message == message) else { return };
        // An answer that has come after the lock opens no window in front of it.
        if crate::app::lock::on() {
            return;
        }
        if self.pip_instead(&shots[at], window, cx) {
            return;
        }
        // One that has a window of its own may show something else already.
        if let Some(old) = self.viewer.take() {
            self.play_none_of(&old.shots);
            old.forget(cx);
        }
        self.menu = None;
        let born = OPENED.with(|opened| opened.replace(opened.get() + 1));
        self.viewer = Some(Viewer {
            born,
            shots: Rc::new(shots),
            at,
            albums: Rc::default(),
            sort: Sort::Films,
            place: None,
            glide: None,
            press: None,
            leafed: None,
            mouse: window.mouse_position(),
            wheel: 0.,
            pinch: 0.,
            flip: (false, false),
            made: None,
            spun: RefCell::default(),
            watched: Cell::default(),
            making: None,
            full: false,
            restore: false,
            controls: Fade::at(1.),
            panel: Fade::at(1.),
            awake: 0,
            overs: [Fade::at(0.); 11],
            menu: None,
            film: Film::default(),
            boost: Boost::default(),
            saved: None,
            rights: None,
            ttl: None,
            more: More::default(),
            list: List::default(),
            strip: Strip::default(),
        });
        self.viewer_stand(window, cx);
        self.viewer_index();
        self.show_shot(0, cx);
        self.viewer_wake(cx);
    }

    /// The window of the viewer takes the whole screen while the viewer is over it.
    pub(super) fn viewer_restore(&mut self, back: bool, window: &mut Window) {
        let full = window.is_fullscreen();
        let Some(viewer) = &mut self.viewer else { return };
        let turn = if back { viewer.restore && full } else { !full };
        if turn {
            crate::app::hidden::toggle_fullscreen(window);
        }
        viewer.restore = !back && (viewer.restore || turn);
        // It lies anew, and what the mouse was over is elsewhere.
        (viewer.place, viewer.glide, viewer.press) = (None, None, None);
        viewer.overs = [Fade::at(0.); 11];
    }

    pub fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer.is_some() && !self.viewer_covers() && self.viewer_is_here(window) {
            return self.viewer_home(Self::close_viewer, window, cx);
        }
        self.viewer_restore(true, window);
        self.viewer_window_close(cx);
        let Some(viewer) = self.viewer.take() else { return };
        self.play_none_of(&viewer.shots);
        viewer.forget(cx);
        self.stop_film(cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Whether the viewer shows a picture whose time is over.
    pub fn view_is_over(&self) -> bool {
        let Some(shot) = self.viewer.as_ref().map(Viewer::shot) else {
            return false;
        };
        let message = self
            .chat(shot.chat)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == shot.message));
        // The parts of a bought post have numbers that no message has.
        shot.vanishes && shot.message > 0 && message.is_none_or(|message| message.media.is_none())
    }

    /// The message of a shot, wherever it was found.
    pub(super) fn shot_message(&self, shot: &Shot) -> Option<&Message> {
        let found = self.viewer.iter().flat_map(|viewer| viewer.list.found.iter());
        let shared = self.profile.iter().flat_map(|profile| &profile.shared);
        self.message(shot.chat, shot.message)
            .or_else(|| found.chain(shared).find(|m| m.id == shot.message))
    }

    /// Whether a shot is a picture that was sent as a file.
    pub(super) fn shot_is_file(&self, shot: &Shot) -> bool {
        shot.media.clip.is_none() && self.shot_message(shot).is_some_and(|m| m.card.is_some())
    }

    /// Asks for the file of the current picture, or starts the current video.
    /// `step` tells which way the user leafs.
    fn show_shot(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        (viewer.place, viewer.glide, viewer.press) = (None, None, None);
        (viewer.flip, viewer.full, viewer.menu) = ((false, false), false, None);
        (viewer.film, viewer.boost) = (Film::default(), Boost::default());
        let shot = viewer.shot().clone();
        let goes_on =
            self.playing.borrow().as_ref().is_some_and(|p| p.plays(shot.chat, shot.message));
        if goes_on {
            // It has come back from the small window.
            self.pip_close(cx);
        } else {
            self.stop_film(cx);
        }
        match shot.media.clip {
            // A GIF plays as it does in the chat, beside whatever sounds.
            Some(clip) if shot.media.kind == MediaKind::Gif => self.want_files(&[clip.file], cx),
            Some(clip) if self.files.contains_key(&clip.file) || self.streams(shot.chat, shot.message) => {
                if !goes_on {
                    self.start_playing(shot.chat, shot.message, clip.file, cx);
                }
            }
            Some(clip) => {
                self.download_and(clip.file, Some((shot.chat, shot.message)), cx);
            }
            None => self.want_files(&[shot.media.full], cx),
        }
        self.viewer_make(cx);
        self.viewer_ask_more(cx);
        self.viewer_ask_rights(cx);
        self.viewer_preload(step, cx);
        self.viewer_strip_moved(cx);
        self.viewer_load(cx);
        cx.notify();
    }

    /// Loads the neighbours before they are asked for (preloadData).
    fn viewer_preload(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let (back, on) = match step {
            0 => (1, 1),
            step if step < 0 => (3, 1),
            _ => (1, 3),
        };
        let near = viewer.at.saturating_sub(back)..=(viewer.at + on).min(viewer.shots.len() - 1);
        let wanted: Vec<i32> = viewer.shots[near]
            .iter()
            .filter(|shot| !shot.vanishes)
            .flat_map(|shot| match shot.media.clip {
                // Films come when they are opened, their pictures now.
                Some(_) => [shot.media.file, shot.media.thumb],
                // A file may be of any size: it comes when it is shown.
                None if viewer.sort == Sort::Files => [shot.media.file, shot.media.thumb],
                None => [shot.media.full, shot.media.thumb],
            })
            .collect();
        self.want_files(&wanted, cx);
    }

    /// Finds out what may be done with the message that is shown.
    fn viewer_ask_rights(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(viewer) = &mut self.viewer else { return };
        let (chat, message, vanishes) = {
            let shot = viewer.shot();
            (shot.chat, shot.message, shot.vanishes)
        };
        if message <= 0 || viewer.rights.is_some_and(|(known, _)| known == message) {
            return;
        }
        let Some(client) = client else {
            // The made-up chats allow everything but what is protected.
            let all = !vanishes && !self.is_file_kept(chat, message);
            let Some(viewer) = &mut self.viewer else { return };
            let rights = Rights { forward: all, copy: all, save: all, for_self: true, for_all: true };
            viewer.rights = Some((message, rights));
            // In the made-up chats only the films among the shared media have ads.
            if chat == 9220 && viewer.shot().media.kind == MediaKind::Video {
                self.viewer_ask_ads(cx);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(MessageProperties::MessageProperties(found)) =
                functions::get_message_properties(chat, message, client).await
            else {
                return;
            };
            let rights = Rights {
                forward: found.can_be_forwarded,
                copy: found.can_be_copied,
                save: found.can_be_saved,
                for_self: found.can_be_deleted_only_for_self,
                for_all: found.can_be_deleted_for_all_users,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(viewer) = this.viewer.as_mut().filter(|v| v.shows(chat, message)) {
                    viewer.rights = Some((message, rights));
                    if found.can_get_video_advertisements {
                        this.viewer_ask_ads(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The picture of a message is seen now, or its sound is heard: Telegram
    /// is told, and the time of what vanishes runs from then.
    pub(super) fn has_opened(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        self.mark_opened(chat, message, cx);
        let client = self.client();
        let shown = |viewer: &&mut Viewer| viewer.shows(chat, message) && viewer.shot().vanishes && message > 0;
        let Some(viewer) = self.viewer.as_mut().filter(shown) else { return };
        let Some(client) = client else {
            // Half a minute, to see the time go.
            let timer = Ttl::Timer { until: Instant::now() + Duration::from_secs(30), total: 30. };
            viewer.ttl = Some((message, if message % 2 == 0 { timer } else { Ttl::Once }));
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Message::Message(sent)) = functions::get_message(chat, message, client).await else { return };
            let ttl = match sent.self_destruct_type {
                Some(MessageSelfDestructType::Immediately) => Ttl::Once,
                Some(MessageSelfDestructType::Timer(timer)) => {
                    let total = timer.self_destruct_time.max(1) as f32;
                    let left = Some(sent.self_destruct_in as f32).filter(|left| *left > 0.);
                    Ttl::Timer { until: Instant::now() + Duration::from_secs_f32(left.unwrap_or(total)), total }
                }
                None => return,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(viewer) = this.viewer.as_mut().filter(|viewer| viewer.shows(chat, message)) {
                    viewer.ttl = Some((message, ttl));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Returns whether there was a picture to go to.
    pub fn leaf(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &mut self.viewer else { return false };
        let Some(at) = viewer.at.checked_add_signed(step).filter(|at| *at < viewer.shots.len()) else {
            // The search may have stopped among files that are no pictures.
            self.viewer_load(cx);
            return false;
        };
        viewer.at = at;
        self.show_shot(step, cx);
        true
    }

    pub(super) fn viewer_go(&mut self, message: i64, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if let Some(at) = viewer.shots.iter().position(|shot| shot.message == message) {
            let step = at as isize - viewer.at as isize;
            viewer.at = at;
            self.show_shot(step, cx);
        }
    }

    /// Shows the buttons again and lets them go when nothing happens (activateControls).
    pub(super) fn viewer_wake(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        viewer.controls.go(1., SHOW);
        viewer.panel.go(1., SHOW);
        viewer.awake += 1;
        let (born, number) = (viewer.born, viewer.awake);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(WAIT)).await;
            let _ = this.update_in(cx, |this, window, cx| this.viewer_doze(born, number, window, cx));
        })
        .detach();
        cx.notify();
    }

    /// Lets the buttons go, unless the user is busy with them (hideControls).
    fn viewer_doze(&mut self, born: u64, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        // The timer of a viewer that is closed counts for nothing in the next one.
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.born == born) else { return };
        let busy = viewer.menu.as_ref().is_some_and(Shown::is_open)
            || viewer.film.speeds.as_ref().is_some_and(Shown::is_open)
            || viewer.film.sliding
            || viewer.press.is_some();
        if viewer.awake != number || busy {
            return;
        }
        viewer.controls.go(0., HIDE);
        if viewer.full {
            viewer.panel.go(0., HIDE);
        }
        match self.windows.viewer.as_ref().and_then(|apart| apart.window) {
            Some(open) => drop(open.update(cx, |_, window, _| hide_pointer(window))),
            None => hide_pointer(window),
        }
        cx.notify();
    }

    fn viewer_over(&mut self, over: Over, on: bool, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        viewer.overs[over as usize].go(if on { 1. } else { 0. }, FADE);
        if over == Over::More && on {
            self.viewer_drop_down(cx);
        }
        cx.notify();
    }

    /// The window as a room for the shown picture, the size of the picture
    /// and where it lies.
    fn viewer_lie(&self, window: &Window) -> Option<(Room, (f32, f32), Place)> {
        let viewer = self.viewer.as_ref()?;
        let view = window.viewport_size();
        let film = viewer.shot().media.kind == MediaKind::Video;
        let strip = if viewer.album().len() > 1 { STRIP } else { 0. };
        let below = if film { self.viewer_panel_tall(viewer) + 2. * SKIP + strip } else { 0. };
        let room = Room { view: (view.width.as_f32(), view.height.as_f32()), below, full: viewer.full };
        let size = viewer.size();
        Some((room, size, viewer.place.unwrap_or_else(|| room.usual(size))))
    }

    /// The left, top, width and height of the picture at this moment.
    fn viewer_rect(&self, window: &Window) -> Option<(f32, f32, f32, f32)> {
        let (room, size, place) = self.viewer_lie(window)?;
        let to = room.rect(size, place);
        let glide = self.viewer.as_ref()?.glide;
        let Some((from, since)) = glide.filter(|(_, since)| since.elapsed() < anim::span(SHOW))
        else {
            return Some(to);
        };
        // widgetFadeDuration, in a straight line
        let t = since.elapsed().as_secs_f32() / anim::span(SHOW).as_secs_f32();
        let between = |a: f32, b: f32| a + (b - a) * t;
        Some((between(from.0, to.0), between(from.1, to.1), between(from.2, to.2), between(from.3, to.3)))
    }

    /// Lets the picture glide from where it is to a new place.
    fn viewer_move(&mut self, place: Place, window: &Window, cx: &mut Context<Self>) {
        let from = self.viewer_rect(window);
        let Some(viewer) = &mut self.viewer else { return };
        viewer.glide = from.map(|from| (from, Instant::now()));
        viewer.place = Some(place);
        cx.notify();
    }

    /// One step larger or smaller around a point, or with zero to the size
    /// of the room and back.
    pub fn viewer_zoom(
        &mut self,
        step: i32,
        anchor: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((room, size, place)) = self.viewer_lie(window) else { return };
        let anchor = anchor.map(|at| (at.x.as_f32(), at.y.as_f32()));
        let new = match step {
            0 => room.reset(size, place),
            step if step > 0 => room.larger(size, place, anchor),
            _ => room.smaller(size, place, anchor),
        };
        if new != place {
            self.viewer_move(new, window, cx);
        }
    }

    /// A video takes the whole screen, or gives it back (playbackToggleFullScreen).
    pub fn viewer_full(&mut self, window: &Window, cx: &mut Context<Self>) {
        let from = self.viewer_rect(window);
        let Some(viewer) = &mut self.viewer else { return };
        if viewer.shot().media.kind != MediaKind::Video {
            return;
        }
        viewer.full = !viewer.full;
        (viewer.place, viewer.menu) = (None, None);
        viewer.glide = from.map(|from| (from, Instant::now()));
        self.viewer_wake(cx);
    }

    /// Turns the picture by a quarter against the clock (playbackControlsRotate).
    fn viewer_turn(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let (key, turns) = ((viewer.shot().chat, viewer.shot().message), (viewer.turns() + 1) % 4);
        TURNS.with_borrow_mut(|all| all.insert(key, turns));
        (viewer.place, viewer.glide) = (None, None);
        self.viewer_make(cx);
        cx.notify();
    }

    /// Mirrors a photo.
    fn viewer_flip(&mut self, upside: bool, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if viewer.shot().media.kind != MediaKind::Photo {
            return;
        }
        if upside {
            viewer.flip.1 = !viewer.flip.1;
        } else {
            viewer.flip.0 = !viewer.flip.0;
        }
        self.viewer_make(cx);
        cx.notify();
    }

    /// What the shown picture is to be made as, and from which file, if it
    /// cannot be drawn as it lies there: it is turned or mirrored, or it came
    /// as a file and may be of any size. A film is turned by its player; this
    /// is for what stands for it until it plays. A photo that vanishes is
    /// always made: so it is known when it is seen.
    fn viewer_to_make(&self, viewer: &Viewer) -> Option<(MadeKey, i32)> {
        let shot = viewer.shot();
        let key = viewer.made_key();
        let watched = shot.vanishes && shot.media.clip.is_none();
        let plain = key.2 == 0 && key.3 == (false, false) && !watched && !self.shot_is_file(shot);
        let file = if shot.media.clip.is_some() { shot.media.file } else { shot.media.full };
        (!plain).then_some((key, file))
    }

    /// Whether that picture is neither made nor being made, though its file is here.
    fn viewer_lacks_made(&self, viewer: &Viewer) -> bool {
        self.viewer_to_make(viewer).is_some_and(|(key, file)| {
            let known = viewer.made.as_ref().is_some_and(|made| made.key == key);
            !known && viewer.making != Some(key) && self.files.contains_key(&file)
        })
    }

    /// Makes the picture that the shown one is drawn as, where it needs one.
    fn viewer_make(&mut self, cx: &mut Context<Self>) {
        let wanted = self.viewer.as_ref().map(|viewer| (self.viewer_to_make(viewer), self.viewer_lacks_made(viewer)));
        let Some(viewer) = &mut self.viewer else { return };
        let (key, file) = match wanted {
            Some((Some(wanted), true)) => wanted,
            Some((None, _)) => {
                if let Some(made) = viewer.made.take() {
                    cx.drop_image(made.image, None);
                }
                return;
            }
            _ => return,
        };
        let Some(path) = self.files.get(&file).cloned() else { return };
        // How large a picture is that came as a file is known only now.
        if viewer.sort == Sort::Files
            && let Some((width, height)) = file_size(&path)
        {
            let at = viewer.at;
            let media = &mut Rc::make_mut(&mut viewer.shots)[at].media;
            (media.width, media.height) = (width, height);
        }
        viewer.making = Some(key);
        let born = viewer.born;
        let work = cx.background_executor().spawn(async move { make(&path, key.2, key.3) });
        cx.spawn(async move |this, cx| {
            // A picture that cannot be read stays as one that is being made,
            // so that it is not asked for with every frame.
            let Some(image) = work.await else { return };
            let _ = this.update(cx, |this, cx| {
                // Another viewer may show a message with the same number by now.
                let Some(viewer) = this.viewer.as_mut().filter(|viewer| viewer.born == born) else { return };
                // It is made: when it is wanted again after another one, it is made again.
                if viewer.making == Some(key) {
                    viewer.making = None;
                }
                if viewer.made_key() == key {
                    let old = viewer.made.replace(Made { key, image });
                    // A turned one was seen before it was turned. A film is
                    // opened by its player, and this is only its still picture.
                    let first = old.as_ref().is_none_or(|old| (old.key.0, old.key.1) != (key.0, key.1));
                    if first && viewer.shot().vanishes && viewer.shot().media.clip.is_none() {
                        this.has_opened(key.0, key.1, cx);
                    }
                    if let Some(old) = old {
                        cx.drop_image(old.image, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Returns whether the key was meant for the viewer.
    pub fn viewer_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.viewer_is_here(window) {
            return self.once_key(event, cx);
        }
        let Some(viewer) = &mut self.viewer else { return false };
        let key = event.keystroke.key.as_str();
        let film = viewer.shot().media.kind == MediaKind::Video;
        let (full, awake) = (viewer.full, viewer.controls.goal() > 0.);
        let menus = viewer.menu.as_ref().is_some_and(Shown::is_open)
            || viewer.film.speeds.as_ref().is_some_and(Shown::is_open);
        let digit = key.parse::<u8>().ok().filter(|_| key.len() == 1);
        match key {
            "escape" if menus => {
                self.viewer_close_menus(cx);
            }
            "k" if film => self.viewer_play(cx),
            // A short press pauses, a long one plays faster while it lasts.
            "space" if film => {
                if !event.is_held {
                    self.viewer_hold(None, cx);
                }
            }
            "j" | "l" if film => {
                self.viewer_wake(cx);
                self.viewer_skip(if key == "j" { -10. } else { 10. });
            }
            "escape" if full => self.viewer_full(window, cx),
            _ if full => {
                // The whole screen belongs to the film: the keys move in it.
                let held = event.keystroke.modifiers.control;
                match (key, digit) {
                    (_, Some(tenths)) if !held => {
                        self.viewer_wake(cx);
                        self.viewer_seek(tenths as f64 / 10.);
                    }
                    ("left", _) | ("right", _) if !held => {
                        self.viewer_wake(cx);
                        self.viewer_skip(if key == "left" { -5. } else { 5. });
                    }
                    ("f", _) if held => self.viewer_full(window, cx),
                    _ => {}
                }
            }
            "escape" => {
                // A film that is shown while it comes is left like any other.
                let shot = viewer.shot().clone();
                match shot.media.clip.map(|clip| clip.file).filter(|file| self.shot_coming(&shot, *file, cx)) {
                    Some(file) => self.cancel_download(file, cx),
                    None => self.close_viewer(window, cx),
                }
            }
            "enter" if film => self.viewer_play(cx),
            "left" | "right" => {
                if awake {
                    self.viewer_wake(cx);
                }
                self.leaf(if key == "left" { -1 } else { 1 }, cx);
            }
            "h" => self.viewer_flip(false, cx),
            "v" => self.viewer_flip(true, cx),
            "f" if event.keystroke.modifiers.control => self.viewer_full(window, cx),
            "f11" => crate::app::hidden::toggle_fullscreen(window),
            "0" if event.keystroke.modifiers.control => self.viewer_zoom(0, None, window, cx),
            _ => {}
        }
        cx.notify();
        true
    }

    /// The keys of the viewer that the table of `app/keys.rs` has, because
    /// they have signs or are held with Ctrl or Alt: the rest of
    /// handleKeyPress. Returns whether the key was meant for the viewer; one
    /// that was not comes to `viewer_key` next.
    pub fn viewer_command(&mut self, key: View, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &self.viewer else { return false };
        let film = viewer.shot().media.kind == MediaKind::Video;
        let (full, again) = (viewer.full, Keys::repeats(cx));
        match key {
            // A key that is held asks once.
            View::Save | View::Full if again => {}
            View::Save => self.viewer_save_as(cx),
            View::Full if film => self.viewer_full(window, cx),
            View::Frame(forward) if film => self.viewer_frame_step(forward, again, cx),
            View::Chapter(forward) if film => return self.viewer_chapter(if forward { 1 } else { -1 }, cx),
            // The whole screen belongs to the film.
            View::Zoom(_) if full => {}
            View::Zoom(larger) => self.viewer_zoom(if larger { 1 } else { -1 }, None, window, cx),
            View::Full | View::Frame(_) | View::Chapter(_) => return false,
        }
        true
    }

    fn viewer_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.viewer_let_go(cx) {
            self.viewer_play(cx);
        }
    }

    /// Plays or pauses the video that is shown.
    pub(super) fn viewer_play(&mut self, cx: &mut Context<Self>) {
        let Some(shot) = self.viewer.as_ref().map(|v| v.shot().clone()) else { return };
        let Some(clip) = shot.media.clip else { return };
        let plays = self.playing.borrow().as_ref().is_some_and(|p| p.plays(shot.chat, shot.message));
        // A film that is still coming is left alone: this is not its button.
        if plays || self.files.contains_key(&clip.file) {
            self.press(shot.chat, shot.message, clip.file, Action::Play, cx);
        }
        self.viewer_wake(cx);
    }

    /// Goes on in the film by so many seconds, or back (seekRelativeTime).
    fn viewer_skip(&mut self, seconds: f64) {
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
            player.skip(seconds);
        }
    }

    /// Shows the next picture of a film that stands, or the one before; the
    /// keys for it are `.` and `,`. A key that is held waits for the picture
    /// before it asks for the next one.
    fn viewer_frame_step(&mut self, forward: bool, again: bool, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if again && viewer.film.stepped.is_some_and(|at| at.elapsed() < STEP) {
            return;
        }
        let playing = self.playing.borrow();
        let film = playing.as_ref().filter(|player| player.track.film && player.state.paused);
        let Some(player) = film.filter(|p| viewer.shows(p.track.chat, p.track.message)) else { return };
        player.step(forward);
        drop(playing);
        viewer.film.stepped = Some(Instant::now());
        self.viewer_wake(cx);
    }

    /// Goes to a part of the film (restartAtProgress).
    fn viewer_seek(&mut self, part: f64) {
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
            player.seek(part);
        }
    }

    /// The picture of a GIF at this moment. It plays as it does in the chat.
    /// ponytail: what plays it draws no side longer than 1024, so a larger
    /// GIF is shown softer; its own player would be needed for more.
    fn viewer_gif(&self, viewer: &Viewer, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let (media, turns) = (&viewer.shot().media, viewer.turns());
        let file = media.motion.filter(|_| media.kind == MediaKind::Gif)?;
        let fit = (1024. / media.width.max(media.height).max(1.)).min(1.);
        let frame = self.motions.show(file, self.files.get(&file)?, (media.width * fit, media.height * fit))?;
        let mut spun = viewer.spun.borrow_mut();
        let known = spun.as_ref().filter(|spun| Arc::ptr_eq(&spun.from, &frame) && spun.turns == turns);
        let image = match known {
            Some(known) => return Some(known.image.clone()),
            None if turns == 0 => None,
            None => {
                let (size, pixels) = (frame.size(0), frame.as_bytes(0)?.to_vec());
                let picture = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
                Some(motion::opaque_bgra(crate::media::player::turned(picture, turns)))
            }
        };
        let old = std::mem::replace(&mut *spun, image.clone().map(|image| Spun { from: frame.clone(), turns, image }));
        if let Some(old) = old {
            // This window draws now, so it cannot be told at once.
            cx.defer(move |cx| cx.drop_image(old.image, None));
        }
        Some(image.unwrap_or(frame))
    }

    /// Puts the photo that is shown, or the frame of the video, into the clipboard.
    pub fn copy_shot(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let shot = viewer.shot().clone();
        if shot.vanishes || (shot.message > 0 && !viewer.rights().save) {
            return;
        }
        // What was made for another picture or another turn is not this one.
        let made = viewer.made_now().map(|made| made.image.clone());
        let before = crate::app::hidden::clipboard_number();
        let playing = self.playing.borrow();
        let film = playing.as_ref().filter(|p| p.plays(shot.chat, shot.message));
        if let Some(player) = film.filter(|player| player.shown.is_some()) {
            // A frame is copied as large as the film is, not as it is shown.
            player.ask_still();
            let shown = player.shown.clone();
            drop(playing);
            cx.spawn(async move |this, cx| {
                let mut still = None;
                for _ in 0..50 {
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                    let taken = this.update(cx, |this, _| {
                        let playing = this.playing.borrow();
                        let film = playing.as_ref().filter(|p| p.plays(shot.chat, shot.message));
                        film.and_then(|player| player.take_still())
                    });
                    match taken {
                        Ok(None) => continue,
                        Ok(taken) => still = taken,
                        Err(_) => return,
                    }
                    break;
                }
                if let Some(image) = still.or(shown) {
                    let _ = this.update(cx, |this, cx| this.copy_image(image, before, cx));
                }
            })
            .detach();
            return;
        }
        drop(playing);
        let gif = self.viewer.as_ref().and_then(|viewer| self.viewer_gif(viewer, cx));
        match (gif.or(made), self.files.get(&shot.media.full).cloned()) {
            (Some(image), _) => self.copy_image(image, before, cx),
            (None, Some(path)) if shot.media.kind == MediaKind::Photo => self.copy_picture(path, cx),
            _ => self.notify_user(t("own_file_loading").into(), cx),
        }
    }

    /// Puts a picture into the clipboard as PNG, unless something else has
    /// been put there since it was asked for: `before` is the number of the
    /// clipboard at that time.
    fn copy_image(&mut self, image: Arc<RenderImage>, before: u32, cx: &mut Context<Self>) {
        let packed = cx.background_executor().spawn(async move { png(&image) });
        cx.spawn(async move |this, cx| {
            let packed = packed.await;
            let _ = this.update(cx, |this, cx| {
                if crate::app::hidden::clipboard_number() != before {
                    return;
                }
                let text = match packed {
                    Some(bytes) => {
                        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
                        crate::app::hidden::copy(cx, gpui::ClipboardItem::new_image(&image));
                        t("own_image_copied")
                    }
                    None => t("own_image_copy_failed"),
                };
                this.notify_user(text.into(), cx);
            });
        })
        .detach();
    }

    /// The file of the picture or video that is shown, if it has come.
    pub(super) fn shot_file(&self) -> Option<PathBuf> {
        let shot = self.viewer.as_ref()?.shot();
        let file = shot.media.clip.map_or(shot.media.full, |clip| clip.file);
        self.files.get(&file).cloned()
    }

    /// Copies the picture or video to the downloads folder.
    pub(super) fn save_shot(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let shot = viewer.shot();
        if shot.vanishes {
            return self.notify_user(t("own_vanishing_not_saved").into(), cx);
        }
        if crate::media::save::asks() {
            return self.viewer_save_as(cx);
        }
        let film = shot.media.clip.is_some();
        let of = (viewer.born, shot.chat, shot.message);
        let Some(path) = self.shot_file() else {
            if let Some(clip) = shot.media.clip.filter(|_| film) {
                // It goes to the same folder once all of it is here.
                let folder = crate::media::save::downloads().map(crate::media::save::Target::Folder);
                self.download_listed((of.1, of.2), clip.file, folder, cx);
            }
            self.notify_user(t("own_file_loading").into(), cx);
            return;
        };
        let Some(folder) = crate::media::save::downloads() else {
            crate::app::files::reveal(&path, cx);
            return;
        };
        let copy = cx.background_executor().spawn(async move { crate::media::save::copy_free(&path, &folder) });
        cx.spawn(async move |this, cx| {
            let done = copy.await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(path) => this.viewer_saved(of, path, film, cx),
                Err(error) => {
                    eprintln!("viewer: {error}");
                    this.notify_user(t("own_file_save_failed").into(), cx);
                }
            });
        })
        .detach();
    }

    /// Tells in the middle of the viewer where the file went (showSaveMsgToast).
    /// `of` is the viewer and the chat and message it showed when it was asked
    /// to save: over anything else the words would be about another picture,
    /// so there it is told as of any other file.
    fn viewer_saved(&mut self, of: (u64, i64, i64), path: PathBuf, film: bool, cx: &mut Context<Self>) {
        let same = |viewer: &&mut Viewer| viewer.born == of.0 && viewer.shows(of.1, of.2);
        let Some(viewer) = self.viewer.as_mut().filter(same) else {
            return self.notify_user(t("own_file_saved").into(), cx);
        };
        viewer.saved = Some(Saved { path, film, since: Instant::now() });
        // It stays as it is for a while, so somebody has to draw its leaving.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(SAVED[0] + SAVED[1])).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn viewer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_wake(cx);
        if self.viewer_close_menus(cx) {
            return;
        }
        let Some((_, _, place)) = self.viewer_lie(window) else { return };
        let Some((left, top, w, h)) = self.viewer_rect(window) else { return };
        let Some(viewer) = &mut self.viewer else { return };
        let (x, y) = (event.position.x.as_f32(), event.position.y.as_f32());
        let inside = (left..left + w).contains(&x) && (top..top + h).contains(&y);
        let film = viewer.shot().media.kind == MediaKind::Video && (inside || viewer.full);
        if film && event.click_count == 2 {
            // The first click has paused it, this one makes up for that.
            viewer.press = None;
            self.viewer_let_go(cx);
            self.viewer_full(window, cx);
            self.viewer_play(cx);
            return;
        }
        viewer.press = Some(Press { from: event.position, place, moved: false, inside, film });
        if film {
            self.viewer_hold(Some(x), cx);
        }
    }

    fn viewer_moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((room, size, _)) = self.viewer_lie(window) else { return };
        let apart = !self.viewer_covers();
        let Some(viewer) = &mut self.viewer else { return };
        let far = |from: Point<Pixels>| {
            (event.position.x - from.x).as_f32().abs() + (event.position.y - from.y).as_f32().abs()
        };
        if viewer.leafed.is_some_and(|at| far(at) >= DELTA) {
            viewer.leafed = None;
        }
        let stirred = far(viewer.mouse) >= DELTA;
        if stirred {
            viewer.mouse = event.position;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            viewer.press = None;
        } else if let Some(press) = viewer.press.as_mut().filter(|press| !press.film) {
            press.moved |= far(press.from) >= DRAG;
            let (_, _, w, h) = room.rect(size, press.place);
            if press.moved && press.inside && apart && !viewer.full && w <= room.view.0 && h <= room.view.1 {
                // A picture that is seen whole moves its window: setBodyTitleArea
                viewer.press = None;
                crate::app::native::drag(window, cx);
            } else if press.moved && press.inside {
                let x = press.place.x + (event.position.x - press.from.x).as_f32();
                let y = press.place.y + (event.position.y - press.from.y).as_f32();
                viewer.place = Some(room.kept(size, Place { x, y, ..press.place }));
                viewer.glide = None;
                cx.notify();
            }
        }
        self.viewer_boost_drag(event.position.x.as_f32(), cx);
        if stirred {
            self.viewer_wake(cx);
        }
    }

    fn viewer_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_wake(cx);
        let rect = self.viewer_rect(window);
        let Some(viewer) = &mut self.viewer else { return };
        let Some(press) = viewer.press.take() else { return };
        let (x, y) = (event.position.x.as_f32(), event.position.y.as_f32());
        let inside = rect.is_some_and(|(left, top, w, h)| {
            (left..left + w).contains(&x) && (top..top + h).contains(&y)
        });
        let near = |at: Point<Pixels>| (x - at.x.as_f32()).abs() + (y - at.y.as_f32()).abs() < DELTA;
        if press.film {
            // A long press only played faster.
            if self.viewer_let_go(cx) && (inside || self.viewer.as_ref().is_some_and(|v| v.full)) {
                self.viewer_play(cx);
            }
        } else if !press.moved && y > TITLE.1 && !viewer.leafed.is_some_and(near) && self.viewer_covers() {
            self.close_viewer(window, cx);
        }
    }

    fn viewer_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if viewer.menu.as_ref().is_some_and(Shown::is_open) {
            return;
        }
        let (along, exact) = match event.delta {
            ScrollDelta::Lines(lines) => (lines.y / wheel_lines(), false),
            // 120 is one step of a wheel.
            ScrollDelta::Pixels(far) => (far.y.as_f32() / 120., true),
        };
        viewer.wheel += along;
        while let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.wheel.abs() >= 1.) {
            let up = viewer.wheel > 0.;
            viewer.wheel -= if up { 1. } else { -1. };
            if event.modifiers.control {
                self.viewer_zoom(if up { 1 } else { -1 }, Some(event.position), window, cx);
            } else if !exact && !viewer.full {
                // Only a real wheel leafs.
                self.leaf(if up { -1 } else { 1 }, cx);
            }
        }
    }

    fn viewer_pinch(&mut self, event: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        viewer.pinch += event.delta;
        while let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.pinch.abs() >= PINCH) {
            let grows = viewer.pinch > 0.;
            viewer.pinch -= if grows { PINCH } else { -PINCH };
            self.viewer_zoom(if grows { 1 } else { -1 }, Some(event.position), window, cx);
        }
    }

    /// How much is seen of a button that the mouse is not over (controlOpacity)
    fn viewer_dim(&self) -> f32 {
        if self.viewer_covers() { DIM } else { DIM_APART }
    }

    /// A round button with a picture: lighter and on a disc under the mouse.
    fn viewer_button(
        &self,
        viewer: &Viewer,
        over: Over,
        names: &[(&'static str, &'static str)],
        seen: f32,
        scale: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let level = viewer.over(over);
        let light = (level + (1. - level) * self.viewer_dim()) * seen;
        div()
            .id(over as usize)
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.viewer_over(over, *on, cx)))
            .child(
                div()
                    .relative()
                    .size(px(36.)) // mediaviewIconOver
                    .rounded(px(18.))
                    .bg(over_color().opacity(OVER * level * seen))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(names.iter().map(|(name, color)| {
                        icon(name, c(color), scale).absolute().opacity(light)
                    })),
            )
    }

    pub fn render_viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(viewer) = self.viewer.as_ref().filter(|_| self.viewer_is_here(window)) else {
            keep_from_capture(window, self.once_hides() || self.pay_hides(cx));
            return None;
        };
        // The file of a picture that is to be made may have come only now.
        if self.viewer_lacks_made(viewer) {
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = view.update(cx, |this, cx| this.viewer_make(cx));
            });
        }
        let gif = self.viewer_gif(viewer, cx);
        // Nothing else tells that a GIF is seen: it has no player and is not made.
        let (chat, message, vanishes) = (viewer.shot().chat, viewer.shot().message, viewer.shot().vanishes);
        if vanishes && gif.is_some() && viewer.watched.replace(message) != message {
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = view.update(cx, |this, cx| this.has_opened(chat, message, cx));
            });
        }
        // Nothing here changes it, so the pieces can share it.
        let cx = &*cx;
        let scale = window.scale_factor();
        let shot = viewer.shot();
        let media = &shot.media;
        let view = window.viewport_size();
        let (vw, vh) = (view.width.as_f32(), view.height.as_f32());
        let film = media.kind == MediaKind::Video;
        let rights = viewer.rights();
        // What may not be saved is not for screenshots either, and nothing is
        // until it is known what may be done with a message. This also holds
        // for a picture that is leaving (refreshScreenshotProtection).
        let known = viewer.rights.is_some_and(|(message, _)| message == shot.message);
        let free = shot.message <= 0 || (known && rights.save);
        keep_from_capture(window, shot.vanishes || !free || self.once_hides());
        let (left, top, w, h) = self.viewer_rect(window)?;
        let turns = viewer.turns();
        let changed = self.viewer_to_make(viewer).is_some();
        let made = viewer.made_now();
        // Until it is made, what is known of it as it lies there will do.
        let upright = turns == 0 && viewer.flip == (false, false);
        // In a film on the whole screen only its panel is left.
        let seen = if viewer.full { 0. } else { viewer.controls.now() };

        let mut playing = self.playing.borrow_mut();
        let mut player = playing.as_mut().filter(|p| p.plays(shot.chat, shot.message));
        let frame = player.as_mut().and_then(|player| {
            player.turn(turns);
            // No sharper than the video itself.
            let ratio = (media.width.max(media.height).max(1.) / (w.max(h) * scale)).min(1.);
            player.resize((w * scale * ratio, h * scale * ratio));
            player.shown.clone()
        });
        let state = player.as_ref().map(|player| (player.state.clone(), player.progress()));
        drop(playing);
        let frame = frame.or(gif);

        let own = frame.map(img).or(made.map(|made| img(made.image.clone()))).or_else(|| {
            let small = self.files.get(&media.file);
            let path = match changed {
                // As it lies in the file it would be stretched, or is too
                // large, and what vanishes is not seen before it is opened.
                true => small.filter(|_| upright && media.file != media.full && !shot.vanishes),
                false => self.files.get(&media.full).or(small),
            };
            path.map(|path| img(path.clone()))
        });
        let preview = media.preview.clone().filter(|_| if changed { upright && made.is_none() } else { true });
        let layer = |image: gpui::Img| {
            image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Contain)
        };
        let file = media.clip.map_or(media.full, |clip| clip.file);
        let loaded = self.files.contains_key(&file);
        // A film that plays while it comes has the line of its panel for that.
        let transfer = self.progress.get(&file).filter(|_| !loaded && state.is_none()).copied();
        let waits = state.as_ref().is_some_and(|(state, _)| {
            state.received.is_some() && !state.ended && (state.waits || state.duration <= 0.)
        });

        let strip = if viewer.album().len() > 1 && !viewer.full { STRIP } else { 0. };
        let panel_top = vh - strip - self.viewer_panel_tall(viewer) - SKIP;

        // The words at the bottom left (updateHeader, updateControls).
        let message = self.shot_message(shot);
        let header = self.viewer_header(viewer);
        let has_all = shot.message > 0 && viewer.sort != Sort::Gifs;
        // A picture of a page has none.
        let date = if shot.date == 0 { String::new() } else { when(shot.date) };
        let name = shot.title.clone();
        let width_of = |text: &str, weight| measure(text, 4000., weight, window).0.ceil();
        let header_width = width_of(&header, FontWeight::SEMIBOLD).min(vw / 3.);
        let name_width = width_of(&name, FontWeight::NORMAL).min(vw / 3.);
        let bullet = "\u{2022}";
        let words = match name.is_empty() {
            true => width_of(&date, FontWeight::NORMAL),
            // mediaviewTextSkipHalf on both sides of the bullet
            false => {
                name_width + 5. + width_of(bullet, FontWeight::NORMAL) + 5. + width_of(&date, FontWeight::NORMAL)
            }
        };
        // What the album and the caption may take (resizeCenteredControls).
        let beside = 14. + header_width.max(words) + MARGIN;
        let middle = (vw - 2. * beside).max(160. + 2. * MARGIN); // msgMinWidth

        let word = |over: Over, top: f32, link: bool| {
            let level = if link { viewer.over(over) } else { 0. };
            div()
                .id(over as usize)
                .relative()
                .h(px(LINE))
                .opacity((level + (1. - level) * self.viewer_dim()) * seen)
                .when(link, |el| {
                    el.cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| this.viewer_over(over, *on, cx)))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(top))
                                .h(px(1.))
                                .bg(c("mediaviewControlFg").opacity(level)),
                        )
                })
        };
        // The line under a link lies one below the letters.
        let under = LINE - 3.;

        let mut caption_top = vh;
        let caption = (!shot.caption.is_empty() && !viewer.full).then(|| {
            let key = (shot.chat, shot.message);
            let entities = message.map(|m| m.entities.clone()).unwrap_or_default();
            let room = |text: &str, entities: &[rich::Entity]| {
                rich::measure(key, text, entities, middle - 2. * MARGIN, &self.selecting, window)
            };
            let tall = |room: &rich::Room| room.lines as f32 * rich::line_height() + room.extra;
            // No more than a quarter of the screen, in whole lines, with three
            // dots where it is cut.
            let most = ((vh / 4.) / rich::line_height()).floor().max(1.) * rich::line_height();
            let cut = cut_to(&shot.caption, |text| tall(&room(text, &within(&entities, text.len()))) <= most);
            let (words, entities) = match &cut {
                Some(cut) => (cut.as_str(), within(&entities, cut.len() - 3)),
                None => (shot.caption.as_str(), entities),
            };
            let room = room(words, &entities);
            let tall = tall(&room).min(most);
            let bottom = match (film, strip > 0.) {
                (true, _) => panel_top - MARGIN,
                (false, true) => vh - strip,
                (false, false) => vh - MARGIN,
            };
            caption_top = bottom - tall - 2. * SKIP;
            let look = rich::Look {
                text: c("mediaviewCaptionFg"),
                link: c("mediaviewTextLinkFg"),
                mono: c("mediaviewCaptionFg"),
                bar: c("mediaviewCaptionFg"),
                selection: c("mediaviewCaptionFg").opacity(0.3),
            };
            let pictures = entities.iter().filter_map(|entity| {
                let rich::Kind::Custom(id) = entity.kind else { return None };
                let file = self.custom.get(&id)?.media.as_ref()?.motion?;
                let frame = self.motions.show(file, self.files.get(&file)?, (18. * scale, 18. * scale))?;
                Some((entity.range.clone(), frame))
            });
            let text = rich::draw(
                key,
                words,
                &entities,
                pictures.collect(),
                Vec::new(),
                None,
                &room.long,
                look,
                scale,
                &self.selecting,
                &cx.weak_entity(),
            );
            div()
                .id("caption")
                .absolute()
                .left(px(((vw - room.widest) / 2.).floor() - MARGIN))
                .top(px(caption_top))
                .px(px(MARGIN)) // mediaviewCaptionPadding
                .py(px(SKIP))
                .rounded(px(6.)) // mediaviewCaptionRadius
                .bg(c("mediaviewCaptionBg"))
                .text_color(c("mediaviewCaptionFg"))
                .opacity(seen)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().w(px(room.widest + 1.)).h(px(tall)).overflow_hidden().child(text))
        });

        let nav = |over: Over, name: &'static str, shadow: &'static str| {
            // mediaviewControlSize wide, mediaviewHeaderTop from the top and the bottom
            self.viewer_button(viewer, over, &[(shadow, "windowShadowFg"), (name, "mediaviewControlFg")], seen, scale, cx)
                .top(px(47.))
                .w(px(90.))
                .h(px(vh - 2. * 47.))
        };
        // mediaviewIconSize, counted from the right
        let corner = |over: Over, name: &'static str, place: f32| {
            self.viewer_button(viewer, over, &[(name, "mediaviewControlFg")], seen, scale, cx)
                .left(px(vw - 46. * place))
                .top(px(vh - 54.))
                .w(px(46.))
                .h(px(54.))
        };
        // The buttons of the title, counted from the right
        let title = |over: Over, shadow: &'static str, name: &'static str, place: f32| {
            let level = viewer.over(over);
            div()
                .id(over as usize)
                .absolute()
                .left(px(vw - TITLE.0 * place))
                .top_0()
                .w(px(TITLE.0))
                .h(px(TITLE.1))
                .bg(over_color().opacity(OVER * level * seen))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_hover(cx.listener(move |this, on: &bool, _, cx| this.viewer_over(over, *on, cx)))
                .children([(shadow, "windowShadowFg"), (name, "mediaviewControlFg")].map(|(name, color)| {
                    let light = (level + (1. - level) * self.viewer_dim()) * seen;
                    icon(name, c(color), scale).absolute().left_0().top_0().opacity(light)
                }))
        };
        let apart = !self.viewer_covers();
        let saves = !shot.vanishes && (shot.message <= 0 || rights.save);

        let saved = viewer.saved.as_ref().and_then(|saved| {
            let passed = saved.since.elapsed().as_secs_f32() / anim::span(1).as_secs_f32();
            let [showing, shown, hiding] = SAVED.map(|ms| ms as f32);
            let seen = match passed {
                passed if passed < showing => passed / showing,
                passed if passed < showing + shown => 1.,
                passed => 1. - (passed - showing - shown) / hiding,
            };
            (seen > 0.).then(|| {
                if seen < 1. {
                    window.request_animation_frame();
                }
                let key = if saved.film { "lng_mediaview_video_saved_to" } else { "lng_mediaview_saved_to" };
                let (before, after) = t(key).split_once("{downloads}").unwrap_or((t(key), ""));
                let path = saved.path.clone();
                let line = div().absolute().inset_0().flex().items_center().justify_center();
                line.child(
                    div()
                        .id("saved")
                        .relative()
                        .pl(px(55.)) // mediaviewSaveMsgPadding
                        .pt(px(19.))
                        .pr(px(29.))
                        .pb(px(20.))
                        .rounded(px(9.)) // mediaviewControllerRadius
                        .bg(c("mediaviewSaveMsgBg"))
                        .text_color(c("mediaviewSaveMsgFg"))
                        .text_size(px(16.)) // mediaviewSaveMsgStyle
                        .opacity(seen)
                        .flex()
                        .whitespace_nowrap()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            icon("mediaview_save_check", c("mediaviewSaveMsgFg"), scale)
                                .absolute()
                                .left(px(23.)) // mediaviewSaveMsgCheckPos
                                .top(px(21.)),
                        )
                        .child(before.to_string())
                        .child(
                            div()
                                .id("saved-where")
                                .cursor_pointer()
                                .text_color(c("mediaviewTextLinkFg"))
                                .child(t("lng_mediaview_downloads"))
                                .on_click(cx.listener(move |_, _, _, cx| crate::app::files::reveal(&path, cx))),
                        )
                        .child(after.to_string()),
                )
            })
        });

        let moving = viewer.controls.moving()
            || viewer.panel.moving()
            || viewer.overs.iter().any(Fade::moving)
            || viewer.glide.is_some_and(|(_, since)| since.elapsed() < anim::span(SHOW))
            || transfer.is_some();
        if moving {
            window.request_animation_frame();
        }

        let overlay = div()
            .id("viewer")
            .track_focus(&self.viewer_focus)
            .occlude()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(if viewer.full { c("mediaviewVideoBg") } else { c("mediaviewBg") })
            .text_color(c("mediaviewControlFg"))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| this.viewer_key_up(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::viewer_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let (x, y) = (event.position.x.as_f32(), event.position.y.as_f32());
                    let inside = (left..left + w).contains(&x) && (top..top + h).contains(&y);
                    // Beside the picture there is nothing to ask about (handleContextMenu).
                    if !this.viewer_close_menus(cx) && inside && y > TITLE.1 {
                        this.viewer_menu(event.position, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.viewer_wake(cx);
                    this.viewer_zoom(0, None, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(Self::viewer_moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::viewer_up))
            .on_scroll(cx.listener(Self::viewer_wheel))
            .on_pinch(cx.listener(Self::viewer_pinch))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .children(preview.map(|preview| layer(img(preview))))
                    .children(own.map(layer))
                    // The shades that keep the buttons seen on a light picture
                    .when(seen > 0., |el| {
                        el.child(
                            icon("mediaview_shadow_bottom", c("windowShadowFg"), scale)
                                .absolute()
                                .left(px(-left))
                                .top(px(vh - 70. - top))
                                .w(px(vw))
                                .h(px(70.))
                                .object_fit(ObjectFit::Fill)
                                .opacity(seen),
                        )
                        .child(
                            icon("mediaview_shadow_top", c("windowShadowFg"), scale)
                                .absolute()
                                .left(px(vw - 150. - left))
                                .top(px(-top))
                                .opacity(seen),
                        )
                    }),
            )
            .children((transfer.is_some() || (film && !loaded && state.is_none())).then(|| {
                // radialSize, in the middle of the window
                let (done, total) = transfer.unwrap_or((0, 0));
                let part = if total > 0 { done as f32 / total as f32 } else { 0. };
                let name = match (film, transfer.is_some()) {
                    (false, _) => None,
                    (true, true) => Some("history_file_cancel"),
                    (true, false) => Some("history_file_download"),
                };
                let (chat, id) = (shot.chat, shot.message);
                div()
                    .id("loading")
                    .absolute()
                    .left(px((vw - 50.) / 2.))
                    .top(px((vh - 50.) / 2.))
                    .size(px(50.))
                    .rounded(px(25.))
                    .bg(c("radialBg"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(transfer.is_some(), |el| el.child(radial(part)))
                    .children(name.map(|name| icon(name, c("historyFileThumbIconFg"), scale)))
                    .when(film, |el| {
                        el.cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.press(chat, id, file, Action::Play, cx);
                            }))
                    })
            }))
            .when(waits, |el| {
                // The ring of a film that waits for its next part (waitingShown)
                let ring = anim::infinite_radial("waiting", 50. - 2. * 5., 3., c("radialFg"));
                let disc = div().absolute().left(px((vw - 50.) / 2.)).top(px((vh - 50.) / 2.)).size(px(50.));
                el.child(disc.p(px(5.)).rounded(px(25.)).bg(c("radialBg")).child(ring))
            })
            .children(saved)
            .children(viewer.ttl.filter(|(message, _)| *message == shot.message).map(|(_, ttl)| {
                // ttlMediaBadgeSize, mediaviewTtlSkip from the corner that has no buttons
                let badge = div()
                    .absolute()
                    .left(px(16.))
                    .top(px(16.))
                    .size(px(44.))
                    .rounded(px(22.))
                    .bg(c("radialBg"))
                    .text_color(c("radialFg"))
                    .flex()
                    .items_center()
                    .justify_center();
                match ttl {
                    Ttl::Once => badge
                        .child(icon("chat_audio_once", c("mediaviewControlFg"), scale))
                        .child(self.viewer_once_tip(shot, window)),
                    Ttl::Timer { until, total } => {
                        let left = until.saturating_duration_since(Instant::now()).as_secs_f32();
                        if left > 0. {
                            window.request_animation_frame();
                        }
                        badge
                            .child(countdown((left / total).min(1.)))
                            .child(tn("lng_seconds_tiny", left.ceil() as i64, &[]))
                    }
                }
            }))
            .children(self.viewer_boost_sign(viewer, window))
            .children(self.viewer_chapter_sign(viewer, window));
        // What is not seen still works: a click on an arrow comes without a move.
        let overlay = if !viewer.full {
            overlay
                .when(viewer.at > 0, |el| {
                    el.child(
                        nav(Over::Left, "mediaview_prev", "mediaview_prev_shadow").left_0().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if this.leaf(-1, cx)
                                    && let Some(viewer) = &mut this.viewer
                                {
                                    viewer.leafed = Some(event.position);
                                }
                                this.viewer_wake(cx);
                            }),
                        ),
                    )
                })
                .when(viewer.at + 1 < viewer.shots.len(), |el| {
                    el.child(
                        nav(Over::Right, "mediaview_next", "mediaview_next_shadow")
                            .left(px(vw - 90.))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if this.leaf(1, cx)
                                        && let Some(viewer) = &mut this.viewer
                                    {
                                        viewer.leafed = Some(event.position);
                                    }
                                    this.viewer_wake(cx);
                                }),
                            ),
                    )
                })
                .child(
                    title(Over::Close, "mediaview_title_viewer_shadow_close", "mediaview_title_viewer_button_close", 1.)
                        .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx))),
                )
                .child(
                    match apart {
                        true => title(Over::Size, "mediaview_title_viewer_shadow_maximize", "mediaview_title_viewer_button_maximize", 2.),
                        false => title(Over::Size, "mediaview_title_viewer_shadow_restore", "mediaview_title_viewer_button_restore", 2.),
                    }
                    .on_click(cx.listener(|this, _, window, cx| this.viewer_turn_over(window, cx))),
                )
                .when(apart, |el| {
                    el.child(
                        title(Over::Minimize, "mediaview_title_viewer_shadow_minimize", "mediaview_title_viewer_button_minimize", 3.)
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                })
                .child(
                    corner(Over::More, "title_menu_dots", 1.)
                        .on_click(cx.listener(|this, _, _, cx| this.viewer_drop_down(cx))),
                )
                .child(
                    corner(Over::Turn, "mediaview_rotate", 2.)
                        .on_click(cx.listener(|this, _, _, cx| this.viewer_turn(cx))),
                )
                .when(saves, |el| {
                    el.child(
                        corner(Over::Save, "mediaview_download", 3.)
                            .on_click(cx.listener(|this, _, _, cx| this.save_shot(cx))),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px(14.)) // mediaviewTextLeft
                        .top(px(vh - 47.)) // mediaviewHeaderTop
                        .max_w(px(vw / 3.))
                        .flex()
                        .child(
                            word(Over::Header, under, has_all)
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(header)
                                .when(has_all, |el| {
                                    el.on_click(cx.listener(|this, _, window, cx| this.viewer_show_all(window, cx)))
                                }),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(14.))
                        .top(px(vh - 26.)) // mediaviewTextTop
                        .flex()
                        .gap(px(5.))
                        .whitespace_nowrap()
                        .when(!name.is_empty(), |el| {
                            let sender = message.map(|m| m.sender_id).filter(|id| *id != 0);
                            el.child(
                                word(Over::Name, under, sender.is_some())
                                    .max_w(px(vw / 3.))
                                    .truncate()
                                    .child(emoji::text(&name))
                                    .when_some(sender, |el, sender| {
                                        el.on_click(cx.listener(move |this, _, window, cx| {
                                            let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                                                this.viewer_make_way(window, cx);
                                                this.open_profile(sender, cx);
                                            };
                                            this.viewer_home(act, window, cx);
                                        }))
                                    }),
                            )
                            .child(div().opacity(self.viewer_dim() * seen).child(bullet))
                        })
                        .child(
                            word(Over::Date, under, shot.message > 0)
                                .child(date)
                                .when(shot.message > 0, |el| {
                                    el.on_click(cx.listener(|this, _, window, cx| this.viewer_to_message(window, cx)))
                                }),
                        ),
                )
                .children(caption)
                .children(self.viewer_strip(viewer, middle, seen, (vw, vh), window, cx))
        } else {
            overlay
        };
        let overlay = if film {
            let wide = PANEL.0.min(vw - 2. * SKIP);
            let place = (((vw - wide) / 2.).floor(), vh - panel_top, wide);
            overlay
                .children(self.viewer_panel(viewer, state, panel_top, vw, scale, cx))
                .children(self.viewer_ads(viewer, place, scale, window, cx))
        } else {
            overlay
        };
        // A picture that fits the window drags it too, but Windows would take
        // the clicks on it: `viewer_moved`.
        let handles = empty_places((vw, vh), (left, top, w, h), caption_top.min(if film { panel_top } else { vh - strip }));
        let handles = handles.into_iter().map(|[x, y, wide, tall]| {
            let place = div().absolute().left(px(x)).top(px(y)).w(px(wide)).h(px(tall));
            place.window_control_area(WindowControlArea::Drag)
        });
        Some(
            overlay
                .when(apart && !viewer.full, |el| el.children(handles))
                .when(!viewer.full && !viewer.menu.as_ref().is_some_and(Shown::is_open), |el| {
                    // setupSwipeNavigation: to the right leads back.
                    let ways = [
                        (viewer.at + 1 < viewer.shots.len()).then_some(Goal::Leaf { next: true }),
                        (viewer.at > 0).then_some(Goal::Leaf { next: false }),
                    ];
                    el.child(self.swipe_ways("viewer", ways, vw, cx))
                })
                .children(self.viewer_menus(viewer, (vw, vh), panel_top, scale, window, cx))
                .into_any_element(),
        )
    }

    /// What stands above the name: which picture of how many it is.
    fn viewer_header(&self, viewer: &Viewer) -> String {
        let shot = viewer.shot();
        // Films and pictures sent as files are called as their files are.
        let sent_as_file = self.shot_is_file(shot);
        let film = shot.media.clip.is_some() || sent_as_file;
        let file = || {
            let name = self.shot_file().and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
            let name = if sent_as_file { Some(shot.media.label.clone()) } else { name };
            name.unwrap_or_else(|| t("lng_mediaview_doc_image").into())
        };
        let (index, count) = viewer.list.counted(viewer.at, viewer.shots.len());
        if count > 1 {
            let (n, amount) = ((index + 1).to_string(), count.to_string());
            return match film {
                true => tf("lng_mediaview_file_n_of_amount", &[("file", &file()), ("n", &n), ("amount", &amount)]),
                false => tf("lng_mediaview_n_of_amount", &[("n", &n), ("amount", &amount)]),
            };
        }
        match (shot.vanishes, film) {
            (true, true) => t("lng_mediaview_disappearing_video").into(),
            (true, false) => t("lng_mediaview_disappearing_photo").into(),
            (false, true) => file(),
            (false, false) if shot.message > 0 || shot.chat == 0 => t("lng_mediaview_single_photo").into(),
            (false, false) => t(match self.chat(shot.chat).map(|chat| chat.kind) {
                Some(model::ChatKind::Channel) => "lng_mediaview_channel_photo",
                Some(model::ChatKind::Group) => "lng_mediaview_group_photo",
                _ => "lng_mediaview_profile_photo",
            })
            .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_and_videos_are_leafed_through_apart_from_gifs() {
        let chats = model::demo();
        let found = shots(3, &chats[0].messages);
        assert_eq!(found.len(), 2);
        assert!(found[1].media.clip.is_some());
        // Only the albums: everything else there plays in the chat.
        assert_eq!(shots(13, &chats[2].messages).len(), 7);
        let gifs = kinds(13, &chats[2].messages, Sort::Gifs);
        assert_eq!(gifs.len(), 1);
        assert_eq!(gifs[0].media.kind, MediaKind::Gif);
    }

    #[test]
    fn a_window_is_dragged_by_what_is_empty() {
        // A picture in the middle of a window: above, beside and below it
        let places = empty_places((800., 600.), (200., 150., 400., 300.), 600.);
        let holds = |x: f32, y: f32| {
            places.iter().any(|p| (p[0]..p[0] + p[2]).contains(&x) && (p[1]..p[1] + p[3]).contains(&y))
        };
        assert!(holds(400., 100.) && holds(150., 300.) && holds(650., 300.) && holds(400., 500.));
        // Not by the picture, the arrows, the buttons of the title and those below
        assert!(!holds(400., 300.) && !holds(40., 300.) && !holds(780., 10.) && !holds(780., 580.));
        // A picture as large as the window leaves the title.
        let places = empty_places((800., 600.), (0., 0., 800., 600.), 600.);
        assert_eq!(places, [[0., 0., 800. - 3. * TITLE.0, TITLE.1]]);
        // One that is larger too, and a caption takes its place.
        assert_eq!(empty_places((800., 600.), (-100., -100., 1000., 800.), 600.).len(), 1);
        let places = empty_places((800., 600.), (200., 150., 400., 300.), 460.);
        assert!(places.iter().all(|p| p[1] + p[3] <= 460.));
    }

    #[test]
    fn values_go_in_a_straight_line() {
        let mut fade = Fade::at(1.);
        assert!(!fade.moving() && fade.now() == 1.);
        fade.go(0., 60_000);
        assert!(fade.moving() && fade.now() > 0.9);
        // Turning round starts from where it is.
        fade.go(1., 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(!fade.moving() && fade.now() == 1.);
    }

    #[test]
    fn a_picture_is_mirrored_before_it_is_turned() {
        let path = std::env::temp_dir().join(format!("rustgram-turn-{}.png", std::process::id()));
        // Red on the left, blue on the right
        let picture = image::RgbaImage::from_fn(2, 1, |x, _| {
            image::Rgba(if x == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })
        });
        picture.save(&path).unwrap();
        // Mirrored, the blue is on the left; a quarter against the clock puts the left below.
        let made = make(&path, 1, (true, false)).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((made.size(0).width.0, made.size(0).height.0), (1, 2));
        let bytes = made.as_bytes(0).unwrap();
        // BGRA: red above, blue below
        assert_eq!(&bytes[..4], [0, 0, 255, 255]);
        assert_eq!(&bytes[4..], [255, 0, 0, 255]);
    }
}
