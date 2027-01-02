//! Themes and wallpapers of single chats, and how Telegram describes any
//! wallpaper. Unlike the wallpaper of all chats, Telegram knows about these.

use crate::{
    app::layout::Layout,
    kit::backdrop::{self, Lines, Paper, Picture},
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::t,
    kit::theme::c,
    ui::{Files, Rustgram},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, SharedString, Window, div, prelude::*, px, rgb,
};
use std::{cell::RefCell, collections::HashMap, path::PathBuf};
use tdlib_rs::{
    enums::{BackgroundFill, BackgroundType, ChatTheme, GiftChatThemes, InputChatTheme},
    functions, types,
};

/// Themes of gifts are kept beside those of emoji, under names that no emoji has.
const GIFT: &str = "gift:";

/// A wallpaper of Telegram and the files it needs
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wall {
    /// Without its picture, which has to be downloaded first
    pub paper: Paper,
    /// The picture or the pattern, and a small one of it; zero for none
    pub file: i32,
    pub thumb: i32,
    /// Where these two are, if Telegram had them when it told about them
    ready: [Option<PathBuf>; 2],
    /// Percent of black over a picture at night
    pub dim: i32,
    /// The wallpaper of this theme is meant
    theme: String,
    /// What a link to it calls it, if there can be one
    pub name: String,
    /// It is made for the night, and it is one of those that everybody has
    pub night: bool,
    pub offered: bool,
}

/// One of the themes that Telegram offers
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    name: String,
    /// The wallpaper and the colour of one's own messages, by day and by night
    sides: [(Option<Wall>, Option<Hsla>); 2],
    /// The gift of the user that it is made of
    gift: Option<Box<types::UpgradedGift>>,
}

fn fill(fill: &BackgroundFill) -> (Vec<u32>, i32) {
    let color = |value: i32| value as u32 & 0xff_ffff;
    match fill {
        BackgroundFill::Solid(solid) => (vec![color(solid.color)], 0),
        BackgroundFill::Gradient(g) => {
            (vec![color(g.top_color), color(g.bottom_color)], g.rotation_angle)
        }
        BackgroundFill::FreeformGradient(g) => {
            (g.colors.iter().take(4).map(|value| color(*value)).collect(), 0)
        }
    }
}

/// How Telegram is told about colours
pub fn filled(paper: &Paper) -> BackgroundFill {
    let colors: Vec<i32> = paper.colors.iter().map(|color| *color as i32).collect();
    match colors[..] {
        [] => BackgroundFill::Solid(types::BackgroundFillSolid { color: 0 }),
        [color] => BackgroundFill::Solid(types::BackgroundFillSolid { color }),
        [top_color, bottom_color] => BackgroundFill::Gradient(types::BackgroundFillGradient {
            top_color,
            bottom_color,
            rotation_angle: paper.angle,
        }),
        _ => BackgroundFill::FreeformGradient(types::BackgroundFillFreeformGradient { colors }),
    }
}

/// What kind of wallpaper Telegram is asked to set
pub fn kind(paper: &Paper) -> BackgroundType {
    match (paper.pattern, &paper.picture) {
        (Some(intensity), _) => BackgroundType::Pattern(types::BackgroundTypePattern {
            fill: filled(paper),
            intensity: intensity.abs(),
            is_inverted: intensity < 0,
            is_moving: false,
        }),
        (None, Some(_)) => BackgroundType::Wallpaper(types::BackgroundTypeWallpaper {
            is_blurred: paper.blurred,
            is_moving: false,
        }),
        (None, None) => BackgroundType::Fill(types::BackgroundTypeFill { fill: filled(paper) }),
    }
}

/// The colour of one's own messages. By day it is as Telegram says; at night
/// white words have to stay readable on it.
fn bubble(fill_of: &BackgroundFill, dark: bool) -> Option<Hsla> {
    let first: Hsla = rgb(*fill(fill_of).0.first()?).into();
    Some(if dark { Hsla { l: first.l.min(0.36), s: first.s.min(0.6), ..first } } else { first })
}

