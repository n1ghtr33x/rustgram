//! The menu of the viewer, by the right button and behind the three dots,
//! and what its entries do (fillContextMenuActions of Telegram Desktop).

use crate::{
    kit::anim,
    kit::boxes::Dialog,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    media::viewer::{FADE, Fade, SHOW, Shot, Sort, Viewer},
    media::viewer_more::{Offers, moment_words},
    messages::forward::Parcel,
    people::profile::Section,
    telegram::model::MediaKind,
    ui::{LINE, Rustgram, measure},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, Pixels, Point, Window, div, prelude::*, px,
};

/// How long a menu that hangs from a button stays without the mouse (InnerDropdown)
const LEAVE: u64 = 300;
/// The room around such a menu that still belongs to it (defaultInnerDropdown.padding)
pub(super) const AROUND: f32 = 10.;
/// scrollPadding of mediaviewPopupMenu, and the height of an entry of menuWithIcons
pub(super) const EDGE: f32 = 8.;
pub(super) const ENTRY: f32 = 8. + LINE + 8.;

/// A menu of the viewer and how much of it is seen.
#[derive(Clone)]
pub(super) struct Shown {
    /// Where the right button was pressed
    pub at: Point<Pixels>,
    /// It hangs from a button and goes when the mouse leaves it.
    pub hangs: bool,
    seen: Fade,
    closing: bool,
    /// The mouse is over it
    inside: bool,
    /// Changes when the mouse comes or goes
    left: u64,
}

impl Shown {
    pub fn open(at: Point<Pixels>, hangs: bool) -> Self {
        let mut seen = Fade::at(0.);
        seen.go(1., SHOW);
        Self { at, hangs, seen, closing: false, inside: false, left: 0 }
    }

    pub fn is_open(&self) -> bool {
        !self.closing
    }

    /// It has appeared whole: a click on what is still growing under the
    /// mouse is not meant for it.
    pub fn is_ready(&self) -> bool {
        !self.closing && !self.seen.moving()
    }

    pub fn close(&mut self) {
        self.closing = true;
        self.seen.go(0., FADE);
    }

    /// Nothing of it is left on the screen.
    pub fn gone(&self) -> bool {
        self.closing && !self.seen.moving()
    }

    /// The mouse came or went. Coming keeps a menu that is going; going gives
    /// the number by which one that hangs is closed after a while.
    pub fn hover(&mut self, inside: bool) -> Option<u64> {
        (self.inside, self.left) = (inside, self.left + 1);
        if inside && self.closing && self.seen.moving() {
            self.closing = false;
            self.seen.go(1., SHOW);
        }
        (self.hangs && !inside && !self.closing).then_some(self.left)
    }

    pub fn inside(&self) -> bool {
        self.inside
    }

    pub fn left(&self) -> u64 {
        self.left
    }

    pub fn moving(&self) -> bool {
        self.seen.moving()
    }
}

/// The box of a menu, growing out of one of its corners while it appears
/// (PanelAnimation) and fading while it goes. `corner` is that corner on the
/// screen; `right` and `bottom` tell which one it is. A menu that hangs from a
/// button has room around it that still belongs to it.
pub(super) fn menu_box(
    shown: &Shown,
    corner: (f32, f32),
    (width, height): (f32, f32),
    (right, bottom): (bool, bool),
    content: Div,
) -> Div {
    let t = shown.seen.now();
    // startWidth 0.5 over 0.6 of the time, startHeight 0.3 over 0.9, startOpacity 0.2 over 0.3
    let (wide, tall, seen) = match shown.closing {
        true => (1., 1., t),
        false => (
            0.5 + 0.5 * (t / 0.6).min(1.),
            0.3 + 0.7 * (t / 0.9).min(1.),
            0.2 + 0.8 * (t / 0.3).min(1.),
        ),
    };
    let around = if shown.hangs { AROUND } else { 0. };
    let left = if right { corner.0 - width } else { corner.0 };
    let top = if bottom { corner.1 - height } else { corner.1 };
    let content = content
        .absolute()
        .w(px(width))
        .h(px(height))
        .py(px(EDGE))
        .when(right, |el| el.right_0())
        .when(!right, |el| el.left_0())
        .when(bottom, |el| el.bottom_0())
        .when(!bottom, |el| el.top_0());
    let grown = div()
        .absolute()
        .w(px((width * wide).round()))
        .h(px((height * tall).round()))
        .when(right, |el| el.right(px(around)))
        .when(!right, |el| el.left(px(around)))
        .when(bottom, |el| el.bottom(px(around)))
        .when(!bottom, |el| el.top(px(around)))
        .rounded(px(8.)) // defaultPopupMenu.radius
        .overflow_hidden()
        .bg(c("groupCallMenuBg"))
        .text_color(c("groupCallMembersFg"))
        .whitespace_nowrap()
        // mediaviewMenuShadow: what hangs at its button has none.
        .when(!shown.hangs, |el| el.shadow(crate::kit::shadow::menu()))
        .opacity(seen)
        .child(content);
    div()
        .absolute()
        .left(px(left - around))
        .top(px(top - around))
        .w(px(width + 2. * around))
        .h(px(height + 2. * around))
        .occlude()
        .child(grown)
}

