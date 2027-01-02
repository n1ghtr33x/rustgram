//! Reactions: what stands under a message, the strip over its menu, and the
//! way of a chosen one to its place.

use crate::{
    app::keys::Keys,
    kit::{anim, emoji, icons::icon, theme::c},
    messages::interact::short_count,
    telegram::model::{Chat, ChatKind, Message, Reaction, ReactionKind},
    ui::{Menu, RowContext, Rustgram, avatar, custom_picture},
};
use gpui::{
    AnyElement, Bounds, Context, Corners, Div, EntityId, FontWeight, Hsla, Img, Pixels, Point, RenderImage,
    ScrollHandle, Size, Stateful, Window, canvas, deferred, div, img, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{AvailableReactions, EmojiReaction, ReactionType},
    functions,
};

/// reactionInlineSize, and reactionInlinePadding (5, 2, 7, 2) around it
const INLINE: f32 = 18.;
const CHIP: f32 = 22.;
const LEFT: f32 = 5.;
const RIGHT: f32 = 7.;
const SKIP: f32 = 3.; // reactionInlineSkip
const BETWEEN: f32 = 4.; // reactionInlineBetween
/// reactionInlineInBubbleLeft: how far they stand out of the text of a bubble
pub const INSET: f32 = 3.;
/// reactionInlineUserpics: size and shift
const FACE: f32 = 20.;
const FACE_SHIFT: f32 = 7.;

/// kFlyDuration, and how high the way goes over both of its ends: reactionFlyUp
const FLY: u64 = 300;
const FLY_UP: f32 = 50.;
/// The side of the picture of an emoji that flies: it is as large as the
/// chosen one of the strip.
const FLYING: f32 = 32.;
/// reactionInlineImage twice: the side of the animation around a reaction
const AROUND: f32 = 64.;

/// A person beside a reaction
#[derive(Clone)]
pub struct Face {
    pub id: i64,
    pub name: String,
    pub photo: Option<PathBuf>,
}

/// InlineListDataFromMessage: the people whose photos stand in place of the
/// count of each reaction. In a chat with one person all of them are known:
/// `pair` is that person and the user. Elsewhere there are no more than three
/// of them for the whole message (kMaxRecentUserpics), or else only counts.
pub fn whose(message: &Message, pair: Option<&[Face; 2]>, faces: &HashMap<i64, Face>) -> Vec<Vec<Face>> {
    if let Some([other, me]) = pair {
        let whose = |reaction: &Reaction| {
            let other = (!reaction.chosen || reaction.count > 1).then_some(other);
            other.into_iter().chain(reaction.chosen.then_some(me)).cloned().collect()
        };
        return message.reactions.iter().map(whose).collect();
    }
    let all = |reaction: &Reaction| {
        let (_, given) = message.given.iter().find(|(kind, _)| *kind == reaction.kind)?;
        let known: Vec<Face> = given.iter().filter_map(|id| faces.get(id).cloned()).collect();
        (known.len() == reaction.count as usize).then_some(known)
    };
    let few = message.reactions.iter().map(|reaction| reaction.count).sum::<i32>() <= 3;
    let shown = message.reactions.iter().map(all).collect::<Option<Vec<_>>>();
    shown.filter(|_| few).unwrap_or_else(|| vec![Vec::new(); message.reactions.len()])
}

/// GenerateUserpicsInRow: the first photo lies on the second, with a line
/// around it in the colour of what is under both. `size` is that of a photo
/// and how far the next one is under it.
pub fn photos(faces: &[Face], (size, shift): (f32, f32), ground: Hsla) -> Div {
    let many = faces.len() as f32 - 1.;
    let row = div().relative().flex_none().h(px(size)).w(px(size + many * (size - shift)));
    row.children(faces.iter().enumerate().rev().map(|(at, face)| {
        div()
            .absolute()
            .left(px(at as f32 * (size - shift) - 1.))
            .top(px(-1.))
            .p(px(1.))
            .rounded_full()
            .when(at + 1 < faces.len(), |el| el.bg(ground))
            .child(avatar(face.id, &face.name, face.photo.as_ref(), size))
    }))
}

type Measure<'a> = &'a dyn Fn(&str, FontWeight) -> f32;

/// How reactions share the lines: the width of each and whose they are, and
/// the height and the width of the last line of all.
pub struct Chips {
    widths: Vec<f32>,
    faces: Vec<Vec<Face>>,
    pub width: f32,
    pub last: f32,
    pub height: f32,
}

pub fn lay_chips(reactions: &[Reaction], faces: Vec<Vec<Face>>, max: f32, measure: Measure) -> Chips {
    let mut chips = Chips { widths: Vec::new(), faces, width: 0., last: 0., height: 0. };
    for (reaction, faces) in reactions.iter().zip(&chips.faces) {
        let width = LEFT + INLINE + match faces.len() {
            0 => SKIP + measure(&short_count(reaction.count), FontWeight::SEMIBOLD) + RIGHT,
            // reactionInlineUserpicsPadding is 1 on every side.
            faces => 2. + FACE + (faces - 1) as f32 * (FACE - FACE_SHIFT),
        };
        if chips.last > 0. && chips.last + BETWEEN + width <= max {
            chips.last += BETWEEN + width;
        } else {
            chips.last = width;
            chips.height += CHIP + if chips.height > 0. { BETWEEN } else { 0. };
        }
        chips.width = chips.width.max(chips.last);
        chips.widths.push(width);
    }
    chips
}

/// What the reactions lie on
#[derive(Clone, Copy)]
pub enum Ground {
    /// The bubble of a message: whether it is the user's, whether it is chosen,
    /// and its colour
    Bubble { out: bool, chosen: bool, bg: Hsla },
    Wall,
}

