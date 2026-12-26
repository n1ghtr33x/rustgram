//! What is behind the messages: a plain colour, a gradient or the user's picture.
//! Only this computer knows about it.

use crate::{media::attach, app::layout::Layout, kit::theme::c, ui::Rustgram};
use anyhow::Result;
use gpui::{
    Context, Div, Hsla, ObjectFit, PathPromptOptions, Stateful, Window, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rgb,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Dark enough for the night; a theme of the day shows them as light as these are dark.
const GRADIENTS: [(u32, u32); 5] = [
    (0x4a2f26, 0x1f1b1a),
    (0x24402f, 0x161d1a),
    (0x223a52, 0x15191f),
    (0x43294a, 0x1d1820),
    (0x4a4024, 0x1e1c17),
];
/// How much darker a picture becomes at night, so that the messages stand out
const SHADE: f32 = 0.35;
/// The longest side of a stored picture
const SIDE: u32 = 2560;
const PREFIX: &str = "background-";

#[derive(Clone, Debug, PartialEq)]
pub enum Backdrop {
    Gradient(usize),
    /// The name of a file beside the other settings
    Picture(String),
}

impl Backdrop {
    pub fn parse(text: &str) -> Option<Self> {
        if let Ok(n) = text.parse::<usize>() {
            return (1..=GRADIENTS.len()).contains(&n).then(|| Self::Gradient(n - 1));
        }
        let safe = |ch: char| ch.is_ascii_alphanumeric() || "-.".contains(ch);
        (text.starts_with(PREFIX) && text.ends_with(".jpg") && text.chars().all(safe))
            .then(|| Self::Picture(text.into()))
    }

    pub fn text(&self) -> String {
        match self {
            Self::Gradient(n) => (n + 1).to_string(),
            Self::Picture(name) => name.clone(),
        }
    }
}

fn gradient(el: Div, n: usize, dark: bool) -> Div {
    let (from, to) = GRADIENTS[n.min(GRADIENTS.len() - 1)];
    let stop = |color: u32, at: f32| {
        let color = Hsla::from(rgb(color));
        let color = if dark { color } else { Hsla { l: 1. - color.l * 1.4, ..color } };
        linear_color_stop(color, at)
    };
    el.bg(linear_gradient(150., stop(from, 0.), stop(to, 1.)))
}

/// Fills what it is put into, under everything that comes after it.
pub fn layer(layout: &Layout) -> Option<Div> {
    let base = div().absolute().inset_0().overflow_hidden();
    Some(match layout.backdrop.as_ref()? {
        Backdrop::Gradient(n) => gradient(base, *n, layout.themes.dark),
        Backdrop::Picture(name) => base
            .child(img(layout.folder().join(name)).size_full().object_fit(ObjectFit::Cover))
            .when(layout.themes.dark, |el| {
                el.child(div().absolute().inset_0().bg(gpui::black().opacity(SHADE)))
            }),
    })
}

/// Stores a smaller copy of the picture and tells its name.
fn keep(picture: &Path, folder: &Path) -> Result<String> {
    let side = |w: u32, h: u32| (w.min(SIDE), h.min(SIDE));
    let flat = attach::upright(fs::read(picture)?, side)?;
    let made = attach::store(&flat, &attach::outgoing())?;
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis();
    let name = format!("{PREFIX}{time}.jpg");
    fs::create_dir_all(folder)?;
    fs::copy(&made, folder.join(&name))?;
    let _ = fs::remove_file(made);
    Ok(name)
}

impl Rustgram {
    fn set_backdrop(&mut self, new: Option<Backdrop>, cx: &mut Context<Self>) {
        let old = self.layout.backdrop.clone();
        if let Some(Backdrop::Picture(name)) = old.filter(|old| new.as_ref() != Some(old)) {
            let _ = fs::remove_file(self.layout.folder().join(name));
        }
        self.change_layout(|layout| layout.backdrop = new, cx);
    }

    fn pick_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Выбрать фото".into()),
        });
        let folder = self.layout.folder();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let kept = cx.background_executor().spawn(async move { keep(&path, &folder) }).await;
            let _ = this.update(cx, |this, cx| match kept {
                Ok(name) => this.set_backdrop(Some(Backdrop::Picture(name)), cx),
                Err(error) => {
                    eprintln!("background: {error:#}");
                    this.notify_user("Не удалось открыть это фото".into(), cx);
                }
            });
        })
        .detach();
    }

    /// The choice in the settings
    pub fn backdrop_row(&self, cx: &mut Context<Self>) -> Div {
        let now = self.layout.backdrop.as_ref();
        let tile = |id: usize, on: bool| -> Stateful<Div> {
            let ring = if on { c("windowActiveTextFg") } else { c("shadowFg") };
            div()
                .id(("backdrop", id))
                .relative()
                .flex_none()
                .size(px(42.))
                .rounded(px(8.))
                .overflow_hidden()
                .border_2()
                .border_color(ring)
                .cursor_pointer()
        };
        let plain = tile(0, now.is_none())
            .bg(c("chatBg"))
            .on_click(cx.listener(|this, _, _, cx| this.set_backdrop(None, cx)));
        let mut row = div().flex_none().px(px(22.)).py(px(8.)).flex().gap(px(7.)).child(plain);
        for n in 0..GRADIENTS.len() {
            let this_one = Backdrop::Gradient(n);
            let on = now == Some(&this_one);
            let fill = gradient(div().absolute().inset_0().rounded(px(6.)), n, self.layout.themes.dark);
            row = row.child(tile(n + 1, on).child(fill).on_click(cx.listener(
                move |this, _, _, cx| this.set_backdrop(Some(this_one.clone()), cx),
            )));
        }
        let own = match now {
            Some(Backdrop::Picture(name)) => Some(self.layout.folder().join(name)),
            _ => None,
        };
        let has = own.is_some();
        row.child(
            tile(GRADIENTS.len() + 1, has)
                .flex()
                .items_center()
                .justify_center()
                .bg(c("windowBgOver"))
                .text_size(px(20.))
                .children(own.map(|path: PathBuf| {
                    img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)
                }))
                .when(!has, |el| el.child("+"))
                .on_click(cx.listener(|this, _, window, cx| this.pick_backdrop(window, cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_files_are_accepted() {
        for text in ["1", "5", "background-17.jpg"] {
            assert_eq!(Backdrop::parse(text).unwrap().text(), text);
        }
        for text in ["", "0", "6", "photo.jpg", "background-../../a.jpg", "background-1.exe"] {
            assert_eq!(Backdrop::parse(text), None, "{text}");
        }
    }

    #[test]
    fn pictures_are_kept_as_copies() {
        let dir = std::env::temp_dir().join(format!("rustgram-back-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.png");
        image::RgbImage::from_pixel(5120, 100, image::Rgb([9, 9, 9])).save(&source).unwrap();
        let name = keep(&source, &dir.join("kept")).unwrap();
        assert!(Backdrop::parse(&name).is_some());
        assert_eq!(image::image_dimensions(dir.join("kept").join(name)).unwrap(), (2560, 50));
        assert!(source.exists());
        fs::write(dir.join("a.png"), b"text").unwrap();
        assert!(keep(&dir.join("a.png"), &dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