/// What an entry of the menu does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Act {
    Cancel,
    ToMessage,
    Folder,
    Copy,
    /// To make a sticker of it
    Sticker,
    /// The stickers that are on it
    Stickers,
    Forward,
    /// To send a film from the moment on that is shown
    Moment,
    Delete,
    SaveAs,
    All,
    /// The photo of a profile becomes the main one
    Main,
    Report,
    /// Who pays for an ad, what ads are, and a complaint about it
    Payer,
    Ads,
    Bad,
}

impl Act {
    /// The picture and the words of the entry: a film has a frame to copy,
    /// and with the pictures sent as files it is among the files of a chat.
    fn look(self, film: bool, file: bool, offers: &Offers) -> (&'static str, String) {
        let (name, words) = match self {
            Self::Moment => return ("menu_share", moment_words(offers.moment.as_deref().unwrap_or_default())),
            Self::Sticker => ("menu_stickers", t("lng_stickers_create_new")),
            Self::Stickers => ("menu_stickers", t("lng_context_attached_stickers")),
            Self::Main => ("menu_profile", t("lng_mediaview_set_userpic")),
            Self::Report => ("menu_report", t("lng_mediaview_report_profile_photo")),
            Self::Payer => ("menu_channel", t("lng_sponsored_info_menu")),
            Self::Ads => ("menu_info", t("lng_sponsored_menu_revenued_about")),
            Self::Bad => ("menu_block", t("lng_sponsored_menu_revenued_report")),
            Self::Cancel => ("menu_cancel", t("lng_cancel")),
            Self::ToMessage => ("menu_show_in_chat", t("lng_context_to_msg")),
            Self::Folder => ("menu_show_in_folder", t("lng_context_show_in_folder")),
            Self::Copy if film => ("menu_copy", t("lng_mediaview_copy_frame")),
            Self::Copy => ("menu_copy", t("lng_mediaview_copy")),
            Self::Forward => ("menu_forward", t("lng_mediaview_forward")),
            Self::Delete => ("menu_delete", t("lng_mediaview_delete")),
            Self::SaveAs => ("menu_download", t("lng_mediaview_save_as")),
            Self::All if file => ("menu_all_media", t("lng_mediaview_files_all")),
            Self::All => ("menu_all_media", t("lng_mediaview_photos_all")),
        };
        (name, words.into())
    }
}

/// What can be done with a picture. `sent` is a message of a chat, `film`
/// anything that has a file of its own: what plays, and pictures sent as
/// files; `coming` is being downloaded, `here` has its file, `seen` is on the
/// screen. Then what Telegram allows: forwarding, saving, deleting, and what
/// only some of the pictures offer.
pub(super) fn acts(
    (sent, film): (bool, bool),
    (coming, here, seen): (bool, bool, bool),
    vanishes: bool,
    (forward, save, delete): (bool, bool, bool),
    offers: &Offers,
) -> Vec<Act> {
    if let Some((_, payer, reported)) = &offers.ad {
        // Menu::FillSponsored
        let all = [(Act::Payer, !payer.is_empty()), (Act::Ads, *reported), (Act::Bad, *reported)];
        return all.into_iter().filter_map(|(act, may)| may.then_some(act)).collect();
    }
    let kept = !vanishes && (save || !sent);
    [
        (Act::Cancel, film && coming),
        (Act::ToMessage, sent),
        (Act::Folder, film && here && kept),
        (Act::Copy, seen && kept),
        (Act::Sticker, offers.sticker),
        (Act::Stickers, offers.stickers),
        (Act::Forward, sent && forward && !vanishes),
        (Act::Moment, offers.moment.is_some()),
        (Act::Delete, if sent { delete } else { offers.delete }),
        (Act::SaveAs, (film || here) && kept),
        (Act::All, sent && !vanishes),
        (Act::Main, offers.main),
        (Act::Report, offers.report),
    ]
    .into_iter()
    .filter_map(|(act, may)| may.then_some(act))
    .collect()
}

