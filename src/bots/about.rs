//! What a bot says about itself in a chat where nothing was said yet: its
//! picture or film, and its description. AboutView and FakeBotAboutTop.

use crate::{
    kit::{emoji, lang::t, theme::c},
    messages::rich::{self, Entity},
    telegram::{
        model::Media,
        requests, td,
    },
    ui::Rustgram,
};
use gpui::{AnyElement, Context, FontWeight, div, img, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// msgMaxWidth of the bubble, and what is free inside of it at both sides
const WIDE: f32 = 430.;
const SIDE: f32 = 13.;

#[derive(Clone, Default)]
pub(super) struct About {
    pub text: String,
    pub links: Vec<Entity>,
    pub media: Option<Media>,
}

impl Rustgram {
    /// Gets the description of a bot whose chat is empty.
    pub fn want_bot_about(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(bot) = self.chat(chat).map(|chat| chat.peer) else { return };
        if self.bots.about.contains_key(&chat) || !self.people.get(&bot).is_some_and(|person| person.bot) {
            return;
        }
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(enums::UserFullInfo::UserFullInfo(full)) = functions::get_user_full_info(bot, client).await else {
                return;
            };
            let Some(info) = full.bot_info else { return };
            // TDLib gives the bare text, and finds the links when it is asked to.
            let found = functions::get_text_entities(info.description.clone(), client).await;
            let entities = found.map_or(Vec::new(), |enums::TextEntities::TextEntities(found)| found.entities);
            let links = requests::entities(&types::FormattedText { text: info.description.clone(), entities });
            // The film goes before the picture.
            let media = match (&info.animation, &info.photo) {
                (Some(film), _) => Some(td::gif_media(film)),
                (None, Some(photo)) => td::photo_media(&photo.sizes, &photo.minithumbnail).map(|(media, _)| media),
                (None, None) => None,
            };
            let _ = this.update(cx, |this, cx| {
                let files: Vec<i32> = media.iter().flat_map(|media| [Some(media.file), media.motion]).flatten().collect();
                this.want_files(&files, cx);
                this.bots.about.insert(chat, About { text: info.description, links, media });
                cx.notify();
            });
        })
        .detach();
    }

    /// The bubble in the middle of an empty chat with a bot
    pub fn render_bot_about(&self, chat: i64, width: f32, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let about = self.bots.about.get(&chat).filter(|about| !about.text.is_empty() || about.media.is_some())?;
        let look = rich::Look {
            text: c("historyTextInFg"),
            link: c("historyLinkInFg"),
            mono: c("msgInMonoFg"),
            bar: c("msgInReplyBarColor"),
            selection: c("msgInBgSelected"),
        };
        let room = (width - 40.).min(WIDE);
        let picture = about.media.as_ref().map(|media| {
            // As wide as the bubble; a tall one is cut.
            let (w, h) = (room, (room * media.height / media.width.max(1.)).min(room));
            let moving = media.motion.and_then(|file| self.motions.show(file, self.files.get(&file)?, (w * scale, h * scale)));
            let frame = moving.map(img);
            let frame = frame.or_else(|| self.files.get(&media.file).map(|path| img(path.clone())));
            let frame = frame.or_else(|| media.preview.clone().map(img));
            div()
                .w(px(room))
                .h(px(h))
                // The picture covers its place and is larger than it.
                .overflow_hidden()
                .rounded_t(px(16.))
                .bg(c("windowBgOver"))
                .children(frame.map(|el| el.size_full().rounded_t(px(16.)).object_fit(gpui::ObjectFit::Cover)))
        });
        // No message has such a number, so its selection is its own.
        let key = (chat, i64::MIN + 1);
        let words = rich::draw(
            key,
            &about.text,
            &about.links,
            vec![],
            vec![],
            None,
            &[],
            look,
            scale,
            &self.selecting,
            &cx.weak_entity(),
        );
        let bubble = div()
            .flex_none()
            .max_w(px(room))
            .overflow_hidden()
            .rounded(px(16.)) // bubbleRadiusLarge
            .bg(c("msgInBg"))
            .text_color(c("historyTextInFg"))
            .text_size(px(rich::line_height() / 18. * 13.))
            .children(picture)
            .when(!about.text.is_empty(), |el| {
                el.child(
                    div()
                        .px(px(SIDE))
                        .py(px(9.)) // msgPadding
                        // FakeBotAboutTop with botDescSkip
                        .child(
                            div()
                                .pb(px(8.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(t("lng_bot_description"))),
                        )
                        .child(words),
                )
            });
        let middle = div().min_h_full().p(px(12.)).flex().flex_col().items_center().justify_center().child(bubble);
        let list = div().id("bot-about").size_full().overflow_y_scroll().child(middle);
        let list = crate::kit::scroll::scrolled("bot-about-scroll", list, |bar| bar.history());
        Some(div().absolute().inset_0().child(list).into_any_element())
    }
}
