//! What the row of a chat shows besides its words: signs on the photo, the
//! small pictures of the last message, the parts of its text that are hidden,
//! and made-up chats that show all of it. Sizes are those of dialogs.style.

use crate::{
    kit::anim::{self, Doing},
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    kit::particles,
    kit::theme::c,
    messages::rich::{Kind, rects},
    telegram::model::{self, COVER, Chat, ChatKind, Mark, MediaKind, Message, Promo},
    ui::{LINE, Rustgram, rounded_avatar},
};
use gpui::{
    AnyElement, App, Context, Div, FontWeight, HighlightStyle, Hsla, PathBuilder,
    StyledText, Window, canvas, div, fill, linear_color_stop, linear_gradient, point,
    prelude::*, px, size,
};
use std::{ops::Range, time::Duration};
use tdlib_rs::{enums::ChatAction, types::ChatActionUploadingDocument};

/// The chats that Telegram itself writes in: kServiceNotificationsId,
/// isRepliesChat and isVerifyCodes of data_peer.cpp
pub const NEWS: i64 = 777000;
const REPLIES: i64 = 1271266957;
const CODES: i64 = 489000;
/// dialogsOnlineBadgeDuration: the sign in the corner of a photo comes and goes
const BADGE: u64 = 150;
/// The made-up people who are always doing something
const BUSY: [i64; 2] = [210, 211];

/// Which drawing of send_action_animations.cpp belongs to the words about
/// what somebody does: CreateImplementationsMap. The words are those of
/// `messages/typing.rs`, which does not hand out the action itself.
pub fn doing_kind(words: &str) -> Doing {
    let has = |part: &str| words.contains(part);
    match () {
        _ if has(t("own_video_message")) => Doing::Round,
        _ if has(t("lng_action_pinned_media_sticker")) => Doing::ChooseSticker,
        _ if has(t("own_is_recording")) => Doing::Record,
        _ if has(t("own_is_sending")) => Doing::Upload,
        _ => Doing::Typing,
    }
}

/// A chat with a name of its own, and mostly a picture
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Special {
    Saved,
    Replies,
    Codes,
}

impl Special {
    pub fn of(chat: &Chat, me: i64) -> Option<Self> {
        match chat.peer {
            peer if peer == me && chat.secret.is_none() => Some(Self::Saved),
            REPLIES => Some(Self::Replies),
            CODES => Some(Self::Codes),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Saved => t("lng_saved_messages"),
            Self::Replies => t("lng_replies_messages"),
            Self::Codes => t("lng_verification_codes"),
        }
    }

    /// What stands for the photo. The codes keep the photo of their chat.
    pub fn photo(self, side: f32, scale: f32) -> Option<Div> {
        let (top, bottom) = (c("historyPeerSavedMessagesBg"), c("historyPeerSavedMessagesBg2"));
        let base = div()
            .flex_none()
            .size(px(side))
            .rounded_full()
            .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
            .flex()
            .items_center()
            .justify_center();
        match self {
            Self::Saved => Some(base.child(bookmark(side))),
            Self::Replies => {
                Some(base.child(icon("replies_userpic", c("historyPeerUserpicFg"), scale)))
            }
            Self::Codes => None,
        }
    }
}

/// The photo of a chat, or what stands for it
pub fn photo_of(chat: &Chat, me: i64, side: f32, scale: f32) -> Div {
    Special::of(chat, me).and_then(|special| special.photo(side, scale)).unwrap_or_else(|| {
        // Groups with topics have rounded squares.
        let round = if chat.forum { side * 0.3 } else { side / 2. };
        rounded_avatar(chat.id, &chat.title, chat.photo.as_ref(), side, round)
    })
}

/// PaintSavedMessagesInner of empty_userpic.cpp: the outline of a bookmark
fn bookmark(side: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _: &mut App| {
            let line = (side * 0.055).round();
            let more = line % 2. + side % 2.;
            let width = (side * 0.15).round() * 2. + more;
            let height = (side * 0.19).round() * 2. + more;
            let add = (side * 0.064).round();
            let (left, top) = (((side - width) / 2.).floor(), ((side - height) / 2.).floor());
            let at = |x: f32, y: f32| bounds.origin + point(px(left + x), px(top + y));
            let mut path = PathBuilder::stroke(px(line));
            path.move_to(at(0., height));
            for (x, y) in [(0., 0.), (width, 0.), (width, height), (width / 2., height - add)] {
                path.line_to(at(x, y));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, c("historyPeerUserpicFg"));
            }
        },
    )
    .size(px(side))
}

