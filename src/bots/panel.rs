//! The window around the page of a mini app: its title, its menu, the buttons
//! that the page asks for, and the questions about what the page wants.
//! SeparatePanel with what attach_bot_webview.cpp puts into it.
//!
//! The page is a window of its own that lies over whatever is drawn here. So
//! it is out of sight while the menu or a question is open, and its picture is
//! drawn instead. A page can neither cover a question nor press its buttons.

use crate::{
    app::hidden,
    bots::webview::{Event, Job, WebPage},
    kit::{
        anim,
        boxes::{button, buttons},
        emoji,
        icons::icon,
        lang::t,
        theme::c,
    },
    ui::menu_item,
};
use futures::{
    channel::{mpsc::UnboundedSender, oneshot},
    future::{Either, select},
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, FocusHandle, FontWeight, Hsla, KeyDownEvent, MouseButton,
    Pixels, Render, RenderImage, SharedString, Size, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowHandle, WindowOptions, canvas, div, img, prelude::*, px, rgb, size,
};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::RECT;

/// separatePanelTitleHeight
const TITLE: f32 = 62.;
/// A question cannot be answered so soon: a page could make the user click
/// where the button is going to be.
pub(super) const GRACE: Duration = Duration::from_millis(500);

/// A button of the page that is drawn below it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    pub shown: bool,
    pub active: bool,
    pub waits: bool,
    pub shines: bool,
    pub text: String,
    /// 0xRRGGBB, or the usual ones
    pub bg: Option<u32>,
    pub fg: Option<u32>,
}

/// Where the second button is beside the main one
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

/// What the menu of the window can do
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    /// A file that the app has let the user download, by its place in the list
    File(usize),
    Settings,
    /// Opens the chat with the bot
    Bot,
    Reload,
    /// Passes a game on
    Share,
    Terms,
    Privacy,
    Report,
    /// Takes the bot out of the menus
    Remove,
}

/// An entry with its icon and its words
pub type Item = (Entry, &'static str, String);

/// Something to ask the user about, over the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Question {
    pub title: String,
    pub text: String,
    /// The words of the buttons, and whether they are in red. The first of
    /// them stands at the right.
    pub buttons: Vec<(String, bool)>,
    /// A small picture that the question is about
    pub face: Option<PathBuf>,
}

/// Where the page is, and the scale of the window
type Room = (Bounds<Pixels>, f32);

pub struct Panel {
    title: String,
    /// The name of the bot, below the page when there is no button
    foot: String,
    events: UnboundedSender<Event>,
    /// The window of the account holds the page, and it goes with that.
    page: Weak<WebPage>,
    focus: FocusHandle,
    /// The page has been there once.
    loaded: bool,
    pub back: bool,
    pub items: Vec<Item>,
    menu: bool,
    /// The question, its number and since when it can be seen
    question: Option<(u64, Question, Option<Instant>)>,
    pub strips: [Strip; 2],
    pub side: Side,
    /// 0xRRGGBB: what the page wants the parts of the window to look like
    pub header: Option<Tint>,
    pub ground: Option<Tint>,
    pub bottom: Option<Tint>,
    /// Whether the page is out of sight
    covered: bool,
    picture: Option<Arc<RenderImage>>,
    /// What the colours were at the last drawing
    seen: Option<u32>,
    place: Rc<Cell<Option<Room>>>,
}

/// A colour of the page's own, or one of the theme that goes on with it
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tint {
    Rgb(u32),
    Named(&'static str),
}

impl Tint {
    pub fn color(self) -> Hsla {
        match self {
            Self::Rgb(value) => rgb(value).into(),
            Self::Named(name) => c(name),
        }
    }
}

pub fn number(color: Hsla) -> u32 {
    let color: gpui::Rgba = color.into();
    let part = |value: f32| (value * 255.).round() as u32;
    part(color.r) << 16 | part(color.g) << 8 | part(color.b)
}

/// What can be read on a colour
fn over(color: Hsla) -> Hsla {
    let color: gpui::Rgba = color.into();
    let light = 0.299 * color.r + 0.587 * color.g + 0.114 * color.b;
    if light > 0.6 { gpui::black() } else { gpui::white() }
}

fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    // GPUI wants its pictures the other way round.
    picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    let frames: smallvec::SmallVec<[_; 1]> = [image::Frame::new(picture)].into_iter().collect();
    Some(Arc::new(RenderImage::new(frames)))
}

