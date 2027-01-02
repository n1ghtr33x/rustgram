//! One message: the bubble with its quote, text and time.

use crate::kit::lang::t;
use crate::stars::post;
use super::*;
use crate::{
    chats::{rows::veiled_text, tabs},
    kit::emoji,
    kit::icons::icon,
    kit::tooltip::{date_text, tip_at_rest, tip_where},
    messages::history::{Places, Quote, quoted_part},
    messages::interact::{self, COMMENTS},
    messages::ranks,
    messages::reactions::{self, Face, Ground},
    telegram::model::{
        self, CardKind, ChatKind, Media, MediaKind, Message,
        Reply, fit,
    },
    media::playback::{self, CIRCLE},
    premium::giveaway,
    messages::rich::{self, Look},
    kit::theme::{c, peer_name},
};
use gpui::{
    AnyElement, App, Bounds, Div, Focusable, FontWeight, Hsla, MouseButton, Pixels, SharedString, Stateful, TextRun,
    WeakEntity, Window, canvas, div, point, px,
};
use std::{cell::RefCell, collections::{BTreeSet, HashMap}, ops::Range, rc::Rc};

/// What a row is told beside its `RowContext`, which `ui/mod.rs` owns.
#[derive(Default)]
pub struct RowMore {
    /// What is quoted of the message that is marked
    pub part: Option<(i64, Quote)>,
    /// Where it writes down the lines of that part
    pub places: Places,
    /// How far the choosing of messages has come in, from 0 to 1
    pub choosing: f32,
    /// In a chat with one person: that person and the user, for reactions
    pub pair: Option<[Face; 2]>,
    /// Elsewhere: those whose photos stand at reactions and at comments
    pub faces: HashMap<i64, Face>,
    /// Where the rows write down the places of their bubbles
    pub bodies: Rc<RefCell<HashMap<i64, Bounds<Pixels>>>>,
    /// The messages that fly to their places
    pub flights: crate::messages::sending::Flights,
    /// The deleted ones that fall to dust, and how long their rows take to close
    pub dusty: HashMap<i64, u64>,
    /// The one that shakes: a picture of it is seen in its place.
    pub shaken: Option<i64>,
    /// What stands beside the names
    pub marks: crate::messages::ranks::Marks,
    /// The polls whose results are on their way
    pub counts: crate::messages::polls::Counts,
    /// The topics of the messages, where they are named at each of them
    pub topics: HashMap<i64, crate::chats::forum::Topic>,
    /// What the giveaways among them say of chats and countries
    pub raffles: HashMap<i64, [String; 2]>,
}

impl RowMore {
    /// Those who commented last. In an album any of the messages may know it.
    fn repliers(&self, message: &Message, album: &[Message]) -> (Vec<Face>, bool) {
        let own = album.iter().chain([message]).find(|one| !one.repliers.is_empty()).unwrap_or(message);
        (own.repliers.iter().filter_map(|id| self.faces.get(id).cloned()).collect(), own.fresh_comments)
    }
}

/// The colour of a chosen message on that of its bubble. The palettes of
/// Telegram Desktop have it solid; one that is not lets the bubble through
/// and not the wallpaper.
pub fn chosen_bg(under: Hsla, top: Hsla) -> Hsla {
    crate::kit::anim::mix(under, Hsla { a: 1., ..top }, top.a)
}

/// msgSelectOverlay over the picture of a chosen message, with its corners.
pub fn veil([tl, tr, br, bl]: [f32; 4]) -> Div {
    let veil = div().absolute().inset_0().bg(c("msgSelectOverlay"));
    veil.rounded_tl(px(tl)).rounded_tr(px(tr)).rounded_br(px(br)).rounded_bl(px(bl))
}

/// Element::paintCustomHighlight: msgSelectOverlay over the whole width of
/// a message that the chat has gone to. `above` and `below` are what its row
/// leaves free around it. Comes with how solid the mark is and how far it has
/// drawn itself together on the quoted part.
fn mark(
    message: i64,
    part: bool,
    (above, below): (f32, f32),
    context: &RowContext,
    window: &mut Window,
) -> Option<(Div, (f32, f32))> {
    let (_, start) = context.flash.filter(|(id, _)| *id == message)?;
    let (solid, folded) = crate::messages::history::marked(start, part);
    if solid <= 0. {
        return None;
    }
    window.request_animation_frame();
    let mut color = c("msgSelectOverlay");
    color.a *= solid;
    // The smaller of the two margins is marked on both sides.
    let around = above.min(below);
    let band = div().absolute().left_0().right_0().top(px(above - around)).bottom(px(below - around));
    Some((band.bg(color), (solid, folded)))
}

/// The mark of a message on its way from the whole bubble to what is quoted.
pub struct Fold {
    part: Range<usize>,
    places: Places,
    /// How solid it is, and how far it has drawn itself together
    solid: f32,
    folded: f32,
}

