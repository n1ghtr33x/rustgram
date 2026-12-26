//! Photos and videos on the whole screen. Sizes are mediaview's.

use crate::{
    kit::emoji,
    kit::icons::icon,
    telegram::model::{self, Media, MediaKind, Message, fit},
    media::playback::seek_area,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, Pixels, Point, ScrollEvent, Stateful, Window, div, img,
    prelude::*, px,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// One picture or video among those that can be leafed through.
#[derive(Clone)]
pub struct Shot {
    pub chat: i64,
    /// Negative for profile photos, which belong to no message.
    pub message: i64,
    pub title: String,
    pub date: i64,
    pub caption: String,
    pub media: Media,
    pub vanishes: bool,
}

#[derive(Clone)]
pub struct Viewer {
    shots: Vec<Shot>,
    at: usize,
    zoom: f32,
    pan: (f32, f32),
    /// Where the button was pressed, the pan at that time, and whether it moved.
    drag: Option<(Point<Pixels>, (f32, f32), bool)>,
    /// The window was not full screen before.
    restore: bool,
}

impl Viewer {
    pub fn shows(&self, chat: i64, message: i64) -> bool {
        self.shots.get(self.at).is_some_and(|s| s.chat == chat && s.message == message)
    }
}

/// Everything among the messages that can be looked at on the whole screen.
pub fn shots(chat: i64, messages: &[Message]) -> Vec<Shot> {
    let shot = |m: &Message| {
        let media = m.media.clone()?;
        let seen = matches!(media.kind, MediaKind::Photo | MediaKind::Video) && m.story.is_none();
        seen.then(|| Shot {
            chat,
            message: m.id,
            title: m.sender.clone(),
            date: m.date,
            caption: m.text.clone(),
            media,
            vanishes: m.vanishes,
        })
    };
    messages.iter().filter_map(shot).collect()
}

/// The size on the screen before zooming.
fn shown_size(media: &Media, (vw, vh): (f32, f32)) -> (f32, f32) {
    if media.clip.is_some() {
        // Videos fill the screen, photos only shrink.
        let ratio = (vw / media.width.max(1.)).min(vh / media.height.max(1.));
        (media.width * ratio, media.height * ratio)
    } else {
        fit(media.width, media.height, vw, vh)
    }
}

/// A picture moves only as far as it is larger than the window.
fn keep_inside(pan: (f32, f32), size: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let room = |size: f32, view: f32| ((size - view) / 2.).max(0.);
    let (x, y) = (room(size.0, view.0), room(size.1, view.1));
    (pan.0.clamp(-x, x), pan.1.clamp(-y, y))
}

impl Viewer {
    fn keep_inside(&mut self, window: &Window) {
        let view = window.viewport_size();
        let view = (view.width.as_f32(), view.height.as_f32());
        let (w, h) = shown_size(&self.shots[self.at].media, view);
        self.pan = keep_inside(self.pan, (w * self.zoom, h * self.zoom), view);
    }
}

/// A name that is not taken yet, as `photo (2).jpg`.
fn free_name(dir: &Path, name: &Path) -> PathBuf {
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name.extension().map(|e| format!(".{}", e.to_string_lossy()));
    let extension = extension.unwrap_or_default();
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}{extension}")),
            _ => dir.join(format!("{stem} ({n}){extension}")),
        })
        .find(|path| !path.exists())
        .expect("some number is free")
}

impl Rustgram {
    /// Shows a message of a chat, with the others of the same chat beside it.
    pub fn view_message(
        &mut self,
        chat: i64,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(story) = self.message(chat, message).and_then(|m| m.story) {
            self.watch_shared(story, window, cx);
            return;
        }
        let loaded = self.chat(chat).map(|chat| shots(chat.id, &chat.messages));
        let mut loaded = loaded.unwrap_or_default();
        // Pictures that disappear are only opened by a click on them.
        if loaded.iter().any(|shot| shot.message == message && shot.vanishes) {
            loaded.retain(|shot| shot.message == message);
        } else {
            loaded.retain(|shot| !shot.vanishes);
        }
        self.view(loaded, message, window, cx);
    }

    pub fn view(
        &mut self,
        shots: Vec<Shot>,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = shots.iter().position(|shot| shot.message == message) else { return };
        let restore = !window.is_fullscreen();
        if restore {
            crate::app::hidden::toggle_fullscreen(window);
        }
        self.menu = None;
        self.viewer = Some(Viewer { shots, at, zoom: 1., pan: (0., 0.), drag: None, restore });
        window.focus(&self.viewer_focus, cx);
        self.show_shot(cx);
    }