impl Rustgram {
    /// Whether the file of what is shown is on its way, and not only for the
    /// player that shows it.
    pub(super) fn shot_coming(&self, shot: &Shot, file: i32, cx: &Context<Self>) -> bool {
        !self.files.contains_key(&file) && self.coming(shot.chat, shot.message, file, cx).is_some()
    }

    fn viewer_acts(&self, viewer: &Viewer, cx: &Context<Self>) -> Vec<Act> {
        let shot = viewer.shot();
        let file = shot.media.clip.map_or(shot.media.full, |clip| clip.file);
        let here = self.files.contains_key(&file);
        let coming = self.shot_coming(shot, file, cx);
        // Of a film there is a frame to copy while it has a player; a GIF plays without one.
        let frame = self.playing.borrow().as_ref().is_some_and(|player| {
            player.plays(shot.chat, shot.message) && player.shown.is_some()
        });
        let film = shot.media.clip.is_some() && shot.media.kind != MediaKind::Gif;
        let seen = if film { frame } else { here };
        let rights = viewer.rights();
        acts(
            (shot.message > 0, shot.media.clip.is_some() || self.shot_is_file(shot)),
            (coming, here, seen),
            shot.vanishes,
            (rights.forward, rights.save, rights.for_self || rights.for_all),
            &self.viewer_offers(viewer, here),
        )
    }

