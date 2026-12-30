//! The files that the user has asked for and that are on their way, and the
//! bar about them under the list of chats (download_bar.cpp).

use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    kit::theme::c,
    media::playback::paint_arc,
    telegram::model,
    ui::{Progress, Rustgram},
};
use gpui::{AnyElement, Context, FontWeight, canvas, div, prelude::*, px};
use std::{
    cell::RefCell,
    path::PathBuf,
    time::{Duration, Instant},
};

/// kClearLoadingTimeout: how long the bar stays when all is done
const STAYS: Duration = Duration::from_secs(5);

/// A file that was asked for, by its message
#[derive(Clone, Debug, PartialEq)]
pub struct Going {
    pub file: i32,
    pub chat: i64,
    pub message: i64,
    pub name: String,
    pub size: i64,
    pub done: bool,
    /// Where the user wants it, if every file is asked about
    pub to: Option<PathBuf>,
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
    static BAR: RefCell<Bar> = RefCell::default();
}

/// Whether the user waits for this file, and not only its player does.
pub fn asked(file: i32) -> bool {
    BAR.with_borrow(|bar| bar.going.iter().any(|one| one.file == file && !one.done))
}

/// The user has asked for a file.
pub fn add(new: Going) {
    BAR.with_borrow_mut(|bar| {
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

pub fn remove(file: i32) {
    BAR.with_borrow_mut(|bar| {
        bar.going.retain(|one| one.file != file);
        if bar.over.is_none() && bar.going.iter().all(|one| one.done) {
            bar.over = Some(Instant::now());
        }
    });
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
#[allow(dead_code)] // ui/demo.rs calls it once both branches are merged.
pub fn make_up(chat: i64, file: i32) {
    add(Going { file, chat, message: 1, name: "Горы зимой.mp4".into(), size: 0, done: false, to: None });
}

impl Rustgram {
    /// A file is here. If it was asked for, it goes where the downloads are
    /// kept, and the bar tells for a while that all is done.
    pub fn download_done(&mut self, file: i32, cx: &mut Context<Self>) {
        let done = BAR.with_borrow_mut(|bar| {
            let one = bar.going.iter_mut().find(|one| one.file == file && !one.done)?;
            one.done = true;
            let to = one.to.take();
            let over = bar.going.iter().all(|one| one.done).then(|| *bar.over.insert(Instant::now()));
            Some((to, over))
        });
        let Some((to, over)) = done else { return };
        self.keep_download(file, to, cx);
        let Some(over) = over else { return };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |_, cx| {
                BAR.with_borrow_mut(|bar| {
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
    #[allow(dead_code)] // ui/chat_list.rs calls it once both branches are merged.
    pub fn download_bar(&self, narrow: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let (going, born) = BAR.with_borrow(|bar| (bar.going.clone(), bar.born));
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
            BAR.with_borrow_mut(|bar| bar.last = Some((title, info)));
        }
        let (title, info) = BAR.with_borrow(|bar| bar.last.clone()).unwrap_or_default();
        let share = if all > 0 { here as f32 / all as f32 } else { 0. };
        // The ring turns once in radialPeriod.
        let ring = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let turned = born.map_or(0., |born| born.elapsed().as_secs_f32() / anim::span(anim::RADIAL_PERIOD).as_secs_f32());
                // downloadLoadingLine, in the middle of the three lines around the circle
                paint_arc(window, bounds, turned.fract(), share.max(1. / 360.), 2., 2., c("windowBgActive"));
                window.request_animation_frame();
            },
        );
        // downloadLoadingSize 24 and three lines around it, at downloadLoadingLeft
        let round = div().absolute().left(px(15. - 6.)).top(px(5.)).size(px(36.));
        let round = anim::follow("download-round", [f32::from(finished)], anim::FADE_WRAP_DURATION, round, move |el, [done]| {
            let inset = 2. + (1. - done) * 4.;
            // downloadIconSize and downloadIconSizeDone
            let side = 16. + 4. * done;
            let sign = icon("dialogs_downloads", c("windowFgActive"), scale).size(px(side));
            let disc = div().absolute().inset(px(inset)).rounded_full().bg(c("windowBgActive"));
            el.when(done < 1., |el| el.child(ring.absolute().inset_0().size_full()))
                .child(disc.flex().items_center().justify_center().child(sign))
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
        let going = BAR.with_borrow_mut(|bar| {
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
        let going = |file, size, done| Going { file, chat: 1, message: 1, name: "a".into(), size, done, to: None };
        let progress: Progress = Rc::new([(1, (30, 100)), (3, (5, 5))].into());
        // One is on its way, one waits, one is here.
        let list = [going(1, 100, false), going(2, 50, false), going(4, 10, true)];
        assert_eq!(loaded(&list, &progress), (40, 160));
        add(going(1, 100, false));
        assert!(asked(1) && !asked(3));
        // The same file is not there twice, and one that is taken off is not waited for.
        add(going(1, 100, false));
        assert_eq!(BAR.with_borrow(|bar| bar.going.len()), 1);
        remove(1);
        assert!(!asked(1) && BAR.with_borrow(|bar| bar.going.is_empty() && bar.over.is_some()));
    }
}
