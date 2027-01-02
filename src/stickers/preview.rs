//! A sticker or a GIF shown large over the window while the mouse holds it:
//! MediaPreviewWidget. Whatever is held in the panel waits here.

use crate::{
    kit::{anim, emoji, theme::c},
    telegram::model::{Media, MediaKind, StickerItem, fit},
    ui::{Rustgram, title_height},
};
use gpui::{AnyElement, Context, Window, anchored, deferred, div, img, point, prelude::*, px};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{Emojis, InputFile},
    functions, types,
};

/// QApplication::startDragTime and kColorPickerDelay
const HOLD: Duration = Duration::from_millis(500);
const SIDE: f32 = 224.; // maxStickerSize
/// stickerPreviewDuration
const FADE: u64 = 150;
/// kStickerPreviewEmojiLimit
const MOST: usize = 10;

/// What is shown large
#[derive(Clone)]
pub struct Look {
    media: Media,
    /// The picture that is there before the whole one
    small: i32,
    emoji: Vec<u16>,
}

impl Look {
    pub fn sticker(item: &StickerItem) -> Self {
        let emoji = emoji::isolated(&item.emoji).unwrap_or_default();
        Self { media: item.media(), small: item.thumbnail, emoji }
    }

    pub fn gif(gif: &Media) -> Self {
        Self { media: gif.clone(), small: gif.file, emoji: Vec::new() }
    }

    fn key(&self) -> i32 {
        self.media.motion.unwrap_or(self.media.file)
    }
}

#[derive(Default)]
pub struct Holding {
    /// How many times something was pressed or let go: only the last one counts.
    number: u64,
    shown: Option<Look>,
    /// The mouse lets go of what was shown, and does not press it.
    looked: bool,
    ghost: RefCell<anim::Ghost<Look>>,
}

impl Rustgram {
    /// Something is pressed. `then` comes if the mouse stays there.
    pub fn panel_hold(&mut self, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        self.panel.holding.number += 1;
        self.panel.holding.looked = false;
        let number = self.panel.holding.number;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            let _ = this.update(cx, |this, cx| {
                if this.panel.holding.number == number {
                    then(this, cx);
                }
            });
        })
        .detach();
    }

    /// The mouse lets go, wherever it is.
    pub fn panel_release(&mut self, cx: &mut Context<Self>) {
        self.panel.holding.number += 1;
        if self.panel.holding.shown.take().is_some() {
            cx.notify();
        }
        self.skin_release(cx);
    }

    /// Whether the click that comes now only ends a look
    pub fn panel_looked(&mut self) -> bool {
        std::mem::take(&mut self.panel.holding.looked)
    }

    /// The mouse has come to another one while it holds a look.
    pub fn panel_look_at(&mut self, look: &Look, cx: &mut Context<Self>) {
        if self.panel.holding.shown.as_ref().is_some_and(|shown| shown.key() != look.key()) {
            self.panel_look(look.clone(), cx);
        }
    }

    pub fn panel_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.want_files(&[look.media.file, look.small, look.media.motion.unwrap_or(0)], cx);
        let (key, sticker) = (look.key(), look.media.kind == MediaKind::Sticker);
        self.panel.holding.shown = Some(look);
        self.panel.holding.looked = true;
        cx.notify();
        let Some(client) = self.client().filter(|_| sticker) else { return };
        // getEmojiListFromSet: all that it stands for
        cx.spawn(async move |this, cx| {
            let file = InputFile::Id(types::InputFileId { id: key });
            let Ok(Emojis::Emojis(found)) = functions::get_sticker_emojis(file, client).await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(look) = this.panel.holding.shown.as_mut().filter(|look| look.key() == key) {
                    let found = found.emojis.iter().filter_map(|emoji| Some(emoji::isolated(emoji)?[0]));
                    look.emoji = found.take(MOST).collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The look, over everything in the window but its title
    pub fn panel_look_layer(&self, window: &mut Window) -> Option<AnyElement> {
        let holding = &self.panel.holding;
        let last = holding.ghost.borrow_mut().step_for(holding.shown.as_ref(), Instant::now(), FADE);
        let seen = last.as_ref().map(|(_, seen)| *seen);
        if seen.is_some() {
            window.request_animation_frame();
        }
        let look = last.map(|(look, _)| look).or_else(|| holding.shown.clone())?;
        let media = &look.media;
        let side = if media.kind == MediaKind::Sticker { SIDE } else { SIDE * 2. };
        let (w, h) = fit(media.width, media.height, side, side);
        let scale = window.scale_factor();
        let frame = media
            .motion
            .and_then(|file| self.motions.show(file, self.files.get(&file)?, (w * scale, h * scale)))
            .map(img)
            .or_else(|| self.files.get(&media.file).map(|path| img(path.clone())))
            .or_else(|| self.files.get(&look.small).map(|path| img(path.clone())))
            .or_else(|| media.preview.clone().map(img));
        const EMOJI: f32 = 24.;
        let view = window.viewport_size();
        let body = div()
            .relative()
            .w(view.width)
            .h(view.height - px(title_height()))
            .bg(c("stickerPreviewBg"))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .children(frame.map(|frame| frame.size_full()))
                    .child(
                        div()
                            .absolute()
                            .top(px(-2. * EMOJI))
                            .left(px(-view.width.as_f32()))
                            .right(px(-view.width.as_f32()))
                            .flex()
                            .justify_center()
                            .gap(px(5.)) // stickerEmojiSkip
                            .children(look.emoji.iter().map(|index| emoji::picture(*index, EMOJI, scale))),
                    ),
            );
        let shown = || anim::show_as("look-in", FADE, anim::linear, body, |el, t| el.opacity(t));
        let shown = anim::with_seen(seen, shown);
        // It hears no mouse: what lies below tells what the mouse has come to.
        Some(deferred(anchored().position(point(px(0.), px(title_height()))).child(shown)).with_priority(2).into_any_element())
    }
}
