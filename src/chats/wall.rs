//! Themes and wallpapers of single chats. Unlike the common background in the
//! settings, Telegram knows about these.

use crate::{
    media::attach,
    kit::boxes::Dialog,
    kit::emoji,
    app::layout::Layout,
    kit::theme::c,
    ui::{Files, Rustgram},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, ObjectFit, PathPromptOptions, SharedString, Window,
    div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb,
};
use std::{fs, path::PathBuf};
use tdlib_rs::{
    enums::{BackgroundFill, BackgroundType, ChatTheme, InputBackground, InputChatTheme, InputFile},
    functions, types,
};

/// The longest side of a picture that is sent
const SIDE: u32 = 2560;
/// Patterns are light lines on black in dark themes. Without the lines the
/// colours have to be about as dark as the whole looks.
const UNDER_PATTERN: f32 = 0.3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wall {
    colors: Vec<Hsla>,
    angle: f32,
    /// A picture instead of the colours, or zero
    file: i32,
    /// Percent
    dim: i32,
}

/// One of the themes that Telegram offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    name: String,
    wall: Wall,
    /// Colour of one's own messages
    bubble: Option<Hsla>,
}

fn color(value: i32) -> Hsla {
    rgb(value as u32 & 0xff_ffff).into()
}

fn fill(fill: &BackgroundFill) -> (Vec<Hsla>, f32) {
    match fill {
        BackgroundFill::Solid(solid) => (vec![color(solid.color)], 0.),
        BackgroundFill::Gradient(g) => {
            (vec![color(g.top_color), color(g.bottom_color)], 180. + g.rotation_angle as f32)
        }
        // Three or four colours in the corners; two of them say enough.
        BackgroundFill::FreeformGradient(g) => {
            let ends = [g.colors.first(), g.colors.last()];
            (ends.into_iter().flatten().map(|value| color(*value)).collect(), 150.)
        }
    }
}

fn darker(color: Hsla, share: f32) -> Hsla {
    Hsla { l: color.l * share, ..color }
}

/// White words have to stay readable on it.
fn bubble(fill_of: &BackgroundFill) -> Option<Hsla> {
    let first = *fill(fill_of).0.first()?;
    Some(Hsla { l: first.l.min(0.36), s: first.s.min(0.6), ..first })
}

impl Wall {
    pub fn read(background: &types::Background, dim: i32) -> Self {
        let filled = |of: &BackgroundFill, share: f32| {
            let (colors, angle) = fill(of);
            let colors = colors.into_iter().map(|color| darker(color, share)).collect();
            Self { colors, angle, file: 0, dim }
        };
        match &background.r#type {
            BackgroundType::Fill(plain) => filled(&plain.fill, 1.),
            BackgroundType::Pattern(p) => {
                filled(&p.fill, if p.is_inverted { UNDER_PATTERN } else { 0.6 })
            }
            BackgroundType::Wallpaper(_) => {
                let file = background.document.as_ref().map_or(0, |document| document.document.id);
                Self { file, dim, ..Self::default() }
            }
            BackgroundType::ChatTheme(_) => Self::default(),
        }
    }

    fn paint(&self, el: Div) -> Div {
        match self.colors[..] {
            [] => el.bg(c("chatBg")),
            [one] => el.bg(one),
            [from, to, ..] => el.bg(linear_gradient(
                self.angle,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            )),
        }
    }

    fn layer(&self, files: &Files) -> Option<Div> {
        let base = div().absolute().inset_0().overflow_hidden();
        let shown = if self.file != 0 {
            let path = files.get(&self.file)?;
            base.child(img(path.clone()).size_full().object_fit(ObjectFit::Cover))
        } else if self.colors.is_empty() {
            return None;
        } else {
            self.paint(base)
        };
        let dim = self.dim.clamp(0, 100) as f32 / 100.;
        // Pictures are as bright as they are; messages have to stand out.
        let dim = if self.file != 0 { dim.max(0.25) } else { dim };
        Some(shown.child(div().absolute().inset_0().bg(gpui::black().opacity(dim))))
    }
}

fn demo_looks() -> Vec<Look> {
    [("🐥", 0x6b5a1e, 0x2b2410, 0x7a6420), ("❄", 0x1e4a6b, 0x101c2b, 0x2a628c), ("💜", 0x4a2a6b, 0x1c102b, 0x63388f)]
        .map(|(name, from, to, own)| Look {
            name: name.into(),
            wall: Wall { colors: vec![color(from), color(to)], angle: 150., file: 0, dim: 0 },
            bubble: Some(color(own)),
        })
        .to_vec()
}