/// FormatTTLBadge of format_values.cpp
fn timer_words(seconds: i32) -> String {
    const DAY: i64 = 86400;
    let time = seconds as i64;
    if time <= 9 * 3600 {
        tn("lng_hours_badge", time / 3600, &[])
    } else if time <= 6 * DAY {
        tn("lng_days_badge", time / DAY, &[])
    } else if time <= 3 * 7 * DAY {
        tn("lng_weeks_badge", time / (DAY * 7), &[])
    } else if time <= 11 * 31 * DAY {
        tn("lng_months_badge", time / (DAY * 31), &[])
    } else if time <= 366 * DAY {
        tn("lng_years_badge", (time as f64 / (DAY * 365) as f64).round() as i64, &[])
    } else {
        String::new()
    }
}

/// PaintTimerIcon of ttl_icon.cpp: half a circle drawn, the other half dotted
fn timer_ring(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _: &mut App| {
            let center = bounds.center();
            let radius = bounds.size.width / 2.;
            // Angles are counted from the top, clockwise.
            let at = |part: f32| {
                let angle = part * std::f32::consts::TAU;
                point(center.x + radius * angle.sin(), center.y - radius * angle.cos())
            };
            let mut path = PathBuilder::stroke(px(1.5));
            path.move_to(at(0.5));
            for step in 1..=24 {
                path.line_to(at(0.5 + step as f32 / 48.));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
            for step in 1..6 {
                let dot = gpui::Bounds::new(
                    at(step as f32 / 12.) - point(px(0.75), px(0.75)),
                    size(px(1.5), px(1.5)),
                );
                window.paint_quad(fill(dot, color).corner_radii(px(0.75)));
            }
        },
    )
    .absolute()
    .inset(px(2.)) // dialogsTTLBadgeInnerMargins
}

/// The sign in the corner of a photo that stands at (10, 8) in its row, which
/// is the group "row": somebody is in the network, a call is on, the channel
/// is paid for, or messages disappear after a while. Row::updateCornerBadgeShown
/// has the first two in its upper layer and the timer in the lower one, and
/// one layer comes as the other goes: PaintCornerBadgeFrame.
pub fn corner(chat: &Chat, active: bool, scale: f32) -> Option<AnyElement> {
    let back = if active { c("dialogsBgActive") } else { c("dialogsBg") };
    let fore = c(if active { "dialogsOnlineBadgeFgActive" } else { "dialogsOnlineBadgeFg" });
    // The row shows through around the sign.
    let hole = move |el: Div| el.bg(back).when(!active, |el| el.group_hover("row", |s| s.bg(c("dialogsBgOver"))));
    if chat.subscribed {
        // dialogsSubscriptionBadgeSize, Skip and OutlineTwice
        let star = emoji::isolated("⭐")?.first().copied()?;
        let place = div().absolute().left(px(10. + 46. + 4. - 16. - 1.5)).top(px(8. + 46. + 4. - 16. - 1.5));
        let place = hole(place.size(px(16. + 3.)).rounded_full().p(px(1.5)));
        return Some(place.child(emoji::picture(star, 16., scale)).into_any_element());
    }
    let person = chat.kind == ChatKind::Private;
    let top = if person { chat.online } else { chat.calling };
    let timer = (chat.timer > 0).then(|| timer_words(chat.timer));
    // dialogsOnlineBadgeSize and Skip, or dialogsCallBadgeSize and Skip
    let (side, skip) = if person { (10., (0., 2.)) } else { (16., (-3., -3.)) };
    let middle = (10. + 46. - skip.0 - side / 2., 8. + 46. - skip.1 - side / 2.);
    let shown = [f32::from(top), f32::from(timer.is_some() && !top)];
    let sign = div().absolute().left_0().top_0();
    let (id, speaking) = (chat.id as u64, f32::from(chat.speaking));
    let sign = anim::follow(("corner", id), shown, BADGE, sign, move |el, [top, low]| {
        let el = el.children(timer.filter(|_| low > 0.).map(|words| timer_badge(words).opacity(low)));
        if top <= 0. {
            return el;
        }
        // A circle of `side` that grows from its middle, and around it a
        // transparent pen of dialogsOnlineBadgeStroke: half of the line
        // takes from the circle, the other half from the photo.
        let (cut, dot) = ((side + 2.) * top, (side - 2.) * top);
        // SpeakingAnimation: three bars in the colour of the row, which move
        // while somebody speaks
        let bars = anim::follow(("speaking", id), [speaking], anim::SPEAKING, div(), move |el, [started]| {
            let [middle, beside] = anim::speaking_bars(started);
            let bar = |(left, half): (f32, f32)| {
                let bar = div().absolute().left(px(dot / 2. + left)).top(px(dot / 2. - half));
                hole(bar.w(px(2.)).h(px(half * 2.)).rounded(px(1.)).opacity(top))
            };
            el.children([(-4., beside), (-1., middle), (2., beside)].map(bar))
                .when(started > 0., |el| el.child(anim::awake().absolute().size(px(dot))))
        });
        let dot = div().relative().size(px(dot)).rounded_full().bg(fore);
        let dot = dot.when(!person, |el| el.child(bars));
        let cut = div().absolute().left(px(middle.0 - cut / 2.)).top(px(middle.1 - cut / 2.)).size(px(cut));
        el.child(hole(cut.rounded_full().flex().items_center().justify_center()).child(dot))
    });
    Some(sign.into_any_element())
}

