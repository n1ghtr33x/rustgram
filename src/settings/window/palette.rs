//! The editor of the palette: every colour of the look that is on with its
//! name, a search among them and a box that makes another one. Together they
//! are a theme from a file of this time of day, which goes to others as one.
//! window/themes/window_theme_editor.cpp, window_theme_editor_block.cpp

use super::*;
use crate::{
    kit::{
        backdrop::{self, Paper, Picture},
        lang::{t, tf, tn},
        theme::{c, own},
    },
    media::save,
    search::words::{RUSSIAN, switched},
};
use gpui::{AnyElement, Div, Stateful, div, px, rgba};
use std::path::Path;

/// ponytail: more rows than this are left to the search. A list that draws
/// only what is seen would do for all of them.
const MOST: usize = 80;

/// Whether every word is somewhere in the name of a colour or in what it is
/// for. Both are English, so what was typed with Russian keys is read as with English ones.
fn found(query: &str, name: &str) -> bool {
    let (query, name) = (query.to_lowercase(), name.to_lowercase());
    query.split_whitespace().all(|word| name.contains(word) || name.contains(&switched(word, RUSSIAN)))
}

impl Rustgram {
    pub fn palette_row(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let words = t("lng_theme_editor_title");
        page_row("theme-editor", "menu_customize", words, String::new(), scale)
            .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Palette, window, cx)))
    }

    pub fn palette_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let query = self.narrowed(cx);
        let mut names = own::now();
        names.retain(|name, _| found(&query, &format!("{name} {}", own::about(name))));
        let more = names.len().saturating_sub(MOST);
        let mut body: Vec<AnyElement> = Vec::new();
        // There is a theme to save only after something was changed.
        if self.layout.themes.own() {
            let words = t("lng_theme_editor_menu_export");
            let save = page_row("palette-save", "menu_download", words, String::new(), scale);
            body.push(save.on_click(cx.listener(|this, _, _, cx| this.palette_save(cx))).into_any_element());
        }
        let words = if names.is_empty() { t("own_nothing_found") } else { t("own_palette_about") };
        body.push(note(words).into_any_element());
        body.extend(names.into_iter().take(MOST).map(|(name, color)| {
            let [r, g, b, a] = color;
            let clear = if a == 255 { String::new() } else { format!("{a:02x}") };
            let value = format!("#{r:02x}{g:02x}{b:02x}{clear}");
            let words = div()
                .min_w_0()
                .child(div().truncate().child(name.clone()))
                .child(div().text_color(c("windowSubTextFg")).child(value))
                .child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(own::about(&name)));
            // themeEditorSampleSize, smaller
            let sample = div()
                .flex_none()
                .w(px(60.))
                .h(px(34.))
                .rounded(px(4.))
                .border_1()
                .border_color(c("windowSubTextFg").opacity(0.4))
                .bg(rgba(u32::from_be_bytes(color)));
            plain_row(format!("palette-{name}"))
                .min_h(px(52.))
                .py(px(6.))
                .child(words)
                .child(sample)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let color = u32::from_be_bytes([0, r, g, b]);
                    this.accent_ask(color, (0, 255), Some((name.clone(), a)), window, cx)
                }))
                .into_any_element()
        }));
        if more > 0 {
            body.push(note(tn("own_palette_more", more as i64, &[])).into_any_element());
        }
        body
    }

    /// «Save» of the box with a colour: it is seen at once and is written down
    /// beside the settings, over the theme that was on.
    pub fn palette_change(&mut self, name: &str, color: u32, opacity: u8, cx: &mut Context<Self>) {
        // The colours of a theme that is only tried must not get in.
        if own::take_off(None).is_some() {
            crate::kit::theme::again(cx);
        }
        let night = self.layout.themes.dark;
        let mut colors = own::now();
        if !colors.contains_key(name) {
            return;
        }
        let [_, r, g, b] = color.to_be_bytes();
        own::change(&mut colors, name, [r, g, b, opacity]);
        let text = own::text(&colors);
        if let Err(error) = own::keep(&self.layout.folder(), night, &text) {
            return self.notify_user(tf("own_theme_not_kept", &[("error", &error.to_string())]), cx);
        }
        own::put(night, Some(text));
        self.change_layout(|layout| layout.themes.files[night as usize] = true, cx);
        cx.refresh_windows();
    }

    /// Editor::exportTheme: the colours go to a file together with the wallpaper.
    fn palette_save(&mut self, cx: &mut Context<Self>) {
        if self.client().is_none() {
            // Made-up chats ask for no place.
            return self.notify_user(t("own_palette_demo").into(), cx);
        }
        let (file, svg) = (own::file(&self.layout.folder(), self.layout.themes.dark), cx.svg_renderer());
        let paper = backdrop::common(&self.layout);
        let chats = u32::from(gpui::Rgba::from(c("chatBg"))) >> 8;
        let folder = save::downloads().unwrap_or_default();
        // The name that Telegram Desktop gives
        let answer = cx.prompt_for_new_path(&folder, Some("awesome.tdesktop-theme"));
        cx.spawn(async move |this, cx| {
            // Otherwise the user has changed their mind.
            let Ok(Ok(Some(to))) = answer.await else { return };
            let work = async move { write_theme(&file, paper, chats, svg, &to).await };
            let words = match cx.background_executor().spawn(work).await {
                Ok(()) => t("lng_theme_editor_done").into(),
                Err(error) => tf("own_theme_not_kept", &[("error", &format!("{error:#}"))]),
            };
            let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
        })
        .detach();
    }
}

