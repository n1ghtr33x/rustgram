//! The wallpaper of all chats in the settings, the gallery of Telegram and the
//! box where a wallpaper is tried on before it is taken.

use super::*;
use crate::{
    chats::wall::{self, Wall},
    kit::backdrop::{self, Lines, Paper, Picture},
    kit::boxes::Dialog,
    kit::icons::icon,
    kit::lang::{t, tf},
    kit::theme::{self, c},
    media::attach,
    telegram::model,
    ui::{Rustgram, plate},
};
use gpui::{
    AnyElement, Bounds, ClipboardItem, Div, FontWeight, MouseButton, MouseMoveEvent, PathPromptOptions, Pixels,
    SharedString, Stateful, canvas, div, px,
};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};
use tdlib_rs::{
    enums::{Background, Backgrounds, HttpUrl, InputBackground, InputFile},
    functions,
};

/// The longest side of a picture of the user that becomes a wallpaper
const SIDE: u32 = 2560;
/// boxWideWidth: the box, and the square where a wallpaper is tried on
const WIDE: f32 = 364.;
/// kLegacy3DefaultBackground and kLegacy2DefaultBackground: what Telegram
/// Desktop began with in earlier years
const EARLIER: [i64; 2] = [5_778_236_420_632_084_488, 5_947_530_738_516_623_361];

/// The box of wallpapers: the gallery of Telegram, one wallpaper tried on, or
/// the question whether to take one out of the gallery
#[derive(Clone)]
pub struct Wallpapers {
    /// The chat that gets the wallpaper; none means all chats
    chat: Option<i64>,
    /// Nothing while Telegram is asked
    list: Option<Vec<Wall>>,
    tried: Option<Tried>,
    /// Whether the gallery is behind the wallpaper that is tried on
    listed: bool,
    /// The one to take out of the gallery
    removing: Option<i64>,
}

#[derive(Clone)]
struct Tried {
    wall: Wall,
    /// A picture of the user, made ready for Telegram, which does not have it yet
    own: Option<PathBuf>,
    blurred: bool,
    /// Percent of black at night, over the wallpaper of one chat, and whether
    /// the slider of that is held
    dim: i32,
    sliding: bool,
    /// It is looked at by day or by night, and not as the window is: _boxDarkMode
    other: bool,
}

impl Tried {
    /// What is seen of it: colours at once, a picture once it is downloaded
    fn paper(&self, files: &crate::ui::Files) -> Option<Paper> {
        let own = self.own.clone().map(|path| Paper { picture: Some(Picture::File(path)), ..Paper::default() });
        // The small picture stands in until the whole one is downloaded. The
        // slider shows the black itself, so that the picture is made once.
        let paper = own.or_else(|| self.wall.paper(files, false, !self.whole(files)))?;
        Some(Paper { blurred: self.blurred && paper.pattern.is_none(), ..paper })
    }

    /// Whether everything it needs is on this computer
    fn whole(&self, files: &crate::ui::Files) -> bool {
        // The usual pattern comes with the program.
        let here = self.wall.file == 0 || self.wall.paper.id == backdrop::USUAL;
        self.own.is_some() || here || self.wall.path(files, false).is_some()
    }

    /// How Telegram is told which wallpaper is meant. Colours are told by their kind alone.
    fn input(&self, paper: Option<&Paper>) -> Option<InputBackground> {
        if let Some(own) = &self.own {
            let path = own.to_string_lossy().into();
            let background = InputFile::Local(tdlib_rs::types::InputFileLocal { path });
            return Some(InputBackground::Local(tdlib_rs::types::InputBackgroundLocal { background }));
        }
        let background_id = self.wall.paper.id;
        (background_id > 0 && paper?.picture.is_some())
            .then_some(InputBackground::Remote(tdlib_rs::types::InputBackgroundRemote { background_id }))
    }

    /// _dimmed: a picture can be made darker for the night, in one chat
    fn dims(&self, chat: Option<i64>) -> bool {
        chat.is_some() && self.wall.paper.pattern.is_none() && (self.own.is_some() || self.wall.file != 0)
    }
}

fn demo_walls() -> Vec<Wall> {
    let colors = |id, colors: &[u32], angle| Wall::made_up(Paper { id, colors: colors.into(), angle, ..Paper::default() }, 0);
    let night = Paper { id: 2, colors: vec![0xfec496, 0xdd6cb9, 0x962fbf, 0x4f5bd5], pattern: Some(-40), ..Paper::usual() };
    let for_night = |mut wall: Wall| {
        wall.night = true;
        wall
    };
    // DEMO_FILES: the photo, with a name for its link
    let mut photo = Wall::made_up(Paper { id: 5, ..Paper::default() }, 1);
    photo.name = "demo".into();
    vec![
        Wall::made_up(Paper::usual(), 0),
        for_night(Wall::made_up(night, 0)),
        colors(3, &[0x7fa381, 0xfff5c5, 0x336f55, 0xfbe37d], 0),
        for_night(colors(4, &[0x2c5e8a, 0x151a36], 45)),
        photo,
        colors(6, &[0x5a7fa6], 0),
    ]
}