impl Wall {
    pub fn read(background: &types::Background, dim: i32) -> Self {
        let document = background.document.as_ref();
        let thumb = document.and_then(|document| document.thumbnail.as_ref());
        let here = |file: &types::File| {
            file.local.is_downloading_completed.then(|| PathBuf::from(&file.local.path))
        };
        let mut paper = Paper { id: background.id, ..Paper::default() };
        let mut theme = String::new();
        match &background.r#type {
            BackgroundType::Fill(plain) => (paper.colors, paper.angle) = fill(&plain.fill),
            BackgroundType::Pattern(p) => {
                (paper.colors, paper.angle) = fill(&p.fill);
                paper.pattern = Some(if p.is_inverted { -p.intensity } else { p.intensity });
            }
            BackgroundType::Wallpaper(picture) => paper.blurred = picture.is_blurred,
            BackgroundType::ChatTheme(of) => theme = of.theme_name.clone(),
        }
        Self {
            paper,
            file: document.map_or(0, |document| document.document.id),
            thumb: thumb.map_or(0, |thumb| thumb.file.id),
            ready: [document.and_then(|document| here(&document.document)), thumb.and_then(|thumb| here(&thumb.file))],
            dim,
            theme,
            // WallPaper::hasShareUrl: colours alone have no link.
            name: document.map_or_else(String::new, |_| background.name.clone()),
            night: background.is_dark,
            offered: background.is_default,
        }
    }

    /// A wallpaper that Telegram has not told about, with a file that is known here
    pub fn made_up(paper: Paper, file: i32) -> Self {
        Self { paper, file, ..Self::default() }
    }

    /// Where the picture is, or the small one of it, once it is downloaded
    pub fn path(&self, files: &Files, small: bool) -> Option<PathBuf> {
        let at = (small && self.thumb != 0) as usize;
        let file = [self.file, self.thumb][at];
        self.ready[at].clone().or_else(|| files.get(&file).cloned())
    }

    /// What to draw. A pattern that is not downloaded yet leaves its colours,
    /// or black if only its lines have them; a picture leaves nothing.
    pub fn paper(&self, files: &Files, dark: bool, small: bool) -> Option<Paper> {
        let mut paper = self.paper.clone();
        if paper.id == backdrop::USUAL && paper.pattern.is_some() {
            paper.picture = Some(Picture::Usual);
        } else if self.file != 0 {
            paper.picture = self.path(files, small).map(Picture::File);
        }
        if paper.picture.is_none() && paper.pattern.is_some_and(|strong| strong >= 0) {
            paper.pattern = None;
        }
        paper.dim = if dark && paper.pattern.is_none() { self.dim } else { 0 };
        (paper.picture.is_some() || !paper.colors.is_empty()).then_some(paper)
    }
}

impl Look {
    fn read(name: String, light: &types::ThemeSettings, dark: &types::ThemeSettings) -> Self {
        let side = |settings: &types::ThemeSettings, dark: bool| {
            let wall = settings.background.as_ref().map(|found| Wall::read(found, 0));
            let own = settings.outgoing_message_fill.as_ref();
            (wall, own.and_then(|fill| bubble(fill, dark)))
        };
        Self { name, sides: [side(light, false), side(dark, true)], gift: None }
    }

    /// GiftChatTheme: only those of the own gifts can be chosen from the list.
    fn of_gift(&self) -> bool {
        self.name.starts_with(GIFT)
    }
}

/// A made-up theme with the colours of a gift
fn gift_look(gift: &types::UpgradedGift) -> Look {
    let colors = &gift.backdrop.colors;
    let side = |colors: [i32; 4], intensity, own| {
        let colors = colors.map(|color| color as u32).into();
        let paper = Paper { id: 0, colors, pattern: Some(intensity), ..Paper::usual() };
        (Some(Wall::made_up(paper, 0)), Some(Hsla::from(rgb(own as u32))))
    };
    let (center, edge, dark) = (colors.center_color, colors.edge_color, colors.symbol_color);
    Look {
        name: format!("{GIFT}{}", gift.id),
        sides: [
            side([colors.text_color, center, colors.text_color, center], 40, colors.text_color),
            side([center, edge, dark, edge], -45, edge),
        ],
        gift: Some(Box::new(gift.clone())),
    }
}

