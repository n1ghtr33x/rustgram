//! The bar below a story of somebody else: the field for an answer, the panel
//! with emoji, stickers and GIFs, and the button for a reaction.
//! ComposeControls as media_stories_reply.cpp makes it

use crate::{
    kit::{
        anim::{self, Shape},
        icons::icon,
        lang::t,
        shadow,
        theme::c,
    },
    media::attach::Attachment,
    messages::interact::short_count,
    stories::{
        beside::{FIELD_TOP, Place},
        story::Layer,
    },
    telegram::{
        model::{Media, ReactionKind, StickerItem},
        td::attachment_content,
        written::{Written, markdown},
    },
    ui::Rustgram,
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, Hsla, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{
    enums::{InputFile, InputMessageContent, InputMessageReplyTo},
    functions, types,
};

/// storiesAttach: a button of the bar
const BUTTON: f32 = 42.;
/// The panel is as high as the window lets it be, between these
const PANEL: (f32, f32) = (220., 480.);

/// A button of the bar
pub fn tool(id: &'static str, name: &'static str, color: Hsla, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        // A press here does not take the focus from the field.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(anim::ripple_of("ripple", Shape::Circle(17.), "groupCallMembersBgRipple"))
        .child(icon(name, color, scale))
}

/// How wide the bar below the story is: storiesControlsMinWidth
pub fn bar_width(place: &Place) -> f32 {
    (place.w + 8.).max(280.)
}

impl Rustgram {
    /// Whether the story can be answered
    pub fn story_answers(&self) -> bool {
        let Some(watching) = &self.story else { return false };
        watching.now().0 != self.me && watching.story().is_some_and(|story| story.can_reply)
    }

    /// Whether the user writes an answer
    pub fn story_writing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.story_reply.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Opens something over the story in place of what is open, or closes it.
    pub fn story_open(&mut self, layer: Layer, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        if watching.layer != layer {
            watching.layer = layer;
            cx.notify();
        }
    }

    /// Opens the panel with emoji, stickers and GIFs, or closes it.
    fn story_panel(&mut self, cx: &mut Context<Self>) {
        if self.story.as_ref().is_some_and(|watching| watching.layer == Layer::Panel) {
            return self.story_open(Layer::None, cx);
        }
        self.panel.open = false;
        self.panel_load(cx);
        self.show_group_set(cx);
        self.load_gifs(cx);
        self.load_moods(cx);
        self.panel.query.clear();
        self.panel.find.clone().update(cx, |field, cx| field.set("", cx));
        self.show_all();
        self.story_open(Layer::Panel, cx);
    }

    /// What is in the field goes to the author of the story.
    pub fn answer_story(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.story_reply.read(cx).written().trim();
        let Some(now) = self.story.as_ref().map(|watching| watching.now()).filter(|_| !text.text.is_empty()) else { return };
        // The words stay in the field until it is known that they may go.
        if !self.star_may_send(&[now.0], 1, cx, move |this, window, cx| {
            if this.story.as_ref().is_some_and(|watching| watching.now() == now) {
                this.answer_story(window, cx);
            }
        }) {
            return;
        }
        self.story_reply.update(cx, |input, cx| input.set("", cx));
        self.story_say(text, cx);
    }

    /// What was not sent waits in the field of its story.
    pub fn story_reply_keep(&mut self, story: (i64, i32), cx: &mut Context<Self>) {
        let text = self.story_reply.read(cx).written().trim();
        if !text.text.is_empty() {
            self.tales.replies.insert(story, text);
        }
        self.story_reply.update(cx, |input, cx| input.set("", cx));
    }

    /// Answers the story with words.
    pub fn story_say(&mut self, text: Written, cx: &mut Context<Self>) {
        let content = InputMessageContent::InputMessageText(types::InputMessageText {
            text: text.write(),
            link_preview_options: None,
            clear_draft: false,
        });
        self.story_send(content, text, None, cx);
    }

    /// An emoji of the panel goes into the field.
    pub fn story_emoji_put(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.story_reply.update(cx, |input, cx| input.insert(emoji, window, cx));
    }

    pub fn story_custom_put(&mut self, item: &StickerItem, cx: &mut Context<Self>) {
        self.want_marks(&[(0..0, item.custom)], cx);
        self.story_reply.update(cx, |input, cx| input.insert_custom(&item.emoji, item.custom, cx));
    }

    pub fn story_sticker(&mut self, sticker: &StickerItem, cx: &mut Context<Self>) {
        if sticker.effect != 0 && !self.may_have_status() {
            return self.notify_user(t("lng_premium_summary_about_premium_stickers").into(), cx);
        }
        let content = InputMessageContent::InputMessageSticker(types::InputMessageSticker {
            sticker: InputFile::Id(types::InputFileId { id: sticker.file }),
            thumbnail: None,
            width: sticker.width as i32,
            height: sticker.height as i32,
            emoji: sticker.emoji.clone(),
        });
        self.story_send(content, Written::default(), Some(sticker.media()), cx);
    }

    pub fn story_gif(&mut self, gif: &Media, caption: Written, cx: &mut Context<Self>) {
        let Some(file) = gif.motion else { return };
        let content = InputMessageContent::InputMessageAnimation(types::InputMessageAnimation {
            animation: InputFile::Id(types::InputFileId { id: file }),
            thumbnail: None,
            added_sticker_file_ids: Vec::new(),
            duration: gif.clip.map_or(0, |clip| clip.seconds),
            width: gif.width as i32,
            height: gif.height as i32,
            caption: Some(caption.write()),
            show_caption_above_media: false,
            has_spoiler: false,
        });
        self.story_send(content, caption, Some(gif.clone()), cx);
    }

    /// The files of the box for sending answer the story, the first of them
    /// with the words.
    // ponytail: several photos go one by one, not as an album.
    pub fn story_files(
        &mut self,
        photos: Vec<Attachment>,
        (as_files, veil): (bool, bool),
        words: Written,
        cx: &mut Context<Self>,
    ) {
        let mut words = Some(words);
        for photo in photos {
            let words = words.take().unwrap_or_default();
            let media = if self.td.is_none() { self.make_up_media(photo.clone(), as_files, veil).0 } else { None };
            let as_file = as_files || photo.plain;
            self.story_send(attachment_content(photo, as_file, Some(words.write()), veil), words, media, cx);
        }
    }

    /// Sends an answer to the story; the made-up account shows it in the chat
    /// with its author. Then the story goes on.
    pub fn story_send(
        &mut self,
        mut content: InputMessageContent,
        text: Written,
        media: Option<Media>,
        cx: &mut Context<Self>,
    ) {
        if !self.story_answers() {
            return self.notify_user(t("lng_stories_cant_reply").into(), cx);
        }
        let Some((chat, id)) = self.story.as_ref().map(|watching| watching.now()) else { return };
        let again = (content.clone(), text.clone(), media.clone());
        if !self.star_may_send(&[chat], 1, cx, move |this, _, cx| {
            if this.story.as_ref().is_some_and(|watching| watching.now() == (chat, id)) {
                let (content, text, media) = again.clone();
                this.story_send(content, text, media, cx);
            }
        }) {
            return;
        }
        if let Some(watching) = &mut self.story {
            (watching.layer, watching.leave) = (Layer::None, true);
        }
        cx.notify();
        let Some(client) = self.client() else {
            self.add_demo_message(chat, text, media, None, None);
            return self.notify_user(t("lng_stories_reply_sent").into(), cx);
        };
        let story = InputMessageReplyTo::Story(types::InputMessageReplyToStory {
            story_poster_chat_id: chat,
            story_id: id,
        });
        let options = self.how_for(chat).options();
        let typed = matches!(content, InputMessageContent::InputMessageText(_)).then_some(text);
        cx.spawn(async move |this, cx| {
            let words = match &mut content {
                InputMessageContent::InputMessageText(m) => Some(&mut m.text),
                InputMessageContent::InputMessagePhoto(m) => m.caption.as_mut(),
                InputMessageContent::InputMessageVideo(m) => m.caption.as_mut(),
                InputMessageContent::InputMessageDocument(m) => m.caption.as_mut(),
                _ => None,
            };
            if let Some(words) = words {
                markdown(words, client).await;
            }
            let sent = functions::send_message(chat, None, Some(story), options, content, client).await;
            let _ = this.update(cx, |this, cx| {
                let said = match sent {
                    Ok(_) => t("lng_stories_reply_sent").to_string(),
                    Err(error) => {
                        this.story_reply_back((chat, id), typed, cx);
                        error.message
                    }
                };
                this.notify_user(said, cx)
            });
        })
        .detach();
    }

    /// The words could not be sent and return, unless something else was written.
    fn story_reply_back(&mut self, story: (i64, i32), words: Option<Written>, cx: &mut Context<Self>) {
        let Some(words) = words else { return };
        if self.story.as_ref().is_none_or(|watching| watching.now() != story) {
            self.tales.replies.entry(story).or_insert(words);
        } else if self.story_reply.read(cx).text().is_empty() {
            self.story_reply.update(cx, |input, cx| input.put(&words, cx));
        }
    }

    /// The button for a reaction. A click gives a heart or takes the reaction
    /// back, the right button shows the others.
    fn story_like_button(&self, count: i32, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.story_reaction();
        let heart = ReactionKind::Emoji("❤".into());
        let look = match &chosen {
            None => icon("chat_input_like", c("groupCallMemberInactiveIcon"), scale).into_any_element(),
            Some(kind) if *kind == heart => icon("chat_input_liked", c("attentionButtonFg"), scale).into_any_element(),
            Some(kind) => match self.reaction_icon(kind, 24., false, scale) {
                Some(picture) => picture.into_any_element(),
                None => icon("chat_input_liked", c("attentionButtonFg"), scale).into_any_element(),
            },
        };
        let sparks = self.story.as_ref().and_then(|watching| watching.burst).filter(|(at, _)| *at == usize::MAX);
        let sparks = sparks.and_then(|(_, start)| self.story_sparks(chosen.as_ref()?, start, 24., scale));
        div()
            .id("story-like")
            .relative()
            .flex_none()
            .h(px(BUTTON))
            .min_w(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(anim::ripple_of("ripple", Shape::Circle(17.), "groupCallMembersBgRipple"))
            .child(div().relative().size(px(24.)).flex().items_center().justify_center().child(look).children(sparks))
            .when(count > 0, |el| {
                // storiesLikesText beside the heart
                let words = div().ml(px(2.)).font_weight(FontWeight::SEMIBOLD).child(short_count(count));
                el.px(px(9.)).child(words)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                let next = this.story_reaction().is_none().then(|| ReactionKind::Emoji("❤".into()));
                this.story_react(next, cx);
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(|this, _, _, cx| this.story_strip_open(cx)))
    }

    /// The bar and what is open over it
    pub fn story_bar(&self, place: &Place, window: &mut Window, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        watching.story()?;
        let wide = bar_width(place);
        let written = !self.story_reply.read(cx).text().trim().is_empty();
        let gray = c("groupCallMemberInactiveIcon");
        let seen = self.story_about().and_then(|about| about.seen.clone());
        let open = watching.layer == Layer::Panel;
        let tools = div().flex_none().flex();
        let bar = div().w_full().min_h(px(BUTTON)).flex().items_end();
        let bar = if self.story_answers() {
            // The circle of the smile is drawn by code: 20px, 1.5px line
            let circle = div().absolute().left(px(11.)).top(px(11.)).size(px(20.)).rounded_full().border(px(1.5));
            let gray = |on: bool| if on { c("groupCallActiveFg") } else { gray };
            bar.rounded(px(21.)) // storiesComposeRadius
                .bg(c("groupCallMembersBg"))
                .text_color(c("groupCallMembersFg"))
                .child(
                    tool("story-attach", "chat_input_attach", gray(false), scale).on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.pick_photos(window, cx)
                        },
                    )),
                )
                .child(
                    div()
                        .id("story-field")
                        .flex_1()
                        .min_w_0()
                        .py(px(12.))
                        .cursor_text()
                        .child(div().max_h(px(90.)).overflow_hidden().child(self.story_reply.clone()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.story_reply.focus_handle(cx), cx);
                        })),
                )
                .child(
                    tools
                        .child(
                            tool("story-smile", "chat_input_smile_face", gray(open), scale)
                                .child(circle.border_color(gray(open)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.story_panel(cx)
                                })),
                        )
                        .when(!written, |el| el.child(self.story_like_button(0, scale, cx)))
                        .when(written, |el| {
                            el.child(
                                tool("story-send", "chat_input_send_round", c("windowFgActive"), scale).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.answer_story(window, cx)
                                    }),
                                ),
                            )
                        }),
                )
        } else {
            // A channel: how many have seen it and how many like it
            let views = seen.as_ref().map(|seen| seen.views).filter(|views| *views > 0);
            let own = i32::from(self.story_reaction().is_some());
            bar.items_center()
                .child(div().flex_1().flex().items_center().text_color(gray).children(views.map(|views| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(icon("mediaview_views", gray, scale))
                        .child(short_count(views))
                })))
                .child(tools.child(self.story_like_button(seen.map_or(0, |seen| seen.liked).max(own), scale, cx)))
        };
        let left = (window.viewport_size().width.as_f32() - wide) / 2.;
        let top = place.top + place.h + FIELD_TOP;
        let panel = open.then(|| {
            let high = (top - 8. - 40.).clamp(PANEL.0.min(top), PANEL.1);
            div()
                .absolute()
                .right_0()
                .bottom(px(BUTTON + 8.))
                .w(px(345.)) // emojiPanWidth
                .h(px(high))
                .text_color(c("windowFg"))
                .rounded(px(8.))
                .shadow(shadow::layer())
                .occlude()
                .child(self.render_panel(high, scale, window, cx).right_0().bottom_0())
        });
        let strips = self.story_strips(place, wide, window, scale, cx);
        let base = div().absolute().left(px(left)).top(px(top)).w(px(wide)).occlude().child(bar).children(panel);
        Some(div().absolute().inset_0().child(base).children(strips).into_any_element())
    }
}