/// BackgroundBox::Inner::sortPapers: the one that is on, those for this time
/// of day, the usual one, those that the user has added, what Telegram
/// Desktop began with in earlier years, and the rest as Telegram tells them.
fn sorted(mut list: Vec<Wall>, now: i64, dark: bool) -> Vec<Wall> {
    list.sort_by_key(|wall| {
        let id = wall.paper.id;
        let first = (id == now, wall.night == dark, id == backdrop::USUAL, !wall.offered, id == EARLIER[0], id == EARLIER[1]);
        std::cmp::Reverse(first)
    });
    list
}

/// Stores a smaller copy of a picture of the user and tells where. The file
/// is neither read nor decoded beyond what every wallpaper may be.
fn keep(picture: PathBuf, folder: PathBuf) -> anyhow::Result<PathBuf> {
    let side = |w: u32, h: u32| (w.min(SIDE), h.min(SIDE));
    let bytes = backdrop::file_bytes(&picture)?;
    backdrop::fits(&bytes)?;
    let flat = attach::upright(bytes, side)?;
    let made = attach::store(&flat, &attach::outgoing())?;
    fs::create_dir_all(&folder)?;
    let kept = folder.join(backdrop::new_name("jpg"));
    fs::copy(&made, &kept)?;
    let _ = fs::remove_file(made);
    Ok(kept)
}

/// The kind of a file of Telegram, by how it begins
fn extension(path: &Path) -> &'static str {
    let mut start = [0u8; 4];
    let read = fs::File::open(path).and_then(|mut file| std::io::Read::read(&mut file, &mut start));
    match (read, start) {
        (Ok(4), [0xff, 0xd8, ..]) => "jpg",
        (Ok(4), [0x89, b'P', b'N', b'G']) => "png",
        _ => "tgv",
    }
}

impl Rustgram {
    fn wallpapers(&mut self) -> Option<&mut Wallpapers> {
        match &mut self.dialog {
            Some(Dialog::Wallpaper(papers)) => Some(papers),
            _ => None,
        }
    }

    /// The wallpaper that all chats, or one of them, have now
    fn wallpaper_now(&self, chat: Option<i64>) -> i64 {
        let own = |chat: i64| Some(self.chat(chat)?.wall.as_ref()?.paper.id);
        match chat {
            Some(chat) => own(chat).unwrap_or(0),
            None => {
                // What a theme has by itself is in the gallery only for the classic one.
                let chosen = self.layout.backdrop[self.layout.themes.dark as usize].as_ref();
                let usual = self.layout.themes.theme() == crate::kit::theme::Theme::Classic;
                chosen.map_or(if usual { backdrop::USUAL } else { 0 }, |paper| paper.id)
            }
        }
    }

    /// BackgroundBox: the gallery, for all chats or for one.
    pub fn wallpapers_ask(&mut self, chat: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let papers = Wallpapers { chat, list: None, tried: None, listed: true, removing: None };
        self.ask(Dialog::Wallpaper(papers), window, cx);
        let Some(client) = self.client() else {
            return self.wallpapers_loaded(demo_walls(), cx);
        };
        let dark = self.layout.themes.dark;
        cx.spawn(async move |this, cx| {
            let found = functions::get_installed_backgrounds(dark, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(Backgrounds::Backgrounds(found)) => {
                    let walls = found.backgrounds.iter().map(|background| Wall::read(background, 0));
                    this.wallpapers_loaded(walls.collect(), cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.wallpapers_loaded(Vec::new(), cx);
                }
            });
        })
        .detach();
    }

    /// What the gallery shows, anew after every choice: BackgroundBox::Inner::updatePapers.
    fn wallpapers_loaded(&mut self, mut list: Vec<Wall>, cx: &mut Context<Self>) {
        let Some(chat) = self.wallpapers().map(|papers| papers.chat) else { return };
        // A pattern without colours cannot be drawn; a chat cannot have the usual one.
        list.retain(|wall| wall.paper.pattern.is_none() || !wall.paper.colors.is_empty());
        list.retain(|wall| chat.is_none() || wall.paper.id != backdrop::USUAL);
        let list = sorted(list, self.wallpaper_now(chat), self.layout.themes.dark);
        let small: Vec<i32> = list.iter().map(|wall| if wall.thumb != 0 { wall.thumb } else { wall.file }).collect();
        self.want_files(&small, cx);
        if let Some(papers) = self.wallpapers() {
            papers.list = Some(list);
        }
        cx.notify();
    }

