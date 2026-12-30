//! A theme from a file: the box that shows what it looks like, and the
//! question whether to keep it. Until that is answered nothing is written
//! down, and without an answer the look that was before comes back.
//! window/themes/window_theme_preview.cpp, window_theme_warning.cpp

use super::*;
use crate::{
    kit::{
        backdrop::{self, Lines, Paper, Picture},
        boxes::Dialog,
        lang::{t, tf, tn},
        theme::{c, own::{self, Own}},
    },
    telegram::model::CardKind,
    ui::Rustgram,
};
use gpui::{Context, Div, Hsla, PathPromptOptions, Stateful, Window, div, px, rgba};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Duration};

/// kWaitBeforeRevertMs: the number of whole seconds that are counted down
const SECONDS: u32 = 15;
/// What the demo has instead of a file
const MADE_UP: &str = "windowBg: #fdf6e3; windowFg: #586e75; windowBgOver: #eee8d5; windowSubTextFg: #93a1a1;\n\
    windowBgActive: #2aa198; windowActiveTextFg: #2aa198; dialogsBgActive: #2aa198; msgInBg: #fffbf0;\n\
    msgOutBg: #d3ebe0; topBarBg: #fdf6e3; historyComposeAreaBg: #fdf6e3; titleBg: #eee8d5; sideBarBg: #073642;";

/// The box with the look of a theme
#[derive(Clone)]
pub struct ThemeFile {
    own: Rc<Own>,
    colors: Rc<HashMap<String, Hsla>>,
    /// Its picture, already a copy beside the settings
    paper: Option<Paper>,
}

/// The question whether to keep a theme that is on already
#[derive(Clone)]
pub struct ThemeKeep {
    own: Rc<Own>,
    before: Rc<RefCell<Option<Before>>>,
    seconds: u32,
}

/// What a theme from a file has replaced
struct Before {
    night: bool,
    named: bool,
    colors: Option<String>,
    paper: Option<Paper>,
    tiled: bool,
}

/// Reads a theme and lays its picture down beside the settings. One that is
/// not taken is removed at the next start, `backdrop::tidy`.
fn read(path: PathBuf, home: PathBuf) -> Option<(Own, Option<Paper>)> {
    let own = own::open(&path)?;
    let paper = match &own.picture {
        Some((bytes, tile)) => {
            let png = bytes.starts_with(b"\x89PNG");
            let file = home.join(backdrop::new_name(if png { "png" } else { "jpg" }));
            std::fs::create_dir_all(&home).and_then(|_| std::fs::write(&file, bytes)).ok()?;
            Some(Paper { picture: Some(Picture::File(file)), tile: *tile, ..Paper::default() })
        }
        None => None,
    };
    Some((own, paper))
}

impl ThemeFile {
    fn new(own: Own, paper: Option<Paper>) -> Self {
        let colors = own.palette().into_iter();
        let colors = colors.map(|(name, color)| (name, rgba(u32::from_be_bytes(color)).into())).collect();
        Self { own: Rc::new(own), colors: Rc::new(colors), paper }
    }
}

impl Rustgram {
    pub fn theme_file_row(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let words = t("own_theme_file");
        page_row("theme-file", "menu_palette", words, String::new(), scale)
            .on_click(cx.listener(|this, _, window, cx| this.theme_file_pick(window, cx)))
    }

