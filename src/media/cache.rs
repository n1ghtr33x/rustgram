//! What TDLib keeps of the files that have come: how much there is of each
//! kind, clearing some of it, and how much and how long it may be kept
//! (settings_local_storage.cpp).

use crate::kit::lang::say;
use crate::{
    kit::anim,
    kit::boxes::Dialog,
    kit::lang::{t, tf, tn},
    kit::theme::c,
    media::{
        boxes::{About, line, named},
        playback::paint_arc,
    },
    settings::window::{gap, head, note},
    telegram::model,
    ui::Rustgram,
};
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, EntityId, Div, FontWeight, Hsla, PathBuilder, Pixels, Window, canvas,
    div, point, prelude::*, px,
};
use std::{
    collections::HashMap,
    cell::{Cell, RefCell},
    os::windows::ffi::OsStrExt,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{FileType, StorageStatistics},
    functions, types,
};
use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::PCWSTR};

/// kChartPartsCount without the stickers: TDLib keeps them for the panel, and
/// so does `heavy`.
const PARTS: usize = 5;
/// PartName and PartColor
const NAMES: [(&str, &str); PARTS] = [
    ("lng_local_storage_image_title", "statisticsChartLineLightblue"),
    ("lng_local_storage_voice_title", "statisticsChartLineLightgreen"),
    ("lng_local_storage_round_title", "statisticsChartLinePurple"),
    ("lng_local_storage_animation_title", "statisticsChartLineGreen"),
    ("lng_local_storage_media_title", "statisticsChartLineBlue"),
];
/// The last part has the limit of large files (cacheBigFile).
const LARGE: usize = PARTS - 1;

type Sizes = [i64; PARTS];

/// Files that Telegram keeps and that can be downloaded again.
pub fn heavy() -> Vec<FileType> {
    vec![
        FileType::Animation,
        FileType::Audio,
        FileType::Document,
        FileType::Photo,
        FileType::PhotoStory,
        FileType::Video,
        FileType::VideoNote,
        FileType::VideoStory,
        FileType::VoiceNote,
    ]
}

/// The types of `heavy` that a part consists of
fn kinds(part: usize) -> Vec<FileType> {
    let of = |kind: &FileType| match kind {
        FileType::Photo | FileType::PhotoStory => 0,
        FileType::VoiceNote => 1,
        FileType::VideoNote => 2,
        FileType::Animation => 3,
        _ => LARGE,
    };
    heavy().into_iter().filter(|kind| of(kind) == part).collect()
}

fn sizes_of(found: &types::StorageStatistics) -> Sizes {
    let mut sizes = [0; PARTS];
    for kept in found.by_chat.iter().flat_map(|chat| &chat.by_file_type) {
        if let Some(part) = (0..PARTS).find(|part| kinds(*part).contains(&kept.file_type)) {
            sizes[part] += kept.size;
        }
    }
    sizes
}

/// The files of the example, which has none
const MADE_UP: Sizes = [188_743_680, 9_437_184, 52_428_800, 83_886_080, 399_507_456];

/// How much the example still has of them
pub fn made_up() -> i64 {
    CACHE.with_borrow(|cache| cache.sizes.unwrap_or(MADE_UP).iter().sum())
}

struct Cache {
    /// Nothing until they have been counted
    sizes: Option<Sizes>,
    chosen: [bool; PARTS],
    /// The parts that the user has been asked about
    asked: Vec<usize>,
    /// The last chosen part does not go out: when it was pressed, and how often.
    refused: (usize, usize),
    /// The size of the disk and what is free on it
    disk: (i64, i64),
}

thread_local! {
    static CACHE: RefCell<Cache> =
        const { RefCell::new(Cache { sizes: None, chosen: [true; PARTS], asked: Vec::new(), refused: (0, 0), disk: (0, 0) }) };
    /// The limits that the user has chosen: megabytes in all, megabytes of
    /// large files, and days, or 0 for ever. Nothing is deleted without them.
    static LIMITS: Cell<Option<[u32; 3]>> = const { Cell::new(None) };
    /// When they were looked at last. Every account has files of its own.
    static TRIMMED: RefCell<HashMap<EntityId, Instant>> = RefCell::default();
}