impl Ground {
    /// InlineList::paint: the colour of a reaction and of its words.
    fn colors(self, mine: bool) -> (Hsla, Hsla) {
        let Self::Bubble { out, chosen, .. } = self else {
            let (bg, fg) = (crate::kit::backdrop::service_bg(), c("msgServiceFg"));
            // AdaptChosenServiceFg
            return if mine { (fg, Hsla { a: bg.a.max(192. / 255.), ..bg }) } else { (bg, fg) };
        };
        let (bg, icon, text) = match (out, chosen) {
            (false, false) => ("msgFileInBg", "historyFileInIconFg", "msgInServiceFg"),
            (false, true) => ("msgFileInBgSelected", "historyFileInIconFgSelected", "msgInServiceFgSelected"),
            (true, false) => ("msgFileOutBg", "historyFileOutIconFg", "msgOutServiceFg"),
            (true, true) => ("msgFileOutBgSelected", "historyFileOutIconFgSelected", "msgOutServiceFgSelected"),
        };
        if mine {
            return (c(bg), c(icon));
        }
        // kInNonChosenOpacity and kOutNonChosenOpacity
        (c(bg).opacity(if out { 0.18 } else { 0.12 }), c(text))
    }
}

/// The reactions to a message.
pub fn chips(
    message: &Message,
    laid: &Chips,
    max: f32,
    ground: Ground,
    context: &RowContext,
) -> Div {
    let (chat, id) = (context.chat, message.id);
    let sizes = laid.widths.iter().zip(&laid.faces);
    let items = message.reactions.iter().zip(sizes).enumerate().map(|(i, (reaction, (width, faces)))| {
        let (kind, view) = (reaction.kind.clone(), context.view.clone());
        let (tag, menu) = (kind.clone(), view.clone());
        let burst = context.burst.as_ref().filter(|burst| {
            (burst.chat, burst.message) == (chat, id) && burst.kind == reaction.kind
        });
        let flown = burst.map_or(1., Burst::flown);
        // One that nobody has given yet comes up only while its picture flies.
        let first = flown < 1. && reaction.count - i32::from(reaction.chosen) < 1;
        let (bg, fg) = ground.colors(reaction.chosen && (flown >= 1. || first));
        let symbol = match &reaction.kind {
            ReactionKind::Emoji(emoji) => emoji.clone(),
            ReactionKind::Custom(id) => {
                context.custom.get(id).map_or("❔".into(), |custom| custom.emoji.clone())
            }
            ReactionKind::Paid => "⭐".into(),
        };
        let own = match &reaction.kind {
            ReactionKind::Custom(id) => context.custom_picture(*id, INLINE),
            _ => None,
        };
        let sparks = burst.and_then(|burst| {
            let picture = match &reaction.kind {
                ReactionKind::Custom(id) => context.custom_frame(*id),
                _ => None,
            };
            let usual = || Some(emoji::sprite(emoji::isolated(&symbol)?[0], FLYING, context.scale));
            burst.draw(picture.or_else(usual), context)
        });
        let shown = match emoji::isolated(&symbol) {
            _ if first => div().size(px(INLINE)).into_any_element(),
            _ if own.is_some() => div().children(own).into_any_element(),
            Some(found) => emoji::picture(found[0], INLINE, context.scale).into_any_element(),
            None => div().w(px(INLINE)).child(symbol).into_any_element(),
        };
        let ring = match ground {
            Ground::Bubble { bg: under, .. } => anim::mix(under, Hsla { a: 1., ..bg }, bg.a),
            Ground::Wall => bg,
        };
        let beside = if faces.is_empty() {
            div().ml(px(SKIP)).child(short_count(reaction.count))
        } else {
            // reactionInlineUserpicsPadding
            photos(faces, (FACE, FACE_SHIFT), ring).ml(px(1.))
        };
        div()
            .id(("reaction", (id as u64).wrapping_mul(1000) + i as u64))
            .relative()
            .flex_none()
            .w(px(*width))
            .h(px(CHIP))
            .cursor_pointer()
            .text_color(fg)
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .h_full()
                    .w(px(if first { CHIP + (width - CHIP) * flown } else { *width }))
                    .when(first, |el| el.opacity(flown))
                    .overflow_hidden()
                    .rounded(px(CHIP / 2.))
                    .bg(bg)
                    .pl(px(LEFT))
                    .flex()
                    .items_center()
                    .child(shown)
                    .child(beside),
            )
            .when(reaction.count >= 1000, |el| crate::kit::tooltip::tip_at_rest(el, reaction.count.to_string()))
            .children(sparks)
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                if menu.update(cx, |this, cx| this.tag_ask(event.position, id, tag.clone(), cx)).unwrap_or(false) {
                    cx.stop_propagation();
                }
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let kind = kind.clone();
                let _ = view.update(cx, |this, cx| this.react(chat, id, kind, cx));
            })
    });
    div().w(px(max)).flex().flex_wrap().gap(px(BETWEEN)).children(items)
}

/// A reaction that the user has just chosen.
#[derive(Clone)]
pub struct Burst {
    pub chat: i64,
    pub message: i64,
    pub kind: ReactionKind,
    start: Instant,
    /// Telegram's animation around it, once it is known
    pub around: Option<i32>,
    /// Where in the window it was chosen, if it flies from there
    from: Option<Bounds<Pixels>>,
    /// Whether the animation around it has begun after the flight
    landed: Rc<Cell<bool>>,
}

/// ComputeFlyParabola: how far something that flies from the height 0 to `to`
/// is at the share `t` of its way. It goes `up` over the higher of both.
pub fn parabola(to: f32, up: f32, t: f32) -> f32 {
    let top = to.min(0.) - up;
    let (a, b) = if to == 0. {
        (-4. * top, 4. * top)
    } else {
        let ratio = top / to;
        let root = (ratio * (ratio - 1.)).sqrt();
        let middle = if to > 0. { ratio + root } else { ratio - root };
        let a = to / (1. - 2. * middle);
        (a, to - a)
    };
    a * t * t + b * t
}

/// One of the small copies that fly from a reaction: its share of
/// kMiniCopiesDurationMax, how large it is, how high it goes, and its end.
struct Copy {
    lasts: f32,
    large: f32,
    up: f32,
    to: (f32, f32),
}