/// Opens the window over the main one, without a page yet.
pub async fn open(
    title: String,
    foot: String,
    (over, room): (Bounds<Pixels>, Size<Pixels>),
    events: UnboundedSender<Event>,
    cx: &mut gpui::AsyncApp,
) -> anyhow::Result<(WindowHandle<Panel>, gpui::Entity<Panel>, isize)> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered_at(over.center(), room))),
        window_min_size: Some(size(px(320.), px(360.))),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(&title)),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: !hidden::on(),
        show: !hidden::on(),
        ..Default::default()
    };
    let opening = cx.update(|cx| {
        cx.open_window(options, move |window, cx| {
            let tell = events.clone();
            // The page or the user may want to be asked first.
            window.on_window_should_close(cx, move |_, _| {
                let _ = tell.unbounded_send(Event::Closed);
                false
            });
            cx.new(|cx| {
                cx.observe_window_activation(window, |this: &mut Panel, window, _| {
                    if window.is_window_active() && !this.covered {
                        this.tell(Job::Focus);
                    }
                })
                .detach();
                // Nothing else takes the keys here: Escape is for the
                // question over the page.
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Panel {
                    title,
                    foot,
                    events,
                    page: Weak::new(),
                    focus,
                    loaded: false,
                    back: false,
                    items: Vec::new(),
                    menu: false,
                    question: None,
                    strips: Default::default(),
                    side: Side::default(),
                    header: None,
                    ground: None,
                    bottom: None,
                    covered: false,
                    picture: None,
                    seen: None,
                    place: Default::default(),
                }
            })
        })
    });
    let window = opening.await?;
    let (panel, handle, scale) =
        window.update(cx, |_, window, cx| (cx.entity(), hidden::handle(window), window.scale_factor()))?;
    let handle = handle.ok_or_else(|| anyhow::anyhow!("a window without a handle"))?;
    if hidden::on() {
        let side = |side: Pixels| (side.as_f32() * scale) as i32;
        hidden::place(handle, side(room.width), side(room.height));
    }
    Ok((window, panel, handle))
}

impl Panel {
    pub fn tell(&self, job: Job) {
        if let Some(page) = self.page.upgrade() {
            page.tell(job);
        }
    }

    pub fn set_page(&mut self, page: Weak<WebPage>, cx: &mut Context<Self>) {
        self.page = page;
        self.place.set(None);
        cx.notify();
    }

    fn say(&self, event: Event) {
        let _ = self.events.unbounded_send(event);
    }