impl Rustgram {
    pub fn on_looks(&mut self, themes: Vec<types::EmojiChatTheme>) {
        self.looks = themes
            .into_iter()
            .map(|theme| {
                let dark = theme.dark_settings;
                let wall = dark.background.as_ref().map(|found| Wall::read(found, 0));
                Look {
                    name: theme.name,
                    wall: wall.unwrap_or_default(),
                    bubble: dark.outgoing_message_fill.as_ref().and_then(bubble),
                }
            })
            .collect();
    }

    pub fn on_chat_look(&mut self, chat: i64, theme: Option<&ChatTheme>) {
        let name = match theme {
            Some(ChatTheme::Emoji(theme)) => theme.name.clone(),
            // Those made of gifts look like nothing special here.
            Some(ChatTheme::Gift(_)) | None => String::new(),
        };
        if let Some(chat) = self.chat_mut(chat) {
            chat.look = name;
        }
    }

    pub fn on_wall(
        &mut self,
        id: i64,
        background: Option<&types::ChatBackground>,
        cx: &mut Context<Self>,
    ) {
        let wall = background.map(|found| Wall::read(&found.background, found.dark_theme_dimming));
        // The picture is loaded when somebody looks at the chat.
        if self.selected == Some(id)
            && let Some(wall) = &wall
        {
            self.want_files(&[wall.file], cx);
        }
        if let Some(chat) = self.chat_mut(id) {
            chat.wall = wall;
        }
    }

    pub fn want_wall(&mut self, id: i64, cx: &mut Context<Self>) {
        let wall = self.chat(id).and_then(|chat| chat.wall.as_ref());
        if let Some(file) = wall.map(|wall| wall.file) {
            self.want_files(&[file], cx);
        }
    }

    fn look_of(&self, chat: i64) -> Option<&Look> {
        let name = &self.chat(chat)?.look;
        self.looks.iter().find(|look| !name.is_empty() && look.name == *name)
    }

    /// What is behind the messages of a chat.
    pub fn wall_layer(&self, chat: i64, common: &Layout) -> Option<Div> {
        let own = self.chat(chat).and_then(|chat| chat.wall.as_ref()?.layer(&self.files));
        own.or_else(|| self.look_of(chat)?.wall.layer(&self.files))
            .or_else(|| crate::kit::backdrop::layer(common))
    }

    pub fn own_bubble(&self, chat: i64) -> Option<Hsla> {
        let bubble = self.look_of(chat)?.bubble?;
        // By day the words are dark, so the colour is as light as it was dark.
        Some(if self.layout.themes.dark { bubble } else { Hsla { l: 1. - bubble.l / 2., ..bubble } })
    }

    pub fn may_look(&self, id: i64) -> bool {
        let Some(chat) = self.chat(id) else { return false };
        let person = self.people.get(&chat.peer);
        chat.kind == crate::telegram::model::ChatKind::Private
            && chat.secret.is_none()
            && chat.peer != self.me
            && person.is_some_and(|person| !person.bot)
    }

    pub fn ask_look(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        if self.td.is_none() && self.looks.is_empty() {
            self.looks = demo_looks();
        }
        self.ask(Dialog::Look { chat }, window, cx);
    }