/// kMiniCopies and kMiniCopiesDurationMax
const COPIES: u32 = 7;
const COPIES_LAST: f32 = 1400.;

impl Copy {
    /// ReactionFlyAnimation::generateMiniCopies, with the same random numbers
    /// for the same reaction in all of its frames.
    fn new(copy: u32, seed: u32) -> Self {
        let between = |from: f32, to: f32, n: u32| {
            let mut x = seed.wrapping_mul(31).wrapping_add(copy * 5 + n).wrapping_mul(0x9E37_79B9);
            x = (x ^ (x >> 15)).wrapping_mul(0x85EB_CA6B);
            x ^= x >> 13;
            from + (to - from) * (x % 16384) as f32 / 16383.
        };
        // reactionInlineImage and a half of it
        const SIZE: f32 = 48.;
        let large = between(0.6, 0.9, 0);
        Self {
            lasts: between(700., COPIES_LAST, 1) / COPIES_LAST,
            large,
            up: between(SIZE / 4., SIZE - large * INLINE / 2., 2),
            to: (between(-SIZE, SIZE, 3), between(SIZE * 0.75, SIZE, 4)),
        }
    }

    /// ReactionFlyAnimation::paintMiniCopies: where it is and how large.
    fn at(&self, t: f32) -> Option<(f32, f32, f32)> {
        if t >= self.lasts {
            return None;
        }
        // kMiniCopiesScaleInDuration and kMiniCopiesScaleOutDuration
        const TURN: f32 = 200. / COPIES_LAST;
        let grown = (t / TURN).min((self.lasts - t) / TURN).min(1.);
        let way = t / self.lasts;
        Some((self.to.0 * way, parabola(self.to.1, self.up, way), self.large * grown))
    }
}

impl Burst {
    pub fn new(chat: i64, message: i64, kind: ReactionKind, from: Option<Bounds<Pixels>>) -> Self {
        Self { chat, message, kind, start: Instant::now(), around: None, from, landed: Rc::default() }
    }

    /// Which share of the way to its place it has flown
    fn flown(&self) -> f32 {
        self.from.map_or(1., |_| anim::progress(self.start, FLY))
    }

    fn draw(&self, picture: Option<Arc<RenderImage>>, context: &RowContext) -> Option<AnyElement> {
        let place = |side: f32| {
            let skip = (INLINE - side) / 2.;
            div().absolute().left(px(LEFT + skip)).top(px((CHIP - side) / 2.)).size(px(side))
        };
        let t = self.flown();
        if let (true, Some(from)) = (t < 1., self.from) {
            let picture = picture?;
            let fly = move |to: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
                let part = |from: Pixels, to: Pixels| from + (to - from) * t;
                let top = parabola((to.top() - from.top()).as_f32(), FLY_UP, t);
                let at = point(part(from.left(), to.left()), from.top() + px(top));
                let side = size(part(from.size.width, to.size.width), part(from.size.height, to.size.height));
                let place = Bounds::new(at, side);
                let _ = window.paint_image(place, place, Corners::default(), picture.clone(), 0, false);
                window.request_animation_frame();
            };
            let flying = place(INLINE).child(canvas(|_, _, _| (), fly).size_full());
            // Over the menu it was chosen in, which is fading away.
            return Some(deferred(flying).with_priority(3).into_any_element());
        }
        if let Some(file) = self.around {
            if self.from.is_some() && !self.landed.replace(true) {
                context.motions.restart(file);
            }
            let side = AROUND * context.scale;
            let frame = context.motions.once(file, context.files.get(&file)?, (side, side))?;
            return Some(deferred(place(AROUND).child(img(frame).size_full())).into_any_element());
        }
        let wait = if self.from.is_some() { FLY } else { 0 };
        copies(self.start, wait, self.message as u32, picture?, INLINE, 1.)
            .map(|copies| place(INLINE).child(copies).into_any_element())
    }
}

/// Copies of a picture that fly from the middle of a square place with this
/// side, `wait` milliseconds after `start`.
fn copies(
    start: Instant,
    wait: u64,
    seed: u32,
    picture: Arc<RenderImage>,
    place_side: f32,
    times: f32,
) -> Option<AnyElement> {
    if crate::media::power::saves(crate::media::power::CHAT_EFFECTS) {
        return None;
    }
    let whole = wait as f32 + COPIES_LAST;
    let t = (anim::progress(start, whole as u64) * whole - wait as f32) / COPIES_LAST;
    if t >= 1. {
        return None;
    }
    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
        for (x, y, large) in (0..COPIES).filter_map(|copy| Copy::new(copy, seed).at(t.max(0.))) {
            let side = px(INLINE * large * times);
            let center = bounds.center() + point(px(x * times), px(y * times));
            let place = Bounds::centered_at(center, size(side, side));
            let _ = window.paint_image(place, place, Corners::default(), picture.clone(), 0, false);
        }
        window.request_animation_frame();
    };
    let place = div().absolute().left_0().top_0().size(px(place_side));
    Some(deferred(place.child(canvas(|_, _, _| (), paint).size_full())).into_any_element())
}

/// The same for an emoji that is tapped or comes with a message.
pub fn fountain(start: Instant, picture: Arc<RenderImage>, place_side: f32, times: f32) -> Option<AnyElement> {
    copies(start, 0, 1, picture, place_side, times)
}

impl Rustgram {
    /// The two people of a chat with one person. In the chat with oneself a
    /// reaction is a tag and has no author.
    pub fn reaction_pair(&self, chat: &Chat) -> Option<[Face; 2]> {
        if chat.kind != ChatKind::Private || chat.peer == self.me {
            return None;
        }
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        Some([
            Face { id: chat.peer, name: chat.title.clone(), photo: chat.photo.clone() },
            Face { id: self.me, name: me.name, photo: self.files.get(&me.photo).cloned() },
        ])
    }

