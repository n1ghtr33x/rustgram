//! Ads that come over a film while it is watched (PlaybackSponsored).

use crate::{
    kit::anim,
    kit::emoji,
    kit::lang::{say, t},
    kit::theme::c,
    media::{playback::paint_arc, viewer::{Fade, Viewer}, viewer_menu::Act},
    messages::previews::of_photo,
    messages::rich::Link,
    ui::Rustgram,
};
use gpui::{
    Context, Div, FontWeight, MouseButton, ObjectFit, PathBuilder, Pixels, Point, Stateful, Window, canvas, div, img,
    point, prelude::*, px,
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use tdlib_rs::{enums::VideoMessageAdvertisements, functions, types};

/// kStartDelayMin and kDurationMin, in seconds
const LEAST_DELAY: f32 = 1.;
const LEAST_SHOWN: f32 = 5.;
/// fadeWrapDuration
const FADE: u64 = 200;
/// How often it is looked whether an ad comes or goes
const STEP: Duration = Duration::from_millis(100);
/// mediaSponsoredSkip, Shift, Thumb and CloseFull
const SKIP: f32 = 16.;
const SHIFT: f32 = 16.;
const THUMB: f32 = 48.;
const CLOSE: f32 = 64.;

#[derive(Clone, Debug, Default)]
struct Ad {
    id: i64,
    title: String,
    text: String,
    /// What is told about who pays for it
    info: String,
    photo: Option<i32>,
    url: String,
    /// After how many seconds it may be closed, and when it goes by itself
    least: f32,
    most: f32,
    reported: bool,
}

impl Ad {
    fn new(found: &types::VideoMessageAdvertisement) -> Self {
        let photo = found.sponsor.photo.as_ref().and_then(of_photo);
        let info = [found.sponsor.info.trim(), found.additional_info.trim()].join("\n");
        Self {
            id: found.unique_id,
            title: found.title.clone(),
            text: found.text.clone(),
            info: info.trim().into(),
            photo: photo.map(|(media, _)| media.file),
            url: found.sponsor.url.clone(),
            least: found.min_display_duration as f32,
            most: found.max_display_duration as f32,
            reported: found.can_be_reported,
        }
    }

    fn long(&self) -> f32 {
        (self.least + LEAST_SHOWN).max(self.most)
    }
}

/// The ads of the film that is shown, one after another
/// ponytail: they begin anew with every opening of the film; Telegram keeps
/// for five minutes which one was the last.
#[derive(Clone)]
pub(super) struct Ads {
    list: Rc<Vec<Ad>>,
    between: f32,
    /// Which one is next, or is shown
    at: usize,
    /// Seconds until it comes; below zero, how long it is here already
    left: f32,
    since: Instant,
    seen: Fade,
    /// The menu of the viewer is that of the ad.
    pub menu: bool,
}

impl Ads {
    fn new(list: Vec<Ad>, first: f32, between: f32) -> Self {
        let (list, left) = (Rc::new(list), first.max(LEAST_DELAY));
        Self { list, between, at: 0, left, since: Instant::now(), seen: Fade::at(0.), menu: false }
    }

    /// The one that is here now
    fn here(&self) -> Option<&Ad> {
        self.list.get(self.at).filter(|_| self.left <= 0.)
    }

    /// The one that is drawn: also the last one while it fades.
    fn drawn(&self) -> Option<&Ad> {
        let last = || self.list.get(self.at.checked_sub(1)?).filter(|_| self.seen.now() > 0.);
        self.here().or_else(last)
    }

    /// Some seconds have passed. Returns whether another one is here now, or none.
    fn pass(&mut self, seconds: f32) -> bool {
        let before = self.here().map(|ad| ad.id);
        self.left -= seconds;
        if self.here().is_some_and(|ad| self.left <= -ad.long()) {
            self.go();
        }
        before != self.here().map(|ad| ad.id)
    }

    /// The one that is here goes, and the next one is waited for.
    fn go(&mut self) {
        self.at += 1;
        self.left = self.between.max(LEAST_DELAY);
    }

    /// How long it cannot be closed yet, in seconds
    fn held(&self) -> f32 {
        self.here().map_or(0., |ad| (ad.least + self.left).max(0.))
    }
}

impl Rustgram {
    /// Asks for the ads of a film that may have some.
    pub(super) fn viewer_ask_ads(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(viewer) = &self.viewer else { return };
        let of = (viewer.shot().chat, viewer.shot().message);
        let Some(client) = client else {
            return self.viewer_ads_come(of, made_up(), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_video_message_advertisements(of.0, of.1, client).await;
            let Ok(VideoMessageAdvertisements::VideoMessageAdvertisements(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                let photos = found.advertisements.iter().filter_map(|ad| of_photo(ad.sponsor.photo.as_ref()?));
                let photos: Vec<i32> = photos.map(|(media, _)| media.file).collect();
                this.want_files(&photos, cx);
                let list = found.advertisements.iter().map(Ad::new).collect();
                this.viewer_ads_come(of, Ads::new(list, found.start_delay as f32, found.between_delay as f32), cx);
            });
        })
        .detach();
    }

    fn viewer_ads_come(&mut self, of: (i64, i64), ads: Ads, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.shows(of.0, of.1)) else { return };
        if ads.list.is_empty() || viewer.more.ads.is_some() {
            return;
        }
        viewer.more.ads = Some(ads);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                if !this.update(cx, |this, cx| this.viewer_ads_step(of, cx)).unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Lets the time of the ads go. It stands until the film has begun, and
    /// while something is open over it. Returns whether there will be more.
    fn viewer_ads_step(&mut self, of: (i64, i64), cx: &mut Context<Self>) -> bool {
        let begun = self.playing.borrow().as_ref().is_some_and(|film| film.plays(of.0, of.1) && film.shown.is_some());
        let covered = self.dialog.is_some();
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.shows(of.0, of.1)) else { return false };
        let open = viewer.menu.as_ref().is_some_and(|menu| !menu.gone());
        let Some(ads) = &mut viewer.more.ads else { return false };
        ads.menu &= open;
        let passed = std::mem::replace(&mut ads.since, Instant::now()).elapsed().as_secs_f32();
        if !begun || covered || ads.menu {
            return true;
        }
        let photo = ads.list.get(ads.at).and_then(|ad| ad.photo);
        if ads.left <= STEP.as_secs_f32() && ads.left > 0. && photo.is_some_and(|file| !self.files.contains_key(&file)) {
            // It comes with its picture.
            return true;
        }
        if ads.pass(passed) {
            let here = ads.here().map(|ad| ad.id);
            ads.seen.go(if here.is_some() { 1. } else { 0. }, FADE);
            if let (Some(id), Some(client)) = (here, self.client()) {
                cx.spawn(async move |_, _| functions::view_video_message_advertisement(id, client).await).detach();
            }
            cx.notify();
        }
        let ads = self.viewer.as_ref().and_then(|viewer| viewer.more.ads.as_ref());
        ads.is_some_and(|ads| ads.at < ads.list.len())
    }

    /// The cross of the ad: before its time it only tells how long to wait.
    fn viewer_ad_close(&mut self, cx: &mut Context<Self>) {
        let Some(ads) = self.viewer.as_mut().and_then(|viewer| viewer.more.ads.as_mut()) else { return };
        match ads.held() {
            0. => {
                ads.go();
                ads.seen.go(0., FADE);
                cx.notify();
            }
            // ponytail: Telegram offers Premium here, which this program does not sell.
            held => {
                let text = say("own_the_ad_can_be_closed", &[("seconds", &(held.ceil() as i32))]);
                self.notify_user(text, cx);
            }
        }
    }

    /// Opens what the ad is about.
    fn viewer_ad_open(&mut self, id: i64, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            cx.spawn(async move |_, _| functions::click_video_message_advertisement(id, client).await).detach();
        }
        self.viewer_home(move |this, window, cx| this.follow(Link::Url(url), window, cx), window, cx);
    }

    fn viewer_ad_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(ads) = self.viewer.as_mut().and_then(|viewer| viewer.more.ads.as_mut()) {
            ads.menu = true;
            self.viewer_menu(at, cx);
        }
    }

    /// What the menu of an ad does.
    pub(super) fn viewer_ad_act(&mut self, act: Act, id: i64, payer: String, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::Payer => {
                crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(payer.clone()));
                self.notify_user(payer, cx);
            }
            Act::Ads => {
                self.viewer_make_way(window, cx);
                let words = ("own_about_ads", "lng_sponsored_ads_launch_button");
                let open = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    this.follow(Link::Url("https://promote.telegram.org".into()), window, cx)
                };
                self.ask_plainly(words, open, window, cx);
            }
            _ => {
                self.viewer_make_way(window, cx);
                self.report_ad(id, String::new(), window, cx);
            }
        }
    }

    /// The ad whose menu is open: its number, what is told about who pays for
    /// it, and whether it can be complained of
    pub(super) fn viewer_ad(viewer: &Viewer) -> Option<(i64, String, bool)> {
        let ads = viewer.more.ads.as_ref().filter(|ads| ads.menu)?;
        ads.here().map(|ad| (ad.id, ad.info.clone(), ad.reported))
    }

    /// The ad over the panel of the film, which is `width` wide and begins at
    /// `bottom` from the bottom of the window
    pub(super) fn viewer_ads(
        &self,
        viewer: &Viewer,
        (left, bottom, width): (f32, f32, f32),
        scale: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let ads = viewer.more.ads.as_ref()?;
        let ad = ads.drawn()?;
        let seen = ads.seen.now();
        let held = ads.held();
        // How far the ring has become a cross
        let free = if ads.here().is_some() { ((-ads.left - ad.least) * 1000. / FADE as f32).clamp(0., 1.) } else { 1. };
        if ads.seen.moving() || free < 1. && !ads.menu {
            window.request_animation_frame();
        }
        let fg = c("mediaviewTextLinkFg");
        let photo = ad.photo.and_then(|file| self.files.get(&file)).cloned();
        let about = div()
            .id("ad-about")
            .relative()
            .flex_none()
            .h(px(18.)) // mediaSponsoredAbout
            .px(px(6.))
            .rounded_full()
            .bg(fg.opacity(0.1))
            .hover(|s| s.bg(fg.opacity(0.15)))
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(fg)
            .cursor_pointer()
            .child(anim::ripple("ripple", Some(9.)))
            .child(t("lng_search_sponsored_button"))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.viewer_ad_menu(event.position(), cx);
            }));
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_center()
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&ad.title)))
                    .child(about),
            )
            .child(emoji::text(&ad.text));
        let ring = if ad.least > 0. { held / ad.least } else { 0. };
        let close = div()
            .id("ad-close")
            .relative()
            .flex_none()
            .size(px(CLOSE))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // mediaSponsoredCloseRipple
            .child(div().absolute().size(px(36.)).child(anim::ripple("ripple", Some(18.))))
            .when(free < 1., |el| {
                // mediaSponsoredCloseFont
                let number = (held.ceil() as i32).to_string();
                let bold = div().text_size(px(12.)).font_weight(FontWeight::BOLD);
                el.child(bold.text_color(fg).opacity(1. - free).child(number))
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        // A ring that is 24 wide, with a gap for the small cross
                        let part = 0.77 * ring;
                        paint_arc(window, bounds, 1. - part, part, 2., (CLOSE - 26.) / 2., fg.opacity(1. - free));
                        let mix = |small: f32, large: f32| small + (large - small) * free;
                        let size = mix(6., 11.);
                        let place = (mix((CLOSE + 24.) / 2. - 1. - 6., (CLOSE - 11.) / 2.), mix((CLOSE - 24.) / 2., (CLOSE - 11.) / 2.));
                        let at = |x: f32, y: f32| bounds.origin + point(px(place.0 + x), px(place.1 + y));
                        for (from, to) in [(at(0., 0.), at(size, size)), (at(size, 0.), at(0., size))] {
                            let mut line = PathBuilder::stroke(px(1.5));
                            line.move_to(from);
                            line.line_to(to);
                            if let Ok(line) = line.build() {
                                window.paint_path(line, fg);
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.viewer_ad_close(cx)
            }));
        let (id, url, _) = (ad.id, ad.url.clone(), scale);
        Some(
            div()
                .id("ad")
                .absolute()
                .left(px(left))
                .bottom(px(bottom + SKIP - SHIFT * (1. - seen)))
                .w(px(width))
                .opacity(seen)
                .pl(px(12.)) // mediaSponsoredPadding
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(6.))
                .bg(c("mediaviewSaveMsgBg"))
                .text_color(c("mediaviewControlFg"))
                .cursor_pointer()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(photo.map(|path| {
                    img(path).flex_none().size(px(THUMB)).rounded_full().object_fit(ObjectFit::Cover)
                }))
                .child(words.py(px(8.)).min_h(px(THUMB + 16.)))
                .child(close)
                .when(ads.here().is_some(), |el| {
                    el.on_click(cx.listener(move |this, _, window, cx| this.viewer_ad_open(id, url.clone(), window, cx)))
                }),
        )
    }
}