fn demo_looks() -> Vec<Look> {
    let pattern = |colors: [u32; 4], intensity| {
        let paper = Paper { colors: colors.into(), pattern: Some(intensity), ..Paper::usual() };
        Some(Wall::made_up(Paper { id: 0, ..paper }, 0))
    };
    let color = |value: u32| Some(Hsla::from(rgb(value)));
    [
        ("🐥", [0xdbddbb, 0x6ba587, 0xd5d88d, 0x88b884], 0xe1ffc7, [0xfbe37d, 0x336f55, 0xfff5c5, 0x7fa381], 0x4d6c47),
        ("❄", [0x97beeb, 0xb1e9ea, 0xc6b1ef, 0xefb7dc], 0xd0e9ff, [0x4f5bd5, 0x962fbf, 0xdd6cb9, 0xfec496], 0x3d5a9a),
        ("💜", [0xe4b2ea, 0x8376c2, 0xeab9d9, 0xb493e6], 0xf0e1ff, [0x8adbf2, 0x888dec, 0xe39fea, 0x679ced], 0x63388f),
    ]
    .map(|(name, day, own_day, night, own_night)| Look {
        name: name.into(),
        sides: [(pattern(day, 50), color(own_day)), (pattern(night, -45), color(own_night))],
        gift: None,
    })
    .to_vec()
}

/// The newest message of a chat and how many of its messages are the user's
type Sent = HashMap<i64, (i64, usize)>;

thread_local! {
    /// How often the wallpaper has turned, and what was seen of every chat:
    /// two windows may draw different ones by turns
    static SENT: RefCell<(u32, Sent)> = RefCell::default();
}

/// How often the wallpaper has turned, given what was seen of the chat
/// before: once more for a new message of the user at its end. A message that
/// has arrived at Telegram only changes its number, and older ones that are
/// loaded leave the newest as it is. Another chat goes on where this one was,
/// as the one ChatTheme of Telegram Desktop does.
fn turned((chat, last, count, turn): (i64, i64, usize, u32), id: i64, newest: i64, sent: bool, own: usize) -> u32 {
    turn + (chat == id && sent && newest != last && own > count) as u32
}

impl Rustgram {
    pub fn on_looks(&mut self, themes: Vec<types::EmojiChatTheme>, cx: &mut Context<Self>) {
        self.looks.retain(Look::of_gift);
        let read = |theme: types::EmojiChatTheme| {
            Look::read(theme.name, &theme.light_settings, &theme.dark_settings)
        };
        self.looks.extend(themes.into_iter().map(read));
        // A chat that was opened before Telegram told the themes has asked for no pattern yet.
        if let Some(chat) = self.selected {
            self.want_wall(chat, cx);
        }
    }

    pub fn on_chat_look(&mut self, chat: i64, theme: Option<&ChatTheme>, cx: &mut Context<Self>) {
        let name = match theme {
            Some(ChatTheme::Emoji(theme)) => theme.name.clone(),
            Some(ChatTheme::Gift(theme)) => {
                let name = format!("{GIFT}{}", theme.gift_theme.gift.id);
                let mut look = Look::read(name.clone(), &theme.gift_theme.light_settings, &theme.gift_theme.dark_settings);
                // One of the own gifts stays in the list.
                look.gift = self.looks.iter().find(|look| look.name == name).and_then(|look| look.gift.clone());
                self.looks.retain(|look| look.name != name);
                self.looks.push(look);
                name
            }
            None => String::new(),
        };
        if let Some(chat) = self.chat_mut(chat) {
            chat.look = name;
        }
        // The pattern of a theme that an open chat has got just now
        if self.selected == Some(chat) {
            self.want_wall(chat, cx);
        }
    }

    pub fn on_wall(
        &mut self,
        id: i64,
        background: Option<&types::ChatBackground>,
        cx: &mut Context<Self>,
    ) {
        let wall = background.map(|found| Wall::read(&found.background, found.dark_theme_dimming));
        if let Some(chat) = self.chat_mut(id) {
            chat.wall = wall;
        }
        // The picture is loaded when somebody looks at the chat.
        if self.selected == Some(id) {
            self.want_wall(id, cx);
        }
    }

    /// Downloads what the wallpaper of a chat is drawn with, and the patterns
    /// of all themes: they are few and small, and when the other side chooses
    /// one for an open chat, nothing here is told to download it.
    pub fn want_wall(&mut self, id: i64, cx: &mut Context<Self>) {
        let own = self.chat(id).and_then(|chat| chat.wall.as_ref()).map(|wall| wall.file);
        let themed = self.looks.iter().flat_map(|look| &look.sides).filter_map(|(wall, _)| Some(wall.as_ref()?.file));
        let files: Vec<i32> = own.into_iter().chain(themed).collect();
        self.want_files(&files, cx);
    }