    /// The picture of a reaction that can be chosen: Telegram's animation of
    /// its appearing, or the one for the mouse `over` it, and then the emoji.
    pub fn reaction_icon(&self, kind: &ReactionKind, side: f32, over: bool, scale: f32) -> Option<Img> {
        let motions = self.motions.of(crate::media::power::EMOJI_REACTIONS);
        let symbol = match kind {
            ReactionKind::Custom(id) => {
                return custom_picture(*id, side, scale, &self.custom, &self.files, &motions);
            }
            ReactionKind::Paid => "⭐",
            ReactionKind::Emoji(emoji) => emoji,
        };
        let motion = self.effects.icons.get(symbol).and_then(|files| {
            let (file, large) = (files[usize::from(over)], FLYING * scale);
            motions.once(file, self.files.get(&file)?, (large, large))
        });
        let picture = motion.or_else(|| Some(emoji::sprite(emoji::isolated(symbol)?[0], FLYING, scale)));
        Some(img(picture?).flex_none().size(px(side)))
    }

    /// Learns the animations of reactions that are about to be shown, and
    /// lets them begin.
    fn want_reaction_icons(&mut self, kinds: &[ReactionKind], cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        for kind in kinds {
            let ReactionKind::Emoji(emoji) = kind else { continue };
            if let Some(files) = self.effects.icons.get(emoji) {
                self.motions.restart(files[0]);
                continue;
            }
            let emoji = emoji.clone();
            cx.spawn(async move |this, cx| {
                let found = functions::get_emoji_reaction(emoji.clone(), client).await;
                let Ok(EmojiReaction::EmojiReaction(found)) = found else { return };
                let files = [found.appear_animation.sticker, found.select_animation.sticker];
                let _ = this.update(cx, |this, cx| {
                    let ids = [files[0].id, files[1].id];
                    Rc::make_mut(&mut this.effects.icons).insert(emoji, ids);
                    files.iter().for_each(|file| this.fetch(file, cx));
                });
            })
            .detach();
        }
    }

    /// Finds out which reactions a message may be given, and hands them to `then`.
    pub fn want_reactions(
        &mut self,
        chat: i64,
        message: i64,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<ReactionKind>, &mut Context<Self>) + 'static,
    ) {
        let Some(client) = self.client() else {
            let secret = self.chat(chat).is_some_and(|chat| chat.secret.is_some());
            let told = self.message(chat, message).is_none_or(|message| message.service.is_some());
            let all = MADE_UP.split(' ').filter(|_| !secret && !told);
            let kinds = self.reactions_ready(all.map(|emoji| ReactionKind::Emoji(emoji.into())).collect(), cx);
            return then(self, kinds, cx);
        };
        cx.spawn(async move |this, cx| {
            let kinds = allowed(chat, message, client).await;
            let _ = this.update(cx, |this, cx| {
                let kinds = this.reactions_ready(kinds, cx);
                then(this, kinds, cx);
            });
        })
        .detach();
    }

    /// Gets the pictures of what a message may be given.
    /// LookupPossibleReactions: the favourite one comes first.
    fn reactions_ready(&mut self, mut kinds: Vec<ReactionKind>, cx: &mut Context<Self>) -> Vec<ReactionKind> {
        let own = kinds.iter().filter(|kind| matches!(kind, ReactionKind::Custom(_)));
        let own = own.map(|kind| Reaction { kind: kind.clone(), count: 0, chosen: false });
        self.want_custom(&own.collect::<Vec<_>>(), cx);
        let quick = self.quick_reaction();
        kinds.sort_by_key(|kind| *kind != quick);
        self.want_reaction_icons(&kinds[..kinds.len().min(FEWEST + 1)], cx);
        kinds
    }

    /// What the message may be given whose menu opens now. Returns it as emoji.
    pub fn reactions_known(&mut self, message: i64, kinds: Vec<ReactionKind>, cx: &mut Context<Self>) -> Vec<String> {
        let kinds = self.reactions_ready(kinds, cx);
        let name = |kind: &ReactionKind| match kind {
            ReactionKind::Emoji(emoji) => emoji.clone(),
            _ => "❔".into(),
        };
        let names = kinds.iter().map(name).collect();
        lay_strip(cx.entity_id(), message, kinds);
        names
    }
}

