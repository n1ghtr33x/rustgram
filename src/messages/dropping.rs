//! Files held over a chat: the places to drop them at, as photos or as they
//! are. history_drag_area.cpp.

use crate::{
    kit::{anim, icons::icon, lang::t, theme::c},
    media::attach::Source,
    ui::Rustgram,
};
use gpui::{
    Bounds, Context, Div, DragMoveEvent, ExternalPaths, FontWeight, Pixels, Point, Window, canvas, div, prelude::*, px,
};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc};

/// dragMargin above and below, and dragPadding beside, above and below
const MARGIN: f32 = 10.;
const PADDING: (f32, f32) = (20., 10.);
/// dragHeight, dragIconSkip and the side of the icons
const HEIGHT: f32 = 72.;
const ICON: f32 = 64. + 4.;
/// DragArea::MinimalHeight with the icon: the line of dragSubfont is 26 high
const LEAST: f32 = HEIGHT + 2. * (26. + PADDING.1) + ICON;
/// Images::kReadBytesLimit
const PHOTO: u64 = 64 << 20;

/// MimeDataState: Files, PhotoFiles and MediaFiles.
/// ponytail: no archives, because nothing here packs files into one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Files,
    Photos,
    Media,
}

#[derive(Default)]
pub struct Dropping {
    /// Whether what is held has been looked at
    known: bool,
    /// What it is, also while the places for it leave
    held: Option<Held>,
    shown: bool,
    at: Point<Pixels>,
    /// The chat with its bars, or the box
    room: Rc<Cell<Bounds<Pixels>>>,
}

/// ComputeMimeDataState. A folder cannot be sent.
fn told(paths: &[PathBuf]) -> Option<Held> {
    let mut held = Held::Photos;
    for path in paths {
        let known = fs::metadata(path).ok().filter(|known| !known.is_dir())?;
        let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        held = match end.as_str() {
            "jpg" | "jpeg" | "png" | "webp" | "bmp" if held == Held::Photos && known.len() <= PHOTO => Held::Photos,
            "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" | "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi"
                if held != Held::Files =>
            {
                Held::Media
            }
            _ => Held::Files,
        };
    }
    (!paths.is_empty()).then_some(held)
}

/// documentHeight: the share of the place for files as they are.
fn upper(full: f32) -> f32 {
    if full / 3. < LEAST { full / 2. } else { full / 3. }
}

impl Rustgram {
    /// Files are moved over the open chat, or over the box with those that are
    /// about to be sent.
    pub fn files_held(&mut self, boxed: bool, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        if boxed == self.photos.is_empty() {
            return;
        }
        let free = !crate::app::carry_out::own()
            && self.can_write()
            && self.dialog.is_none()
            && !self.viewer_covers()
            && self.editor_focus(cx).is_none();
        let dropping = &mut *self.bar.shown.dropping.borrow_mut();
        if !std::mem::replace(&mut dropping.known, true) {
            dropping.held = free.then(|| told(event.drag(cx).paths())).flatten();
        }
        dropping.room.set(event.bounds);
        dropping.at = event.event.position;
        let was = std::mem::replace(
            &mut dropping.shown,
            dropping.held.is_some() && event.bounds.contains(&event.event.position),
        );
        if was || dropping.shown {
            cx.notify();
        }
    }

    /// Where the box is that takes more files
    pub fn dropping_room(&self) -> impl IntoElement + use<> {
        let room = self.bar.shown.dropping.borrow().room.clone();
        canvas(move |bounds, _, _| room.set(bounds), |_, _, _, _| {}).absolute().size_full()
    }