    fn look_of(&self, chat: i64) -> Option<&Look> {
        let chat = self.chat(chat)?;
        // A wallpaper can be that of a theme: backgroundTypeChatTheme.
        let named = chat.wall.as_ref().map(|wall| &wall.theme).filter(|name| !name.is_empty());
        let name = named.unwrap_or(&chat.look);
        self.looks.iter().find(|look| !name.is_empty() && look.name == *name)
    }

    /// A new message of the user turns a free gradient a step further.
    fn wall_turn(&self, id: i64) -> u32 {
        let messages = self.chat(id).map_or(&[][..], |chat| &chat.messages);
        let (newest, sent) = messages.last().map_or((0, false), |message| (message.id, message.out));
        let own = messages.iter().filter(|message| message.out).count();
        let sent = sent && !crate::media::power::saves(crate::media::power::CHAT_BACKGROUND);
        SENT.with_borrow_mut(|(turn, chats)| {
            let (last, count) = chats.insert(id, (newest, own)).unwrap_or((newest, own));
            *turn = turned((id, last, count, *turn), id, newest, sent, own);
            *turn
        })
    }

    /// What is behind the messages of a chat: its own wallpaper, that of its
    /// theme by day or by night, or the one of all chats.
    pub fn wall_layer(&self, chat: i64, common: &Layout) -> Option<Div> {
        let dark = common.themes.dark;
        let paper = |wall: &Wall| wall.paper(&self.files, dark, false);
        let own = self.chat(chat).and_then(|chat| chat.wall.as_ref()).and_then(paper);
        let themed = || self.look_of(chat).and_then(|look| look.sides[dark as usize].0.as_ref()).and_then(paper);
        let special = own.or_else(themed);
        // adjustPaletteRequired: service messages keep the colours of the
        // theme only over the wallpaper that the theme itself has.
        let tint = special.is_some() || common.has_backdrop();
        let paper = special.or_else(|| backdrop::common(common));
        Some(backdrop::layer(self.room_wall(), chat, paper.as_ref(), self.wall_turn(chat), tint, Lines::High))
    }