/// How often the limits are looked at while files come
const TRIM: Duration = Duration::from_secs(60 * 60);
/// kTotalSizeLimitsCount, kMediaSizeLimitsCount and kTimeLimitsCount
const STEPS: [u32; 3] = [18, 18, 16];
/// kMinimalSizeLimit, in megabytes
const LEAST: u32 = 100;

/// TotalSizeLimitInMB, MediaSizeLimitInMB and TimeLimitInDays
fn step(limit: usize, index: u32) -> u32 {
    match limit {
        0 if index < 8 => (index + 2) * 100,
        0 => (index - 7) * 1024,
        1 if index < 9 => (index + 1) * 100,
        1 => (index - 8) * 1024,
        _ if index < 3 => (index + 1) * 7,
        _ if index < 15 => {
            let months = index - 2;
            // How many days so many months have over 30 each
            months * 30 + [1, 0, 0, 0, 1, 1, 2, 3, 3, 4, 4, 5][months as usize - 1] - u32::from(months == 2)
        }
        _ => 0,
    }
}

/// The largest ones, until the user has chosen
fn limits() -> [u32; 3] {
    LIMITS.get().unwrap_or([0, 1, 2].map(|limit| step(limit, STEPS[limit] - 1)))
}

/// Changes a limit. What is left for the small files has to be enough, so
/// the other size follows (updateMediaLimit and updateTotalLimit).
fn choose(mut limits: [u32; 3], limit: usize, value: u32) -> [u32; 3] {
    limits[limit] = value;
    if limits[0] < limits[1] + LEAST {
        if limit == 0 {
            let fits = (0..STEPS[1]).map(|index| step(1, index)).take_while(|media| media * 2 <= value);
            limits[1] = fits.last().unwrap_or(LEAST);
        } else {
            let fits = (0..STEPS[0]).map(|index| step(0, index)).find(|total| *total >= value * 2);
            limits[0] = fits.unwrap_or(step(0, STEPS[0] - 1));
        }
    }
    limits
}

/// SizeLimitText and TimeLimitText
fn limit_text(limit: usize, value: u32) -> String {
    match (limit, value) {
        (2, 0) => t("lng_local_storage_limit_never").into(),
        (2, days @ 29..) => tn("lng_months", days as i64 / 29, &[]),
        (2, days) => tn("lng_weeks", days as i64 / 7, &[]),
        (_, size @ 1024..) => format!("{} {}", size / 1024, t("lng_size_gigabytes")),
        (_, size) => format!("{size} {}", t("lng_size_megabytes")),
    }
}

/// RoundCheckView: a ring that fills and gets a tick
pub(super) fn mark(on: bool, side: f32, color: &'static str) -> impl IntoElement {
    let ring = div().flex_none().relative().size(px(side)).rounded_full().border_2();
    anim::follow("mark", [f32::from(u8::from(on))], 160, ring, move |el, [t]| {
        let fill = anim::mix(c("checkboxFg"), c(color), t);
        let tick = canvas(|_, _, _| {}, move |bounds, _, window, _| {
            tick(bounds, 2., c("overviewCheckFgActive").opacity(t), window)
        });
        // It lies over the frame too.
        el.border_color(fill).bg(fill.opacity(t)).child(tick.absolute().inset(px(-2.)))
    })
}

/// The line of `layout.txt` about the limits
pub(super) fn lines() -> String {
    LIMITS.get().map_or_else(String::new, |[total, media, days]| format!("cache_limits = {total} {media} {days}\n"))
}

/// Takes that line. Returns whether it was it.
pub(super) fn read(name: &str, value: &str) -> bool {
    if name == "cache_limits" {
        let numbers: Vec<u32> = value.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        // Only what the sliders could have chosen: a wrong number must not delete anything.
        let known = |(limit, value): (usize, &u32)| (0..STEPS[limit]).any(|index| step(limit, index) == *value);
        if let Ok(limits) = <[u32; 3]>::try_from(numbers)
            && limits.iter().enumerate().all(known)
            && limits[0] >= limits[1] + LEAST
        {
            LIMITS.set(Some(limits));
        }
    }
    name == "cache_limits"
}