    fn set_look(&mut self, chat: i64, name: String, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let theme = (!name.is_empty())
                .then_some(InputChatTheme::Emoji(types::InputChatThemeEmoji { name }));
            let request = functions::set_chat_theme(chat, theme, client);
            self.attempt("Не удалось изменить тему", cx, request);
        } else if let Some(chat) = self.chat_mut(chat) {
            chat.look = name;
        }
        cx.notify();
    }

    fn drop_wall(&mut self, chat: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let request = functions::delete_chat_background(chat, false, client);
            self.attempt("Не удалось убрать обои", cx, request);
        } else if let Some(chat) = self.chat_mut(chat) {
            chat.wall = None;
        }
        cx.notify();
    }

    fn pick_wall(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(chat) = self.chat_mut(chat) {
                chat.wall = Some(Wall { file: 1, ..Wall::default() });
            }
            return cx.notify();
        };
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Выбрать фото".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let made = cx.background_executor().spawn(async move {
                let side = |w: u32, h: u32| (w.min(SIDE), h.min(SIDE));
                attach::store(&attach::upright(fs::read(path)?, side)?, &attach::outgoing())
            });
            let path: anyhow::Result<PathBuf> = made.await;
            let _ = this.update(cx, |this, cx| {
                let Ok(path) = path else {
                    return this.notify_user("Не удалось открыть это фото".into(), cx);
                };
                let path = path.to_string_lossy().into_owned();
                let background = InputBackground::Local(types::InputBackgroundLocal {
                    background: InputFile::Local(types::InputFileLocal { path }),
                });
                let kind = BackgroundType::Wallpaper(types::BackgroundTypeWallpaper {
                    is_blurred: false,
                    is_moving: false,
                });
                let request = async move {
                    let (what, kind) = (Some(background), Some(kind));
                    functions::set_chat_background(chat, what, kind, 25, true, client).await
                };
                this.attempt("Не удалось поставить обои", cx, request);
            });
        })
        .detach();
    }

    pub fn look_box(&self, id: i64, cx: &mut Context<Self>) -> Div {
        let chat = self.chat(id);
        let now = chat.map_or("", |chat| &chat.look);
        let has_wall = chat.is_some_and(|chat| chat.wall.is_some());
        let tile = |key: SharedString, on: bool, back: Div, own: Hsla, face: AnyElement| {
            let ring = if on { c("windowActiveTextFg") } else { c("shadowFg") };
            div()
                .id(key)
                .relative()
                .w(px(72.))
                .h(px(96.))
                .rounded(px(10.))
                .overflow_hidden()
                .border_2()
                .border_color(ring)
                .cursor_pointer()
                .child(back.absolute().inset_0().rounded(px(8.)))
                .child(div().absolute().left(px(7.)).top(px(26.)).w(px(34.)).h(px(12.)).rounded(px(6.)).bg(c("msgInBg")))
                .child(div().absolute().right(px(7.)).top(px(10.)).w(px(34.)).h(px(12.)).rounded(px(6.)).bg(own))
                .child(div().absolute().bottom(px(8.)).w_full().flex().justify_center().child(face))
        };
        let plain = tile(
            "look-none".into(),
            now.is_empty(),
            div().bg(c("chatBg")),
            c("msgOutBg"),
            div().text_size(px(12.)).child("Обычная").into_any_element(),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.set_look(id, String::new(), cx)));
        let mut tiles = div()
            .id("looks")
            .mt(px(6.))
            .max_h(px(330.))
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(plain);
        for look in &self.looks {
            let name = look.name.clone();
            let face = div().text_size(px(20.)).child(emoji::text(&name)).into_any_element();
            let own = look.bubble.unwrap_or(c("msgOutBg"));
            let key = SharedString::from(format!("look-{name}"));
            let back = look.wall.paint(div());
            tiles = tiles.child(
                tile(key, now == name, back, own, face)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_look(id, name.clone(), cx))),
            );
        }
        let link = |key: &'static str, label: &'static str| {
            div()
                .id(key)
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg"))
                .child(label)
        };
        div()
            .child(tiles)
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(20.))
                    .child(link("wall-pick", "Выбрать обои").on_click(
                        cx.listener(move |this, _, window, cx| this.pick_wall(id, window, cx)),
                    ))
                    .when(has_wall, |el| {
                        el.child(link("wall-drop", "Убрать обои").on_click(
                            cx.listener(move |this, _, _, cx| this.drop_wall(id, cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .mt(px(10.))
                    .text_color(c("windowSubTextFg"))
                    .child("Тему увидит и собеседник, а обои – только вы."),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_messages_stay_readable() {
        let bright = BackgroundFill::Solid(types::BackgroundFillSolid { color: 0xffffff });
        assert!(bubble(&bright).unwrap().l <= 0.36);
        let none = BackgroundFill::FreeformGradient(types::BackgroundFillFreeformGradient { colors: vec![] });
        assert_eq!(bubble(&none), None);
    }

    #[test]
    fn patterns_are_darker_than_plain_colours() {
        let solid = BackgroundFill::Solid(types::BackgroundFillSolid { color: 0x808080 });
        let of = |kind| types::Background {
            id: 1,
            is_default: false,
            is_dark: true,
            name: String::new(),
            document: None,
            r#type: kind,
        };
        let plain = Wall::read(&of(BackgroundType::Fill(types::BackgroundTypeFill { fill: solid.clone() })), 0);
        let lines = Wall::read(
            &of(BackgroundType::Pattern(types::BackgroundTypePattern {
                fill: solid,
                intensity: 50,
                is_inverted: true,
                is_moving: false,
            })),
            0,
        );
        assert!(lines.colors[0].l < plain.colors[0].l);
    }
}