    /// The places over the chat. They come and go in boxDuration, and the one
    /// under the mouse takes the colour of what answers. The box, which has no
    /// window at hand, has only one place, for the way that is chosen in it:
    /// SendFilesBox::setupDragArea.
    pub fn dropping_layer(&self, window: Option<&Window>, scale: f32, cx: &mut Context<Self>) -> Div {
        let dropping = &mut *self.bar.shown.dropping.borrow_mut();
        let boxed = window.is_none();
        // `--drag`: the mouse over the chat holds two photos.
        if self.td.is_none() && std::env::args().any(|arg| arg == "--drag") {
            if let Some(window) = window {
                if self.photos.is_empty() {
                    let spot = self.list.viewport_bounds();
                    let top = px(crate::ui::title_height());
                    let room = gpui::size(spot.size.width, window.viewport_size().height - top);
                    dropping.room.set(Bounds::new(gpui::point(spot.left(), top), room));
                }
                dropping.at = window.mouse_position();
                window.request_animation_frame();
            }
            (dropping.held, dropping.shown) = (Some(Held::Photos), dropping.room.get().contains(&dropping.at));
        } else if !cx.has_active_drag() {
            (dropping.known, dropping.shown) = (false, false);
        }
        if boxed == self.photos.is_empty() {
            return div();
        }
        // The places are always there, so that they can come from nothing.
        let held = dropping.held.unwrap_or(Held::Files);
        let room = dropping.room.get();
        let (shown, at, room) = (dropping.shown, dropping.at - room.origin, room.size);
        let full = room.height.as_f32() - 2. * MARGIN;
        let plain = held == Held::Files || boxed && self.as_files;
        let first = if plain { full } else if boxed { 0. } else { upper(full) };
        let words = match held {
            _ if boxed && !plain => [("lng_drag_images_here", "lng_drag_to_send_quick"); 2],
            Held::Photos if !plain => [
                ("lng_drag_images_here", "lng_drag_to_send_no_compression"),
                ("lng_drag_photos_here", "lng_drag_to_send_quick"),
            ],
            Held::Media if !plain => [
                ("lng_drag_files_here", "lng_drag_to_send_files"),
                ("lng_drag_media_here", "lng_drag_to_send_media"),
            ],
            _ => [("lng_drag_files_here", "lng_drag_to_send_files"); 2],
        };
        let places = [(MARGIN, first, true), (MARGIN + first, full - first, false)];
        let areas = places
            .into_iter()
            .zip(words)
            .map(|((top, height, files), (text, more))| {
                let width = room.width.as_f32() - 2. * PADDING.0;
                let inner = Bounds::new(
                    gpui::point(px(PADDING.0), px(top + PADDING.1)),
                    gpui::size(px(width), px(height - 2. * PADDING.1)),
                );
                let line = |high: f32, size: f32, words: &str| {
                    div()
                        .h(px(high))
                        .text_size(px(size))
                        .line_height(px(high))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words.to_string())
                };
                let place = div()
                    .id(("drop", u64::from(files)))
                    .absolute()
                    .left(inner.left())
                    .top(inner.top())
                    .w(inner.size.width)
                    .h(inner.size.height)
                    .rounded(px(8.)) // boxRadius
                    .bg(c("boxBg"))
                    .shadow(crate::kit::shadow::layer())
                    .occlude()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                        cx.stop_propagation();
                        let sources = paths.paths().iter().cloned().map(Source::File).collect();
                        this.attach(sources, window, cx);
                        // The box that opens has the same choice in it.
                        if !boxed {
                            this.as_files = files;
                        }
                        cx.notify();
                    }));
                let name = if files { "local_storage_documents" } else { "local_storage_photos" };
                let shown = shown && height > 0.;
                let look = [f32::from(shown), f32::from(shown && inner.contains(&at))];
                anim::follow(("drop-in", u64::from(files)), look, anim::BOX_DURATION, place, move |el, [seen, over]| {
                    // A place takes files as soon as it is wanted, before it is seen.
                    if seen <= 0. && !shown {
                        return el.invisible().size(px(0.));
                    }
                    let color = anim::mix(c("windowSubTextFg"), c("windowActiveTextFg"), over);
                    el.opacity(seen)
                        .text_color(color)
                        .when(height >= LEAST, |el| el.child(icon(name, color, scale).mb(px(4.))))
                        // dragFont and dragSubfont; the box has no room for the first
                        .child(line(HEIGHT - 26., if boxed { 20. } else { 27. }, t(text)))
                        .child(line(26., if boxed { 16. } else { 19. }, t(more)))
                })
            });
        div().absolute().inset_0().children(areas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_told_apart_by_what_can_be_seen() {
        let dir = std::env::temp_dir().join(format!("rustgram-drop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            fs::write(dir.join(name), b"1").unwrap();
            dir.join(name)
        };
        let (photo, film, text) = (file("a.JPG"), file("b.mp4"), file("c.txt"));
        assert_eq!(told(&[photo.clone()]), Some(Held::Photos));
        assert_eq!(told(&[film.clone(), photo.clone()]), Some(Held::Media));
        assert_eq!(told(&[photo.clone(), text]), Some(Held::Files));
        // Neither a folder nor what is not there
        assert_eq!([told(&[photo, dir.clone()]), told(&[dir.join("d.png")]), told(&[])], [None; 3]);
        fs::remove_dir_all(dir).unwrap();
        // The two places are equal until the upper third has room for its icon.
        assert_eq!([upper(600.), upper(900.)], [300., 300.]);
    }
}
