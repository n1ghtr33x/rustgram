//! The words under a story. Long ones are folded to two lines, and the whole
//! of them slides up over the story: refreshCaptionGeometry of
//! media_view_overlay_widget.cpp and media_stories_caption_full_view.cpp.

use crate::{
    kit::{anim, lang::t, theme::c},
    messages::rich::{self, Kind},
    stories::{beside::RADIUS, story::Watching},
    telegram::{
        model::{Reaction, ReactionKind},
        written::Written,
    },
    ui::{Rustgram, measure},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};

/// kMaxShownCaptionLines and kCollapsedCaptionLines
const MOST_LINES: usize = 4;
const FOLDED_LINES: usize = 2;
/// mediaviewCaptionPadding
const SIDE: f32 = 11.;
const SKIP: f32 = 6.;
/// storiesShadowTop and storiesShadowBottom: the height and the darkest place
const SHADOW: f32 = 70.;
const DARK: f32 = 88. / 255.;
/// kFullContentFade
const FADE: f32 = 0.6;

/// The end of the text that is shown before the words "Show more": the
/// longest that `fits`, at the end of a letter.
fn cut(text: &str, fits: impl Fn(&str) -> bool) -> usize {
    // No more than this can be in two lines.
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).take(400).collect();
    let count = ends.partition_point(|end| fits(&text[..*end]));
    text[..ends[count.saturating_sub(1)]].trim_end().len()
}

/// The words of the made-up stories. One is longer than the window.
pub fn demo(id: i32) -> Written {
    let entity = |text: &str, part: &str, kind| {
        let start = text.find(part).expect("part of the text");
        rich::Entity { range: start..start + part.len(), kind }
    };
    match id {
        4 => {
            let start = "Дневник похода. День первый: вышли рано, на перевале туман, тропа мокрая. Подробности на example.com";
            let day = "\n\nДальше шли вдоль реки, дважды переходили её вброд, а к вечеру поставили палатки у старой мельницы.";
            let text = format!("{start}{}", day.repeat(14));
            let entities = vec![
                entity(&text, "Дневник похода.", Kind::Bold),
                entity(&text, "example.com", Kind::Link(rich::Link::Url("example.com".into()))),
            ];
            Written { text, entities }
        }
        id if id % 2 == 0 => Written::from("Проверяю видео 🎬".to_string()),
        _ => Written::from("Закат 🌅".to_string()),
    }
}

/// Whether the words can be unfolded, and the height of what is shown first
struct Folded {
    long: bool,
    tall: f32,
}

impl Rustgram {
    /// Whether the whole caption is there, and shows or hides it.
    pub fn story_unfold(&mut self, full: bool, cx: &mut Context<Self>) {
        if let Some(watching) = &mut self.story {
            watching.full = full;
            cx.notify();
        }
    }

    /// Asks for the emoji in a caption.
    pub fn story_emoji(&mut self, caption: &Written, cx: &mut Context<Self>) {
        let custom = caption.entities.iter().filter_map(|entity| match entity.kind {
            Kind::Custom(id) => Some(Reaction { kind: ReactionKind::Custom(id), count: 1, chosen: false }),
            _ => None,
        });
        let custom: Vec<Reaction> = custom.collect();
        self.want_custom(&custom, cx);
    }