/// dialogsTTLBadgeSize and dialogsTTLBadgeSkip. The dark circle stands for
/// the blurred and darkened part of the photo.
fn timer_badge(words: String) -> Div {
    let fg = c("premiumButtonFg");
    div()
        .absolute()
        .left(px(10. + 46. - 20. + 1.))
        .top(px(8. + 46. - 20. + 1.))
        .size(px(20.))
        .rounded_full()
        .bg(c("msgDateImgBg"))
        .child(timer_ring(fg))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                // dialogsScamFont, down to dialogsTTLBadgeMinFont
                .text_size(px(if words.chars().count() > 2 { 7. } else { 9. }))
                .line_height(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(words),
        )
}

/// dialogsUnreadMention and dialogsUnreadReaction: a sign of 18 in the line
/// of the unread count.
pub fn sign(name: &'static str, color: Hsla, scale: f32) -> Div {
    div().flex_none().size(px(18.)).child(icon(name, color, scale))
}

/// dialogRowOpenBot: the button of a bot that has an app of its own.
pub fn open_button(active: bool) -> Div {
    let (bg, fg) = if active {
        (c("activeButtonFg"), c("activeButtonBg"))
    } else {
        (c("activeButtonBg"), c("activeButtonFg"))
    };
    div()
        .flex_none()
        .h(px(20.))
        .px(px(9.)) // half of the font's height on each side
        .pt(px(1.)) // textTop
        .rounded(px(10.))
        .bg(bg)
        .when(!active, |el| el.hover(|s| s.bg(c("activeButtonBgOver"))))
        .text_color(fg)
        .line_height(px(LINE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t("lng_profile_open_app_short"))
}

/// What stands in place of the date of a chat that Telegram has put on top.
pub fn promo_words(promo: &Promo) -> &'static str {
    match promo {
        Promo::Proxy => t("lng_proxy_sponsor"),
        Promo::News(_) => t("lng_badge_psa_default"),
    }
}

/// SpoilerLoginCode of history_item.cpp, which looks for
/// `(?<![\w\-#])(\d[\d\-]{least-2,6}\d)(?!\w\-)`: the first run of `least`
/// to 8 digits and dashes between two digits. Its `\w` knows only the Latin
/// letters, the digits and `_`, so a number right after a Russian word counts.
fn login_code(text: &str, least: usize) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    (0..bytes.len()).find_map(|at| {
        let joined = at > 0 && (word(&bytes[at - 1]) || matches!(bytes[at - 1], b'-' | b'#'));
        if !bytes[at].is_ascii_digit() || joined {
            return None;
        }
        let run = bytes[at..].iter().take(8).take_while(|b| b.is_ascii_digit() || **b == b'-').count();
        // The longest one first, as the expression tries them. It must not be
        // followed by a letter or a digit with a dash after it.
        let fits = |end: &usize| {
            let after = (bytes.get(*end), bytes.get(*end + 1));
            bytes[*end - 1].is_ascii_digit() && !matches!(after, (Some(b), Some(b'-')) if word(b))
        };
        (at + least.max(2)..=at + run).rev().find(fits).map(|end| at..end)
    })
}

