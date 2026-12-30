//! The files that the user has asked for and that are on their way, and the
//! bar about them under the list of chats (download_bar.cpp).

use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    kit::theme::c,
    media::{playback::paint_arc, save::Target},
    telegram::model,
    ui::{Progress, Rustgram},
};
use gpui::{AnyElement, Context, EntityId, FontWeight, ObjectFit, canvas, div, img, prelude::*, px};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

/// kClearLoadingTimeout: how long the bar stays when all is done
const STAYS: Duration = Duration::from_secs(5);

/// A file that was asked for, by its message
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Going {
    pub file: i32,
    pub chat: i64,
    pub message: i64,
    pub name: String,
    pub size: i64,
    /// The file of its small picture, or zero
    pub thumb: i32,
    pub done: bool,
    /// The list of TDLib has it.
    pub listed: bool,
    /// Where the user wants it, if not where all downloads go
    pub to: Option<Target>,
}

#[derive(Default)]
struct Bar {
    going: Vec<Going>,
    /// Since when nothing is on its way any more
    over: Option<Instant>,
    /// What the bar says while it leaves
    last: Option<(String, String)>,
    /// When the bar came, for its ring to turn from there
    born: Option<Instant>,
}

thread_local! {
    /// By account: the files of two of them have the same numbers.
    static BARS: RefCell<HashMap<EntityId, Bar>> = RefCell::default();
}

fn with<R>(account: EntityId, act: impl FnOnce(&mut Bar) -> R) -> R {
    BARS.with_borrow_mut(|bars| act(bars.entry(account).or_default()))
}

/// Whether the user waits for this file, and not only its player does.
pub fn asked(account: EntityId, file: i32) -> bool {
    with(account, |bar| bar.going.iter().any(|one| one.file == file && !one.done))
}

/// The files that the user waits for
pub fn waited(account: EntityId) -> Vec<i32> {
    with(account, |bar| bar.going.iter().filter(|one| !one.done).map(|one| one.file).collect())
}

/// The user has asked for a file.
pub fn add(account: EntityId, new: Going) {
    with(account, |bar| {
        // What the bar has told about is over once something new begins.
        if bar.going.iter().all(|one| one.done) {
            bar.going.clear();
            bar.born = Some(Instant::now());
        }
        bar.going.retain(|one| one.file != new.file);
        bar.going.push(new);
        bar.over = None;
    });
}

/// What the list of TDLib has on its way now, and whether each of these is
/// held. One that goes on by itself, as after a restart, is waited for from
/// now on. Returns those that have left the list since: they are here, or
/// nobody wants them any more.
pub fn follow(account: EntityId, listed: Vec<(Going, bool)>) -> Vec<i32> {
    let known: Vec<i32> = listed.iter().map(|(one, _)| one.file).collect();
    for (one, held) in listed {
        let found = with(account, |bar| {
            let found = bar.going.iter_mut().find(|known| known.file == one.file && !known.done);
            found.map(|known| known.listed = true).is_some()
        });
        if !found && !held {
            add(account, Going { listed: true, ..one });
        }
    }
    let left = |one: &&Going| one.listed && !one.done && !known.contains(&one.file);
    with(account, |bar| bar.going.iter().filter(left).map(|one| one.file).collect())
}

/// Takes a file away. Returns when all is over, if that is just now.
fn remove(account: EntityId, file: i32) -> Option<Instant> {
    with(account, |bar| {
        bar.going.retain(|one| one.file != file);
        let over = bar.over.is_none() && bar.going.iter().all(|one| one.done);
        over.then(|| *bar.over.insert(Instant::now()))
    })
}

/// How much of what was asked for is here, and how much there is in all
/// (loadingProgressValue)
fn loaded(going: &[Going], progress: &Progress) -> (i64, i64) {
    going.iter().fold((0, 0), |(here, all), one| {
        let (done, total) = progress.get(&one.file).copied().unwrap_or((0, one.size));
        let total = total.max(one.size);
        (here + if one.done { total } else { done.min(total) }, all + total)
    })
}