/// Two ads for the films of the made-up chats
fn made_up() -> Ads {
    let ad = |id, title: &str, text: &str, photo| Ad {
        id,
        title: title.into(),
        text: text.into(),
        info: "ООО «Пример», ИНН 0000000000".into(),
        photo,
        url: "https://www.rust-lang.org/".into(),
        least: 5.,
        most: 15.,
        reported: true,
    };
    let first = ad(1, "Язык Rust", "Надёжные и быстрые программы без сборщика мусора. Начать можно с бесплатного учебника.", Some(1));
    Ads::new(vec![first, ad(2, "Настолки по пятницам", "Приходите играть.", None)], 2., 6.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ads_come_and_go_one_after_another() {
        let ad = |id, least, most| Ad { id, least, most, ..Ad::default() };
        let mut ads = Ads::new(vec![ad(1, 5., 0.), ad(2, 0., 20.)], 0., 30.);
        // Never at once
        assert!(ads.here().is_none() && !ads.pass(0.5));
        assert!(ads.pass(0.6) && ads.here().unwrap().id == 1);
        // It can be closed after its time, and goes by itself five seconds later.
        assert!((ads.held() - 4.9).abs() < 0.001);
        assert!(!ads.pass(5.) && ads.held() == 0.);
        assert!(ads.pass(5.) && ads.here().is_none() && ads.left == 30.);
        assert!(ads.pass(30.) && ads.here().unwrap().id == 2 && ads.held() == 0.);
        assert!(!ads.pass(19.) && ads.pass(1.));
        // Nothing is left.
        assert!(!ads.pass(100.) && ads.here().is_none() && ads.at == 2);
    }
}