/// What is not shown of the text of a message in the list of chats: what its
/// author has hidden, and the code of a sign-in.
fn hidden_parts(message: &Message, peer: i64) -> Vec<Range<usize>> {
    let spoilers = message.entities.iter().filter(|entity| entity.kind == Kind::Spoiler);
    let mut hidden: Vec<Range<usize>> = spoilers.map(|entity| entity.range.clone()).collect();
    let least = match peer {
        NEWS => 5, // kMinLoginCode
        CODES => 4,
        _ => 0,
    };
    if least > 0
        && !message.out
        && let Some(code) = login_code(&message.text, least)
        // Formatting that begins before the code must not reach into it.
        && !message.entities.iter().any(|e| e.range.start < code.start && e.range.end > code.start)
    {
        hidden.push(code);
    }
    hidden
}

/// The words of the last message in the row of its chat
#[derive(Default)]
pub struct Words {
    pub text: String,
    /// Custom emoji and hidden parts, by their places in `text`
    pub marks: Vec<Mark>,
    pub hidden: Vec<Range<usize>>,
}

/// With small pictures before them, the words are the caption alone. `shown`
/// are the messages of one album, or the last message.
fn words(shown: &[&Message], pictures: bool, peer: i64) -> Words {
    let Some(last) = shown.last() else { return Words::default() };
    let said = shown.iter().find(|message| !message.text.is_empty()).unwrap_or(last);
    if pictures && said.text.is_empty() && shown.len() > 1 {
        return Words { text: t("lng_in_dlg_album").into(), ..Words::default() };
    }
    let text = if pictures && !said.text.is_empty() {
        said.text.replace('\n', " ")
    } else {
        said.preview()
    };
    if said.poll.is_some() || said.tasks.is_some() || !text.ends_with(&said.text.replace('\n', " ")) {
        return Words { text, ..Words::default() };
    }
    // The text stands at the end, after what the message is.
    let skip = text.len() - said.text.len();
    let moved = |range: Range<usize>| range.start + skip..range.end + skip;
    let marks = model::marks(&said.entities).into_iter().map(|(range, id)| (moved(range), id));
    Words {
        marks: marks.collect(),
        hidden: hidden_parts(said, peer).into_iter().map(moved).collect(),
        text,
    }
}

impl Rustgram {
    /// SessionController::openPeerStories: the stories of the chat whose photo
    /// has the ring, and of nobody after it. Returns whether there are any.
    pub fn watch_ring(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(stories) = self.stories.iter().find(|stories| stories.chat == chat).cloned() else { return false };
        let at = stories.ids.iter().position(|id| *id > stories.read).unwrap_or(0);
        self.watch_all(vec![stories], 0, at, window, cx);
        true
    }

    /// The small pictures of the last message of a chat, up to three for an
    /// album (kMaxPreviewImages), and its words.
    pub fn chat_row_last(&self, chat: &Chat, scale: f32) -> (Vec<Div>, Words) {
        let Some(last) = chat.last.as_ref() else { return Default::default() };
        let mut shown = vec![last];
        if last.album != 0 && chat.messages.last().is_some_and(|m| m.id == last.id) {
            shown = chat.messages.iter().rev().take_while(|m| m.album == last.album).collect();
            shown.reverse();
        }
        let picture = |message: &&Message| {
            let media = message.media.as_ref().filter(|_| !message.vanishes && message.service.is_none())?;
            let film = media.clip.is_some() && media.kind != MediaKind::Gif;
            // dialogsMiniPreview, and its corners are dialogsMiniPreviewRadius
            let square = crate::messages::thumb::square(media, media.veiled, &self.files, 16.);
            Some(
                square
                    .filter(|_| media.kind != MediaKind::Sticker)?
                    .mt(px(1.)) // dialogsMiniPreviewTop
                    .mr(px(2.)) // dialogsMiniPreviewSkip
                    .when(film && !media.veiled, |el| {
                        let play = icon("dialogs_dialogs_mini_play", c("videoPlayIconFg"), scale);
                        el.child(play.absolute().left_0().top_0())
                    }),
            )
        };
        let pictures: Vec<Div> = shown.iter().filter_map(picture).take(3).collect();
        let words = words(&shown, !pictures.is_empty(), chat.peer);
        (pictures, words)
    }
}