/// The parts that are cleared: those that are chosen and have something
fn cleared(cache: &Cache) -> Vec<usize> {
    let sizes = cache.sizes.unwrap_or_default();
    (0..PARTS).filter(|part| cache.chosen[*part] && sizes[*part] > 0).collect()
}

/// What is asked before the chosen parts are cleared. Only what it names is cleared then.
pub fn question() -> String {
    let (parts, sizes) = CACHE.with_borrow_mut(|cache| {
        cache.asked = cleared(cache);
        (cache.asked.clone(), cache.sizes.unwrap_or_default())
    });
    let size = model::file_size(parts.iter().map(|part| sizes[*part]).sum());
    let names: Vec<&str> = parts.iter().map(|part| t(NAMES[*part].0)).collect();
    tf("own_cache_clear_sure", &[("size", &size), ("kinds", &names.join(", "))])
}

/// Whole parts of a hundred that are a hundred together (PiePartsPercentage)
fn percents(sizes: Sizes) -> [i32; PARTS] {
    let sum = sizes.iter().sum::<i64>().max(1) as f64;
    let exact = sizes.map(|size| size as f64 * 100. / sum);
    let mut whole = exact.map(|part| part.floor() as i32);
    let mut order: Vec<usize> = (0..PARTS).filter(|part| sizes[*part] > 0).collect();
    order.sort_by(|a, b| exact[*b].fract().total_cmp(&exact[*a].fract()));
    let left = 100 - whole.iter().sum::<i32>();
    for part in order.into_iter().take(left.max(0) as usize) {
        whole[part] += 1;
    }
    whole
}

/// The middle and the half of every part of the ring, in turns from its right
/// end (computeTargets): the parts stand apart, and none is too small to see.
fn ring(sizes: Sizes) -> [f32; PARTS * 2] {
    /// kChartSeparator and kChartMinFraction
    const APART: f32 = 2. / 360.;
    const SMALL: f32 = 0.02;
    let sum = sizes.iter().sum::<i64>().max(1) as f32;
    let parts = sizes.map(|size| size as f32 / sum);
    let small = || parts.iter().filter(|part| **part > 0. && **part < SMALL);
    let taken = SMALL * small().count() as f32 - small().sum::<f32>();
    let count = parts.iter().filter(|part| **part > 0.).count();
    let sweep = 1. - APART * if count > 1 { count as f32 } else { 0. };
    let mut from = 0.;
    let mut places = [0.; PARTS * 2];
    for (at, part) in parts.into_iter().enumerate() {
        let shown = match part {
            0. => 0.,
            part if part < SMALL => SMALL,
            part => part * (1. - taken),
        };
        (places[at], places[PARTS + at]) = (from + shown * sweep / 2., shown * sweep / 2.);
        if part > 0. {
            from += shown * sweep + APART;
        }
    }
    places
}

/// FormatStoragePercent
fn share(part: i64, whole: i64) -> String {
    match part as f64 / whole.max(1) as f64 {
        _ if whole <= 0 => "0%".into(),
        ratio if ratio < 0.001 => "<0.1%".into(),
        ratio if ratio < 0.005 => "<1%".into(),
        ratio => format!("{}%", (ratio * 100.).round()),
    }
}

/// The size of the disk with the files and what is free on it
fn disk() -> (i64, i64) {
    let folder: Vec<u16> = crate::telegram::td::root().as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: the path ends with a zero, and the numbers outlive the call.
    let found = unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), Some(&mut total), None) };
    found.map_or((0, 0), |_| (total as i64, free as i64))
}