/// Renderer::composeHighlightPath: each line of the quoted part comes from the
/// edges of the bubble to its place. They lie over each other on the way, and
/// a path is filled once, so this gives the pieces that cover the same and do
/// not. `scale` puts them on whole pixels, where they join without a seam.
fn drawn_together(
    lines: &[Bounds<Pixels>],
    bubble: Bounds<Pixels>,
    folded: f32,
    scale: f32,
) -> Vec<Bounds<Pixels>> {
    let edges = |of: &Bounds<Pixels>| [of.left(), of.top(), of.right(), of.bottom()].map(Pixels::as_f32);
    let whole = edges(&bubble);
    let on_way = |line: &Bounds<Pixels>| {
        let line = edges(line);
        std::array::from_fn(|i| ((whole[i] + (line[i] - whole[i]) * folded) * scale).round() / scale)
    };
    let lines: Vec<[f32; 4]> = lines.iter().map(on_way).collect();
    let mut levels: Vec<f32> = lines.iter().flat_map(|line| [line[1], line[3]]).collect();
    levels.sort_by(f32::total_cmp);
    levels.dedup();
    let mut found = Vec::new();
    for level in levels.windows(2) {
        let across = lines.iter().filter(|line| line[1] <= level[0] && line[3] >= level[1]);
        let mut across: Vec<(f32, f32)> = across.map(|line| (line[0], line[2])).collect();
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<(f32, f32)> = Vec::new();
        for (left, right) in across {
            match joined.last_mut() {
                Some(last) if left <= last.1 => last.1 = last.1.max(right),
                _ => joined.push((left, right)),
            }
        }
        found.extend(joined.into_iter().map(|(left, right)| {
            Bounds::from_corners(point(px(left), px(level[0])), point(px(right), px(level[1])))
        }));
    }
    found
}

/// Measures `text` as Telegram lays it out: the widest line, the width of the
/// last line and the number of lines.
pub fn measure(text: &str, max: f32, weight: FontWeight, window: &Window) -> (f32, f32, usize) {
    let mut font = gpui::font(FONT);
    font.weight = weight;
    let prepared = emoji::prepare(text);
    let run = TextRun {
        len: prepared.text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window
        .text_system()
        .shape_text(
            prepared.text.clone().into(),
            px(13.),
            &prepared.runs(run),
            Some(px(max)),
            None,
        )
        .unwrap_or_default();
    let widest = lines.iter().fold(0f32, |w, line| w.max(line.width().as_f32()));
    let count = lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum();
    let last = lines
        .last()
        .and_then(|line| line.position_for_index(line.len(), px(LINE)))
        .map_or(0., |p| p.x.as_f32());
    (widest.ceil(), last.ceil(), count)
}

/// Where the time goes: returns the text block's width and height so that the
/// time fits after the last line, or below it when it does not.
pub fn fit_time(widest: f32, last: f32, lines: usize, info: f32, max: f32) -> (f32, f32) {
    // msgDateSpace 12, msgDateDelta (2, 5)
    let needed = last + 12. + info - 2.;
    let height = lines as f32 * LINE;
    if needed <= max {
        (widest.max(needed), height)
    } else {
        (widest, height + LINE - 5.)
    }
}

/// The quoted original above an answer. A click scrolls to it.
pub fn quote(reply: &Reply, owner: i64, color: Hsla, bg: Hsla, context: &RowContext) -> Stateful<Div> {
    let (view, original) = (context.view.clone(), reply.message_id);
    let quoted = reply.quote.map(|at| Quote { text: reply.text.clone(), at });
    let own = owns(&reply.custom, &context.custom, &context.files, &context.motions);
    // historyReplyPadding (11, 2, 6, 2)
    div()
        .id(("quote", owner as u64))
        .relative()
        .h(px(40.))
        .rounded(px(5.))
        .overflow_hidden()
        .cursor_pointer()
        .bg(bg)
        .pl(px(11.))
        .pr(px(6.))
        .py(px(2.))
        .child(div().absolute().left_0().top_0().h_full().w(px(3.)).bg(color))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(emoji::text(&reply.author)),
        )
        .child(div().truncate().child(veiled_text(&reply.text, own)))
        .on_click(move |_, window, cx| {
            let _ = view.update(cx, |this, cx| this.jump_to_answered(owner, original, quoted.clone(), window, cx));
        })
}

/// Natural width of a quote, padding included.
pub fn quote_width(reply: &Reply, window: &Window) -> f32 {
    let author = measure(&reply.author, 4000., FontWeight::SEMIBOLD, window).0;
    let text = measure(&reply.text, 4000., FontWeight::NORMAL, window).0;
    author.max(text) + 18.
}

/// Opens the profile of whoever sent a message.
pub fn show_sender(
    sender: i64,
    view: &WeakEntity<Rustgram>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let view = view.clone();
    move |_, _, cx| {
        cx.stop_propagation();
        let _ = view.update(cx, |this, cx| this.open_profile(sender, cx));
    }
}

/// Something that happened, on a plate in the middle.
pub fn service_row(message: &Message, context: &RowContext, window: &mut Window) -> AnyElement {
    let target = message.service.unwrap_or(0);
    let flash = mark(message.id, false, (6., 4.), context, window).map(|(band, _)| band);
    let (menu, view, clicked) = (context.view.clone(), context.view.clone(), message.clone());
    let from = message.id;
    let card = crate::gifts::card::card(message, context, window);
    div()
        .id(("message", message.id as u64))
        .relative()
        .w_full()
        .flex()
        .justify_center()
        .px(px(24.))
        .when(context.wide, |el| el.pr(px(24. + context.width - WIDE_LINE)))
        .pt(px(6.))
        .pb(px(4.))
        .children(flash)
        .on_mouse_down(MouseButton::Right, move |event, _, cx: &mut App| {
            let _ = menu.update(cx, |this, cx| this.open_menu(event.position, clicked.clone(), None, cx));
        })
        .child(div().flex().flex_col().items_center().gap(px(6.)).children(
            message.media.as_ref().filter(|_| card.is_none()).map(|media| {
                picture(message.id, media, context, (120., 120.), [0.; 4])
            }),
        ).child(
            self::plate()
                .id(("service", message.id as u64))
                .max_w(px((context.width - 48.).clamp(100., 420.)))
                .text_center()
                .map(|el| match (&message.decided, message.entities.is_empty()) {
                    // chatSuggestInfoWidth
                    (Some(words), _) => el.p(px(16.)).rounded(px(16.)).child(crate::suggest::decision(words)),
                    (None, true) => el.child(emoji::text(&message.text)),
                    (None, false) => el.child(service_words(message, context)),
                })
                .when(target != 0 && context.chosen.is_none(), |el| {
                    el.cursor_pointer().on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.jump_to_answered(from, target, None, window, cx)
                        });
                    })
                }),
        ).children(card))
        .into_any_element()
}