/// `--demo` shows the bar with this file, which `add_demo_transfer` has on its way.
pub fn make_up(account: EntityId, chat: i64, file: i32, thumb: i32) {
    add(account, Going { file, chat, message: 1, name: "Горы зимой.mp4".into(), thumb, ..Going::default() });
}

impl Rustgram {
    /// A file is here. If it was asked for, it goes where the downloads are
    /// kept, and the bar tells for a while that all is done.
    pub fn download_done(&mut self, file: i32, cx: &mut Context<Self>) {
        let account = cx.entity_id();
        let done = with(account, |bar| {
            let one = bar.going.iter_mut().find(|one| one.file == file && !one.done)?;
            one.done = true;
            let to = one.to.take();
            let over = bar.going.iter().all(|one| one.done).then(|| *bar.over.insert(Instant::now()));
            Some((to, over))
        });
        let Some((to, over)) = done else { return };
        self.keep_download(file, to, cx);
        if let Some(over) = over {
            self.bar_stays(over, cx);
        }
    }

    /// Nobody waits for a file any more.
    pub fn bar_drop(&mut self, file: i32, cx: &mut Context<Self>) {
        if let Some(over) = remove(cx.entity_id(), file) {
            self.bar_stays(over, cx);
        }
    }

    /// The bar goes a while after all is over.
    fn bar_stays(&self, over: Instant, cx: &mut Context<Self>) {
        let account = cx.entity_id();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |_, cx| {
                with(account, |bar| {
                    if bar.over == Some(over) {
                        bar.going.clear();
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The bar under the list of chats, which only has a height while
    /// something that was asked for is on its way.
    pub fn download_bar(&self, narrow: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let account = cx.entity_id();
        let (going, born) = with(account, |bar| (bar.going.clone(), bar.born));
        let finished = going.iter().all(|one| one.done);
        let (here, all) = loaded(&going, &self.progress);
        if let [first, others @ ..] = &going[..] {
            let title = match others.len() {
                0 => first.name.clone(),
                more => tn("lng_profile_files", more as i64 + 1, &[]),
            };
            let info = match (finished, others.is_empty()) {
                (false, _) => model::transferred(here, all),
                (true, true) => t("lng_downloads_view_in_chat").into(),
                (true, false) => t("lng_downloads_view_in_section").into(),
            };
            with(account, |bar| bar.last = Some((title, info)));
        }
        let (title, info) = with(account, |bar| bar.last.clone()).unwrap_or_default();
        let share = if all > 0 { here as f32 / all as f32 } else { 0. };
        // Nothing turns while all of it is held, nor without animations.
        let turns = going.iter().any(|one| !one.done && self.progress.contains_key(&one.file))
            && !anim::STILL.load(Ordering::Relaxed);
        // The ring turns once in radialPeriod.
        let ring = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let turned = born.filter(|_| turns);
                let turned = turned.map_or(0., |born| born.elapsed().as_secs_f32() / anim::span(anim::RADIAL_PERIOD).as_secs_f32());
                // downloadLoadingLine, in the middle of the three lines around the circle
                paint_arc(window, bounds, turned.fract(), share.max(1. / 360.), 2., 2., c("windowBgActive"));
                if turns {
                    window.request_animation_frame();
                }
            },
        );
        // refreshThumbnail: the picture of the only file
        let thumb = match &going[..] {
            [one] => self.files.get(&one.thumb).cloned(),
            _ => None,
        };
        // downloadLoadingSize 24 and three lines around it, at downloadLoadingLeft
        let round = div().absolute().left(px(15. - 6.)).top(px(5.)).size(px(36.));
        let round = anim::follow("download-round", [f32::from(finished)], anim::FADE_WRAP_DURATION, round, move |el, [done]| {
            let inset = 2. + (1. - done) * 4.;
            // downloadIconSize and downloadIconSizeDone
            let side = 16. + 4. * done;
            let sign = icon("dialogs_downloads", c("windowFgActive"), scale).size(px(side));
            let disc = div().absolute().inset(px(inset)).rounded_full();
            let disc = match thumb {
                Some(thumb) => disc.child(img(thumb).size_full().rounded_full().object_fit(ObjectFit::Cover)),
                None => disc.bg(c("windowBgActive")).flex().items_center().justify_center().child(sign),
            };
            el.when(done < 1., |el| el.child(ring.absolute().inset_0().size_full())).child(disc)
        });
        let line = |top: f32| div().absolute().left(px(57.)).right(px(44.)).top(px(top)).truncate();
        let bar = div()
            .id("download-bar")
            .group("download-bar")
            .relative()
            .w_full()
            .h(px(46.)) // downloadBarHeight
            .border_t_1()
            .border_color(c("shadowFg"))
            .bg(c("windowBg"))
            .cursor_pointer()
            .child(anim::ripple("ripple", None))
            .child(round)
            .when(!narrow, |el| {
                let color = if finished { "windowActiveTextFg" } else { "windowSubTextFg" };
                // downloadTitleTop, downloadInfoTop and downloadArrowRight
                el.child(line(4.).font_weight(FontWeight::SEMIBOLD).text_color(c("windowBoldFg")).child(emoji::text(&title)))
                    .child(line(23.).text_color(c(color)).child(info))
                    .child(
                        div()
                            .absolute()
                            .right(px(10.))
                            .top_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(icon("fast_to_original", c("menuIconFg"), scale)),
                    )
            })
            .on_click(cx.listener(|this, _, window, cx| this.download_bar_click(window, cx)));
        let place = div().flex_none().overflow_hidden();
        let shown = f32::from(!going.is_empty());
        anim::follow("download-bar-in", [shown], anim::SLIDE_WRAP_DURATION, place, move |el, [t]| {
            el.h(px(46. * t)).when(t > 0., |el| el.child(bar))
        })
        .into_any_element()
    }

    /// One file is shown in its chat, several in their list; what the bar has
    /// told about is over then.
    fn download_bar_click(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let going = with(cx.entity_id(), |bar| {
            let going = bar.going.clone();
            if bar.over.is_some() {
                bar.going.clear();
            }
            going
        });
        match &going[..] {
            [] => {}
            [one] => self.show_message(one.chat, one.message, window, cx),
            _ => self.open_downloads(window, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn the_bar_counts_what_was_asked_for() {
        let going = |file, size, done| Going { file, size, done, ..Going::default() };
        let progress: Progress = Rc::new([(1, (30, 100)), (3, (5, 5))].into());
        // One is on its way, one waits, one is here.
        let list = [going(1, 100, false), going(2, 50, false), going(4, 10, true)];
        assert_eq!(loaded(&list, &progress), (40, 160));
        let [one, other] = [1, 2].map(EntityId::from);
        add(one, going(1, 100, false));
        // The other account has another file of that number.
        assert!(asked(one, 1) && !asked(one, 3) && !asked(other, 1));
        // The same file is not there twice, and one that is taken off is not waited for.
        add(one, going(1, 100, false));
        assert_eq!(waited(one), [1]);
        remove(other, 1);
        assert!(asked(one, 1));
        remove(one, 1);
        assert!(!asked(one, 1) && with(one, |bar| bar.going.is_empty() && bar.over.is_some()));
    }

    #[test]
    fn what_goes_on_by_itself_is_waited_for() {
        let account = EntityId::from(3);
        let one = |file| Going { file, ..Going::default() };
        // One has just been asked for, and the list does not know it yet.
        add(account, one(1));
        assert!(follow(account, vec![(one(2), false), (one(3), true)]).is_empty());
        assert_eq!(waited(account), [1, 2]);
        assert!(follow(account, vec![(one(1), true), (one(2), false)]).is_empty());
        assert_eq!(follow(account, vec![(one(2), false)]), [1]);
        // What is here is not asked for again.
        with(account, |bar| bar.going.iter_mut().for_each(|one| one.done = true));
        assert!(follow(account, Vec::new()).is_empty() && waited(account).is_empty());
    }
}