    pub fn own_bubble(&self, chat: i64) -> Option<Hsla> {
        self.look_of(chat)?.sides[self.layout.themes.dark as usize].1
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
            self.looks.push(gift_look(&crate::gifts::demo_unique(1207)));
        }
        self.ask(Dialog::Look { chat }, window, cx);
        self.want_look_files(cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_gift_chat_themes(String::new(), 100, client).await;
            let _ = this.update(cx, |this, cx| {
                // Without them the usual themes are there all the same.
                let Ok(GiftChatThemes::GiftChatThemes(found)) = found else { return };
                this.looks.retain(|look| look.gift.is_none());
                for theme in found.themes {
                    let name = format!("{GIFT}{}", theme.gift.id);
                    this.looks.retain(|look| look.name != name);
                    let look = Look::read(name, &theme.light_settings, &theme.dark_settings);
                    this.gift_fetch(&theme.gift.model.sticker, cx);
                    this.looks.push(Look { gift: Some(Box::new(theme.gift)), ..look });
                }
                this.want_look_files(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The theme that a made-up gift would be
    pub fn demo_gift_look(&mut self, chat: i64, gift: &types::UpgradedGift) {
        let look = gift_look(gift);
        let name = look.name.clone();
        self.looks.retain(|look| look.name != name);
        self.looks.push(look);
        if let Some(chat) = self.chat_mut(chat) {
            chat.look = name;
        }
    }

    /// The tiles show the patterns, small.
    fn want_look_files(&mut self, cx: &mut Context<Self>) {
        let dark = self.layout.themes.dark as usize;
        let small = |look: &Look| look.sides[dark].0.as_ref().map(|wall| if wall.thumb != 0 { wall.thumb } else { wall.file });
        let files: Vec<i32> = self.looks.iter().filter_map(small).collect();
        self.want_files(&files, cx);
    }

    pub fn set_look(&mut self, chat: i64, name: String, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let theme = (!name.is_empty())
                .then_some(InputChatTheme::Emoji(types::InputChatThemeEmoji { name }));
            let request = functions::set_chat_theme(chat, theme, client);
            self.attempt(t("own_chat_theme_failed"), cx, request);
        } else if let Some(chat) = self.chat_mut(chat) {
            chat.look = name;
        }
        cx.notify();
    }

    fn drop_wall(&mut self, chat: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let request = functions::delete_chat_background(chat, false, client);
            self.attempt(t("own_chat_wallpaper_stays"), cx, request);
        } else if let Some(chat) = self.chat_mut(chat) {
            chat.wall = None;
        }
        cx.notify();
    }

    pub fn look_box(&self, id: i64, cx: &mut Context<Self>) -> Div {
        let chat = self.chat(id);
        let now = chat.map_or("", |chat| &chat.look);
        let has_wall = chat.is_some_and(|chat| chat.wall.is_some());
        let dark = self.layout.themes.dark;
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
                .child(back)
                .child(div().absolute().left(px(7.)).top(px(26.)).w(px(34.)).h(px(12.)).rounded(px(6.)).bg(c("msgInBg")))
                .child(div().absolute().right(px(7.)).top(px(10.)).w(px(34.)).h(px(12.)).rounded(px(6.)).bg(own))
                .child(div().absolute().bottom(px(8.)).w_full().flex().justify_center().child(face))
        };
        let usual = backdrop::common(&self.layout);
        let plain = tile(
            "look-none".into(),
            now.is_empty(),
            backdrop::layer("look-none", 0, usual.as_ref(), 0, false, Lines::Tall(480)),
            c("msgOutBg"),
            div().text_size(px(12.)).line_height(px(14.)).text_center().child(t("lng_chat_theme_none")).into_any_element(),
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
        for look in self.looks.iter().filter(|look| !look.of_gift() || look.gift.is_some()) {
            let (name, gift) = (look.name.clone(), look.gift.clone());
            let face = match &gift {
                Some(gift) => self.gift_picture(&gift.model.sticker, 28.).into_any_element(),
                None => div().text_size(px(20.)).child(emoji::text(&name)).into_any_element(),
            };
            let (wall, own) = &look.sides[dark as usize];
            let key = SharedString::from(format!("look-{name}"));
            let paper = wall.as_ref().and_then(|wall| wall.paper(&self.files, dark, true));
            // The pattern is as large as in the settings: BackgroundRow.
            let back = backdrop::layer(key.clone(), 0, paper.as_ref(), 0, false, Lines::Tall(480));
            tiles = tiles.child(
                tile(key, now == name, back, own.unwrap_or(c("msgOutBg")), face)
                    .on_click(cx.listener(move |this, _, window, cx| match &gift {
                        Some(gift) => this.gift_theme_to(0, (**gift).clone(), id, window, cx),
                        None => this.set_look(id, name.clone(), cx),
                    })),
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
            .child(crate::kit::scroll::scrolled("looks-scroll", tiles, |bar| bar.solid().edges().outside(24.)))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(20.))
                    .child(link("wall-pick", if has_wall { t("lng_chat_theme_change_wallpaper") } else { t("lng_chat_theme_wallpaper") }).on_click(
                        cx.listener(move |this, _, window, cx| this.wallpapers_ask(Some(id), window, cx)),
                    ))
                    .when(has_wall, |el| {
                        el.child(link("wall-drop", t("lng_settings_bg_remove")).on_click(
                            cx.listener(move |this, _, _, cx| this.drop_wall(id, cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .mt(px(10.))
                    .text_color(c("windowSubTextFg"))
                    .child(t("own_chat_theme_about")),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn background(kind: BackgroundType) -> types::Background {
        types::Background { id: 1, is_default: false, is_dark: true, name: String::new(), document: None, r#type: kind }
    }

    #[test]
    fn own_messages_stay_readable() {
        let bright = BackgroundFill::Solid(types::BackgroundFillSolid { color: 0xffffff });
        assert!(bubble(&bright, true).unwrap().l <= 0.36);
        // By day the words are dark, and the colour stays what Telegram says.
        assert_eq!(bubble(&bright, false).unwrap().l, 1.);
        let none = BackgroundFill::FreeformGradient(types::BackgroundFillFreeformGradient { colors: vec![] });
        assert_eq!(bubble(&none, true), None);
    }

    #[test]
    fn telegram_describes_a_wallpaper() {
        let colors = vec![0xdbddbb, 0x6ba587, 0xd5d88d, 0x88b884];
        let free = BackgroundFill::FreeformGradient(types::BackgroundFillFreeformGradient { colors: colors.clone() });
        let pattern = BackgroundType::Pattern(types::BackgroundTypePattern {
            fill: free,
            intensity: 40,
            is_inverted: true,
            is_moving: false,
        });
        let wall = Wall::read(&background(pattern.clone()), 0);
        assert_eq!((wall.paper.pattern, wall.paper.colors.len(), wall.file), (Some(-40), 4, 0));
        // And is told the same again
        let whole = Paper { picture: Some(Picture::Usual), ..wall.paper.clone() };
        assert_eq!(kind(&whole), pattern);
        let files = Files::default();
        // Without its file black waits for the lines that have the colours,
        // and a pattern that lies on the colours leaves them alone.
        let waiting = Wall { file: 5, ..wall.clone() };
        let dark = waiting.paper(&files, true, false).unwrap();
        assert_eq!((dark.pattern, dark.picture), (Some(-40), None));
        let light = Wall { paper: Paper { pattern: Some(40), ..waiting.paper.clone() }, ..waiting };
        assert_eq!(light.paper(&files, false, false).unwrap().pattern, None);
        let two = BackgroundFill::Gradient(types::BackgroundFillGradient {
            top_color: 0x112233,
            bottom_color: 0x445566,
            rotation_angle: 45,
        });
        let plain = BackgroundType::Fill(types::BackgroundTypeFill { fill: two });
        let paper = Wall::read(&background(plain.clone()), 0).paper(&files, false, false).unwrap();
        assert_eq!((paper.colors.clone(), paper.angle), (vec![0x112233, 0x445566], 45));
        assert_eq!(kind(&paper), plain);
        // A picture is dimmed only at night, and is nothing before it is downloaded.
        let photo = BackgroundType::Wallpaper(types::BackgroundTypeWallpaper { is_blurred: true, is_moving: false });
        let wall = Wall { file: 5, ready: [Some("a.jpg".into()), None], ..Wall::read(&background(photo), 30) };
        let dims = |dark| wall.paper(&files, dark, false).unwrap().dim;
        assert_eq!((dims(true), dims(false)), (30, 0));
        assert_eq!(Wall { ready: [None, None], ..wall }.paper(&files, true, false), None);
    }

    #[test]
    fn a_sent_message_turns_the_wallpaper() {
        let seen = (7, 100, 3, 2);
        // A new message of the user, and the same once Telegram has given it its number
        assert_eq!(turned(seen, 7, 101, true, 4), 3);
        assert_eq!(turned((7, 101, 4, 3), 7, 5000, true, 4), 3);
        // Somebody else's message, older messages that were loaded, a deleted one, another chat
        assert_eq!(turned(seen, 7, 101, false, 3), 2);
        assert_eq!(turned(seen, 7, 100, true, 9), 2);
        assert_eq!(turned(seen, 7, 99, true, 2), 2);
        assert_eq!(turned(seen, 8, 101, true, 4), 2);
    }

    #[test]
    fn a_theme_has_a_day_and_a_night() {
        let side = |color: i32| types::ThemeSettings {
            base_theme: tdlib_rs::enums::BuiltInTheme::Classic,
            accent_color: 0,
            background: Some(background(BackgroundType::Fill(types::BackgroundTypeFill {
                fill: BackgroundFill::Solid(types::BackgroundFillSolid { color }),
            }))),
            outgoing_message_fill: Some(BackgroundFill::Solid(types::BackgroundFillSolid { color })),
            animate_outgoing_message_fill: false,
            outgoing_message_accent_color: 0,
        };
        let look = Look::read("🐥".into(), &side(0xeeffdd), &side(0x223311));
        let [day, night] = &look.sides;
        assert_eq!(day.0.as_ref().unwrap().paper.colors, [0xeeffdd]);
        assert_eq!(night.0.as_ref().unwrap().paper.colors, [0x223311]);
        assert!(day.1.unwrap().l > 0.8 && night.1.unwrap().l < 0.36);
        assert!(!look.of_gift() && demo_looks().iter().all(|look| look.sides[0].0.is_some()));
    }
}