/// Which reactions Telegram lets a message have, none when it does not tell.
pub async fn allowed(chat: i64, message: i64, client: i32) -> Vec<ReactionKind> {
    let found = functions::get_message_available_reactions(chat, message, 8, client).await;
    let Ok(AvailableReactions::AvailableReactions(found)) = found else { return Vec::new() };
    let mut kinds: Vec<ReactionKind> = Vec::new();
    for one in found.top_reactions.into_iter().chain(found.recent_reactions).chain(found.popular_reactions) {
        let kind = match one.r#type {
            _ if one.needs_premium => continue,
            ReactionType::Emoji(emoji) => ReactionKind::Emoji(emoji.emoji),
            ReactionType::CustomEmoji(custom) => ReactionKind::Custom(custom.custom_emoji_id),
            ReactionType::Paid => continue,
        };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

/// The reactions of the demonstration, in the order of Telegram
const MADE_UP: &str = "❤ 👍 👎 🔥 🥰 👏 😁 🤔 🤯 😱 🤬 😢 🎉 🤩 🤮 💩 🙏 👌 🕊 🤡 🥱 🥴 😍 🐳 🌚 🌭 💯 🤣 ⚡ 🍌 🏆 💔 🤨 😐 🍓 🍾 💋 😈 😴 😭 🤓 👻 👀 🎃 🙈 😇 😨 🤝 ✍ 🤗 🫡 🎅 🎄 ☃ 💅 🤪 🗿 🆒 💘 🙉 🦄 😘 💊 🙊 😎 👾 🤷 😡";

/// reactStripHeight, reactStripSize, reactStripImage and reactStripSkip
const STRIP_HIGH: f32 = 40.;
const CELL: f32 = 32.;
const IMAGE: f32 = 26.;
const STRIP_SKIP: f32 = 7.;
/// reactStripExtend: how much the strip stands out of the menu to the left,
/// upwards and to the right
const EXTEND: (f32, f32, f32) = (21., 49., 39.);
/// kMinNonTransparentColumns
const FEWEST: usize = 7;
/// kHoverScale and kHoverScaleDuration
pub const OVER: f32 = 1.24;
pub const OVER_LASTS: u64 = 200;
/// kExpandDuration, kScaleDuration and kExpandDelay
const EXPAND: f32 = 300.;
const EXPAND_SCALE: f32 = 120.;
const EXPAND_DELAY: u64 = 40;
/// emojiPanMinHeight, which the opened strip does not grow over
const PANEL_HIGH: f32 = 278.;

/// The strip of reactions over the menu of a message. A window has one menu
/// at a time.
#[derive(Default)]
struct Strip {
    message: i64,
    kinds: Vec<ReactionKind>,
    scale: f32,
    /// The size of the window
    window: Size<Pixels>,
    /// Where the menu and the strip were drawn last
    menu: Bounds<Pixels>,
    pill: Bounds<Pixels>,
    /// The icon under the mouse
    over: Option<usize>,
    /// The cell that the keys have come to
    key: Option<usize>,
    /// When it was asked to open wide
    open: Option<Instant>,
    scroll: ScrollHandle,
}

impl Strip {
    /// The milliseconds of its opening that have passed
    fn opened(&self) -> f32 {
        const WHOLE: f32 = EXPAND + EXPAND_SCALE;
        self.open.map_or(0., |open| anim::progress(open, WHOLE as u64) * WHOLE)
    }
}

thread_local! {
    /// That of every window, by what is drawn in it
    static STRIPS: RefCell<HashMap<EntityId, Strip>> = RefCell::default();
    /// How many pixels make one in the window that was drawn last
    static PIXELS: Cell<f32> = const { Cell::new(1.) };
}

fn with_strip<T>(owner: EntityId, act: impl FnOnce(&mut Strip) -> T) -> T {
    STRIPS.with_borrow_mut(|strips| act(strips.entry(owner).or_default()))
}

/// Puts the strip of another message in place of the last one.
fn lay_strip(owner: EntityId, message: i64, kinds: Vec<ReactionKind>) {
    with_strip(owner, |strip| {
        *strip = Strip { message, kinds, scale: strip.scale, window: strip.window, ..Strip::default() }
    });
}

/// Takes note of the size of the window and of its pixels.
pub fn note_window(owner: EntityId, window: &Window) {
    let scale = window.scale_factor();
    PIXELS.set(scale);
    let before = with_strip(owner, |strip| {
        strip.window = window.viewport_size();
        std::mem::replace(&mut strip.scale, scale)
    });
    if before != scale {
        // Their pictures are cut before the strip is opened wide.
        std::thread::spawn(move || {
            for index in MADE_UP.split(' ').filter_map(|emoji| Some(emoji::isolated(emoji)?[0])) {
                emoji::sprite(index, FLYING, scale);
            }
        });
    }
}

/// How many pixels of the window that is drawn make one of the styles.
pub fn pixels() -> f32 {
    PIXELS.get()
}

/// Whether a point is on the strip, so that a click there is not beside the menu.
pub fn on_strip(owner: EntityId, at: Point<Pixels>) -> bool {
    with_strip(owner, |strip| !strip.kinds.is_empty() && strip.pill.contains(&at))
}

/// Where a key of the wide strip leads: MoveEmojiKeyboardSelection. A page has
/// so many rows.
fn strip_to(key: &str, now: Option<usize>, count: usize, columns: usize, page: usize) -> usize {
    let last = count - 1;
    let Some(at) = now else { return if key == "end" { last } else { 0 } };
    let down = |rows: usize| (at / columns + rows).min(last / columns) * columns + at % columns;
    let up = |rows: usize| (at / columns).saturating_sub(rows) * columns + at % columns;
    let to = match key {
        "home" => 0,
        "end" => last,
        "left" => at.saturating_sub(1),
        "right" => at + 1,
        "up" => up(1),
        "pageup" => up(page),
        "pagedown" => down(page),
        _ => down(1),
    };
    to.min(last)
}

/// Whether the keys are in the strip and not in the menu below it
pub fn strip_led(owner: EntityId) -> bool {
    with_strip(owner, |strip| strip.key.is_some())
}

/// Scrolls the wide strip to a row that the keys have come to.
fn show_cell(strip: &Strip, row: usize) {
    let (view, now) = (strip.scroll.bounds().size.height, -strip.scroll.offset().y);
    let (top, bottom) = (px(row as f32 * CELL), px((row + 1) as f32 * CELL));
    strip.scroll.set_offset(point(px(0.), -now.min(top).max(bottom - view)));
}

/// Moves the corner of a menu so that there is room for the strip over it.
fn room_above(at: Point<Pixels>, high: f32, window: Size<Pixels>) -> Point<Pixels> {
    let least = crate::ui::title_height() + 8. + EXTEND.1;
    let (y, whole) = (at.y.as_f32(), window.height.as_f32());
    // The menu stands over the pointer when it has no room below.
    let y = if y + high > whole && y - high < least { whole - high - 8. } else { y };
    point(at.x, px(y.max(least)))
}

/// How the strip lies over its menu: AdjustMenuGeometryForSelector and
/// Selector::initGeometry. The columns, and the whole strip while it is closed.
fn strip_place(menu: Bounds<Pixels>, count: usize, window: Size<Pixels>) -> (usize, Bounds<Pixels>) {
    let wanted = menu.size.width.as_f32() + EXTEND.0 + EXTEND.2;
    let columns = (((wanted - 2. * STRIP_SKIP) / CELL).ceil() as usize).max(FEWEST).min(count);
    let wide = 2. * STRIP_SKIP + columns as f32 * CELL;
    let right = (menu.right().as_f32() + EXTEND.2).min(window.width.as_f32() - 4.);
    let left = (right - wide).max(4.);
    let top = (menu.top().as_f32() - EXTEND.1).max(4.);
    (columns, Bounds::new(point(px(left), px(top)), size(px(wide), px(STRIP_HIGH))))
}

impl Rustgram {
    /// The menu of a message opens: which reactions are over it.
    pub fn reactions_for_menu(&mut self, menu: &Menu, cx: &mut Context<Self>) {
        let message = menu.speaker().id;
        if menu.offered.is_empty() {
            return lay_strip(cx.entity_id(), message, Vec::new());
        }
        // Telegram has been asked before the menu: `reactions_known`.
        let Some(chat) = self.selected.filter(|_| self.client().is_none()) else { return };
        self.want_reactions(chat, message, cx, move |_, kinds, cx| lay_strip(cx.entity_id(), message, kinds));
    }

    /// A key for the strip of the menu that is open: Selector::handleMenuKey.
    /// `past` when an arrow has come to an end of the menu, which leads into
    /// the strip. Returns whether the strip has taken it.
    pub fn strip_key(&mut self, key: &str, past: bool, cx: &mut Context<Self>) -> bool {
        let moves = matches!(key, "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "tab");
        let acts = matches!(key, "enter" | "space");
        // Another menu may be open now, over the same message.
        let mine = self.menu.as_ref().is_some_and(|menu| !menu.offered.is_empty());
        let again = Keys::repeats(cx);
        let chosen = with_strip(cx.entity_id(), |strip| {
            let count = strip.kinds.len();
            if !mine || count == 0 || !(moves || acts) {
                return Err(false);
            }
            let (columns, _) = strip_place(strip.menu, count, strip.window);
            let line = columns - usize::from(count > columns);
            if strip.open.is_some() {
                let Some(at) = strip.key.filter(|_| acts) else {
                    // It takes no key while it opens.
                    if moves && strip.opened() >= EXPAND + EXPAND_SCALE {
                        let page = (strip.scroll.bounds().size.height.as_f32() / CELL) as usize;
                        let to = strip_to(key, strip.key, count, columns, page.max(1));
                        strip.key = Some(to);
                        show_cell(strip, to / columns);
                    }
                    return Err(true);
                };
                return if again { Err(true) } else { Ok(at) };
            }
            let Some(at) = strip.key else {
                strip.key = past.then_some(0);
                return Err(past);
            };
            match key {
                "left" | "right" | "home" | "end" => {
                    strip.key = Some(strip_to(key, Some(at), columns, columns, 1));
                    Err(true)
                }
                "enter" | "space" if again => Err(true),
                "enter" | "space" if at < line => Ok(at),
                "enter" | "space" => {
                    (strip.open, strip.key) = (Some(Instant::now()), None);
                    Err(true)
                }
                // Back into the menu
                "up" | "down" => {
                    strip.key = None;
                    Err(false)
                }
                _ => Err(false),
            }
        });
        let at = match chosen {
            Ok(at) => at,
            Err(taken) => {
                cx.notify();
                return taken;
            }
        };
        let (message, kind, from) = with_strip(cx.entity_id(), |strip| {
            let (columns, closed) = strip_place(strip.menu, strip.kinds.len(), strip.window);
            let middle = |n: usize| (n as f32 + 0.5) * CELL;
            let at_cell = point(px(STRIP_SKIP + middle(at % columns)), px(4. + middle(at / columns)));
            let side = px(IMAGE * OVER);
            let place = closed.origin + at_cell + strip.scroll.offset();
            (strip.message, strip.kinds[at].clone(), Bounds::centered_at(place, size(side, side)))
        });
        // The key does nothing in what comes to have the focus.
        Keys::spend(cx);
        if let Some(chat) = self.selected {
            self.react_from(chat, message, kind, Some(from), cx);
        }
        true
    }

    /// The strip itself, `t` of the way to its full width.
    fn strip_view(&self, strip: &Strip, t: f32, cx: &mut Context<Self>) -> Option<(AnyElement, Bounds<Pixels>)> {
        let (chat, message, scale, kinds) = (self.selected?, strip.message, strip.scale, &strip.kinds);
        if kinds.is_empty() {
            return None;
        }
        let (columns, closed) = strip_place(strip.menu, kinds.len(), strip.window);
        // The last cell of the line opens the rest.
        let more = kinds.len() > columns;
        let line = if more { columns - 1 } else { columns };
        let (whole, ms) = (strip.open.is_some(), strip.opened());
        // Selector::minimalHeight; it reaches at least the end of the menu.
        let rows = kinds.len().div_ceil(columns) as f32;
        let full = (4. + (rows * CELL).min(PANEL_HIGH) + STRIP_SKIP)
            .max((strip.menu.bottom() - closed.top()).as_f32());
        let high = STRIP_HIGH + (full - STRIP_HIGH) * anim::ease_out_circ(ms / EXPAND);
        let wide = closed.size.width.as_f32();
        // Selector::countAppearedWidth
        let least = 2. * STRIP_SKIP + CELL;
        let seen = least + (wide - least) * t;

        let cell = |(i, kind): (usize, &ReactionKind)| {
            let on = strip.over == Some(i) || (!whole && strip.key == Some(i));
            let picture = self.reaction_icon(kind, IMAGE, on, scale);
            // The rows that open come up when there is room for them.
            let from = EXPAND * ((i / columns) as f32 * CELL / full).min(1.);
            let grown = if i < line { 1. } else { ((ms - from) / EXPAND_SCALE).clamp(0., 1.) };
            let picture = anim::follow(("react-over", i), [f32::from(on)], OVER_LASTS, div(), move |el, [t]| {
                let side = IMAGE * grown * (1. + (OVER - 1.) * anim::sine_in_out(t));
                el.flex_none().children(picture.map(|picture| picture.size(px(side))))
            });
            let at = Rc::new(Cell::new(Bounds::default()));
            let (note, kind, over) = (at.clone(), kind.clone(), kind.clone());
            div()
                .id(("react", i))
                .relative()
                .flex_none()
                .size(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(strip.key == Some(i), |el| el.bg(c("windowBgOver")).rounded(px(8.))) // emojiPanRadius
                .child(canvas(move |bounds, _, _| note.set(bounds), |_, _, _, _| {}).absolute().inset_0())
                .child(picture)
                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                    with_strip(cx.entity_id(), |strip| match on {
                        true => (strip.over, strip.key) = (Some(i), None),
                        false if strip.over == Some(i) => strip.over = None,
                        false => {}
                    });
                    this.reaction_over(&over, *on, cx);
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let side = px(IMAGE * OVER);
                    let from = Bounds::centered_at(at.get().center(), size(side, side));
                    this.react_from(chat, message, kind.clone(), Some(from), cx);
                }))
        };
        let shown = if whole { kinds.len() } else { line };
        let cells: Vec<Stateful<Div>> = kinds.iter().take(shown).enumerate().map(cell).collect();
        // Selector::paintFadingExpandIcon: it gives its place to a reaction.
        let faded = ms / (EXPAND + EXPAND_SCALE);
        let sign = (more && faded < 1.).then(|| {
            div()
                .id("react-more")
                .absolute()
                .left(px(line as f32 * CELL))
                .top_0()
                .size(px(CELL))
                .opacity(1. - faded)
                .cursor_pointer()
                .when(strip.key == Some(line), |el| el.bg(c("windowBgOver")).rounded(px(8.)))
                .child(icon("chat_reactions_round_big", c("windowBgRipple"), scale).absolute().left(px(4.)).top(px(4.)))
                .child(icon("chat_reactions_expand_panel", c("windowSubTextFg"), scale).absolute().left(px(4.)).top(px(4.)))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(EXPAND_DELAY)).await;
                        let _ = this.update(cx, |_, cx| {
                            with_strip(cx.entity_id(), |strip| strip.open = strip.open.or_else(|| Some(Instant::now())));
                            cx.notify();
                        });
                    })
                    .detach();
                }))
        });
        let grid = div().relative().w(px(columns as f32 * CELL)).flex().flex_wrap().children(cells).children(sign);
        let list = div()
            .id("react-list")
            .absolute()
            .left(px(STRIP_SKIP))
            .top(px(4.))
            .bottom(px(if whole { STRIP_SKIP * ms.min(EXPAND) / EXPAND } else { 0. }))
            .w(px(wide - STRIP_SKIP))
            .when(whole, |el| el.overflow_y_scroll().track_scroll(&strip.scroll))
            .child(grid);
        // Selector::paintBubble: the drops between the strip and the menu.
        let drops = (!whole).then(|| {
            let left = seen - 21. - 20f32.min((seen - 21.) / 2.); // reactStripBubbleRight
            [("chat_reactions_bubble_shadow", "windowShadowFg"), ("chat_reactions_bubble", "emojiPanBg")]
                .map(|(name, color)| icon(name, c(color), scale).absolute().left(px(left)).top(px(high)))
        });
        let pill = div()
            .occlude()
            .relative()
            .size_full()
            .rounded(px(STRIP_HIGH / 2.))
            .bg(c("emojiPanBg"))
            .shadow(crate::kit::shadow::menu())
            .child(
                div()
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .child(list)
                    .children(whole.then(|| crate::kit::scroll::bar(&strip.scroll).emoji())),
            )
            .children(drops.into_iter().flatten())
            .children(anim::shield());
        Some((pill.into_any_element(), Bounds::new(closed.origin, size(px(seen), px(high)))))
    }

    /// The mouse has come to a reaction that can be chosen, or has left it.
    pub fn reaction_over(&mut self, kind: &ReactionKind, on: bool, cx: &mut Context<Self>) {
        if let (true, ReactionKind::Emoji(emoji)) = (on, kind)
            && let Some(files) = self.effects.icons.get(emoji)
        {
            self.motions.restart(files[1]);
        }
        cx.notify();
    }
}