/// A check mark as the ring has it when nothing is left
fn tick(bounds: Bounds<Pixels>, line: f32, color: Hsla, window: &mut Window) {
    let at = |x: f32, y: f32| point(bounds.left() + bounds.size.width * x, bounds.top() + bounds.size.height * y);
    let mut path = PathBuilder::stroke(px(line));
    path.move_to(at(0.348, 0.538));
    path.line_to(at(0.447, 0.636));
    path.line_to(at(0.678, 0.402));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// localStorageChartHeight, ChartDiameter, ChartThickness and ChartThicknessThin
const HEIGHT: f32 = 200.;
const WIDE: f32 = 172.;
const THICK: f32 = 38.;
const THIN: f32 = 12.;

/// The ring of the parts that are chosen, and how much they are together.
/// ponytail: the signs that fly through the parts and the stars around the
/// check mark of Telegram Desktop are left out.
fn chart(sizes: Option<Sizes>) -> Div {
    let known = sizes.unwrap_or_default();
    let total: i64 = known.iter().sum();
    let percents = percents(known);
    let done = sizes.is_some() && total == 0;
    let mut to = [0.; PARTS * 2 + 1];
    to[..PARTS * 2].copy_from_slice(&ring(known));
    to[PARTS * 2] = f32::from(u8::from(total > 0));
    let place = div().relative().size(px(WIDE));
    // kChartMorphDuration
    let ring = anim::follow("cache-ring", to, 650, place, move |el, values| {
        let full = anim::ease_out_quint(values[PARTS * 2]);
        let line = THIN + (THICK - THIN) * full;
        let labels = (0..PARTS).filter(|part| percents[*part] > 5 && percents[*part] < 100).map(|part| {
            let angle = values[part] * std::f32::consts::TAU;
            let radius = (WIDE - line) / 2.;
            div()
                .absolute()
                .left(px(WIDE / 2. + radius * angle.cos() - 20.))
                .top(px(WIDE / 2. + radius * angle.sin() - 10.))
                .w(px(40.))
                .line_height(px(20.))
                .text_center()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("historyFileThumbIconFg").opacity(full))
                .child(format!("{}%", percents[part]))
        });
        let arcs = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_arc(window, bounds, 0., 1., line, 0., c("windowBgOver"));
                for (part, (_, color)) in NAMES.into_iter().enumerate() {
                    let half = values[PARTS + part];
                    // The arcs are told from the top.
                    paint_arc(window, bounds, values[part] - half + 0.25, half * 2., line, 0., c(color).opacity(full));
                }
                if done {
                    let good = c("statisticsChartLineGreen").opacity(1. - full);
                    paint_arc(window, bounds, 0., 1., line, 0., good);
                    tick(bounds, THIN, good, window);
                }
            },
        );
        el.child(arcs.absolute().inset_0()).children(labels)
    });
    let amount = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(32.))
                .line_height(px(40.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowBoldFg"))
                .child(((total + (1 << 20) - 1) >> 20).to_string()),
        )
        .child(div().text_color(c("windowSubTextFg")).child(t("lng_size_megabytes")));
    div()
        .flex_none()
        .relative()
        .h(px(HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .child(ring)
        .when(total > 0, |el| el.child(amount))
}

/// How much of the disk all of it takes (DeviceBar)
fn device(kept: i64, (total, free): (i64, i64)) -> Div {
    let used = (total - free).max(0);
    let kept = kept.min(used);
    let part = |size: i64| px(174. * size as f32 / total.max(1) as f32);
    let size = |name, size| format!("{}: {}", t(name), model::file_size(size));
    let about = [
        size("lng_local_storage_device_telegram", kept),
        size("lng_local_storage_device_other", used - kept),
        size("lng_local_storage_device_free", free),
        size("lng_local_storage_device_total", total),
    ];
    let fill = |width: Pixels, color| div().absolute().left_0().top_0().h_full().w(width).rounded_full().bg(c(color));
    let bar = div()
        .relative()
        .w(px(174.)) // localStorageUsageBarWidth
        .h(px(4.))
        .rounded_full()
        .overflow_hidden()
        .bg(c("windowBgRipple"))
        .child(fill(part(used), "scrollBg"))
        .child(fill(part(kept), "activeButtonBg"));
    div()
        .flex()
        .flex_col()
        .items_center()
        .px(px(22.))
        .text_center()
        .text_color(c("windowSubTextFg"))
        .child(tf("lng_local_storage_device_usage", &[("percent", &share(kept, total))]))
        .child(crate::kit::tooltip::tip(div().id("cache-disk").py(px(8.)), about.join("\n")).child(bar))
}

impl Rustgram {
    pub fn open_cache_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        CACHE.with_borrow_mut(|cache| {
            cache.sizes = cache.sizes.or(Some(MADE_UP)).filter(|_| client.is_none());
            (cache.chosen, cache.disk) = ([true; PARTS], disk());
        });
        self.open_media_box(About::Cache, window, cx);
        let Some(client) = client else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_storage_statistics(0, client).await;
            let _ = this.update(cx, |this, cx| match found {
                // Another account may have come to the front, and the box is its own now.
                Ok(StorageStatistics::StorageStatistics(found)) if this.shown => {
                    CACHE.with_borrow_mut(|cache| cache.sizes = Some(sizes_of(&found)));
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => this.cache_failed(error, cx),
            });
        })
        .detach();
    }

    /// A press on the row of a part. The last one stays (toggleSelected).
    fn toggle_cache(&mut self, part: usize, cx: &mut Context<Self>) {
        CACHE.with_borrow_mut(|cache| {
            if cache.chosen[part] && cleared(cache).len() <= 1 {
                cache.refused = (part, cache.refused.1 + 1);
            } else {
                cache.chosen[part] = !cache.chosen[part];
            }
        });
        cx.notify();
    }

    /// What the user has been asked about is cleared. Tells how much of it is gone.
    pub fn clear_cache(&mut self, cx: &mut Context<Self>) {
        let parts = CACHE.with_borrow_mut(|cache| std::mem::take(&mut cache.asked));
        // To TDLib no types would mean every type.
        if parts.is_empty() {
            return self.storage_cleared(cx);
        }
        let parts = parts.into_iter();
        let Some(client) = self.client() else {
            let freed = CACHE.with_borrow_mut(|cache| {
                let sizes = cache.sizes.get_or_insert(MADE_UP);
                parts.map(|part| std::mem::take(&mut sizes[part])).sum()
            });
            return self.cache_cleared(Ok(freed), cx);
        };
        let types: Vec<FileType> = parts.flat_map(kinds).collect();
        cx.spawn(async move |this, cx| {
            let gone = functions::optimize_storage(0, 0, 0, 0, types, Vec::new(), Vec::new(), true, 0, client).await;
            let gone = gone.map(|StorageStatistics::StorageStatistics(gone)| gone.size);
            let _ = this.update(cx, |this, cx| this.cache_cleared(gone, cx));
        })
        .detach();
    }

    fn cache_cleared(&mut self, gone: Result<i64, types::Error>, cx: &mut Context<Self>) {
        match gone {
            Ok(0) => {}
            Ok(size) => {
                let text = tf("lng_local_storage_cleared", &[("size", &model::file_size(size))]);
                self.notify_user(text, cx);
            }
            Err(error) => self.cache_failed(error, cx),
        }
        self.storage_cleared(cx);
    }

    fn cache_failed(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        self.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
    }

    /// Deletes what is over the limits, if the user has chosen any. What has
    /// been used within the last hour stays: storage_immunity_delay.
    fn trim_cache(&mut self, cx: &mut Context<Self>) {
        let (Some([total, media, days]), Some(client)) = (LIMITS.get(), self.client()) else { return };
        TRIMMED.with_borrow_mut(|trimmed| trimmed.insert(cx.entity_id(), Instant::now()));
        let days = if days == 0 { i32::MAX } else { days as i32 * 24 * 60 * 60 };
        let small = ((0..LARGE).flat_map(kinds).collect::<Vec<_>>(), total - media);
        cx.spawn(async move |this, cx| {
            let mut gone = 0;
            for (types, size) in [small, (kinds(LARGE), media)] {
                let size = i64::from(size) << 20;
                let none = Vec::new;
                let done =
                    functions::optimize_storage(size, days, i32::MAX, -1, types, none(), none(), true, 0, client).await;
                match done {
                    Ok(StorageStatistics::StorageStatistics(done)) => gone += done.size,
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
            }
            if gone > 0 {
                let _ = this.update(cx, |this, cx| this.forget_missing_files(cx));
            }
        })
        .detach();
    }

    /// A file has come: now and then the limits are looked at.
    pub fn cache_grows(&mut self, cx: &mut Context<Self>) {
        let last = TRIMMED.with_borrow(|trimmed| trimmed.get(&cx.entity_id()).copied());
        if LIMITS.get().is_some() && last.is_none_or(|last| last.elapsed() >= TRIM) {
            self.trim_cache(cx);
        }
    }

    pub(super) fn cache_box(&self, cx: &mut Context<Self>) -> Div {
        let (sizes, chosen, refused, disk) =
            CACHE.with_borrow(|cache| (cache.sizes, cache.chosen, cache.refused, cache.disk));
        let all = sizes.unwrap_or_default();
        let shown = std::array::from_fn(|part| if chosen[part] { all[part] } else { 0 });
        let percents = percents(shown);
        let freed: i64 = shown.iter().sum();
        let whole = (0..PARTS).all(|part| chosen[part]);
        let mut rows = Vec::new();
        for part in (0..PARTS).filter(|part| all[*part] > 0) {
            rows.push(self.cache_row(part, chosen[part], all[part], percents[part], refused, cx));
        }
        let clear = crate::ui::key_stop(div().id("cache-clear"), "activeButtonBgOver")
            .relative()
            .flex_none()
            .mx(px(12.)) // localStorageClearMargin
            .mt(px(6.))
            .mb(px(9.))
            .h(px(38.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(c("activeButtonBg"))
            .text_color(c("activeButtonFg"))
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Rounded(19.), "activeButtonBgRipple"))
            .child(t(if whole { "lng_local_storage_clear" } else { "lng_local_storage_clear_selected" }))
            .child(div().opacity(0.6).child(model::file_size(freed)))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_media_box(window, cx);
                this.ask(Dialog::ClearStorage, window, cx)
            }));
        div()
            .child(chart(sizes.map(|_| shown)))
            .child(device(all.iter().sum(), disk))
            .children(rows)
            .children((freed > 0).then_some(clear))
            .child(note(t("lng_local_storage_about")))
            .child(gap())
            .child(head(t("lng_local_storage_manage_title")))
            .children(self.cache_limits(cx))
            .child(note(t("lng_local_storage_max_size_about")))
    }

    fn cache_row(
        &self,
        part: usize,
        on: bool,
        size: i64,
        percent: i32,
        refused: (usize, usize),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, color) = NAMES[part];
        let row = crate::ui::key_stop(div().id(("cache-part", part)), "windowBgOver")
            .relative()
            .flex_none()
            .h(px(44.)) // localStorageCategoryHeight
            .px(px(22.))
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(anim::ripple("ripple", None))
            .child(mark(on, 20., color)) // localStorageCategoryCheck
            .child(div().ml(px(14.)).min_w_0().truncate().text_color(c("windowBoldFg")).child(t(name)))
            .children((percent > 0).then(|| {
                let percent = div().flex_none().ml(px(8.)).font_weight(FontWeight::SEMIBOLD).child(format!("{percent}%"));
                percent.text_color(c("windowBoldFg"))
            }))
            .child(div().flex_1())
            .child(div().flex_none().pl(px(8.)).text_color(c("windowActiveTextFg")).child(model::file_size(size)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_cache(part, cx)));
        if refused.1 == 0 || refused.0 != part {
            return row.into_any_element();
        }
        let animation = Animation::new(anim::span(anim::SHAKE_DURATION));
        row.with_animation(("cache-shake", refused.1), animation, |el, t| el.left(px(anim::shake(t)))).into_any_element()
    }

    /// The three sliders (setupLimits)
    fn cache_limits(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let now = limits();
        let names = [
            ("cache-total", "lng_local_storage_size_limit_title"),
            ("cache-media", "lng_local_storage_media_limit_title"),
            ("cache-time", "lng_local_storage_time_limit_title"),
        ];
        let sliders = names.into_iter().enumerate().map(|(limit, (id, name))| {
            let last = STEPS[limit] - 1;
            let index = (0..=last).find(|index| step(limit, *index) == now[limit]).unwrap_or(last);
            let view = cx.entity().downgrade();
            let slider = line(id, index as f32 / last as f32, last, move |part, done, _, cx| {
                let value = step(limit, (part * last as f32).round() as u32);
                LIMITS.set(Some(choose(limits(), limit, value)));
                let _ = view.update(cx, |this, cx| {
                    if done {
                        this.media_settings_save(cx);
                        this.trim_cache(cx);
                    }
                    cx.notify();
                });
            });
            // Until the user has chosen nothing is deleted, however much there is.
            let text = match LIMITS.get() {
                None if limit < 2 => t("own_cache_no_limit").into(),
                _ => limit_text(limit, now[limit]),
            };
            div().child(named(t(name), text)).child(slider)
        });
        sliders.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_question_names_is_cleared() {
        let part = |cache: &mut Cache| (cache.chosen, cache.sizes) = ([true, false, true, true, true], Some([5, 5, 0, 5, 0]));
        CACHE.with_borrow_mut(part);
        let named = question();
        assert_eq!(CACHE.with_borrow(|cache| cache.asked.clone()), [0, 3]);
        assert!(named.contains(t(NAMES[3].0)) && !named.contains(t(NAMES[2].0)));
        // Something has come of another kind since.
        CACHE.with_borrow_mut(|cache| cache.sizes = Some([5; PARTS]));
        assert_eq!(CACHE.with_borrow(|cache| cache.asked.clone()), [0, 3]);
    }

    #[test]
    fn limits_go_in_steps_and_keep_room_for_each_other() {
        let all = |limit: usize| (0..STEPS[limit]).map(|index| step(limit, index)).collect::<Vec<_>>();
        assert_eq!((all(0)[0], all(0)[7], all(0)[8], all(0)[17]), (200, 900, 1024, 10240));
        assert_eq!((all(1)[0], all(1)[8], all(1)[9], all(1)[17]), (100, 900, 1024, 9216));
        assert_eq!(all(2), [7, 14, 21, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334, 365, 0]);
        // A small limit in all takes the large files down, and they push it up.
        assert_eq!(choose([10240, 9216, 0], 0, 500), [500, 200, 0]);
        assert_eq!(choose([500, 200, 0], 1, 1024), [2048, 1024, 0]);
        assert_eq!(choose([500, 200, 0], 1, 500), [1024, 500, 0]);
        for value in all(0) {
            let [total, media, _] = choose([10240, 9216, 0], 0, value);
            assert!(total == value && total >= media + LEAST);
        }
        for value in all(1) {
            let [total, media, _] = choose([200, 100, 0], 1, value);
            assert!(media == value && total >= media + LEAST);
        }
        assert_eq!((limit_text(0, 800), limit_text(0, 2048)), ("800 МБ".into(), "2 ГБ".into()));
        assert_eq!((limit_text(2, 31), limit_text(2, 0)), ("1 месяц".into(), "Никогда".into()));

        // Nothing is limited until the user says so, and a broken line says nothing.
        assert!(read("cache_limits", "0 0 0") && read("cache_limits", "500 480 7") && LIMITS.get().is_none());
        assert_eq!(lines(), "");
        assert!(read("cache_limits", "500 200 31") && !read("downloads_place", ""));
        assert_eq!(lines(), "cache_limits = 500 200 31\n");
    }

    #[test]
    fn the_ring_is_whole_and_shows_the_smallest_part() {
        let sizes = [1, 0, 0, 499, 500];
        assert_eq!(percents(sizes).iter().sum::<i32>(), 100);
        assert_eq!(percents(sizes)[1], 0);
        let places = ring(sizes);
        let whole: f32 = places[PARTS..].iter().map(|half| half * 2.).sum::<f32>() + 3. * 2. / 360.;
        assert!((whole - 1.).abs() < 0.001 && places[PARTS] * 2. > 0.019);
        assert_eq!(ring([5, 0, 0, 0, 0])[PARTS], 0.5);
        assert_eq!((share(0, 100), share(3, 1000), share(33, 100)), ("<0.1%".into(), "<1%".into(), "33%".into()));

        // Each type is in one part, and the photos of people in none.
        let kept = |file_type, size| types::StorageStatisticsByFileType { file_type, size, count: 1 };
        let chat = types::StorageStatisticsByChat {
            by_file_type: vec![kept(FileType::Photo, 3), kept(FileType::ProfilePhoto, 9), kept(FileType::Audio, 4)],
            ..Default::default()
        };
        let found = types::StorageStatistics { by_chat: vec![chat], ..Default::default() };
        assert_eq!(sizes_of(&found), [3, 0, 0, 0, 4]);
    }
}