    pub fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.take() else { return };
        if viewer.restore && window.is_fullscreen() {
            crate::app::hidden::toggle_fullscreen(window);
        }
        self.stop_film(cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Whether the viewer shows a picture whose time is over.
    pub fn view_is_over(&self) -> bool {
        let Some(shot) = self.viewer.as_ref().map(|viewer| &viewer.shots[viewer.at]) else {
            return false;
        };
        let message = self
            .chat(shot.chat)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == shot.message));
        shot.vanishes && message.is_none_or(|message| message.media.is_none())
    }

    /// Asks for the file of the current picture, or starts the current video.
    fn show_shot(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        (viewer.zoom, viewer.pan, viewer.drag) = (1., (0., 0.), None);
        let shot = viewer.shots[viewer.at].clone();
        let goes_on =
            self.playing.borrow().as_ref().is_some_and(|p| p.plays(shot.chat, shot.message));
        if !goes_on {
            self.stop_film(cx);
        }
        match shot.media.clip {
            Some(clip) if self.files.contains_key(&clip.file) => {
                if !goes_on {
                    self.start_playing(shot.chat, shot.message, clip.file, cx);
                }
            }
            Some(clip) => {
                self.download_and(clip.file, Some((shot.chat, shot.message)), cx);
            }
            None => self.want_files(&[shot.media.full], cx),
        }
        if shot.vanishes && shot.media.clip.is_none() {
            self.mark_opened(shot.chat, shot.message, cx);
        }
        cx.notify();
    }

    fn leaf(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let Some(at) = viewer.at.checked_add_signed(step).filter(|at| *at < viewer.shots.len())
        else {
            return;
        };
        viewer.at = at;
        self.show_shot(cx);
    }

    /// Returns whether the key was meant for the viewer.
    pub fn viewer_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(viewer) = &mut self.viewer else { return false };
        match event.keystroke.key.as_str() {
            "escape" => self.close_viewer(window, cx),
            "left" => self.leaf(-1, cx),
            "right" => self.leaf(1, cx),
            "space" => self.press_shot(cx),
            "f" | "f11" => crate::app::hidden::toggle_fullscreen(window),
            "0" => (viewer.zoom, viewer.pan) = (1., (0., 0.)),
            _ => {}
        }
        cx.notify();
        true
    }

    /// Play or pause.
    fn press_shot(&mut self, cx: &mut Context<Self>) {
        let Some(shot) = self.viewer.as_ref().map(|v| v.shots[v.at].clone()) else { return };
        if let Some(clip) = shot.media.clip {
            self.press(shot.chat, shot.message, clip.file, crate::media::playback::Action::Play, cx);
        }
    }

    /// Puts the photo that is shown into the clipboard.
    pub fn copy_shot(&mut self, cx: &mut Context<Self>) {
        let Some(shot) = self.viewer.as_ref().map(|v| &v.shots[v.at]) else { return };
        if shot.vanishes || shot.media.kind != MediaKind::Photo {
            return;
        }
        match self.files.get(&shot.media.full).cloned() {
            Some(path) => self.copy_picture(path, cx),
            None => self.notify_user("Файл ещё загружается".into(), cx),
        }
    }

    /// Copies the picture or video to the downloads folder.
    fn save_shot(&mut self, cx: &mut Context<Self>) {
        let Some(shot) = self.viewer.as_ref().map(|v| &v.shots[v.at]) else { return };
        if shot.vanishes {
            return self.notify_user("Исчезающие фото и видео не сохраняются".into(), cx);
        }
        let file = shot.media.clip.map_or(shot.media.full, |clip| clip.file);
        let Some(path) = self.files.get(&file).cloned() else {
            self.notify_user("Файл ещё загружается".into(), cx);
            return;
        };
        let folder = std::env::var_os("USERPROFILE").map(|home| Path::new(&home).join("Downloads"));
        let Some(folder) = folder.filter(|folder| folder.is_dir()) else {
            cx.reveal_path(&path);
            return;
        };
        let copy = cx.background_executor().spawn(async move {
            let name = path.file_name().map(PathBuf::from).unwrap_or_else(|| "photo.jpg".into());
            fs::copy(&path, free_name(&folder, &name))
        });
        cx.spawn(async move |this, cx| {
            let text = match copy.await {
                Ok(_) => "Сохранено в папку «Загрузки»",
                Err(error) => {
                    eprintln!("viewer: {error}");
                    "Не удалось сохранить файл"
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text.into(), cx));
        })
        .detach();
    }

    pub fn render_viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let viewer = self.viewer.as_ref()?;
        let scale = window.scale_factor();
        let shot = &viewer.shots[viewer.at];
        let media = &shot.media;
        let view = window.viewport_size();
        let (vw, vh) = (view.width.as_f32(), view.height.as_f32());
        let film = media.clip.is_some();
        let (w, h) = shown_size(media, (vw, vh));
        let (w, h) = (w * viewer.zoom, h * viewer.zoom);
        let pan = keep_inside(viewer.pan, (w, h), (vw, vh));
        let (left, top) = ((vw - w) / 2. + pan.0, (vh - h) / 2. + pan.1);

        let mut playing = self.playing.borrow_mut();
        let mut player = playing.as_mut().filter(|p| p.plays(shot.chat, shot.message));
        let frame = player.as_mut().and_then(|player| {
            // No sharper than the video itself.
            let ratio = (media.width.max(1.) / (w * scale)).min(1.);
            player.resize((w * scale * ratio, h * scale * ratio));
            player.shown.clone()
        });
        let state = player.as_ref().map(|player| (player.state.clone(), player.progress()));
        drop(playing);

        let own = frame.map(img).or_else(|| {
            let path = self.files.get(&media.full).or_else(|| self.files.get(&media.file))?;
            Some(img(path.clone()))
        });
        let layer = |image: gpui::Img| {
            image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Contain)
        };
        let file = media.clip.map_or(media.full, |clip| clip.file);
        let transfer = self.progress.get(&file).filter(|_| !self.files.contains_key(&file));
        let header = match (viewer.shots.len(), film) {
            (1, _) => String::new(),
            (n, _) => format!("{} из {n}", viewer.at + 1),
        };
        let control = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .size(px(50.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .opacity(0.8)
                .hover(|s| s.opacity(1.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(icon(name, c("mediaviewControlFg"), scale))
        };
        let side = |id: &'static str, name: &'static str| {
            control(id, name).absolute().top(px(50.)).w(px(90.)).h(px(vh - 180.)) // mediaviewControlSize
        };

        let overlay = div()
            .id("viewer")
            .track_focus(&self.viewer_focus)
            .occlude()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(if film { c("mediaviewVideoBg") } else { c("mediaviewBg") })
            .text_color(c("mediaviewControlFg"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    if let Some(viewer) = &mut this.viewer {
                        viewer.drag = Some((event.position, viewer.pan, false));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(viewer) = &mut this.viewer else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    viewer.drag = None;
                } else if let Some((from, pan, moved)) = &mut viewer.drag {
                    let dx = (event.position.x - from.x).as_f32();
                    let dy = (event.position.y - from.y).as_f32();
                    if *moved || dx.abs() + dy.abs() > 6. {
                        *moved = true;
                        viewer.pan = (pan.0 + dx, pan.1 + dy);
                        viewer.keep_inside(window);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                    let drag = this.viewer.as_mut().and_then(|viewer| viewer.drag.take());
                    let Some((_, _, false)) = drag else { return };
                    let (x, y) = (event.position.x.as_f32(), event.position.y.as_f32());
                    let inside = (left..left + w).contains(&x) && (top..top + h).contains(&y);
                    if film {
                        this.press_shot(cx);
                    } else if !inside {
                        this.close_viewer(window, cx);
                    }
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let Some(viewer) = &mut this.viewer else { return };
                let turn = event.delta.pixel_delta(px(40.)).y.as_f32();
                let zoom = (viewer.zoom * (turn / 200.).exp()).clamp(1., 8.);
                // The point under the cursor stays where it is.
                let view = window.viewport_size();
                let cursor = (
                    event.position.x.as_f32() - view.width.as_f32() / 2.,
                    event.position.y.as_f32() - view.height.as_f32() / 2.,
                );
                let grown = zoom / viewer.zoom;
                viewer.pan = if zoom == 1. {
                    (0., 0.)
                } else {
                    (
                        cursor.0 - (cursor.0 - viewer.pan.0) * grown,
                        cursor.1 - (cursor.1 - viewer.pan.1) * grown,
                    )
                };
                viewer.zoom = zoom;
                viewer.keep_inside(window);
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .children(media.preview.clone().map(|preview| layer(img(preview))))
                    .children(own.map(layer)),
            )
            .children(transfer.map(|(done, total)| {
                div().absolute().left_0().right_0().top(px(vh / 2. - 14.)).flex().justify_center().child(
                    div()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(14.))
                        .bg(c("radialBg"))
                        .child(model::transferred(*done, *total)),
                )
            }))
            .when(viewer.at > 0, |el| {
                el.child(
                    side("previous", "mediaview_prev")
                        .left_0()
                        .on_click(cx.listener(|this, _, _, cx| this.leaf(-1, cx))),
                )
            })
            .when(viewer.at + 1 < viewer.shots.len(), |el| {
                el.child(
                    side("next", "mediaview_next")
                        .right_0()
                        .on_click(cx.listener(|this, _, _, cx| this.leaf(1, cx))),
                )
            })
            .child(
                control("close-viewer", "player_panel_close")
                    .absolute()
                    .top_0()
                    .right_0()
                    .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(14.)) // mediaviewTextLeft
                    .bottom(px(10.))
                    .max_w(px(((vw - 480.) / 2. - 24.).max(200.)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(header))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(emoji::text(&shot.title)),
                    )
                    .child(div().opacity(0.7).child(model::date_time(shot.date))),
            )
            .child(
                control("save", "mediaview_download")
                    .absolute()
                    .right(px(6.))
                    .bottom(px(6.))
                    .on_click(cx.listener(|this, _, _, cx| this.save_shot(cx))),
            )
            .when(!shot.caption.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(if film { 108. } else { 56. }))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px((vw * 0.7).min(700.)))
                                .max_h(px(vh * 0.3))
                                .overflow_hidden()
                                .px(px(11.)) // mediaviewCaptionPadding
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(c("mediaviewCaptionBg"))
                                .child(emoji::text(&shot.caption)),
                        ),
                )
            });
        Some(if film {
            let controls = self.controls(shot, state, (vw - 16.).min(480.), scale, cx);
            let bottom = div().absolute().left_0().right_0().bottom(px(if vw < 940. { 84. } else { 24. })).flex().justify_center();
            overlay.child(bottom.child(controls)).into_any_element()
        } else {
            overlay.into_any_element()
        })
    }

    /// The panel under a video: mediaviewControllerSize 480x72.
    fn controls(
        &self,
        shot: &Shot,
        state: Option<(crate::media::player::State, f32)>,
        panel: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .absolute()
                .top(px(4.))
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(name, c("mediaviewPlaybackIconFgOver"), scale))
        };
        let seconds = shot.media.clip.map_or(0, |clip| clip.seconds);
        let (position, total, paused, progress) = match &state {
            Some((state, progress)) => (
                state.position as i32,
                if state.duration > 0. { state.duration as i32 } else { seconds },
                state.paused,
                *progress,
            ),
            None => (0, seconds, true, 0.),
        };
        let play = if paused { "player_player_play_big" } else { "player_player_pause_big" };
        let volume = if self.muted { "player_player_volume_off" } else { "player_player_volume_on" };
        let label = || {
            div().absolute().top(px(44.)).text_size(px(12.)).text_color(c("mediaviewPlaybackProgressFg"))
        };
        let width = panel - 120.;
        div()
            .id("controls")
            .relative()
            .w(px(panel))
            .h(px(72.))
            .rounded(px(9.)) // mediaviewControllerRadius
            .bg(c("mediaviewSaveMsgBg"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                button("sound", volume)
                    .left(px(6.))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute_player(cx))),
            )
            .child(
                button("play", play)
                    .left(px(panel / 2. - 18.))
                    .on_click(cx.listener(|this, _, _, cx| this.press_shot(cx))),
            )
            .child(
                button("fullscreen", "player_player_fullscreen").right(px(8.)).on_click(
                    cx.listener(|_, _, window, _| crate::app::hidden::toggle_fullscreen(window)),
                ),
            )
            .child(label().left(px(12.)).child(model::duration(position)))
            .child(label().right(px(12.)).child(model::duration(total)))
            .child(
                div()
                    .absolute()
                    .left(px(60.))
                    .top(px(45.))
                    .w(px(width))
                    .h(px(16.))
                    .child(line(width, c("mediaviewPlaybackInactiveOver")))
                    .child(line(width * progress, c("mediaviewPlaybackActiveOver")))
                    .when(state.is_some(), |el| {
                        el.child(seek_area(shot.message, &self.playing))
                    }),
            )
    }
}