/// The words of a service message one by one: so its lines stand in the
/// middle, and the links in them can be pressed.
fn service_words(message: &Message, context: &RowContext) -> Div {
    let text = &message.text;
    let ends = message.entities.iter().flat_map(|entity| [entity.range.start, entity.range.end]);
    let spaces = text.match_indices(' ').map(|(at, _)| at + 1);
    let ends: BTreeSet<usize> = ends.chain(spaces).chain([0, text.len()]).collect();
    let ends: Vec<usize> = ends.into_iter().collect();
    let words = ends.windows(2).map(|ends| {
        let inside = |entity: &&rich::Entity| entity.range.start <= ends[0] && ends[1] <= entity.range.end;
        let entities = || message.entities.iter().filter(inside);
        let picture = entities().find_map(|entity| context.frame(entity));
        let link = entities().find_map(|entity| match &entity.kind {
            rich::Kind::Link(link) => Some(link.clone()),
            _ => None,
        });
        div()
            .id(("service-word", ends[0]))
            .map(|el| match picture {
                Some(picture) => el.child(gpui::img(picture).size(px(LINE))),
                None => el.child(emoji::text(&text[ends[0]..ends[1]])),
            })
            .when_some(link, |el, link| {
                let (view, menu, id) = (context.view.clone(), context.view.clone(), message.id);
                let who = match &link {
                    rich::Link::User(who) => Some(*who),
                    _ => None,
                };
                el.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| this.follow(link.clone(), window, cx));
                    })
                    .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                        cx.stop_propagation();
                        let _ = menu.update(cx, |this, cx| this.journal_menu(event.position, id, who, cx));
                    })
            })
    });
    div().flex().flex_wrap().justify_center().children(words)
}