    /// The shadows of a story, the words below, and what makes it dark while
    /// they are read or an answer is written. `head` is how much of the story
    /// its header takes.
    pub fn story_words(
        &self,
        watching: &Watching,
        (w, h, head): (f32, f32, f32),
        writing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let key = watching.message();
        let words = watching.words();
        let line = rich::line_height();
        let room = w - 2. * SIDE;
        let size = |text: &str| rich::measure(key, text, &words.entities, room, &self.selecting, window);
        let whole = size(&words.text);
        let tall = whole.lines as f32 * line + whole.extra;
        let long = whole.lines > MOST_LINES;
        let folded = Folded { long, tall: if long { FOLDED_LINES as f32 * line } else { tall } };
        let more = measure(t("lng_stories_show_more"), 4000., FontWeight::SEMIBOLD, window).0.ceil();

        // The shadow begins a line above the words and goes on as it ends.
        let below = (!words.text.is_empty()).then_some(folded.tall + 2. * SKIP + line);
        let faded = f32::from(writing || watching.full);
        let shades = div().absolute().inset_0().rounded(px(RADIUS)).overflow_hidden();
        let shades = anim::follow(
            // A new story is never dark at once.
            ("story-fade", key.1 as u64),
            [faded],
            anim::FADE_WRAP_DURATION,
            shades,
            move |el: Div, [faded]| {
                let dark = gpui::black().opacity(DARK * (1. - faded));
                let shade = |angle| {
                    let clear = linear_color_stop(gpui::black().opacity(0.), 0.);
                    div().absolute().left_0().right_0().h(px(SHADOW)).bg(linear_gradient(
                        angle,
                        clear,
                        linear_color_stop(dark, 1.),
                    ))
                };
                el.when(head > 0., |el| el.child(shade(0.).top_0()))
                    .children(below.map(|below| shade(180.).bottom(px(below - SHADOW))))
                    .children(below.filter(|below| *below > SHADOW).map(|below| {
                        div().absolute().left_0().right_0().bottom_0().h(px(below - SHADOW)).bg(dark)
                    }))
                    .child(div().absolute().inset_0().bg(gpui::black().opacity(FADE * faded)))
            },
        );
        if words.text.is_empty() {
            return [shades.into_any_element(), div().into_any_element()];
        }

        let scale = window.scale_factor();
        let look = rich::Look {
            text: c("mediaviewCaptionFg"),
            link: c("mediaviewTextLinkFg"),
            mono: c("mediaviewCaptionFg"),
            bar: c("mediaviewCaptionFg"),
            selection: c("mediaviewCaptionFg").opacity(0.3),
        };
        let draw = |words: &Written, cx: &mut Context<Self>| {
            let pictures = words.entities.iter().filter_map(|entity| {
                let Kind::Custom(id) = entity.kind else { return None };
                let file = self.custom.get(&id)?.media.as_ref()?.motion?;
                let frame = self.motions.show(file, self.files.get(&file)?, (18. * scale, 18. * scale))?;
                Some((entity.range.clone(), frame))
            });
            let (pictures, view) = (pictures.collect(), cx.weak_entity());
            rich::draw(key, &words.text, &words.entities, pictures, vec![], None, &whole.long, look, scale, &self.selecting, &view)
        };
        let full = watching.full;
        let first = long.then(|| {
            // storiesShowMorePadding beside the words "Show more"
            let free = room - (more + 2. * 6. - SIDE);
            let end = cut(&words.text, |start| {
                let room = size(&format!("{}…", start.trim_end()));
                room.lines < FOLDED_LINES || room.lines == FOLDED_LINES && room.last <= free
            });
            let mut first = words.part(&(0..end));
            first.text.push('…');
            first
        });
        let first = draw(first.as_ref().unwrap_or(&words), cx);
        let all = long.then(|| draw(&words, cx));
        let unfold = cx.listener(|this, _, _, cx| this.story_unfold(true, cx));
        let fold = cx.listener(move |this, _, _, cx| {
            // A text that was marked with the mouse stays.
            let marked = this.selecting.borrow();
            if marked.key() != key || marked.picked_range(key, &this.story_text()).is_none() {
                drop(marked);
                this.story_unfold(false, cx);
            }
        });
        let place = div()
            .id(("story-words", key.1 as u64))
            // A click on the words does not leaf to another story.
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .text_color(c("mediaviewCaptionFg"))
            .when(full, |el| el.on_click(fold));
        let outer = h - head;
        let words = anim::follow(
            ("story-unfold", key.1 as u64),
            [f32::from(full)],
            anim::FADE_WRAP_DURATION,
            place,
            move |el: Stateful<Div>, [shown]| {
                let shown = anim::sine_in_out(shown);
                let pad = |el: Div| el.px(px(SIDE)).pt(px(SKIP));
                let small = folded.tall + 2. * SKIP;
                let Some(all) = all.filter(|_| shown > 0.) else {
                    return el.h(px(small)).child(pad(div()).child(first)).when(folded.long, |el| {
                        el.child(
                            div()
                                .id("story-more")
                                .absolute()
                                .right(px(6.)) // storiesShowMorePadding
                                .bottom(px(SKIP))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(px(line))
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .child(t("lng_stories_show_more"))
                                .on_click(unfold),
                        )
                    });
                };
                let large = (tall + 2. * SKIP + line).min(outer);
                // A click above the words folds them too.
                let above = if shown >= 1. { outer - large } else { 0. };
                el.h(px(small + (large - small) * shown + above)).pt(px(above)).child(
                    div()
                        .id("story-words-all")
                        .size_full()
                        .overflow_y_scroll()
                        .child(pad(div()).pb(px(SKIP + line * shown)).child(all)),
                )
            },
        );
        [shades.into_any_element(), words.into_any_element()]
    }

    fn story_text(&self) -> String {
        self.story.as_ref().map(|watching| watching.words().text).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_caption_is_cut_at_a_letter() {
        // Ten letters fit.
        let fits = |text: &str| text.chars().count() <= 10;
        let text = "Дневник похода и ещё много слов";
        assert_eq!(&text[..cut(text, fits)], "Дневник по");
        // Not after a space
        assert_eq!(&text[..cut(text, |text| text.chars().count() <= 8)], "Дневник");
        assert_eq!(cut(text, |_| false), 0);
        // The long one of the example has its marks where they belong.
        let long = demo(4);
        assert_eq!(&long.text[long.entities[1].range.clone()], "example.com");
    }
}