    /// Opens the menu where the right button was pressed.
    pub(super) fn viewer_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        if self.viewer_acts(viewer, cx).is_empty() {
            return;
        }
        if let Some(viewer) = &mut self.viewer {
            viewer.menu = Some(Shown::open(at, false));
        }
        self.viewer_wake(cx);
    }

    /// Opens the same menu in the corner, behind the three dots (showDropdown).
    pub(super) fn viewer_drop_down(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if viewer.menu.as_ref().is_some_and(|menu| menu.is_open() && menu.hangs) {
            return;
        }
        // Its place is known when it is drawn.
        viewer.menu = Some(Shown::open(Point::default(), true));
        cx.notify();
    }

    /// Closes the menus that are open, and tells whether there were any.
    pub(super) fn viewer_close_menus(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &mut self.viewer else { return false };
        let mut open = false;
        for menu in [&mut viewer.menu, &mut viewer.film.speeds].into_iter().flatten() {
            open |= menu.is_open();
            menu.close();
        }
        if open {
            self.viewer_wake(cx);
        }
        open
    }

    /// The menu of the picture, or that of the speeds of a film.
    fn viewer_hung(&mut self, speeds: bool) -> Option<&mut Shown> {
        let viewer = self.viewer.as_mut()?;
        if speeds { viewer.film.speeds.as_mut() } else { viewer.menu.as_mut() }
    }

    /// The mouse came to a menu or left it: one that hangs goes after a while.
    pub(super) fn viewer_menu_hover(&mut self, speeds: bool, inside: bool, cx: &mut Context<Self>) {
        let Some(number) = self.viewer_hung(speeds).and_then(|menu| menu.hover(inside)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(LEAVE)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(menu) = this.viewer_hung(speeds).filter(|menu| menu.left() == number) {
                    menu.close();
                    this.viewer_wake(cx);
                }
            });
        })
        .detach();
    }

    /// Goes to the message in its chat (toMessage).
    pub(super) fn viewer_to_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, message)) = self.viewer.as_ref().map(|v| (v.shot().chat, v.shot().message))
        else {
            return;
        };
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.close_viewer(window, cx);
            this.show_message(chat, message, window, cx);
        };
        self.viewer_home(act, window, cx);
    }

    /// Shows what the chat has of this kind (showMediaOverview).
    pub(super) fn viewer_show_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let chat = viewer.shot().chat;
        let section = match (viewer.sort, viewer.shot().media.kind) {
            (Sort::Files, _) => Section::Files,
            (Sort::Gifs, _) => Section::Gifs,
            (_, MediaKind::Video) => Section::Videos,
            _ => Section::Photos,
        };
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.viewer_make_way(window, cx);
            this.open_profile(chat, cx);
            this.open_section(section, cx);
        };
        self.viewer_home(act, window, cx);
    }

    fn viewer_act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let ad = self.viewer.as_ref().and_then(Self::viewer_ad);
        self.viewer_close_menus(cx);
        let Some(viewer) = &self.viewer else { return };
        let (shot, rights) = (viewer.shot().clone(), viewer.rights());
        let (chat, id) = (shot.chat, shot.message);
        match act {
            Act::Cancel => {
                if let Some(clip) = shot.media.clip {
                    self.cancel_download(clip.file, cx);
                }
            }
            Act::ToMessage => self.viewer_to_message(window, cx),
            Act::Folder => {
                if let Some(path) = self.shot_file() {
                    crate::app::files::reveal(&path, cx);
                    if self.viewer_covers() {
                        self.close_viewer(window, cx);
                    }
                }
            }
            Act::Copy => self.copy_shot(cx),
            Act::Sticker => self.viewer_make_sticker(window, cx),
            // Those of a film are known by the film, not by its picture.
            Act::Stickers => {
                let file = shot.media.clip.map_or(shot.media.full, |clip| clip.file);
                self.viewer_stickers(file, window, cx)
            }
            Act::Moment => self.viewer_share_moment(&shot, window, cx),
            Act::Main => self.viewer_set_main(&shot, cx),
            Act::Report => self.viewer_report_photo(&shot, window, cx),
            Act::Payer | Act::Ads | Act::Bad => {
                if let Some((number, payer, _)) = ad {
                    self.viewer_ad_act(act, number, payer, window, cx);
                }
            }
            Act::Delete if id < 0 => self.viewer_ask_delete_photo(shot, window, cx),
            Act::Forward => {
                let Some(message) = self.shot_message(&shot).cloned() else { return };
                self.viewer_make_way(window, cx);
                let parcel =
                    Parcel { from: chat, messages: vec![message], nameless: false, may_hide: rights.copy, at: None };
                self.ask_forward(parcel, window, cx);
            }
            Act::Delete => {
                self.viewer_make_way(window, cx);
                self.close_viewer(window, cx);
                let choice = rights.for_self && rights.for_all;
                let dialog =
                    Dialog::Delete { chat, messages: vec![id], revoke: !rights.for_self, choice };
                self.ask(dialog, window, cx);
            }
            Act::SaveAs => self.viewer_save_as(cx),
            Act::All => self.viewer_show_all(window, cx),
        }
    }

    /// Asks where to put the file that is shown, if it may be kept (saveAs),
    /// and downloads it there if it is not here yet; the key for it is Ctrl+S.
    pub fn viewer_save_as(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.as_ref().filter(|v| self.viewer_acts(v, cx).contains(&Act::SaveAs)) else { return };
        let shot = viewer.shot();
        let (of, file) = ((shot.chat, shot.message), shot.media.clip.map_or(shot.media.full, |clip| clip.file));
        match self.shot_file() {
            Some(path) => self.save_as(path, cx),
            None => self.download_as(of, file, cx),
        }
    }

    /// The open menus: that of the picture and that of the speed of a film.
    pub(super) fn viewer_menus(
        &self,
        viewer: &Viewer,
        (vw, vh): (f32, f32),
        panel_top: f32,
        scale: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut menus = Vec::new();
        if [&viewer.menu, &viewer.film.speeds].into_iter().flatten().any(Shown::moving) {
            window.request_animation_frame();
        }
        if let Some(shown) = viewer.menu.as_ref().filter(|shown| !shown.gone()) {
            let film = viewer.shot().media.kind != MediaKind::Photo;
            let file = film || self.shot_is_file(viewer.shot());
            let acts = self.viewer_acts(viewer, cx);
            let offers = self.viewer_offers(viewer, true);
            let widest = acts
                .iter()
                .map(|act| measure(&act.look(film, file, &offers).1, 4000., FontWeight::NORMAL, window).0)
                .fold(0f32, f32::max);
            // itemPadding of menuWithIcons, between widthMin and widthMax of defaultMenu
            let size = ((54. + widest.ceil() + 17.).clamp(156., 300.), 2. * EDGE + ENTRY * acts.len() as f32);
            let entries = acts.into_iter().map(|act| {
                let (name, label) = act.look(film, file, &offers);
                entry(name, label, scale).when(shown.is_ready(), |el| {
                    el.on_click(cx.listener(move |this, _, window, cx| {
                        this.viewer_home(move |this, window, cx| this.viewer_act(act, window, cx), window, cx)
                    }))
                })
            });
            let content = div().children(entries);
            let menu = match shown.hangs {
                // In the right bottom corner of the window, over its button
                true => menu_box(shown, (vw - AROUND, vh - AROUND), size, (true, true), content),
                // Where there is room for it
                false => {
                    let (x, y) = (shown.at.x.as_f32(), shown.at.y.as_f32());
                    menu_box(shown, (x, y), size, (x + size.0 > vw, y + size.1 > vh), content)
                }
            };
            menus.push(self.viewer_hanging(menu, false, cx));
        }
        menus.extend(self.viewer_speeds(viewer, vw, panel_top, scale, window, cx));
        menus
    }

    /// Lets a menu know about the mouse, and keeps clicks in it from the picture.
    pub(super) fn viewer_hanging(&self, menu: Div, speeds: bool, cx: &Context<Self>) -> AnyElement {
        menu.id(if speeds { "speeds" } else { "menu" })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                this.viewer_menu_hover(speeds, *inside, cx)
            }))
            .into_any_element()
    }
}