pub fn message_row(row: &Row, context: &RowContext, more: &RowMore, window: &mut Window) -> AnyElement {
    let Row::Message { message, first, last, read, album, .. } = row else {
        return div().into_any_element();
    };
    if message.service.is_some() {
        return service_row(message, context, window);
    }
    // A round message whose words are shown is a voice message.
    let told = crate::media::speech::told_round(message, context);
    let message = told.as_ref().unwrap_or(message);
    let RowContext { kind, width, view, .. } = context;
    let (kind, width) = (*kind, *width);
    let (first, last, out) = (*first, *last, message.out && kind != ChatKind::Channel);
    let sent = out.then_some(match (message.way, *read) {
        (model::Way::Sending, _) => Tick::Sending,
        (model::Way::Failed, _) => Tick::Failed,
        (model::Way::Sent, true) => Tick::Read,
        (model::Way::Sent, false) => Tick::Sent,
    });
    let group = kind == ChatKind::Group;
    // hasRightLayout and hasFromPhoto
    let right = out && !context.wide;
    let photo = if context.wide { kind != ChatKind::Channel } else { group && !out };
    let photo_skip = if photo { PHOTO_SKIP } else { 0. };
    // msgMargin 16/56
    let room = width - 16. - 56. - photo_skip;

    // msgMargin.top or msgMarginTopAttached above it, msgMargin.bottom below
    let margins = (if first { 6. } else { 0. }, 2.);
    let part = more.part.as_ref().filter(|(id, _)| *id == message.id);
    let part = part.and_then(|(_, quote)| quoted_part(&message.text, quote));
    let (flash, along) = mark(message.id, part.is_some(), margins, context, window).unzip();
    let (solid, folded) = along.unwrap_or_default();
    let fold = part.map(|part| Fold { part, places: more.places.clone(), solid, folded });
    let width_of = |text: &str, weight| measure(text, 4000., weight, window).0;
    let wide = interact::keyboard_width(message, &width_of).min(room.clamp(182., BUBBLE_MAX));
    let alone = lone_emoji(message);
    let chosen = all_chosen(message, album, context);
    // What has no bubble lies under msgSelectOverlay while it is chosen.
    let veiled = |body: Div, round: f32| body.when(chosen, |el| el.child(veil([round; 4])));
    let (body, body_width, inside) = match &message.media {
        Some(media) if media.kind == MediaKind::Sticker => {
            let size = fit(media.width, media.height, STICKER_MAX, STICKER_MAX);
            let body = match more.flights.get(&message.id) {
                // It is drawn on its way to here.
                Some(flight) => div().relative().w(px(size.0)).h(px(size.1)).child(flight.note()),
                None => veiled(picture(message.id, media, context, size, [0.; 4]), SMALL),
            };
            // A click shows the set it is from.
            let (view, chat, id) = (context.view.clone(), context.chat, message.id);
            let whole = media.label.contains(t("own_ticker")) && context.chosen.is_none();
            let body = div().relative().child(body.id(("sticker-body", id as u64)).when(whole, |el| {
                el.cursor_pointer().on_click(move |event, window, cx| {
                    if event.click_count() == 1 {
                        let _ = view.update(cx, |this, cx| {
                            if !this.sticker_effect(chat, id, cx) {
                                this.show_set(id, window, cx);
                            }
                        });
                    }
                })
            }));
            let body = body.children(crate::messages::taps::premium_effect(message, size, context));
            (unwrapped(message, body, size.0, sent, room, context, window), size.0, false)
        }
        Some(media) if media.kind == MediaKind::Circle => {
            let side = CIRCLE.min(room);
            let body = match message.vanishes {
                true => crate::media::once::covered(message, media, side, context),
                false => picture(message.id, media, context, (side, side), [side / 2.; 4]),
            };
            let body = veiled(body, side / 2.);
            (unwrapped(message, body, side, sent, room, context, window), side, false)
        }
        None if message.card.is_none() && let Some(emoji) = &alone => {
            let moving = message.lively.as_ref().and_then(|own| lively_emoji(message, own, context));
            let (body, body_width) =
                moving.unwrap_or_else(|| large_emoji(emoji, out, context.scale));
            let body = match emoji.len() {
                1 => crate::messages::taps::tappable(message, body, context),
                _ => body,
            };
            let body = veiled(body, SMALL);
            (unwrapped(message, body, body_width, sent, room, context, window), body_width, false)
        }
        _ => bubble(message, album, first, last, sent, room, wide, fold, more, context, window),
    };
    let bodies = more.bodies.clone();
    let id = message.id;
    let content = div()
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .map(|el| if right { el.items_end() } else { el.items_start() })
        .child(body)
        .child(
            canvas(
                move |bounds, _, _| {
                    bodies.borrow_mut().insert(id, bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .when(!inside && !message.reactions.is_empty(), |el| {
            let faces = reactions::whose(message, more.pair.as_ref(), &more.faces);
            let laid = reactions::lay_chips(&message.reactions, faces, room.min(BUBBLE_MAX), &width_of);
            let chips = reactions::chips(message, &laid, laid.width + 1., Ground::Wall, context);
            el.child(chips.mt(px(4.)))
        })
        .when(!message.buttons.is_empty(), |el| {
            el.child(interact::inline_keyboard(message, body_width.max(wide), context))
        });

    let cover = crate::messages::batch::cover(message, context);
    let line = div()
        .id(("message", message.id as u64))
        .relative()
        .w_full()
        .flex()
        .items_end()
        .pt(px(margins.0))
        .pb(px(margins.1))
        .children(flash)
        .on_mouse_down(MouseButton::Right, {
            let (view, message) = (view.clone(), message.clone());
            move |event, _, cx: &mut App| {
                let _ = view.update(cx, |this, cx| {
                    this.open_menu(event.position, message.clone(), None, cx);
                });
            }
        })
        .on_click({
            // A double click answers, as in Telegram Desktop.
            let (view, message) = (view.clone(), message.clone());
            move |event, window, cx| {
                // What the recent actions tell of cannot be answered.
                if event.click_count() == 2 && message.id > 0 {
                    let _ = view
                        .update(cx, |this, cx| match this.selected.filter(|_| this.layout.quick) {
                            Some(chat) => this.react_quickly(chat, message.id, cx),
                            None => this.start_reply(message.clone(), window, cx),
                        });
                }
            }
        });
    // While messages are chosen each has its round check mark at the right.
    let choosing = more.choosing;
    // The mark in a wide chat: msgMaxWidth, msgPhotoSkip, msgSelectionOffset,
    // msgPadding and the mark itself
    let free = if context.wide { (width - (BUBBLE_MAX + PHOTO_SKIP + 30. + 11. + 20.)).max(0.) } else { 0. };
    let check = crate::messages::batch::check(id, chosen, choosing, free, context.scale);
    if right {
        // Outgoing bubbles sit at the right in the normal, narrow chat mode,
        // and make room for the mark: AdditionalSpaceForSelectionCheckbox
        // finds 16 where msgPadding and msgSelectionOffset need 41.
        let right = 16. + 25. * choosing;
        line.justify_end().pr(px(right)).child(content).children(cover).child(check).into_any_element()
    } else {
        line.pl(px(16.))
            // The photo of the author is drawn over the rows: `messages/faces.rs`.
            .when(photo, |el| el.child(div().flex_none().w(px(PHOTO_SKIP))))
            .child(content)
            .children(cover)
            .child(check)
            .into_any_element()
    }
}

/// The emoji of a message that is nothing else and is shown large.
pub fn lone_emoji(message: &Message) -> Option<Vec<u16>> {
    emoji::isolated(&message.text).filter(|_| crate::stickers::options::options().large && !message.hides())
}

/// HistoryInner::computeRenderSelection: an album is chosen when all of it is.
fn all_chosen(message: &Message, album: &[Message], context: &RowContext) -> bool {
    let chosen = |part: &Message| context.chosen.as_ref().is_some_and(|ids| ids.contains(&part.id));
    chosen(message) && album.iter().all(chosen)
}

/// Whether a message is shown without a bubble.
pub fn alone_or_round(message: &Message, alone: &Option<Vec<u16>>) -> bool {
    match &message.media {
        Some(media) => matches!(media.kind, MediaKind::Sticker | MediaKind::Circle),
        None => message.card.is_none() && alone.is_some(),
    }
}

/// The bubble, its width, and whether the reactions are inside. It is at least
/// `wide` when there are buttons below.
#[allow(clippy::too_many_arguments)]
pub fn bubble(
    message: &Message,
    album: &[Message],
    first: bool,
    last: bool,
    sent: Option<Tick>,
    room: f32,
    wide: f32,
    fold: Option<Fold>,
    more: &RowMore,
    context: &RowContext,
    window: &Window,
) -> (Div, f32, bool) {
    let RowContext { kind, scale, view, .. } = context;
    let sold = message.paid.as_ref().map(|paid| paid.album(message)).unwrap_or_default();
    let album = if sold.is_empty() { album } else { &sold };
    let scale = *scale;
    let out = sent.is_some();
    let right = out && !context.wide;
    let full = room.clamp(182., BUBBLE_MAX);
    let max = full - 22.; // msgPadding 11
    let time = message.stamp();
    let time_width = measure(&time, 200., FontWeight::NORMAL, window).0;
    let name = (first && !out && *kind != ChatKind::Private).then(|| message.sender.clone());
    let topic = more.topics.get(&message.thread).filter(|_| first);

    let radius = |on_author_side: bool, joined: bool, tail: bool| match (on_author_side, joined, tail)
    {
        (true, true, _) => SMALL,
        (true, false, true) => 0.,
        _ => LARGE,
    };
    // A picture at the very bottom has no tail below it.
    let tail = message.media.is_none() || !message.text.is_empty();
    let radii = [
        radius(!right, !first, false),
        radius(right, !first, false),
        radius(right, !last, tail),
        radius(!right, !last, tail),
    ];
    let chosen = all_chosen(message, album, context);
    // HistoryInner: a click on the time of a message chooses it.
    let choose = || {
        let (view, id) = (view.clone(), message.id);
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.choose_message(id, false, cx));
        }
    };
    // The time also pulls the message out of the chat, with all of its album.
    let pulled = || {
        let ids = album.iter().map(|part| part.id).chain([message.id]);
        std::rc::Rc::new(ids.collect::<BTreeSet<i64>>())
    };
    let plate = || {
        let plate = time_plate(message, time_width, sent, c("msgDateImgBg"), c("msgDateImgFg"), context)
            .right(px(4.)) // msgDateImgDelta
            .bottom(px(4.))
            .id(("stamp-plate", message.id as u64))
            .on_click(choose());
        crate::chats::carry::pulls(plate, pulled(), context)
    };
    let photo = message.media.as_ref().map(|media| {
        let limit = if media.kind == MediaKind::Gif { GIF_MAX } else { MEDIA_MAX };
        let (w, h) = fit(media.width, media.height, full.min(limit), limit);
        if !album.is_empty() {
            let w = full.min(MEDIA_MAX);
            return (media, w, crate::media::album::height(album, w));
        }
        (media, w.max(PHOTO_MIN), h.max(PHOTO_MIN))
    });
    let picture = |id, media: &Media, context: &RowContext, size: (f32, f32), radii| {
        let shown = match album {
            [] => picture(id, media, context, size, radii).children(post::cover(message, message.id, context)),
            album => crate::media::album::mosaic(message, album, size.0, radii, context),
        };
        let shown = shown.children(post::price_tag(message));
        shown.when(chosen && album.is_empty(), |el| el.child(veil(radii)))
    };
    if let Some((media, w, h)) = photo
        && message.text.is_empty()
        && message.reply.is_none()
        && message.origin.is_none()
        && message.comments.is_none()
        && message.via.is_empty()
        && name.is_none()
        && topic.is_none()
    {
        return (picture(message.id, media, context, (w, h), radii).child(plate()), w, false);
    }

    let (mut text_width, mut text_height) = ((wide - 22.).max(0.), 0.);
    let pin = pin_width(message);
    let info = time_width + pin + if out { STATE } else { 0. };
    let reacted = !message.reactions.is_empty();
    let mut long = Vec::new();
    if !message.text.is_empty() {
        let key = (context.chat, message.id);
        let text =
            rich::measure(key, &message.text, &message.entities, max, &context.selecting, window);
        let lines = text.lines as f32 * rich::line_height();
        let framed =
            message.fact.is_some() || message.page.as_ref().is_some_and(|page| !page.above);
        let (widest, below) = if reacted || framed {
            (text.widest, 0.)
        } else {
            fit_time(text.widest, text.last, 0, info, max)
        };
        text_width = text_width.max(widest);
        text_height = lines + below + text.extra;
        long = text.long;
    }
    let width_of = |text: &str, weight| measure(text, 4000., weight, window).0;
    let faces = reactions::whose(message, more.pair.as_ref(), &more.faces);
    let laid = reactions::lay_chips(&message.reactions, faces, max, &width_of);
    let mut chips_height = 0.;
    if reacted {
        let (widest, height) = fit_time(laid.width, laid.last, 1, info, max);
        text_width = text_width.max(widest);
        chips_height = laid.height + height - LINE;
    }
    if message.poll.is_some() || message.tasks.is_some() {
        text_width = text_width.max(max.min(340.));
    }
    if message.raffle.is_some() {
        text_width = text_width.max(max.min(giveaway::ROOM));
    }
    if message.comments.is_some() {
        text_width = text_width.max(max.min(240.));
    }
    let rank = name.as_ref().and_then(|_| more.marks.rank(message, context.chat));
    if let Some(name) = &name {
        let sign = if more.marks.has_sign(message.sender_id) { ranks::SIGN } else { 0. };
        let rank = rank.as_ref().map_or(0., |(role, rank)| ranks::room(*role, width_of(rank, FontWeight::NORMAL)));
        text_width = text_width.max((width_of(name, FontWeight::SEMIBOLD) + sign + rank).min(max));
    }
    if let Some(topic) = topic {
        text_width = text_width.max((width_of(&topic.name, FontWeight::NORMAL) + tabs::BUTTON).min(max));
    }
    let origin = message.origin.as_ref().map(|origin| {
        let text = if message.story.is_some() { t("own_story_by") } else { t("own_forwarded_from") };
        let width = width_of(text, FontWeight::NORMAL)
            + 4.
            + width_of(&origin.name, FontWeight::SEMIBOLD);
        text_width = text_width.max(width.min(max));
        (origin.clone(), text, width)
    });
    let via = (!message.via.is_empty() && origin.is_none()).then(|| format!("@{}", message.via));
    if let Some(via) = &via {
        let width = width_of(t("own_via"), FontWeight::NORMAL) + 4. + width_of(via, FontWeight::SEMIBOLD);
        text_width = text_width.max(width.min(max));
    }
    if let Some(reply) = &message.reply {
        text_width = text_width.max(quote_width(reply, window).min(max));
    }
    if let Some(card) = &message.card {
        let button = crate::media::speech::button_room(message, context.chat);
        text_width = text_width.max((playback::card_width(card, max) + button).min(max));
        if let CardKind::Document { thumb: Some(_), .. } = card.kind {
            // Document::thumbedLinkMaxWidth: the time stands beside the longest of the links.
            let link = playback::LINKS.map(|key| width_of(&crate::kit::lang::t(key).to_uppercase(), FontWeight::SEMIBOLD));
            let link = link.into_iter().fold(0., f32::max);
            text_width = text_width.max((playback::THUMB_TEXT + link + 14. + info).min(max));
        }
    }
    if message.fact.is_some() {
        text_width = text_width.max(max.min(280.));
    }
    if message.page.is_some() {
        text_width = text_width.max(crate::messages::previews::width(max));
    }
    if let Some((_, w, _)) = photo {
        text_width = text_width.max(w.max(200.) - 22.); // historyPhotoBubbleMinWidth
    }

    // ChatStyle::messageStyle: a chosen message has its own colours.
    let (bg, fg, date_fg) = match (out, chosen) {
        (true, false) => (context.bubble.unwrap_or(c("msgOutBg")), c("historyTextOutFg"), c("msgOutDateFg")),
        (true, true) => {
            let bg = chosen_bg(c("msgOutBg"), c("msgOutBgSelected"));
            (bg, c("historyTextOutFgSelected"), c("msgOutDateFgSelected"))
        }
        (false, false) => (c("msgInBg"), c("historyTextInFg"), c("msgInDateFg")),
        (false, true) => {
            let bg = chosen_bg(c("msgInBg"), c("msgInBgSelected"));
            (bg, c("historyTextInFgSelected"), c("msgInDateFgSelected"))
        }
    };
    let mut bubble = div()
        .relative()
        .w(px(text_width + 22.))
        .px(px(11.)) // msgPadding
        .py(px(8.))
        .bg(bg)
        .text_color(fg)
        .rounded_tl(px(radii[0]))
        .rounded_tr(px(radii[1]))
        .rounded_br(px(radii[2]))
        .rounded_bl(px(radii[3]))
        .shadow(vec![gpui::BoxShadow::new(px(0.), px(SHADOW), shade(out, chosen))]);
    let headless =
        name.is_none() && topic.is_none() && message.reply.is_none() && origin.is_none() && via.is_none();
    let width = text_width + 22.;
    let accent = c(match (out, chosen) {
        (true, false) => "msgOutServiceFg",
        (true, true) => "msgOutServiceFgSelected",
        (false, false) => "windowActiveTextFg",
        (false, true) => "msgInServiceFgSelected",
    });
    let bar = message.comments.map(|count| {
        let faces = more.repliers(message, album);
        interact::comments_bar(message, count, &faces, (accent, bg), context)
    });
    let about = message.raffle.as_ref().map(|_| giveaway::view_button(message, accent, context));
    let lift = if bar.is_some() { COMMENTS } else { 0. } + if about.is_some() { giveaway::BUTTON } else { 0. };
    let bar = (lift > 0.).then(|| div().mx(px(-11.)).mb(px(-8.)).children(about).children(bar));
    if let Some(name) = name {
        let color = if chosen { accent } else { peer_name(message.sender_id) };
        let name = div()
            .id(("sender", message.id as u64))
            .cursor_pointer()
            .on_click(show_sender(message.sender_id, view))
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(emoji::text(&name));
        bubble = bubble.child(
            div()
                .h(px(LINE))
                .flex()
                .items_center()
                .child(name)
                .children(more.marks.sign(message.sender_id, color, context))
                .children(rank.map(|(role, rank)| ranks::pill(role, rank))),
        );
    }
    bubble = bubble.children(topic.map(|topic| tabs::topic_button(message, topic, accent, context)));
    if let Some((origin, text, width)) = origin {
        let (view, from, chat) = (view.clone(), message.clone(), context.chat);
        // CursorState::Forwarded: the words that have no room in the line
        let whole = SharedString::from(format!("{text}{}", origin.name));
        let line = tip_where(div(), move |bounds, _, _, _| (bounds.size.width < px(width)).then(|| whole.clone()));
        bubble = bubble.child(
            line
                .id(("origin", message.id as u64))
                .h(px(LINE))
                .flex()
                .gap(px(4.))
                .text_color(accent)
                .child(div().flex_none().whitespace_nowrap().child(text.trim_end()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&origin.name)),
                )
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |this, cx| this.side_origin(chat, &from, false, window, cx));
                }),
        );
    }
    if let Some(via) = via {
        let (view, bot) = (view.clone(), format!("{via} "));
        bubble = bubble.child(
            div()
                .id(("via", message.id as u64))
                .h(px(LINE))
                .flex()
                .gap(px(4.))
                .text_color(accent)
                .cursor_pointer()
                .child(div().flex_none().child(t("own_via_2")))
                .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(via))
                .on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        // HistoryMessageVia: with Ctrl it is the profile of the bot.
                        if window.modifiers().control {
                            let link = format!("tg://resolve?domain={}&profile", bot.trim_matches(['@', ' ']));
                            this.open_telegram_link(link, false, window, cx);
                        } else if this.can_write() {
                            this.composer.update(cx, |field, cx| field.set(&bot, cx));
                            window.focus(&this.composer.focus_handle(cx), cx);
                        }
                    });
                }),
        );
    }
    if let Some(reply) = &message.reply {
        let color = if out { c("msgOutServiceFg") } else { peer_name(reply.author_id) };
        // historyReplyTop/Bottom 2
        bubble = bubble
            .child(quote(reply, message.id, color, color.opacity(0.12), context).my(px(2.)));
    }
    if let Some((media, _, h)) = photo {
        // Pictures reach the edges of the bubble.
        let captioned = !message.text.is_empty();
        let top = if headless { [radii[0], radii[1]] } else { [0.; 2] };
        let edge = !captioned && bar.is_none();
        let bottom = if edge { [radii[2], radii[3]] } else { [0.; 2] };
        let corners = [top[0], top[1], bottom[0], bottom[1]];
        bubble = bubble.child(
            picture(message.id, media, context, (text_width + 22., h), corners)
                .ml(px(-11.))
                .mt(px(if headless { -8. } else { 5. })) // mediaInBubbleSkip
                .mb(px(if captioned { 5. } else if edge { -8. } else { 0. })) // mediaCaptionSkip
                .when(!captioned, |el| el.child(plate())),
        );
        if !captioned {
            return (bubble.children(bar), width, false);
        }
    }
    if let Some(card) = &message.card {
        let bare = message.text.is_empty() && message.page.is_none() && !reacted && bar.is_none();
        let large = [headless && radii[0] > SMALL, bare && radii[3] > SMALL];
        let row = playback::card_row(message, card, (out, chosen), large, text_width, context);
        let row = crate::chats::carry::pulls(row, std::rc::Rc::new([message.id].into()), context);
        bubble = bubble.child(row.when(!message.text.is_empty(), |el| el.mb(px(6.))));
    }
    if let Some(poll) = &message.poll {
        bubble = bubble.child(interact::poll_view(message, poll, (out, chosen), accent, date_fg, &more.counts, context));
    }
    if let Some(tasks) = &message.tasks {
        bubble = bubble.child(crate::messages::tasks::view(message, tasks, accent, date_fg, context));
    }
    if let Some(raffle) = &message.raffle {
        let plate = c(if out { "msgFileOutBg" } else { "msgFileInBg" });
        let words = more.raffles.get(&message.id);
        bubble = bubble.child(giveaway::view(message, raffle, words, &more.faces, (accent, bg, plate), context));
    }
    let look = Look {
        text: fg,
        link: c(match (out, chosen) {
            (true, false) => "historyLinkOutFg",
            (true, true) => "historyLinkOutFgSelected",
            (false, false) => "historyLinkInFg",
            (false, true) => "historyLinkInFgSelected",
        }),
        mono: c(match (out, chosen) {
            (true, false) => "msgOutMonoFg",
            (true, true) => "msgOutMonoFgSelected",
            (false, false) => "msgInMonoFg",
            (false, true) => "msgInMonoFgSelected",
        }),
        bar: accent,
        selection: c("msgInBgSelected"),
    };
    // The words of a voice message, with room for the time if it stands there
    let bare = message.text.is_empty() && message.page.is_none() && !reacted;
    let said = crate::media::speech::words(message, look, (text_width, bare.then_some(info)), context, window);
    bubble = bubble.children(said.map(|words| words.when(!bare, |el| el.mb(px(5.)))));
    // Message::draw: a quarter of the colour of links, over the text.
    let link = look.link;
    let framed = |above: bool| {
        let page = message.page.as_ref().filter(|page| page.above == above)?;
        Some(crate::messages::previews::view(message, page, accent, text_width, context))
    };
    let (above, below) = (framed(true), framed(false));
    bubble = bubble
        .children(above.map(|page| page.mb(px(5.))))
        .when(!message.text.is_empty(), |el| {
            let key = (context.chat, message.id);
            // One spare pixel so that rounding never adds a line break.
            let flight = more.flights.get(&message.id).map(|flight| flight.note());
            let words = div().relative().h(px(text_height)).mr(px(-1.)).text_color(date_fg).children(flight);
            el.child(words.child(rich::draw(
                key,
                &message.text,
                &message.entities,
                message.entities.iter().filter_map(|e| Some((e.range.clone(), context.frame(e)?))).collect(),
                context
                    .marked
                    .as_ref()
                    .map(|query| crate::search::finder::marks(&message.text, query))
                    .unwrap_or_default(),
                fold.as_ref().map(|fold| (fold.part.clone(), fold.places.clone())),
                &long,
                look,
                scale,
                &context.selecting,
                view,
            )))
        })
        .children(message.fact.as_ref().map(|text| {
            let last = !reacted && below.is_none();
            crate::messages::hush::fact_view(text, accent).mt(px(5.)).when(last, |el| el.mb(px(17.)))
        }))
        // The time stands below it.
        .children(below.map(|page| page.mt(px(5.)).mb(px(if reacted { 0. } else { 17. }))))
        .when(reacted, |el| {
            let ground = Ground::Bubble { out, chosen, bg };
            let chips = reactions::chips(message, &laid, text_width + 1. + reactions::INSET, ground, context);
            el.child(div().mt(px(5.)).ml(px(-reactions::INSET)).h(px(chips_height)).child(chips))
        })
        .when(bar.is_some(), |el| el.child(div().h(px(8.))))
        .children(bar);
    // A call has the time in its own line.
    let call = matches!(&message.card, Some(card) if matches!(card.kind, CardKind::Call { .. }));
    let stamped = !call || reacted;
    let (counts, clock) = counts(&time, date_fg, scale);
    bubble = bubble.when(stamped, |el| {
        el.child(
            tip_at_rest(div().id(("stamp", message.id as u64)), date_text(message))
                .absolute()
                .right(px(9. + if out { STATE } else { 0. }))
                .bottom(px(3. + lift))
                .text_color(date_fg)
                .flex()
                .whitespace_nowrap()
                .children(counts)
                .children(crate::messages::effects::mark(message, context))
                .when(pin > 0., |el| {
                    // The pin is at historyPinTop, which is the top of the line.
                    let slot = div().relative().flex_none().w(px(pin)).h(px(LINE));
                    el.child(slot.child(icon("history_pin", date_fg, scale).absolute().left_0().top_0()))
                })
                .child(clock.to_string())
                .on_click(choose())
                .map(|el| crate::chats::carry::pulls(el, pulled(), context)),
        )
    });
    if let Some(tick) = sent.filter(|_| stamped) {
        // historySendStatePosition (-17, -19) plus the icon's own (2, 4)
        bubble = bubble.child(
            div()
                .absolute()
                .right(px(9.))
                .bottom(px(3. + lift))
                .size_0()
                .child(
                    tick.draw(c(if chosen { "historyOutIconFgSelected" } else { "historyOutIconFg" }), scale)
                        .absolute()
                        .left(px(-15.))
                        .top(px(-15.)),
                ),
        );
    }
    if last {
        let tail = if right { "bubble_tail_flipped" } else { "bubble_tail" };
        let tail = icon(tail, bg, scale).absolute().bottom_0();
        // PaintBubbleGeneric: the shadow goes on under the tail.
        let under = div().absolute().bottom(px(-SHADOW)).w(px(TAIL)).h(px(SHADOW)).bg(shade(out, chosen));
        bubble = match right {
            true => bubble.child(tail.right(px(-TAIL))).child(under.right(px(-TAIL))),
            false => bubble.child(tail.left(px(-TAIL))).child(under.left(px(-TAIL))),
        };
    }
    let fold = fold.filter(|fold| fold.folded > 0.).map(|fold| {
        let color = Hsla { a: 0.25 * fold.folded * fold.solid, ..link };
        let paint = move |bubble, _, window: &mut Window, _: &mut App| {
            let lines = fold.places.borrow();
            for piece in drawn_together(&lines, bubble, fold.folded, window.scale_factor()) {
                window.paint_quad(gpui::fill(piece, color));
            }
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    });
    (bubble.children(fold), width, true)
}