/// The parts in their order. Those that meet have become one, so that none
/// of them stays open behind another.
fn merged(mut parts: Vec<Range<usize>>) -> Vec<Range<usize>> {
    parts.sort_by_key(|part| part.start);
    parts.dedup_by(|next, before| {
        let meets = next.start < before.end;
        if meets {
            before.end = before.end.max(next.end);
        }
        meets
    });
    parts
}

/// A text in which `model::covered` has hidden something, in another place
/// than its message: particles instead of the signs that stand for it.
pub fn veiled_text(content: &str, own: Vec<emoji::Own>) -> AnyElement {
    let text = emoji::prepare(content).text;
    let hidden = text.match_indices(COVER).map(|(at, sign)| at..at + sign.len()).collect();
    covered_text(content, own, hidden, None)
}

/// The words of a row. What is hidden has no letters, and particles of their
/// colour, or of that of the text, in their place, as inside a chat.
pub fn covered_text(
    content: &str,
    own: Vec<emoji::Own>,
    hidden: Vec<Range<usize>>,
    color: Option<Hsla>,
) -> AnyElement {
    let emoji::Prepared { text, emoji } = emoji::prepare(content);
    let whole = |range: &Range<usize>| {
        range.start < range.end
            && range.end <= text.len()
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end)
    };
    let hidden = merged(hidden.into_iter().filter(whole).collect());
    if hidden.is_empty() {
        return emoji::text_with(content, own);
    }
    let covers = |at: usize| hidden.iter().any(|range| range.contains(&at));
    // Emoji under the particles are not drawn at all.
    let emoji: Vec<_> = emoji.into_iter().filter(|(range, _)| !covers(range.start)).collect();
    // A clear colour would be mixed with that of the text and leave it as it is.
    let clear = HighlightStyle { fade_out: Some(1.), ..Default::default() };
    let mut styles: Vec<_> = hidden.iter().map(|range| (range.clone(), clear)).collect();
    styles.extend(emoji.iter().map(|(range, _)| (range.clone(), HighlightStyle::default())));
    styles.sort_by_key(|(range, _)| range.start);
    let styled = StyledText::new(text)
        .with_highlights(styles)
        .with_font_family_overrides(emoji.iter().map(|(r, _)| (r.clone(), emoji::FAMILY.into())));
    let layout = styled.layout().clone();
    let over = canvas(
        |_, _, _| (),
        move |bounds, _, window: &mut Window, cx: &mut App| {
            let style = window.text_style();
            let font_size = style.font_size.to_pixels(window.rem_size());
            let shown = layout.text();
            let height = layout.line_height();
            for (range, index) in &emoji {
                let glyph = range.start..range.start + emoji::HOLDER.len();
                // Truncated text ends before the emoji that did not fit.
                if shown.get(glyph.clone()) == Some(emoji::HOLDER)
                    && let Some(end) = layout.position_for_index(glyph.end)
                {
                    let side = emoji::place(end, font_size, height).size.width.as_f32();
                    let side = side * window.scale_factor();
                    let own = own.iter().find(|own| own.range.contains(&range.start));
                    match own.and_then(|own| own.motions.show(own.file, &own.path, (side, side))) {
                        Some(frame) => emoji::paint_own(frame, end, font_size, height, window),
                        None => emoji::paint(*index, end, font_size, height, window),
                    }
                }
            }
            let place = |range: &Range<usize>| {
                // Three dots of the cut text are still covered.
                let end = range.end.min(shown.len());
                if range.start < end { rects(&layout, range.start..end, layout.bounds().bottom()) } else { Vec::new() }
            };
            let places: Vec<_> = hidden.iter().flat_map(place).collect();
            particles::cover(&places, bounds.origin, Default::default(), Some(color.unwrap_or(style.color)), window, cx);
        },
    );
    div().relative().child(styled).child(over.absolute().size_0()).into_any_element()
}