fn line(width: f32, color: gpui::Hsla) -> Div {
    div().absolute().left_0().top(px(6.)).h(px(4.)).w(px(width)).rounded(px(2.)).bg(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_files_never_replace_others() {
        let dir = std::env::temp_dir().join(format!("rustgram-save-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let name = Path::new("a b.jpg");
        assert_eq!(free_name(&dir, name), dir.join("a b.jpg"));
        fs::write(dir.join("a b.jpg"), b"x").unwrap();
        assert_eq!(free_name(&dir, name), dir.join("a b (2).jpg"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pictures_move_only_when_larger_than_the_window() {
        let view = (1000., 800.);
        assert_eq!(keep_inside((300., -200.), (400., 700.), view), (0., 0.));
        // Taller but not wider: only up and down, and never past the edge.
        assert_eq!(keep_inside((300., -200.), (900., 1000.), view), (0., -100.));
        assert_eq!(keep_inside((300., -50.), (2000., 1000.), view), (300., -50.));
    }

    #[test]
    fn only_photos_and_videos_are_leafed_through() {
        let chats = model::demo();
        let found = shots(3, &chats[0].messages);
        assert_eq!(found.len(), 2);
        assert!(found[1].media.clip.is_some());
        // Only the album: everything else there plays in the chat.
        assert_eq!(shots(13, &chats[2].messages).len(), 5);
    }
}