/// The kept colours and the wallpaper in one file. A picture of the user goes
/// as it is, and anything else as a new one: CollectData.
async fn write_theme(colors: &Path, paper: Option<Paper>, chats: u32, svg: gpui::SvgRenderer, to: &Path) -> anyhow::Result<()> {
    let colors = std::fs::read_to_string(colors)?;
    let plain = paper.as_ref().filter(|paper| paper.pattern.is_none() && !paper.blurred && paper.dim == 0);
    let (own, tiled) = match plain {
        Some(Paper { picture: Some(Picture::File(path)), tile, .. }) => (own::taken(path), *tile),
        _ => (None, false),
    };
    let (picture, tiled) = match own {
        Some(own) => (own, tiled),
        None => {
            let mut made = Vec::new();
            let seen = backdrop::whole(paper, chats, svg).await?;
            seen.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut made, 87))?;
            (made, false)
        }
    };
    Ok(std::fs::write(to, own::pack(&colors, (&picture, tiled)))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_found_by_parts_of_the_name() {
        assert!(found("", "windowBg"));
        assert!(found("bg window", "windowBgOver"));
        assert!(!found("bg menu", "windowBgOver"));
        assert!(found("цштвщц", "windowBg"));
    }

    #[test]
    fn a_theme_goes_to_a_file_with_its_wallpaper() {
        let folder = std::env::temp_dir().join(format!("rustgram-palette-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (colors, to) = (folder.join("colors"), folder.join("awesome.tdesktop-theme"));
        std::fs::write(&colors, "windowBg: #102030;\n").unwrap();
        let written = |paper: Option<Paper>| {
            let svg = gpui::SvgRenderer::new(std::sync::Arc::new(()));
            futures::executor::block_on(write_theme(&colors, paper, 0x0a141e, svg, &to)).unwrap();
            let (picture, tiled) = own::open(&to).unwrap().picture.unwrap();
            assert!(!tiled);
            image::load_from_memory(&picture).unwrap().to_rgb8()
        };
        let near = |was: image::Rgb<u8>, is: [u8; 3]| was.0.iter().zip(is).all(|(was, is)| was.abs_diff(is) < 4);
        // No wallpaper: the colour of the chats, as large as the reference has it
        let plain = written(None);
        assert!(plain.dimensions() == (512, 512) && near(*plain.get_pixel(9, 9), [0x0a, 0x14, 0x1e]));
        // The first colour of two is at the top, and red is red.
        let two = written(Some(Paper { colors: vec![0xff0000, 0x0000ff], ..Paper::default() }));
        let (top, bottom) = (*two.get_pixel(two.width() / 2, 4), *two.get_pixel(two.width() / 2, two.height() - 5));
        assert!(top[0] > 200 && top[2] < 60 && bottom[2] > 200 && bottom[0] < 60, "{top:?} {bottom:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