impl Rustgram {
    /// Two of the made-up people are busy for as long as the program runs:
    /// one records a voice message and the other sends a file. Like Telegram
    /// they say so again every five seconds. With `--alive` more goes on,
    /// every four seconds: one of them comes and goes, the other does one
    /// thing after another, and the connection is lost and found.
    pub fn chat_rows_demo_busy(&mut self, cx: &mut Context<Self>) {
        let alive = std::env::args().any(|arg| arg == "--alive");
        let actions = [
            ChatAction::UploadingDocument(ChatActionUploadingDocument { progress: 50 }),
            ChatAction::RecordingVideoNote,
            ChatAction::ChoosingSticker,
            ChatAction::Typing,
            ChatAction::RecordingVoiceNote,
        ];
        cx.spawn(async move |this, cx| {
            for step in 0.. {
                let done = this.update(cx, |this, cx| {
                    let [speaks, sends] = BUSY;
                    this.on_action(speaks, speaks, &ChatAction::RecordingVoiceNote, cx);
                    this.on_action(sends, sends, &actions[if alive { step % actions.len() } else { 0 }], cx);
                    if alive {
                        if let Some(chat) = this.chat_mut(speaks) {
                            chat.online = step % 2 == 0;
                        }
                        let lost = step % 4 >= 2;
                        this.chat_list.proxy = step % 8 >= 4;
                        this.link = lost.then(|| (t("lng_connecting"), std::time::Instant::now() - Duration::from_secs(2)));
                    }
                    cx.notify();
                });
                if done.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(if alive { 4 } else { 5 })).await;
            }
        })
        .detach();
    }
}