    /// The page can be shown now.
    pub fn load_done(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.loaded, true) && !self.covered {
            self.tell(Job::Show(true));
            self.tell(Job::Focus);
            cx.notify();
        }
    }

    pub fn ask(&mut self, number: u64, question: Question, cx: &mut Context<Self>) {
        self.menu = false;
        self.question = Some((number, question, None));
        self.cover(cx);
    }

    /// The question is over, whatever the answer was.
    pub fn drop_question(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        self.uncover(cx);
    }

    /// The question gets its picture, which came later.
    pub fn set_face(&mut self, number: u64, path: PathBuf, cx: &mut Context<Self>) {
        if let Some((asked, question, _)) = &mut self.question
            && *asked == number
        {
            question.face = Some(path);
            cx.notify();
        }
    }

    /// Puts the picture of the page in place of the page.
    fn cover(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if std::mem::replace(&mut self.covered, true) {
            return self.seen_now();
        }
        let page = self.page.upgrade().filter(|_| self.loaded);
        let (sender, picture) = oneshot::channel();
        if let Some(page) = page {
            page.tell(Job::Picture(sender));
        }
        cx.spawn(async move |this, cx| {
            // A page that hangs cannot keep a question away.
            let wait = cx.background_executor().timer(Duration::from_millis(250));
            let bytes = match select(picture, wait).await {
                Either::Left((Ok(bytes), _)) => bytes,
                _ => Vec::new(),
            };
            let picture = cx.background_executor().spawn(async move { decode(&bytes) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(old) = std::mem::replace(&mut this.picture, picture) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
            // The picture is drawn before the page goes.
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let _ = this.update(cx, |this, cx| {
                if this.covered {
                    this.tell(Job::Show(false));
                    // Only now, also for what was asked while the page was still there
                    if let Some((_, _, since)) = &mut this.question {
                        *since = Some(Instant::now());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn seen_now(&mut self) {
        if let Some((_, _, since)) = &mut self.question {
            since.get_or_insert_with(Instant::now);
        }
    }

    fn uncover(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.menu || self.question.is_some() {
            return;
        }
        self.covered = false;
        if self.loaded {
            self.tell(Job::Show(true));
            self.tell(Job::Focus);
        }
    }

    fn answer(&mut self, choice: Option<usize>, cx: &mut Context<Self>) {
        let Some((number, _, since)) = &mut self.question else { return };
        // Only a no is taken at once.
        if choice.is_some() && !since.is_some_and(|since| since.elapsed() >= GRACE) {
            *since = since.map(|_| Instant::now());
            return;
        }
        let number = *number;
        self.say(Event::Answer(number, choice));
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.menu) {
            self.uncover(cx);
        }
    }

    fn header_row(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let bg = self.header.map(Tint::color);
        let fg = bg.map_or(c("boxTitleFg"), over);
        let sign = bg.map_or(c("boxTitleCloseFg"), |bg| over(bg).opacity(0.6));
        // separatePanelClose, separatePanelMenu and separatePanelBack
        let sign_button = |id: &'static str, name: &'static str, wide: f32, left: f32| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .w(px(wide))
                .h(px(60.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(8.))
                        .size(px(44.))
                        .child(anim::ripple_of("ripple", anim::Shape::Circle(22.), "windowBgOver")),
                )
                .child(icon(name, sign, scale))
        };
        div()
            .flex_none()
            .h(px(TITLE))
            .flex()
            .when_some(bg, |el, bg| el.bg(bg))
            .when(self.back, |el| {
                el.child(sign_button("web-back", "box_button_back", 60., 8.).on_click(cx.listener(
                    |this, _, _, _| {
                        if this.question.is_none() {
                            this.say(Event::Back)
                        }
                    },
                )))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .pl(px(if self.back { 0. } else { 22. }))
                    .pt(px(18.))
                    .text_size(px(18.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(div().truncate().child(emoji::text(&self.title))),
            )
            .when(!self.items.is_empty(), |el| {
                el.child(sign_button("web-menu", "title_menu_dots", 44., 0.).on_click(cx.listener(
                    |this, _, window, cx| {
                        if this.question.is_none() {
                            this.menu = true;
                            window.focus(&this.focus, cx);
                            this.cover(cx);
                        }
                    },
                )))
            })
            .child(
                sign_button("web-close", "box_button_close", 60., 8.)
                    .on_click(cx.listener(|this, _, _, _| this.say(Event::Closed))),
            )
    }

    /// botWebViewBottomButton
    fn strip(&self, second: bool, cx: &mut Context<Self>) -> AnyElement {
        let strip = &self.strips[usize::from(second)];
        let bg = strip.bg.map_or(c("windowBgActive"), |bg| rgb(bg).into());
        let fg = strip.fg.map_or(c("windowFgActive"), |fg| rgb(fg).into());
        let ready = strip.active && !strip.waits;
        div()
            .id(if second { "web-second" } else { "web-main" })
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .rounded(px(6.)) // callRadius
            .overflow_hidden()
            .bg(bg)
            .text_color(if strip.active { fg } else { fg.opacity(0.5) })
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.))
            .child(match strip.waits {
                true => anim::infinite_radial("web-waits", 24., 3., fg).into_any_element(),
                false => div().min_w_0().truncate().child(emoji::text(&strip.text)).into_any_element(),
            })
            .when(strip.shines && ready, |el| el.child(anim::glare("web-shine", "windowFgActive")))
            .when(ready, |el| {
                el.cursor_pointer().hover(|s| s.opacity(0.92)).on_click(cx.listener(move |this, _, _, _| {
                    this.say(if second { Event::Second } else { Event::Main })
                }))
            })
            .into_any_element()
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let bg = self.bottom.map(Tint::color);
        let base = div().flex_none().when_some(bg, |el, bg| el.bg(bg));
        let [main, second] = [&self.strips[0], &self.strips[1]].map(|strip| strip.shown);
        if !main && !second {
            return base
                .h(px(if self.foot.is_empty() { 0. } else { 32. }))
                .flex()
                .items_center()
                .justify_center()
                .text_color(bg.map_or(c("windowSubTextFg"), |bg| over(bg).opacity(0.6)))
                .child(self.foot.clone());
        }
        let row = base.p(px(12.)).flex(); // botWebViewBottomPadding
        if !(main && second) {
            return row.child(div().flex_1().min_w_0().flex().child(self.strip(second, cx)));
        }
        let (a, b) = (self.strip(false, cx), self.strip(true, cx));
        let part = |el: AnyElement| div().flex_1().min_w_0().flex().child(el);
        // botWebViewBottomSkip
        match self.side {
            Side::Left => row.gap(px(12.)).child(part(b)).child(part(a)),
            Side::Right => row.gap(px(12.)).child(part(a)).child(part(b)),
            Side::Top => row.flex_col().gap(px(8.)).child(div().flex().child(b)).child(div().flex().child(a)),
            Side::Bottom => row.flex_col().gap(px(8.)).child(div().flex().child(a)).child(div().flex().child(b)),
        }
    }

    fn menu_layer(&self, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let items = self.items.iter().enumerate().map(|(at, (entry, sign, words))| {
            let entry = *entry;
            let red = entry == Entry::Remove;
            menu_item(("web-entry", at), sign, words.clone(), scale)
                .when(red, |el| el.text_color(c("attentionButtonFg")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_menu(cx);
                    this.say(Event::Menu(entry));
                }))
        });
        let list = div()
            .id("web-menu-list")
            .absolute()
            .top(px(52.)) // separatePanelMenuPosition
            .right(px(8.))
            .min_w(px(156.))
            .max_w(px(300.))
            .max_h(px(360.)) // botWebViewMenu
            .overflow_y_scroll()
            .py(px(5.))
            .rounded(px(6.))
            .bg(c("windowBg"))
            .text_color(c("windowFg"))
            .shadow(crate::kit::shadow::menu())
            .occlude()
            .children(items);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_menu(cx)))
            .child(anim::show("web-menu-in", anim::QUICK, list, |el, t| el.opacity(t)))
            .into_any_element()
    }

    fn question_layer(&self, question: &Question, cx: &mut Context<Self>) -> AnyElement {
        const IDS: [&str; 3] = ["web-answer", "web-answer-2", "web-answer-3"];
        let titled = !question.title.is_empty();
        let answers = std::iter::zip(IDS, &question.buttons).enumerate().map(|(at, (id, (words, red)))| {
            button(id, words.clone(), if *red { "attentionButtonFg" } else { "lightButtonFg" })
                .on_click(cx.listener(move |this, _, _, cx| this.answer(Some(at), cx)))
        });
        // The first of them is the main one and stands last.
        let answers: Vec<_> = answers.collect::<Vec<_>>().into_iter().rev().collect();
        let frame = div()
            .w(px(320.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(c("boxBg"))
            .text_color(c("boxTextFg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(titled, |el| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(24.))
                        .pt(px(13.))
                        .pb(px(13.))
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("boxTitleFg"))
                        .child(emoji::text(&question.title)),
                )
            })
            .child(
                crate::kit::scroll::scrolled(
                    "web-question-scroll",
                    div()
                        .id("web-question")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(24.))
                        .pb(px(8.))
                        .when(!titled, |el| el.pt(px(22.)))
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .children(question.face.clone().map(|face| {
                            div().flex().justify_center().pb(px(10.)).child(img(face).size(px(64.)))
                        }))
                        .child(emoji::text(&question.text)),
                    |bar| bar.solid().edges(),
                ),
            )
            .child(buttons().flex_wrap().children(answers));
        let frame = anim::show_as("web-box", anim::BOX_DURATION, anim::linear, frame, |el, t| el.opacity(t));
        div()
            .absolute()
            .inset_0()
            // The window can be closed whatever the page asks.
            .top(px(TITLE))
            .occlude()
            .p(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .bg(c("layerBg"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.answer(None, cx)))
            .child(frame)
            .into_any_element()
    }
}

/// The place of the page in the window, in pixels of the screen
fn rect(bounds: Bounds<Pixels>, scale: f32) -> RECT {
    let at = |side: Pixels| (side.as_f32() * scale).round() as i32;
    RECT { left: at(bounds.left()), top: at(bounds.top()), right: at(bounds.right()), bottom: at(bounds.bottom()) }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        let scale = window.scale_factor();
        let ground = self.ground.map_or(c("windowBg"), Tint::color);
        // The page has to know about another theme.
        let now = number(c("windowBg")) ^ number(c("windowBgActive")).rotate_left(7) ^ number(c("windowFg")).rotate_left(13);
        if self.seen.replace(now).is_some_and(|before| before != now) {
            self.say(Event::Theme);
        }
        let (page, known) = (self.page.clone(), self.place.clone());
        let place = canvas(
            move |bounds, _, _| {
                if let Some(page) = page.upgrade()
                    && known.replace(Some((bounds, scale))) != Some((bounds, scale))
                {
                    page.tell(Job::Place(rect(bounds, scale)));
                    page.tell(Job::Run(super::webapp::VIEWPORT.into()));
                }
            },
            |_, _, _, _| {},
        );
        let middle = div()
            .relative()
            .flex_1()
            .min_h_0()
            .bg(ground)
            .child(place.absolute().inset_0())
            .children(self.picture.clone().filter(|_| self.covered).map(|picture| img(picture).absolute().inset_0().size_full()))
            .when(!self.loaded, |el| {
                el.flex().items_center().justify_center().child(anim::infinite_radial(
                    "web-loading",
                    24., // paymentsLoading
                    4.,
                    c("windowSubTextFg"),
                ))
            });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(crate::ui::FONT)
            .text_size(px(13.))
            .line_height(px(18.))
            .bg(c("windowBg"))
            .text_color(c("windowFg"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    match this.question {
                        Some(_) => this.answer(None, cx),
                        None => this.close_menu(cx),
                    }
                }
            }))
            .child(self.header_row(scale, cx))
            .child(middle)
            .child(self.footer(cx))
            .when(self.menu, |el| el.child(self.menu_layer(scale, cx)))
            .children(self.question.as_ref().map(|(_, question, _)| self.question_layer(question, cx)))
    }
}

/// Closes the window, which has no page any more.
pub fn close(window: WindowHandle<Panel>, cx: &mut App) {
    let _ = window.update(cx, |this, window, cx| {
        if let Some(picture) = this.picture.take() {
            cx.drop_image(picture, None);
        }
        window.remove_window();
    });
}

/// The words of the usual answers, the main one first
pub fn yes_or_no(yes: &'static str) -> Vec<(String, bool)> {
    vec![(t(yes).into(), false), (t("lng_cancel").into(), false)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_read_on_any_colour() {
        assert_eq!(over(rgb(0xffffff).into()), gpui::black());
        assert_eq!(over(rgb(0x262624).into()), gpui::white());
        assert_eq!(number(rgb(0xC6613F).into()), 0xC6613F);
        assert_eq!(Tint::Rgb(0x112233).color(), rgb(0x112233).into());
    }
}