/// The strip over the menu of a message, and two lines without height for the
/// top and the bottom of that menu, which tell where it is.
pub fn strip(menu: &Menu, cx: &mut Context<Rustgram>) -> ([Stateful<Div>; 2], AnyElement) {
    // The menu is never so narrow that the shortest strip does not fit it.
    let least = 2. * STRIP_SKIP + FEWEST as f32 * CELL - EXTEND.0 - EXTEND.2;
    let owner = cx.entity_id();
    let lines = ["react-top", "react-bottom"].map(|name| {
        let note = move |line: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| {
            with_strip(owner, |strip| match name {
                // scrollPadding of the menu
                "react-top" => strip.menu = Bounds::new(line.origin - point(px(0.), px(5.)), line.size),
                _ => strip.menu.size.height = line.top() + px(5.) - strip.menu.top(),
            })
        };
        div().id(name).w_full().min_w(px(least)).h_0().child(canvas(note, |_, _, _, _| {}).size_full())
    });
    let (view, leaving) = (cx.weak_entity(), anim::shield().is_some());
    let shown = Rc::new(Cell::new(1.));
    let width = shown.clone();
    let pill = canvas(
        move |_, window, cx| {
            // The mouse may come to one of its icons while it is laid out.
            let strip = with_strip(owner, std::mem::take);
            let draw = |this: &mut Rustgram, cx: &mut Context<Rustgram>| {
                anim::with_seen(leaving.then_some(1.), || this.strip_view(&strip, width.get(), cx))
            };
            let drawn = view.update(cx, draw).ok().flatten();
            let place = drawn.as_ref().map_or(Bounds::default(), |(_, place)| *place);
            if strip.open.is_some() && strip.opened() < EXPAND + EXPAND_SCALE {
                window.request_animation_frame();
            }
            with_strip(owner, |now| *now = Strip { pill: place, ..strip });
            let (mut pill, _) = drawn?;
            pill.prepaint_as_root(place.origin, place.size.into(), window, cx);
            Some(pill)
        },
        |_, pill: Option<AnyElement>, window, cx| {
            if let Some(mut pill) = pill {
                pill.paint(window, cx);
            }
        },
    );
    let name = gpui::SharedString::from(format!("strip-{}-{}", menu.at.x.as_f32(), menu.at.y.as_f32()));
    // Selector::updateShowState: it opens along with the menu, in showDuration
    // of defaultPopupMenu, and as its width and its height do.
    let pill = anim::show_as(name, 200, anim::linear, div().child(pill.size_0()), move |el, t| {
        shown.set(if leaving { 1. } else { anim::ease_out_circ(t / 0.9) });
        el.opacity(if leaving { t } else { anim::unfolded_alpha(t) })
    });
    (lines, deferred(pill).with_priority(2).into_any_element())
}