    fn theme_file_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.client().is_none() {
            // Made-up chats ask for no file.
            let Some(own) = Own::of("Solarized", MADE_UP) else { return };
            return self.ask(Dialog::ThemeFile(ThemeFile::new(own, None)), window, cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("own_theme_file").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(files))) = picked.await else { return };
            let Some(file) = files.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.theme_file_open(file, window, cx));
        })
        .detach();
    }

    /// A click on a file of a message: a theme is shown and not looked for in
    /// its folder. Tells whether it was one that is here.
    pub fn theme_file_view(&mut self, chat: i64, id: i64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let card = self.message(chat, id).and_then(|message| message.card.as_ref());
        let path = card.and_then(|card| match &card.kind {
            CardKind::Document { name, .. } if own::is_theme(name) => self.files.get(&card.file).cloned(),
            _ => None,
        });
        let Some(path) = path else { return false };
        self.theme_file_open(path, window, cx);
        true
    }

    /// Shows the theme of a file. Nothing changes before the user takes it.
    pub fn theme_file_open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let home = backdrop::home(&self.layout);
        cx.spawn_in(window, async move |this, cx| {
            let theme = cx.background_executor().spawn(async move { read(path, home) }).await;
            let _ = this.update_in(cx, |this, window, cx| match theme {
                Some((own, paper)) => this.ask(Dialog::ThemeFile(ThemeFile::new(own, paper)), window, cx),
                None => this.notify_user(t("lng_theme_preview_invalid").into(), cx),
            });
        })
        .detach();
    }

    /// Everything is drawn with the settings as they are now, which are not
    /// written down by this.
    fn theme_file_shown(&mut self, cx: &mut Context<Self>) {
        self.layout.apply();
        self.list.remeasure();
        cx.refresh_windows();
        cx.notify();
    }

    /// «Apply this theme»: it lies over the theme of this time of day at once,
    /// and the user is asked whether it stays.
    pub fn theme_file_try(&mut self, file: ThemeFile, window: &mut Window, cx: &mut Context<Self>) {
        let night = self.layout.themes.dark;
        let at = night as usize;
        let before = Before {
            night,
            named: self.layout.themes.files[at],
            colors: own::put(night, Some(file.own.colors.clone())),
            paper: self.layout.backdrop[at].clone(),
            tiled: self.layout.backdrop_tiled(),
        };
        self.layout.themes.files[at] = true;
        // A theme without a picture leaves the wallpaper as it is.
        if let Some(mut paper) = file.paper {
            let name = paper.kept().and_then(|path| backdrop::copied(&backdrop::home(&self.layout), path));
            self.layout.tile_backdrop(night, paper.tile);
            paper.picture = name.map(Picture::File);
            self.layout.backdrop[at] = Some(paper);
        }
        self.theme_file_shown(cx);
        let before = Rc::new(RefCell::new(Some(before)));
        let keep = ThemeKeep { own: file.own, before, seconds: SECONDS };
        self.ask(Dialog::ThemeKeep(keep.clone()), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            for left in (0..SECONDS).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes_on = this.update_in(cx, |this, window, cx| {
                    let same = |dialog: &Dialog| matches!(dialog, Dialog::ThemeKeep(box_of) if Rc::ptr_eq(&box_of.before, &keep.before));
                    let shown = this.open_box(|dialog| match dialog {
                        Dialog::ThemeKeep(keep) => Some(keep),
                        _ => None,
                    });
                    if let Some(shown) = shown.filter(|shown| Rc::ptr_eq(&shown.before, &keep.before) && left > 0) {
                        shown.seconds = left;
                        cx.notify();
                        return true;
                    }
                    // The time is over, or the box went in some other way.
                    this.close_box(same, window, cx);
                    this.theme_file_back(&keep, cx);
                    false
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The look that was before comes back, unless that was decided already.
    pub fn theme_file_back(&mut self, keep: &ThemeKeep, cx: &mut Context<Self>) {
        let Some(before) = keep.before.take() else { return };
        let at = before.night as usize;
        self.layout.themes.files[at] = before.named;
        self.layout.backdrop[at] = before.paper;
        self.layout.tile_backdrop(before.night, before.tiled);
        own::put(before.night, before.colors);
        self.theme_file_shown(cx);
    }

    /// «Keep changes»: the colours are written down beside the settings, which name them.
    pub fn theme_file_keep(&mut self, keep: ThemeKeep, cx: &mut Context<Self>) {
        let Some(night) = keep.before.borrow().as_ref().map(|before| before.night) else { return };
        if let Err(error) = own::keep(&self.layout.folder(), night, &keep.own.colors) {
            self.theme_file_back(&keep, cx);
            return self.notify_user(tf("own_theme_not_kept", &[("error", &error.to_string())]), cx);
        }
        keep.before.take();
        self.change_layout(|_| {}, cx);
    }

    /// The text of the question
    pub fn theme_keep_box(&self, keep: &ThemeKeep) -> Div {
        crate::kit::boxes::label(&tn("lng_theme_reverting", keep.seconds.into(), &[]))
    }

    /// The window of Telegram as the theme paints it, small and without words:
    /// themePreviewSize with the list of chats and a few messages.
    pub fn theme_file_box(&self, file: &ThemeFile) -> Div {
        let color = |name: &str| file.colors[name];
        let bar = |width: f32, name: &str| div().h(px(4.)).w(px(width)).rounded(px(2.)).bg(color(name));
        let chat = |at: usize| {
            let on = at == 1;
            let of = |usual: &'static str, active: &'static str| if on { active } else { usual };
            let lines = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(bar(34. + 9. * (at % 3) as f32, of("dialogsNameFg", "dialogsNameFgActive")))
                .child(bar(58. - 8. * (at % 2) as f32, of("dialogsTextFg", "dialogsTextFgActive")));
            let face = div().size(px(22.)).rounded_full().bg(color(&format!("historyPeer{}UserpicBg", at % 8 + 1)));
            let unread = div().ml_auto().size(px(8.)).rounded_full().bg(color("dialogsUnreadBg"));
            div()
                .h(px(33.))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .bg(color(of("dialogsBg", "dialogsBgActive")))
                .child(face)
                .child(lines)
                .when(at == 2, |el| el.child(unread))
        };
        let bubble = |out: bool, lines: &[f32]| {
            let (bg, fg, date) = match out {
                true => ("msgOutBg", "historyTextOutFg", "msgOutDateFg"),
                false => ("msgInBg", "historyTextInFg", "msgInDateFg"),
            };
            let words = lines.iter().map(|width| bar(*width, fg));
            let time = div().flex().justify_end().child(bar(14., date));
            let body = div().p(px(7.)).rounded(px(8.)).bg(color(bg)).flex().flex_col().gap(px(5.)).children(words).child(time);
            div().flex().when(out, |el| el.justify_end()).child(body)
        };
        let list = div()
            .w(px(118.))
            .flex_none()
            .flex()
            .flex_col()
            .bg(color("dialogsBg"))
            .border_r_1()
            .border_color(color("shadowFg"))
            .child(div().m(px(7.)).h(px(16.)).rounded_full().bg(color("filterInputInactiveBg")))
            .children((0..6).map(chat));
        // The place of the messages: the picture of the theme, or its colour.
        let back = match &file.paper {
            Some(paper) => backdrop::layer("theme-file", 0, Some(paper), 0, false, Lines::Wide),
            None => div().absolute().inset_0().bg(color("chatBg")),
        };
        let messages = div()
            .absolute()
            .inset_0()
            .p(px(8.))
            .flex()
            .flex_col()
            .justify_end()
            .gap(px(6.))
            .child(bubble(false, &[96., 70.]))
            .child(bubble(true, &[84.]))
            .child(bubble(false, &[52.]))
            .child(bubble(true, &[104., 60.]));
        let top = div()
            .h(px(30.))
            .px(px(9.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(5.))
            .bg(color("topBarBg"))
            .child(bar(48., "dialogsNameFg"))
            .child(bar(30., "windowActiveTextFg"));
        let field = div()
            .h(px(28.))
            .px(px(9.))
            .flex()
            .items_center()
            .justify_between()
            .bg(color("historyComposeAreaBg"))
            .child(bar(66., "historyComposeAreaFgService"))
            .child(div().size(px(10.)).rounded_full().bg(color("historySendIconFg")));
        let open = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(top)
            .child(div().relative().flex_1().overflow_hidden().child(back).child(messages))
            .child(field);
        let name = div().pb(px(10.)).truncate().text_color(c("windowSubTextFg"));
        div().child(name.child(crate::kit::emoji::text(&file.own.name))).child(
            div()
                .h(px(236.))
                .rounded(px(6.))
                .overflow_hidden()
                .border_1()
                .border_color(c("boxDividerBg"))
                .flex()
                .flex_col()
                .child(div().flex_none().h(px(12.)).bg(color("titleBg")))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(div().flex_none().w(px(24.)).bg(color("sideBarBg")))
                        .child(list)
                        .child(open),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Own, ThemeFile, MADE_UP};

    /// The box asks for its colours by name, and a file may leave out all of them but one.
    #[test]
    fn every_colour_of_the_box_is_there() {
        let source = include_str!("theme_file.rs").split("#[cfg(test)]").next().unwrap();
        let file = ThemeFile::new(Own::of("a", "windowBg: #ffffff;").unwrap(), None);
        let names = source.split('"').skip(1).step_by(2).filter(|word| {
            let last = |ends: &[&str]| ends.iter().any(|end| word.ends_with(end));
            !word.contains([' ', '{']) && last(&["Bg", "Fg", "FgActive", "BgActive", "Service"])
        });
        let names: Vec<&str> = names.collect();
        assert!(names.len() > 15, "{names:?}");
        assert_eq!(names.iter().find(|name| !file.colors.contains_key(**name)), None);
        assert!(Own::of("a", MADE_UP).unwrap().colors.lines().count() > 12);
    }
}