    /// BackgroundPreviewBox for a wallpaper of the gallery
    fn wallpaper_try(&mut self, wall: Wall, cx: &mut Context<Self>) {
        self.want_files(&[wall.file], cx);
        let (blurred, dim) = (wall.paper.blurred, wall.dim);
        if let Some(papers) = self.wallpapers() {
            papers.tried = Some(Tried { wall, own: None, blurred, dim, sliding: false, other: false });
        }
        cx.notify();
    }

    /// ResolveBackground: the wallpaper of a link is tried on, and nothing
    /// changes before the user takes it.
    pub fn wallpaper_show(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let show = |this: &mut Self, wall: Wall, window: &mut Window, cx: &mut Context<Self>| {
            let papers = Wallpapers { chat: None, list: None, tried: None, listed: false, removing: None };
            this.ask(Dialog::Wallpaper(papers), window, cx);
            this.wallpaper_try(wall, cx);
        };
        let Some(client) = self.client() else { return show(self, demo_walls().swap_remove(4), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::search_background(name, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(Background::Background(found)) => show(this, Wall::read(&found, 0), window, cx),
                Err(_) => this.notify_user(t("lng_background_bad_link").into(), cx),
            });
        })
        .detach();
    }

    /// ChooseFromFile: a picture of the user is tried on, for all chats or for one.
    pub fn wallpaper_pick(&mut self, chat: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let listed = self.wallpapers().is_some();
        let show = move |this: &mut Self, own: PathBuf, window: &mut Window, cx: &mut Context<Self>| {
            let tried = Tried { wall: Wall::default(), own: Some(own), blurred: false, dim: 0, sliding: false, other: false };
            let list = this.wallpapers().and_then(|papers| papers.list.take());
            let papers = Wallpapers { chat, list, tried: Some(tried), listed, removing: None };
            this.ask(Dialog::Wallpaper(papers), window, cx);
        };
        if self.client().is_none() {
            // Made-up chats ask for no file: the photo of the first chat is the picture.
            let Some(photo) = self.files.get(&1).cloned() else { return };
            return show(self, photo, window, cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("lng_choose_image").into()),
        });
        // That of all chats stays with the copies of the settings, that of a chat only until it is sent.
        let folder = if chat.is_none() { backdrop::home(&self.layout) } else { attach::outgoing() };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let kept = cx.background_executor().spawn(async move { keep(path, folder) }).await;
            let _ = this.update_in(cx, |this, window, cx| match kept {
                Ok(own) => show(this, own, window, cx),
                Err(error) => {
                    eprintln!("wallpaper: {error:#}");
                    this.notify_user(t("own_wallpaper_unreadable").into(), cx);
                }
            });
        })
        .detach();
    }

    /// Cancelling a wallpaper that is tried on, or the question about one,
    /// leads back to the gallery. Tells whether it did. The picture that was
    /// tried on may be somebody else's file, so nothing is removed here: a
    /// copy that was not taken goes at the next start, `backdrop::tidy`.
    pub fn wallpapers_back(&mut self) -> bool {
        let Some(papers) = self.wallpapers() else { return false };
        let asked = papers.removing.take().is_some();
        let tried = papers.tried.take();
        asked || (tried.is_some() && papers.listed)
    }

    /// BackgroundPreviewBox::share: the link to a wallpaper of Telegram goes
    /// into the clipboard, with the look that it has in the box.
    pub fn wallpaper_share(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Some(Dialog::Wallpaper(papers)) = &self.dialog else { return None };
        let tried = papers.tried.as_ref().filter(|tried| tried.own.is_none() && papers.removing.is_none())?;
        let name = Some(tried.wall.name.clone()).filter(|name| !name.is_empty())?;
        let kind = wall::kind(&tried.paper(&self.files)?);
        let button = crate::kit::boxes::button("wallpaper-share", t("lng_background_share"), "lightButtonFg");
        Some(button.on_click(cx.listener(move |this, _, _, cx| {
            let copied = |this: &mut Self, link: String, cx: &mut Context<Self>| {
                crate::app::hidden::copy(cx, ClipboardItem::new_string(link));
                this.notify_user(t("lng_background_link_copied").into(), cx);
            };
            let Some(client) = this.client() else { return copied(this, format!("https://t.me/bg/{name}"), cx) };
            let (name, kind) = (name.clone(), kind.clone());
            cx.spawn(async move |this, cx| {
                let found = functions::get_background_url(name, kind, client).await;
                let _ = this.update(cx, |this, cx| match found {
                    Ok(HttpUrl::HttpUrl(link)) => copied(this, link.url, cx),
                    Err(error) => this.notify_user(crate::settings::account::explain(&error.message), cx),
                });
            })
            .detach();
        })))
    }

    /// The main button: the wallpaper is taken, or one leaves the gallery.
    pub fn wallpaper_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(papers) = self.wallpapers() else { return };
        if let Some(id) = papers.removing.take() {
            if let Some(list) = &mut papers.list {
                list.retain(|wall| wall.paper.id != id);
            }
            if let Some(client) = client {
                // BackgroundBox::removePaper
                self.attempt(t("own_wallpaper_stays"), cx, functions::remove_installed_background(id, client));
            }
            return cx.notify();
        }
        let (Some(tried), chat, listed) = (papers.tried.clone(), papers.chat, papers.listed) else { return };
        if !tried.whole(&self.files) {
            return self.notify_user(t("lng_contacts_loading").into(), cx);
        }
        match chat {
            Some(chat) => self.wallpaper_to_chat(chat, &tried, cx),
            None => self.wallpaper_to_all(&tried, cx),
        }
        if listed {
            // The gallery stays, in the order that the new choice gives it.
            let list = self.wallpapers().and_then(|papers| {
                papers.tried = None;
                papers.list.take()
            });
            self.wallpapers_loaded(list.unwrap_or_default(), cx);
        } else {
            self.dialog = None;
            self.close_dialog(window, cx);
        }
        cx.notify();
    }

    /// Local::writeBackground and what Telegram is told: the wallpaper of all
    /// chats for this time of day. Its file is copied to the settings first,
    /// so that Telegram hears of nothing that is not kept here.
    fn wallpaper_to_all(&mut self, tried: &Tried, cx: &mut Context<Self>) {
        let dark = self.layout.themes.dark;
        let home = backdrop::home(&self.layout);
        let Some(mut paper) = tried.paper(&self.files) else { return };
        let (kind, input) = (wall::kind(&paper), tried.input(Some(&paper)));
        // A picture of the user is a copy there already. Every other file is
        // somebody else's, also what Telegram has downloaded beside the settings.
        if let Some(from) = paper.kept().cloned() {
            let name = match backdrop::copied(&home, &from) {
                Some(name) => Ok(name),
                None => {
                    let name = backdrop::new_name(extension(&from));
                    fs::create_dir_all(&home).and_then(|_| fs::copy(&from, home.join(&name))).map(|_| name.into())
                }
            };
            match name {
                Ok(name) => paper.picture = Some(Picture::File(name)),
                Err(error) => {
                    eprintln!("wallpaper: {error}");
                    return self.notify_user(t("own_wallpaper_failed").into(), cx);
                }
            }
        }
        if let Some(client) = self.client() {
            let request = async move {
                functions::set_default_background(input, Some(kind), dark, client).await.map(drop)
            };
            self.attempt(t("own_wallpaper_failed"), cx, request);
        }
        // The usual pattern is what the classic theme has by itself.
        let classic = self.layout.themes.theme() == crate::kit::theme::Theme::Classic;
        self.wallpaper_put(dark, Some(paper).filter(|paper| !(classic && paper.id == backdrop::USUAL)), cx);
    }

    /// Writes down the wallpaper of all chats for the day or for the night. The
    /// copy of the one before stays until the next start: only then is it
    /// known that the settings which name the new one were written, and
    /// `backdrop::tidy` removes what they no longer name.
    fn wallpaper_put(&mut self, night: bool, paper: Option<Paper>, cx: &mut Context<Self>) {
        self.change_layout(|layout| layout.backdrop[night as usize] = paper, cx);
    }

    /// ApplyDefaultWithPath and ToggleNightMode with a theme: a theme that is
    /// chosen brings its own wallpaper for its time of day, which is the
    /// usual pattern for the classic one and one colour for the others.
    pub fn wallpaper_of_theme(&mut self, night: bool, cx: &mut Context<Self>) {
        if self.layout.backdrop[night as usize].is_none() {
            return;
        }
        if let Some(client) = self.client() {
            self.attempt(t("own_wallpaper_failed"), cx, functions::delete_default_background(night, client));
        }
        self.wallpaper_put(night, None, cx);
    }

    /// The wallpaper of one chat, which only the user sees there.
    fn wallpaper_to_chat(&mut self, chat: i64, tried: &Tried, cx: &mut Context<Self>) {
        let Some(paper) = tried.paper(&self.files) else { return };
        let Some(client) = self.client() else {
            let mut wall = match &tried.own {
                Some(_) => Wall::made_up(paper, 0),
                None => tried.wall.clone(),
            };
            (wall.paper.blurred, wall.dim) = (tried.blurred, tried.dim);
            if let Some(chat) = self.chat_mut(chat) {
                chat.wall = Some(wall);
            }
            return;
        };
        let input = tried.input(Some(&paper));
        // In a group or channel it is for everybody.
        let own = self.chat(chat).is_none_or(|chat| !matches!(chat.kind, model::ChatKind::Group | model::ChatKind::Channel));
        let request = functions::set_chat_background(chat, input, Some(wall::kind(&paper)), tried.dim, own, client);
        self.attempt(t("own_wallpaper_failed"), cx, request);
    }

    /// The part of the settings: BackgroundRow and the checkbox under it.
    pub fn backdrop_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let paper = backdrop::common(&self.layout);
        let link = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .hover(|s| s.underline())
                .child(label)
        };
        // settingsBackgroundPadding, settingsBackgroundThumb, settingsThumbSkip,
        // settingsFromGalleryTop and settingsFromFileTop. The pattern is as large
        // as in a window of windowMinHeight.
        let row = div()
            .flex_none()
            .pl(px(22.))
            .pr(px(10.))
            .pt(px(11.))
            .pb(px(12.))
            .flex()
            .gap(px(16.))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(76.))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .child(backdrop::layer("wallpaper-thumb", 0, paper.as_ref(), 0, false, Lines::Tall(480))),
            )
            .child(
                div()
                    .pt(px(2.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(14.))
                    .child(link("wallpaper-gallery", t("lng_settings_bg_from_gallery")).on_click(
                        cx.listener(|this, _, window, cx| this.wallpapers_ask(None, window, cx)),
                    ))
                    .child(link("wallpaper-file", t("lng_settings_bg_from_file")).on_click(
                        cx.listener(|this, _, window, cx| this.wallpaper_pick(None, window, cx)),
                    )),
            );
        let mut rows = vec![row.into_any_element()];
        // Only a picture can be repeated: neither a pattern nor colours.
        if paper.is_some_and(|paper| paper.picture.is_some() && paper.pattern.is_none()) {
            let tile = toggle("wallpaper-tile", t("lng_settings_bg_tile"), self.layout.backdrop_tiled());
            rows.push(
                tile.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(
                        |layout| match layout.themes.dark {
                            true => layout.no_tile_night = !layout.no_tile_night,
                            false => layout.tile_day = !layout.tile_day,
                        },
                        cx,
                    )
                }))
                .into_any_element(),
            );
        }
        rows
    }

    /// What the box shows, its title, its main button and the colour of that
    pub fn wallpapers_box(
        &self,
        papers: &Wallpapers,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        if papers.removing.is_some() {
            let sure = div().px(px(24.)).pt(px(4.)).child(t("lng_background_sure_delete"));
            return (t("lng_backgrounds_header"), sure, t("lng_selected_delete"), "attentionButtonFg");
        }
        match &papers.tried {
            Some(tried) => {
                let action = match papers.chat {
                    Some(_) => t("lng_background_apply_button"),
                    None => t("lng_settings_apply"),
                };
                let dark = self.layout.themes.dark != tried.other;
                let body = theme::under(dark, || self.wallpaper_tried(papers.chat, tried, scale, cx));
                // backgroundSwitchToDark and ToLight: a top button of the box
                let name = if dark { "menu_header_mode_day" } else { "menu_header_mode_night" };
                let switch = div().id("wallpaper-look").size(px(40.)).rounded_full().flex().items_center().justify_center();
                let switch = crate::ui::key_stop(switch.cursor_pointer(), "windowBgOver")
                    .child(icon(name, c("boxTitleCloseFg"), scale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tried) = this.wallpapers().and_then(|papers| papers.tried.as_mut()) {
                            tried.other = !tried.other;
                        }
                        cx.notify();
                    }));
                let body = div().relative().child(body).child(div().absolute().top(px(-44.)).right(px(4.)).child(switch));
                (t("lng_background_header"), body, action, "lightButtonFg")
            }
            None => (t("lng_backgrounds_header"), self.wallpapers_gallery(papers, scale, cx), "", "lightButtonFg"),
        }
    }

    fn wallpapers_gallery(&self, papers: &Wallpapers, scale: f32, cx: &mut Context<Self>) -> Div {
        let (chat, dark) = (papers.chat, self.layout.themes.dark);
        let now = self.wallpaper_now(chat);
        let Some(list) = &papers.list else {
            // noContactsHeight, noContactsColor
            let wait = div().h(px(100.)).flex().items_center().justify_center().text_color(c("windowSubTextFg"));
            return div().child(wait.child(t("lng_contacts_loading")));
        };
        // infoProfileButton with infoIconMediaPhoto at infoSharedMediaButtonIconPosition
        let from_file = div()
            .id("wallpapers-file")
            .relative()
            .pl(px(79.))
            .pr(px(8.))
            .pt(px(10.))
            .pb(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(crate::kit::anim::ripple("ripple", None))
            .child(icon("info_media_photo", c("menuIconFg"), scale).absolute().left(px(20.)).top(px(3.)))
            .child(t("lng_settings_bg_from_file"))
            .on_click(cx.listener(move |this, _, window, cx| this.wallpaper_pick(chat, window, cx)));
        // backgroundSize, backgroundPadding, overviewCheck and overviewCheckSkip
        let tile = |at: usize, wall: &Wall| {
            let id = wall.paper.id;
            let paper = wall.paper(&self.files, dark, true);
            let place = SharedString::from(format!("wallpaper-{id}"));
            let group = SharedString::from(format!("wallpaper-group-{at}"));
            let check = div()
                .absolute()
                .right(px(5.))
                .bottom(px(5.))
                .size(px(29.))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .border_2()
                        .border_color(c("overviewCheckBorder"))
                        .bg(c("overviewCheckBgActive")),
                )
                .child(icon("overview_photo_check", c("overviewCheckFgActive"), scale).absolute().left(px(4.)).top(px(8.)));
            // Telegram's own wallpapers stay in the gallery, and so does the one that is on.
            let leaves = chat.is_none() && id > 0 && id != backdrop::USUAL && id != now;
            // stickerPanDeleteIconBg and Fg with their opacities
            let cross = div()
                .id(("wallpaper-remove", at))
                .absolute()
                .top_0()
                .right_0()
                .size(px(14.))
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .child(icon("emoji_emoji_delete_bg", c("stickerPanDeleteBg"), scale).absolute().opacity(0.3).hover(|s| s.opacity(0.5)))
                .child(icon("emoji_emoji_delete", c("stickerPanDeleteFg"), scale).absolute().opacity(0.8).hover(|s| s.opacity(1.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(papers) = this.wallpapers() {
                        papers.removing = Some(id);
                    }
                    cx.notify();
                }));
            let wall = wall.clone();
            div()
                .id(("wallpaper", at))
                .group(group)
                .relative()
                .flex_none()
                .w(px(108.))
                .h(px(193.))
                .overflow_hidden()
                .cursor_pointer()
                .child(backdrop::layer(place, 0, paper.as_ref(), 0, false, Lines::High))
                .when(id == now, |el| el.child(check))
                .when(leaves, |el| el.child(cross))
                .on_click(cx.listener(move |this, _, _, cx| this.wallpaper_try(wall.clone(), cx)))
        };
        let tiles: Vec<_> = list.iter().enumerate().map(|(at, wall)| tile(at, wall)).collect();
        // boxMaxListHeight
        div().min_h_0().flex().flex_col().child(crate::kit::scroll::scrolled(
            "wallpapers-scroll",
            div()
                .id("wallpapers")
                .min_h_0()
                .max_h(px(492.))
                .overflow_y_scroll()
                .child(div().pt(px(8.)).pb(px(8.)).child(from_file))
                .child(gap())
                .child(div().p(px(10.)).flex().flex_wrap().gap(px(10.)).children(tiles)),
            |bar| bar.solid().edges(),
        ))
    }

    /// BackgroundPreviewBox: the wallpaper under two messages, and what can be changed about it
    fn wallpaper_tried(&self, chat: Option<i64>, tried: &Tried, scale: f32, cx: &mut Context<Self>) -> Div {
        const PLACE: &str = "wallpaper-tried";
        let dark = self.layout.themes.dark != tried.other;
        let paper = tried.paper(&self.files);
        let photo = paper.as_ref().is_some_and(|paper| paper.picture.is_some() && paper.pattern.is_none());
        let slides = tried.dims(chat) && dark;
        let shade = (slides && tried.dim > 0)
            .then(|| div().absolute().inset_0().bg(gpui::black().opacity(tried.dim as f32 / 100.)));
        let now = model::now();
        let bubble = |text: &'static str, out: bool| {
            let (bg, fg, date) = match out {
                true => (c("msgOutBg"), c("historyTextOutFg"), c("msgOutDateFg")),
                false => (c("msgInBg"), c("historyTextInFg"), c("msgInDateFg")),
            };
            let tail = icon(if out { "bubble_tail_flipped" } else { "bubble_tail" }, bg, scale).absolute().bottom_0();
            let time = div()
                .flex()
                .justify_end()
                .items_center()
                .gap(px(3.))
                .text_size(px(12.))
                .text_color(date)
                .child(model::clock(now))
                .when(out, |el| el.child(icon("history_sent", c("historyOutIconFg"), scale)));
            // msgMargin, msgPadding and the radius of a bubble with a tail
            let body = div()
                .relative()
                .max_w(px(290.))
                .px(px(11.))
                .pt(px(8.))
                .pb(px(5.))
                .rounded(px(16.))
                .bg(bg)
                .text_color(fg)
                .child(text)
                .child(time)
                .child(if out { tail.right(px(-6.)) } else { tail.left(px(-6.)) });
            let body = if out { body.rounded_br(px(0.)) } else { body.rounded_bl(px(0.)) };
            div().w_full().px(px(13.)).pt(px(4.)).flex().when(out, |el| el.justify_end()).child(body)
        };
        let told = match chat {
            Some(chat) => tf("lng_background_other_info", &[("user", &self.chat_name(chat))]),
            None => model::day_label(now),
        };
        let words = match chat {
            Some(_) => ["lng_background_apply1", "lng_background_apply2"],
            None => ["lng_background_text1", "lng_background_text2"],
        };
        let service = || plate().bg(backdrop::service_at(PLACE));
        // MakeChatServiceCheckbox with backgroundCheck: a ring of 18, and a
        // check in it when it is on
        let blur = photo.then(|| {
            let mark = div()
                .flex_none()
                .size(px(18.))
                .rounded_full()
                .border_2()
                .border_color(c("msgServiceFg"))
                .flex()
                .items_center()
                .justify_center()
                .when(tried.blurred, |el| el.child(icon("history_sent", c("msgServiceFg"), scale)));
            service()
                .id("wallpaper-blur")
                .mt(px(8.))
                .h(px(30.))
                .py(px(0.))
                .pl(px(10.))
                .pr(px(14.))
                .rounded(px(15.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .child(mark)
                .child(t("lng_background_blur"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(tried) = this.wallpapers().and_then(|papers| papers.tried.as_mut()) {
                        tried.blurred = !tried.blurred;
                    }
                    cx.notify();
                }))
        });
        let texts = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .pb(px(8.)) // historyPaddingBottom
            .flex()
            .flex_col()
            .items_center()
            .child(div().pb(px(2.)).child(service().child(told)))
            .child(bubble(t(words[0]), false))
            .child(bubble(t(words[1]), true))
            .children(blur);
        let slider = slides.then(|| self.wallpaper_slider(tried.dim, cx));
        div()
            .child(
                div()
                    .relative()
                    .w(px(WIDE))
                    .h(px(WIDE))
                    .overflow_hidden()
                    .child(backdrop::layer(PLACE, 0, paper.as_ref(), 0, false, Lines::Wide))
                    .children(shade)
                    .child(div().absolute().inset_0().flex().flex_col().child(div().relative().flex_1().child(texts)).children(slider)),
            )
    }

    /// The slider of the dimming follows the pointer to `x` while it is held.
    fn wallpaper_slide(&mut self, x: Pixels, track: Bounds<Pixels>, held: bool, cx: &mut Context<Self>) {
        let tried = self.wallpapers().and_then(|papers| papers.tried.as_mut());
        let Some(tried) = tried.filter(|tried| tried.sliding) else { return };
        // The button may have been released outside of the window.
        tried.sliding = held;
        if held && track.size.width > px(0.) {
            tried.dim = (((x - track.left()) / track.size.width).clamp(0., 1.) * 100.).round() as i32;
        }
        cx.notify();
    }

    /// The dimming of a wallpaper for the night: a subsection title and a
    /// defaultContinuousSlider with localStorageLimitMargin
    fn wallpaper_slider(&self, dim: i32, cx: &mut Context<Self>) -> Div {
        let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let part = dim.clamp(0, 100) as f32 / 100.;
        let view = cx.weak_entity();
        // The pointer is followed wherever it goes while the button is held,
        // as a slider of Telegram Desktop takes the mouse.
        let follow = canvas(
            {
                let bounds = bounds.clone();
                move |area, _, _| bounds.set(area)
            },
            move |area, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let held = event.pressed_button == Some(MouseButton::Left);
                        let _ = view.update(cx, |this, cx| this.wallpaper_slide(event.position.x, area, held, cx));
                    }
                });
            },
        );
        let line = |color| div().absolute().top(px(3.)).h(px(3.)).rounded(px(1.5)).bg(c(color));
        let track = div()
            .id("wallpaper-dim")
            .relative()
            .h(px(9.))
            .cursor_pointer()
            .child(follow.absolute().size_full())
            .child(line("mediaPlayerInactiveFg").left_0().right_0())
            .child(line("mediaPlayerActiveFg").left_0().w(gpui::relative(part)))
            .child(
                div().absolute().top_0().left(gpui::relative(part)).ml(px(-4.5)).size(px(9.)).rounded_full().bg(c("mediaPlayerActiveFg")),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(tried) = this.wallpapers().and_then(|papers| papers.tried.as_mut()) {
                    tried.sliding = true;
                }
                this.wallpaper_slide(event.position.x, bounds.get(), true, cx);
            }));
        div()
            .flex_none()
            .bg(c("boxBg"))
            .child(
                div()
                    .px(px(22.))
                    .pt(px(15.))
                    .pb(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowActiveTextFg"))
                    .child(t("lng_background_dimming")),
            )
            .child(div().pl(px(22.)).pr(px(20.)).pt(px(5.)).pb(px(10.)).child(track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gallery_begins_with_what_is_on() {
        let wall = |id, night, offered| {
            let mut wall = Wall::made_up(Paper { id, ..Paper::default() }, 0);
            (wall.night, wall.offered) = (night, offered);
            wall
        };
        let told = vec![
            wall(EARLIER[1], false, true),
            wall(1, true, true),
            wall(2, false, true),
            wall(backdrop::USUAL, false, true),
            wall(3, false, false),
            wall(4, true, false),
            wall(5, false, true),
        ];
        let order = |now, dark| sorted(told.clone(), now, dark).iter().map(|wall| wall.paper.id).collect::<Vec<i64>>();
        // By day: the usual one, the user's own, an earlier one, the others as
        // Telegram tells them, and then those of the night
        assert_eq!(order(0, false), [backdrop::USUAL, 3, EARLIER[1], 2, 5, 4, 1]);
        assert_eq!(order(5, false)[..3], [5, backdrop::USUAL, 3]);
        assert_eq!(order(5, true), [5, 4, 1, backdrop::USUAL, 3, EARLIER[1], 2]);
    }

    #[test]
    fn a_picture_of_the_user_is_kept_as_a_copy() {
        let dir = std::env::temp_dir().join(format!("rustgram-wallpaper-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.png");
        image::RgbImage::from_pixel(5120, 100, image::Rgb([9, 9, 9])).save(&source).unwrap();
        let kept = keep(source.clone(), dir.join("kept")).unwrap();
        // Beside the settings, under a name that they take, and no larger than a wallpaper is
        let name = kept.strip_prefix(dir.join("kept")).unwrap().to_str().unwrap();
        assert!(Paper::parse(&format!("picture:{name}")).is_some());
        assert_eq!(image::image_dimensions(&kept).unwrap(), (2560, 50));
        assert!(source.exists());
        fs::write(dir.join("a.png"), b"text").unwrap();
        assert!(keep(dir.join("a.png"), dir.clone()).is_err());
        // The beginning of a picture of 60000 by 60000 points is refused before it is decoded.
        let mut huge = b"BM".to_vec();
        huge.extend([0u32, 0, 54, 40].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([60_000i32, 60_000].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([1u16, 24].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([0u32; 6].iter().flat_map(|number| number.to_le_bytes()));
        fs::write(dir.join("huge.bmp"), &huge).unwrap();
        let refused = keep(dir.join("huge.bmp"), dir.join("kept")).unwrap_err();
        assert!(refused.to_string().contains("too large"), "{refused:#}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wallpaper_is_tried_on() {
        let files = crate::ui::Files::default();
        let walls = demo_walls();
        // Every kind is there: a pattern by day and one for the night, colours and a picture.
        assert!(walls[0].paper.pattern == Some(50) && walls[1].paper.pattern.is_some_and(|strong| strong < 0));
        assert!(walls.iter().any(|wall| wall.file != 0) && walls.iter().any(|wall| wall.paper.colors.len() == 1));
        let tried = |wall: &Wall| Tried { wall: wall.clone(), own: None, blurred: true, dim: 40, sliding: false, other: false };
        // Colours are whole at once; a picture waits for its file and is the only thing to blur or dim.
        let pattern = tried(&walls[0]);
        assert!(pattern.whole(&files) && !pattern.dims(Some(1)));
        assert!(!pattern.paper(&files).unwrap().blurred);
        assert!(matches!(pattern.input(pattern.paper(&files).as_ref()), Some(InputBackground::Remote(_))));
        assert_eq!(tried(&walls[2]).input(walls[2].paper(&files, false, false).as_ref()), None);
        let photo = tried(&walls[4]);
        assert!(!photo.whole(&files) && photo.paper(&files).is_none());
        assert!(photo.dims(Some(1)) && !photo.dims(None));
        let own = Tried { own: Some("a.jpg".into()), ..tried(&Wall::default()) };
        let paper = own.paper(&files).unwrap();
        assert!(own.whole(&files) && paper.blurred && paper.dim == 0);
        assert!(matches!(own.input(Some(&paper)), Some(InputBackground::Local(_))));
    }
}