/// An entry of mediaviewMenu. Its words name it: two may have the same picture.
pub(super) fn entry(name: &'static str, label: impl Into<gpui::SharedString>, scale: f32) -> gpui::Stateful<Div> {
    let label = label.into();
    div()
        .id(label.clone())
        .relative()
        .h(px(ENTRY))
        .pl(px(54.)) // itemPadding
        .pr(px(17.))
        .py(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(c("groupCallMenuBgOver")))
        .child(anim::ripple("ripple", None))
        .child(icon(name, c("mediaviewMenuFg"), scale).absolute().left(px(15.)).top(px(5.)))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_offers_what_the_picture_allows() {
        let all = (true, true, true);
        let acts = |what, how, vanishes, may| acts(what, how, vanishes, may, &Offers::default());
        // A photo of a chat that has come
        let photo = acts((true, false), (false, true, true), false, all);
        assert_eq!(photo, [Act::ToMessage, Act::Copy, Act::Forward, Act::Delete, Act::SaveAs, Act::All]);
        // A film that is still being downloaded can be stopped, or sent to another place.
        let coming = acts((true, true), (true, false, false), false, all);
        assert_eq!(coming, [Act::Cancel, Act::ToMessage, Act::Forward, Act::Delete, Act::SaveAs, Act::All]);
        // A photo that has not come has nothing to save.
        assert!(!acts((true, false), (false, false, false), false, all).contains(&Act::SaveAs));
        // A film that has come has a file to show.
        assert!(acts((true, true), (false, true, false), false, all).contains(&Act::Folder));
        assert!(!acts((true, true), (false, true, false), false, all).contains(&Act::Copy));
        // What may not be saved may not be copied either.
        let kept = acts((true, false), (false, true, true), false, (false, false, false));
        assert_eq!(kept, [Act::ToMessage, Act::All]);
        // The photo of a profile belongs to no message.
        let own = acts((false, false), (false, true, true), false, (false, false, false));
        assert_eq!(own, [Act::Copy, Act::SaveAs]);
        // A picture that disappears is only looked at.
        let gone = acts((true, false), (false, true, true), true, all);
        assert_eq!(gone, [Act::ToMessage, Act::Delete]);
        // The menu of an ad is only about it.
        let ad = Offers { ad: Some((1, String::new(), true)), ..Offers::default() };
        assert_eq!(super::acts((true, true), (false, true, true), false, all, &ad), [Act::Ads, Act::Bad]);
    }

    #[test]
    fn some_pictures_offer_more() {
        let none = (false, false, false);
        // One of the user's own photos, which is not the main one
        let own = Offers { sticker: true, main: true, delete: true, ..Offers::default() };
        let found = acts((false, false), (false, true, true), false, none, &own);
        assert_eq!(found, [Act::Copy, Act::Sticker, Act::Delete, Act::SaveAs, Act::Main]);
        // The photo of somebody else
        let other = Offers { report: true, ..Offers::default() };
        let found = acts((false, false), (false, true, true), false, none, &other);
        assert_eq!(found, [Act::Copy, Act::SaveAs, Act::Report]);
        // A film that plays can be sent from where it is.
        let film = Offers { moment: Some("0:03".into()), ..Offers::default() };
        let found = acts((true, true), (false, true, true), false, (true, true, true), &film);
        assert_eq!(found[2..5], [Act::Copy, Act::Forward, Act::Moment]);
        assert!(Act::Moment.look(true, true, &film).1.contains("0:03"));
    }
}