/// Made-up chats that show what a row can say. Their messages have numbers of
/// their own, from 5000 on.
pub fn demo() -> Vec<Chat> {
    use crate::messages::rich::Entity;
    let now = model::now();
    let mut next = 5000;
    let mut chat = |id: i64, kind, title: &str, ago: i64, text: &str| {
        next += 1;
        let mut chat = Chat::new(id, kind, title);
        chat.status = "был(а) недавно".into();
        chat.read_outbox = i64::MAX;
        chat.messages = vec![Message {
            id: next,
            sender_id: id,
            sender: title.into(),
            text: text.into(),
            date: now - ago * 60,
            ..Message::default()
        }];
        chat
    };
    let private = ChatKind::Private;

    // The last three messages are one album.
    let mut album = chat(201, private, "Фото с дачи", 330, "Яблони зацвели 🌸");
    for (number, kind) in [(1, MediaKind::Photo), (2, MediaKind::Video)] {
        let mut part = album.messages[0].clone();
        (part.id, part.text) = (part.id + 100 * number, String::new());
        part.media = Some(model::demo_media(kind));
        album.messages.push(part);
    }
    album.messages[0].media = Some(model::demo_media(MediaKind::Photo));
    album.messages.iter_mut().for_each(|message| message.album = 5001);

    let mut film = chat(202, private, "Видео без подписи", 340, "");
    film.messages[0].media = Some(model::demo_media(MediaKind::Video));

    let mut secret = chat(203, private, "Сюрприз", 350, "Подарим ей билеты на концерт, только тихо");
    let part = "билеты на концерт";
    let start = secret.messages[0].text.find(part).expect("part of the text");
    secret.messages[0].entities.push(Entity { range: start..start + part.len(), kind: Kind::Spoiler });
    let mut veiled = model::demo_media(MediaKind::Photo);
    veiled.veiled = true;
    secret.messages[0].media = Some(veiled);

    let mut fading = chat(204, private, "Исчезающие", 360, "Через неделю этого не будет");
    fading.timer = 7 * 86400;

    let mut calling = chat(205, ChatKind::Group, "Киноклуб", 370, "Заходите, начинаем");
    (calling.calling, calling.speaking, calling.status) = (true, true, "8 участников".into());
    calling.messages[0].sender_id = 21;
    calling.messages[0].sender = "Кирилл".into();

    let mut bot = chat(206, private, "Игровой бот", 380, "Ваш ход!");
    (bot.bot, bot.main_app, bot.status) = (true, true, "бот".into());

    let mut paid = chat(207, ChatKind::Channel, "Закрытый клуб", 390, "Запись эфира уже в канале");
    (paid.subscribed, paid.status) = (true, "512 подписчиков".into());

    let mut news = chat(NEWS, private, "Telegram", 400, "Код для входа: 51734. Никому его не давайте.");
    news.status = "сервисные уведомления".into();

    let mut codes = chat(CODES, private, "Verification Codes", 410, "Код 4821 для входа на example.com");
    let mut replies = chat(REPLIES, private, "Replies", 420, "Тимур ответил на ваш комментарий");
    (codes.bot, replies.bot) = (true, true);

    let mut promo = chat(208, ChatKind::Channel, "Канал прокси", 430, "Спасибо, что вы с нами");
    promo.promo = Some(Promo::Proxy);

    let mut liked = chat(209, private, "Вера Орлова", 440, "Договорились 👍");
    (liked.messages[0].out, liked.messages[0].sender_id, liked.hearts) = (true, 1, 1);

    // `chat_rows_demo_busy` keeps these two doing something.
    let mut speaks = chat(BUSY[0], private, "Денис Орехов", 60, "Сейчас наговорю, так быстрее");
    (speaks.online, speaks.status) = (true, "в сети".into());
    let sends = chat(BUSY[1], private, "Катя Лисицына", 70, "Договор пришлю файлом");

    let mut chats =
        vec![album, film, secret, fading, calling, bot, paid, news, codes, replies, promo, liked, speaks, sends];
    for chat in &mut chats {
        chat.last = chat.messages.last().cloned();
        let order = chat.last.as_ref().map_or(0, |message| message.date);
        let folder = match chat.kind {
            ChatKind::Private => 1,
            ChatKind::Group => 2,
            ChatKind::Channel => 3,
        };
        chat.place(folder, order, false);
        chat.place(model::ALL, order, false);
    }
    chats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::rich::Entity;

    #[test]
    fn codes_of_sign_ins_are_found() {
        assert_eq!(login_code("Login code: 51734. Do not give it", 5), Some(12..17));
        assert_eq!(login_code("Код 4821 для входа", 5), None);
        assert_eq!(login_code("Код 4821 для входа", 4).map(|r| r.len()), Some(4));
        // A dash belongs to the code, but not at its end.
        assert_eq!(login_code("code 123-456- now", 5), Some(5..12));
        assert_eq!(login_code("order #12345 and a12345", 5), None);
        assert_eq!(login_code("in 2025", 5), None);
        // Only Latin letters join a number, and of a longer one the first eight digits count.
        let skip = "код".len();
        assert_eq!(login_code("код12345", 5), Some(skip..skip + 5));
        assert_eq!(login_code("123456789", 5), Some(0..8));
        // No letter or digit with a dash may follow, so the code gets shorter or is none.
        assert_eq!(login_code("123456789-", 5), Some(0..7));
        assert_eq!(login_code("12345a-", 5), None);
    }

    #[test]
    fn hidden_parts_that_meet_are_one() {
        assert_eq!(merged(vec![6..9, 0..4, 2..5, 3..4]), vec![0..5, 6..9]);
    }

    #[test]
    fn a_row_hides_spoilers_and_codes() {
        let mut message = Message { text: "тайна: 12345".into(), ..Message::default() };
        let start = "тайна: ".len();
        message.entities = vec![Entity { range: 0.."тайна".len(), kind: Kind::Spoiler }];
        assert_eq!(hidden_parts(&message, 3), vec![0.."тайна".len()]);
        assert_eq!(hidden_parts(&message, NEWS), vec![0.."тайна".len(), start..start + 5]);
        message.out = true;
        assert_eq!(hidden_parts(&message, NEWS).len(), 1);
        // After the name of a picture everything stands further on.
        message.media = Some(model::demo_media(MediaKind::Photo));
        let skip = "Фотография, ".len();
        assert_eq!(words(&[&message], false, 3).hidden, vec![skip..skip + "тайна".len()]);
        let said = words(&[&message], true, 3);
        assert_eq!((said.text.as_str(), said.hidden), ("тайна: 12345", vec![0.."тайна".len()]));
        message.text.clear();
        assert_eq!(words(&[&message, &message], true, 3).text, t("lng_in_dlg_album"));
    }

    #[test]
    fn every_action_has_its_drawing() {
        let kinds = [
            ("печатает", Doing::Typing),
            ("Лена записывает голосовое", Doing::Record),
            ("записывает видео", Doing::Record),
            ("отправляет файл", Doing::Upload),
            ("отправляет фото", Doing::Upload),
            ("записывает кружок", Doing::Round),
            ("отправляет кружок", Doing::Round),
            ("выбирает стикер", Doing::ChooseSticker),
            ("выбирает место", Doing::Typing),
            ("играет", Doing::Typing),
            ("3 печатают", Doing::Typing),
        ];
        for (words, kind) in kinds {
            assert_eq!(doing_kind(words), kind, "{words}");
        }
    }

    #[test]
    fn timers_are_told_in_short() {
        let said = [3600, 86400, 7 * 86400, 31 * 86400, 365 * 86400].map(timer_words);
        assert_eq!(said, ["1ч", "1д", "1н", "1м", "1г"]);
    }
}