/// The corner at which the menu of a message opens.
pub fn menu_corner(owner: EntityId, menu: &Menu, entries: usize) -> Point<Pixels> {
    if menu.offered.is_empty() {
        return menu.at;
    }
    // An entry is 34 high, and scrollPadding is 5 above and below them.
    with_strip(owner, |strip| room_above(menu.at, entries as f32 * 34. + 10., strip.window))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_wrap() {
        let measure = |_: &str, _: FontWeight| 7.;
        let reaction = Reaction { kind: ReactionKind::Paid, count: 1, chosen: false };
        let laid = lay_chips(&vec![reaction.clone(); 3], vec![vec![]; 3], 100., &measure);
        assert_eq!((laid.width, laid.last, laid.height), (84., 40., 48.));
        // With one person it is known who has reacted.
        let face = |id| Face { id, name: String::new(), photo: None };
        let pair = [face(3), face(1)];
        let ids = |message: &Message, pair, faces: &HashMap<i64, Face>| -> Vec<Vec<i64>> {
            whose(message, pair, faces).iter().map(|faces| faces.iter().map(|face| face.id).collect()).collect()
        };
        let mut message = Message { reactions: vec![reaction.clone()], ..Message::default() };
        assert_eq!(ids(&message, Some(&pair), &HashMap::new()), [[3]]);
        message.reactions = vec![Reaction { count: 2, chosen: true, ..reaction.clone() }];
        let faces = whose(&message, Some(&pair), &HashMap::new());
        assert_eq!(lay_chips(&message.reactions, faces, 100., &measure).width, 58.);
        // In a group, when all who have reacted are known
        let known: HashMap<i64, Face> = [3, 4, 5].map(|id| (id, face(id))).into();
        message.given = vec![(ReactionKind::Paid, vec![5, 4])];
        assert_eq!(ids(&message, None, &known), [[5, 4]]);
        message.reactions.push(Reaction { kind: ReactionKind::Custom(1), ..reaction });
        assert_eq!(ids(&message, None, &known), [[], []] as [[i64; 0]; 2]);
        message.given.push((ReactionKind::Custom(1), vec![3]));
        assert_eq!(ids(&message, None, &known), [vec![5, 4], vec![3]]);
        // More than three are only counted.
        message.reactions[0].count = 3;
        message.given[0].1.push(3);
        assert_eq!(ids(&message, None, &known), [[], []] as [[i64; 0]; 2]);
    }

    #[test]
    fn a_reaction_flies_over_both_ends_of_its_way() {
        for to in [-120f32, 0., 80.] {
            assert!(parabola(to, 50., 0.).abs() < 0.01);
            assert!((parabola(to, 50., 1.) - to).abs() < 0.01, "{to}");
            let top = (0..=100).map(|i| parabola(to, 50., i as f32 / 100.)).fold(f32::MAX, f32::min);
            assert!((top - (to.min(0.) - 50.)).abs() < 1., "{to}: {top}");
        }
        for copy in 0..COPIES {
            let copy = Copy::new(copy, 7);
            assert!((0.5..=1.).contains(&copy.lasts) && copy.at(1.).is_none());
            assert!(copy.at(0.25).is_some_and(|(_, _, large)| (0.6..=0.9).contains(&large)));
        }
    }

    #[test]
    fn the_keys_go_through_the_wide_strip() {
        // Three rows of seven, and two in the last one
        let to = |key, now| strip_to(key, now, 16, 7, 2);
        assert_eq!(["down", "end"].map(|key| to(key, None)), [0, 15]);
        assert_eq!(["left", "up", "pageup"].map(|key| to(key, Some(0))), [0; 3]);
        assert_eq!(["right", "down", "pagedown"].map(|key| to(key, Some(3))), [4, 10, 15]);
        assert_eq!(["right", "down", "up", "home"].map(|key| to(key, Some(15))), [15, 15, 8, 0]);
        // From one line to the next
        assert_eq!([to("right", Some(6)), to("left", Some(7))], [7, 6]);
    }

    #[test]
    fn the_strip_stands_over_its_menu() {
        let window = size(px(1000.), px(700.));
        let menu = Bounds::new(point(px(300.), px(200.)), size(px(200.), px(300.)));
        let (columns, place) = strip_place(menu, 60, window);
        assert_eq!((columns, place.size.width, place.right()), (8, px(270.), px(539.)));
        assert_eq!(place.top(), px(151.));
        // Fewer reactions than fit make it shorter, and the window keeps it.
        assert_eq!(strip_place(menu, 5, window).1.size.width, px(174.));
        let edge = Bounds::new(point(px(790.), px(200.)), menu.size);
        assert_eq!(strip_place(edge, 60, window).1.right(), px(996.));
        // A menu leaves room for it above itself.
        let at = |y: f32, high: f32| room_above(point(px(5.), px(y)), high, window).y;
        assert_eq!((at(300., 200.), at(30., 200.), at(600., 200.), at(400., 500.)), (px(300.), px(81.), px(600.), px(192.)));
    }
}