/// adaptiveChatWideWidth: from this width on a chat is wide
pub const ADAPTIVE_WIDE: f32 = 880.;
/// WideChatWidth: the dates and other lines stand in the middle of this then
pub const WIDE_LINE: f32 = BUBBLE_MAX + 2. * PHOTO_SKIP + 2. * 16.;

/// The width of the picture of a tail
const TAIL: f32 = 6.;

/// msgShadow: how far the shadow of a bubble shows below it. It is the bubble
/// itself, that much lower: Images::PrepareCorners lays the same under the
/// rounded corners, and PaintBubbleGeneric a line between them.
// ponytail: GPUI lays it under the whole bubble, so a palette whose bubbles
// let the wallpaper through gets them darker by it; those of ours have no shadow.
const SHADOW: f32 = 2.;

fn shade(out: bool, chosen: bool) -> Hsla {
    c(match (out, chosen) {
        (true, false) => "msgOutShadow",
        (true, true) => "msgOutShadowSelected",
        (false, false) => "msgInShadow",
        (false, true) => "msgInShadowSelected",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_draws_itself_together_on_its_lines() {
        let at = |left: f32, top: f32, right: f32, bottom: f32| {
            Bounds::from_corners(point(px(left), px(top)), point(px(right), px(bottom)))
        };
        let bubble = at(0., 0., 200., 100.);
        let lines = [at(100., 20., 180., 38.), at(10., 38., 60., 56.)];
        // At the end there are the lines alone, and at the beginning the
        // bubble, once.
        assert_eq!(drawn_together(&lines, bubble, 1., 1.), lines);
        assert_eq!(drawn_together(&lines, bubble, 0., 1.), [bubble]);
        // On the way the lines cross, and nothing is covered twice.
        let half = drawn_together(&lines, bubble, 0.5, 1.);
        assert_eq!(half, [at(50., 10., 190., 19.), at(5., 19., 190., 69.), at(5., 69., 130., 78.)]);
        assert!(drawn_together(&[], bubble, 0.5, 1.).is_empty());
    }

    #[test]
    fn time_shares_the_last_line_when_it_fits() {
        assert_eq!(fit_time(50., 50., 1, 30., 408.), (90., 18.));
        // A long earlier line already leaves enough room.
        assert_eq!(fit_time(300., 50., 2, 30., 408.), (300., 36.));
    }

    #[test]
    fn time_goes_below_when_the_last_line_is_full() {
        assert_eq!(fit_time(400., 390., 3, 30., 408.), (400., 67.));
    }
}
