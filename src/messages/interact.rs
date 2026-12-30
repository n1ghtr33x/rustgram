//! The parts of a message that answer to clicks: buttons of bots, reactions,
//! polls and the way to the comments. Also what their clicks and links do.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    telegram::model::{self, Button, ButtonLook, Message, Poll, Press, Reaction, ReactionKind, plural},
    messages::rich::Link,
    kit::theme::c,
    ui::{RowContext, Rustgram, menu_stop, popup_of},
    bots::webapp::{From, Launch},
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, Corners, Div,
    FontWeight, Hsla, MouseButton, PathBuilder, Pixels, Point, RenderImage, Stateful, Window,
    canvas, deferred, div, img, point, prelude::*, px, size,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const BUTTON: f32 = 36.; // msgBotKbButton.height
const BUTTON_SKIP: f32 = 4.;
const SPINNER: f32 = 14.;
const CHIP: f32 = 26.;
const CHIP_SKIP: f32 = 4.; // reactionInlineBetween
/// Height of the way to the comments.
pub const COMMENTS: f32 = 38.;

/// An address that may be handed to the browser. Other programs are never
/// started from messages.
pub fn web_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if raw.is_empty() || raw.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return None;
    }
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(raw.to_string());
    }
    // `host:port` is fine, `scheme:` is not.
    let host = lower.split(['/', '?', '#']).next().unwrap_or("");
    let port = host.split_once(':').is_none_or(|(_, port)| {
        !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit())
    });
    (host.contains('.') && port).then(|| format!("http://{raw}"))
}

/// Links that lead to something inside Telegram.
pub fn is_telegram(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("tg:") {
        return true;
    }
    let rest = lower.strip_prefix("https://").or(lower.strip_prefix("http://")).unwrap_or(&lower);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    ["t.me", "telegram.me", "telegram.dog"].contains(&host) || host.ends_with(".t.me")
}

/// 1234 as `1,2K`, as Telegram shortens counts.
pub fn short_count(n: i32) -> String {
    let short = |unit: i32, name: &str| match (n / unit, n / (unit / 10) % 10) {
        (whole, 0) => format!("{whole}{name}"),
        (whole, tenth) => format!("{whole},{tenth}{name}"),
    };
    match n {
        ..1000 => n.max(0).to_string(),
        ..1_000_000 => short(1000, "K"),
        _ => short(1_000_000, "M"),
    }
}

impl Rustgram {
    pub fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(text));
        self.notify_user("Скопировано".into(), cx);
    }

    /// What is selected in the open chat.
    pub fn selected_text(&self) -> Option<String> {
        let state = self.selecting.borrow();
        let key = state.key();
        let message = self.chat(key.0)?.messages.iter().find(|m| m.id == key.1)?;
        state.picked(key, &message.text)
    }

    /// A click on a link in a message.
    pub fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        if self.story.is_some() && self.story_link(&link, window, cx) {
            return;
        }
        match link {
            Link::Url(url) | Link::Hidden(url) if is_telegram(&url) => {
                self.open_telegram_link(url, window, cx)
            }
            Link::Url(url) => self.open_address(&url, cx),
            // The words may promise something else than the address.
            Link::Hidden(url) => match web_address(&url) {
                Some(url) => self.ask(Dialog::Open(url), window, cx),
                None => self.notify_user("Такие ссылки не поддерживаются".into(), cx),
            },
            Link::Mention(name) => {
                self.open_public(name.trim_start_matches('@').to_string(), None, window, cx)
            }
            Link::User(id) => self.open_profile(id, cx),
            Link::Tag(tag) => {
                // The list of chats shows what was found.
                self.forums.open = None;
                self.search.update(cx, |search, cx| search.set(&tag, cx));
            }
            Link::Command(command) => {
                if self.can_write() {
                    self.send_plain(command, cx);
                }
            }
            Link::Email(address) => {
                if address.chars().all(|ch| ch.is_alphanumeric() || "@.-_+".contains(ch)) {
                    cx.open_url(&format!("mailto:{address}"));
                }
            }
            Link::Phone(number) => self.copy_text(number, cx),
            Link::Time(seconds) => {
                let key = self.selecting.borrow().key();
                self.play_from(key, seconds, cx);
            }
        }
    }

    pub fn open_address(&mut self, url: &str, cx: &mut Context<Self>) {
        match web_address(url) {
            Some(url) => cx.open_url(&url),
            None => self.notify_user("Такие ссылки не поддерживаются".into(), cx),
        }
    }

    /// A click on a button under a message of a bot.
    pub fn press_button(
        &mut self,
        chat: i64,
        message: i64,
        press: Press,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match press {
            Press::Url(url) => self.follow(Link::Hidden(url), window, cx),
            Press::Login { url, button } => {
                self.press_login((chat, message, button), url, window, cx)
            }
            Press::Copy(text) => self.copy_text(text, cx),
            Press::User(id) => self.open_profile(id, cx),
            Press::Callback(data) => self.call_back(chat, message, data, cx),
            Press::Giveaway => self.ask_giveaway(chat, message, cx),
            Press::Secret(data) => {
                self.ask_form(crate::settings::account::Step::Press { chat, message, data }, window, cx)
            }
            Press::Text(text) => {
                self.send_plain(text, cx);
                if self.chat(chat).and_then(|c| c.keyboard.as_ref()).is_some_and(|k| k.one_time) {
                    self.keyboard_open = false;
                }
            }
            Press::Phone => self.ask(Dialog::Phone { bot: chat }, window, cx),
            Press::App(url) => {
                let sender = self.message(chat, message).map(|message| message.sender_id);
                let Some(bot) = sender else { return };
                self.launch(Launch { chat, bot, from: From::Button { url } }, window, cx)
            }
            Press::KeyboardApp { url, text } => {
                let Some(bot) = self.chat(chat).map(|chat| chat.peer) else { return };
                self.launch(Launch { chat, bot, from: From::Keyboard { url, text } }, window, cx)
            }
            Press::Buy => self.open_bill(chat, message, window, cx),
            Press::Game => {
                let sender = self.message(chat, message).map(|message| message.sender_id);
                let Some(bot) = sender else { return };
                self.launch(Launch { chat, bot, from: From::Game { message } }, window, cx)
            }
            Press::Inline { question, here } => {
                let Some(message) = self.message(chat, message) else { return };
                // The message may have been written by somebody else through the bot.
                let via = self.people.iter().find(|(_, person)| {
                    !message.via.is_empty() && person.username == message.via
                });
                let bot = via.map_or(message.sender_id, |(id, _)| *id);
                self.switch_inline(bot, question, here, window, cx)
            }
            Press::Place => self.ask_form(crate::settings::account::Step::Place { chat }, window, cx),
            Press::Poll { quiz } => {
                self.ask_poll(chat, window, cx);
                if let Some(Dialog::Poll(making)) = &mut self.dialog {
                    making.quiz = quiz;
                }
            }
            Press::Hand { button, want } => {
                self.ask_hand((chat, message), button, want, window, cx)
            }
        }
    }

    /// Adds the user's reaction, or takes it back.
    pub fn react(&mut self, chat: i64, message: i64, kind: ReactionKind, cx: &mut Context<Self>) {
        self.menu = None;
        if kind == ReactionKind::Paid {
            self.notify_user("Платные реакции пока не поддерживаются".into(), cx);
            return;
        }
        let found = self.message(chat, message).map(|m| {
            m.reactions.iter().any(|reaction| reaction.kind == kind && reaction.chosen)
        });
        let Some(chosen) = found else { return };
        self.burst = (!chosen).then(|| Burst {
            chat,
            message,
            kind: kind.clone(),
            start: Instant::now(),
            around: None,
        });
        if let (false, ReactionKind::Emoji(emoji)) = (chosen, &kind) {
            self.load_burst(emoji.clone(), cx);
        }
        if self.td.is_some() {
            self.send_reaction(chat, message, kind, !chosen, cx);
            return;
        }
        if let Some(message) = self.message_mut(chat, message) {
            toggle_reaction(&mut message.reactions, kind);
        }
        self.refresh();
        cx.notify();
    }

    /// A click on an answer of a poll.
    fn choose(&mut self, chat: i64, message: i64, option: usize, cx: &mut Context<Self>) {
        let Some(poll) = self.message(chat, message).and_then(|m| m.poll.as_ref()) else { return };
        if poll.shows_results() {
            return;
        }
        if poll.multiple {
            let picks = self.picks.entry((chat, message)).or_default();
            if !picks.remove(&option) {
                picks.insert(option);
            }
            cx.notify();
        } else {
            self.vote(chat, message, vec![option], cx);
        }
    }

    fn submit_picks(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(picks) = self.picks.remove(&(chat, message)).filter(|picks| !picks.is_empty()) {
            self.vote(chat, message, picks.into_iter().collect(), cx);
        }
    }

    /// No options take the vote back.
    pub fn vote(&mut self, chat: i64, message: i64, options: Vec<usize>, cx: &mut Context<Self>) {
        if self.td.is_some() {
            self.send_vote(chat, message, options, cx);
            return;
        }
        if let Some(poll) = self.message_mut(chat, message).and_then(|m| m.poll.as_mut()) {
            poll.vote(&options);
        }
        self.refresh();
        cx.notify();
    }

    /// The buttons that a bot offers instead of typing.
    pub fn reply_keyboard(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.selected.and_then(|id| self.chat(id))?;
        let keyboard = chat.keyboard.as_ref().filter(|_| self.keyboard_open)?;
        let (id, message) = (chat.id, keyboard.message);
        let rows = keyboard.rows.iter().enumerate().map(|(y, row)| {
            div().flex().gap(px(8.)).children(row.iter().enumerate().map(|(x, button)| {
                let press = button.press.clone();
                div()
                    .id(("key", y * 100 + x))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(36.)) // botKbButton
                    .px(px(8.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(match button.look {
                        ButtonLook::Usual => c("botKbBg"),
                        ButtonLook::Primary => c("botKbPrimaryBg"),
                        ButtonLook::Danger => c("botKbDangerBg"),
                        ButtonLook::Success => c("botKbSuccessBg"),
                    })
                    .hover(|s| s.bg(c("botKbDownBg")))
                    .relative()
                    .child(crate::kit::anim::ripple_of("ripple", crate::kit::anim::Shape::Rounded(6.), "botKbDownBg"))
                    .text_color(c("botKbColor"))
                    .child(div().min_w_0().truncate().child(emoji::text(&button.text)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.press_button(id, message, press.clone(), window, cx)
                    }))
            }))
        });
        let _ = scale;
        Some(
            div()
                .id("keyboard")
                .flex_none()
                .max_h(px(224.))
                .overflow_y_scroll()
                .bg(c("historyComposeAreaBg"))
                .border_t_1()
                .border_color(c("shadowFg"))
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(rows),
        )
    }

    /// The commands of a bot over its button.
    pub fn commands_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut at: Point<Pixels> = self.commands_open?;
        let chat = self.selected.and_then(|id| self.chat(id))?;
        // Above the button; long lists scroll.
        let height = (chat.commands.len() as f32 * 32.).min(320.);
        at.y = (at.y - px(height + 44.)).max(px(0.));
        let items: Vec<_> = chat
            .commands
            .iter()
            .enumerate()
            .map(|(i, (command, about))| {
                let command = format!("/{command}");
                let entry = div()
                    .id(("command", i))
                    .px(px(16.))
                    .py(px(7.))
                    .max_w(px(340.))
                    .flex()
                    .gap(px(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(command.clone()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c("windowSubTextFg"))
                            .child(emoji::text(about)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commands_open = None;
                        this.send_plain(command.clone(), cx);
                    }));
                // The arrows go through the commands, not to the list of them.
                menu_stop(entry)
            })
            .collect();
        let list = div()
            .id("command-list")
            .h(px(height))
            .overflow_y_scroll()
            .children(items);
        Some(popup_of(
            at,
            vec![list],
            cx.listener(|this, _, _, cx| {
                this.commands_open = None;
                cx.notify();
            }),
        ))
    }
}

/// Without Premium a message has one reaction of a person.
/// A reaction that the user has just chosen.
#[derive(Clone)]
pub struct Burst {
    pub chat: i64,
    pub message: i64,
    pub kind: ReactionKind,
    pub start: Instant,
    /// Telegram's animation around it, once it is known
    pub around: Option<i32>,
}

/// How long small copies fly from a reaction, and how many
const FLIGHT: u64 = 900;
const COPIES: usize = 7;
/// The side of Telegram's animation around a reaction
const AROUND: f32 = 100.;

/// Where a copy is at `t` from 0 to 1, from the middle of the reaction, and its size.
fn flight(copy: usize, t: f32) -> (f32, f32, f32) {
    let side = copy as f32 / (COPIES - 1) as f32 * 2. - 1.;
    let high = 34. + 22. * ((copy * 5 % COPIES) as f32 / COPIES as f32);
    // Up quickly, then down like a thrown ball
    let y = -4. * high * t * (1. - t) + 14. * t * t;
    (side * 46. * t, y, 13. * (1. - t * t * t))
}

impl Burst {
    fn draw(&self, picture: Option<Arc<RenderImage>>, context: &RowContext) -> Option<AnyElement> {
        // The centre of the emoji in its chip
        let at = |side: f32| div().absolute().left(px(16. - side / 2.)).top(px((CHIP - side) / 2.)).size(px(side));
        let side = AROUND * context.scale;
        let playing = self.around.and_then(|file| {
            context.motions.once(file, context.files.get(&file)?, (side, side))
        });
        if let Some(frame) = playing {
            return Some(deferred(at(AROUND).child(img(frame).size_full())).into_any_element());
        }
        let picture = picture.filter(|_| self.around.is_none())?;
        fountain(self.start, picture, CHIP, 1.).map(|copies| {
            at(CHIP).child(copies).into_any_element()
        })
    }
}

/// Copies of a picture that fly from the middle of a square place with this side.
pub fn fountain(
    start: Instant,
    picture: Arc<RenderImage>,
    place_side: f32,
    times: f32,
) -> Option<AnyElement> {
    {
        if start.elapsed() >= crate::kit::anim::span(FLIGHT) {
            return None;
        }
        let copies = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let t = start.elapsed().as_secs_f32() / crate::kit::anim::span(FLIGHT).as_secs_f32();
                let center = bounds.center();
                for (x, y, side) in (0..COPIES).map(|copy| flight(copy, t.min(1.))) {
                    let (x, y, side) = (x * times, y * times, side * times);
                    let half = point(px(side / 2.), px(side / 2.));
                    let place = Bounds::new(center + point(px(x), px(y)) - half, size(px(side), px(side)));
                    let _ = window.paint_image(place, place, Corners::default(), picture.clone(), 0, false);
                }
                window.request_animation_frame();
            },
        );
        let place = div().absolute().left_0().top_0().size(px(place_side));
        Some(deferred(place.child(copies.size_full())).into_any_element())
    }
}

fn toggle_reaction(reactions: &mut Vec<Reaction>, kind: ReactionKind) {
    let chosen = reactions.iter().any(|r| r.kind == kind && r.chosen);
    for reaction in reactions.iter_mut().filter(|r| r.chosen) {
        reaction.chosen = false;
        reaction.count -= 1;
    }
    if !chosen {
        match reactions.iter_mut().find(|r| r.kind == kind) {
            Some(reaction) => {
                reaction.chosen = true;
                reaction.count += 1;
            }
            None => reactions.push(Reaction { kind, count: 1, chosen: true }),
        }
    }
    reactions.retain(|r| r.count > 0);
}

type Measure<'a> = &'a dyn Fn(&str, FontWeight) -> f32;

/// The width that the buttons under a message ask for.
pub fn keyboard_width(message: &Message, measure: Measure) -> f32 {
    let row = |row: &Vec<Button>| {
        let widest = row
            .iter()
            .map(|button| measure(&button.text, FontWeight::SEMIBOLD) + 46.)
            .fold(0f32, f32::max);
        row.len() as f32 * (widest + BUTTON_SKIP) - BUTTON_SKIP
    };
    message.buttons.iter().map(row).fold(0f32, f32::max)
}

/// Turns at the right edge of a button until the bot answers.
fn spinner() -> impl IntoElement {
    div()
        .absolute()
        .right(px(4.))
        .top(px((BUTTON - SPINNER) / 2. - 1.))
        .size(px(SPINNER))
        .with_animation(
            "bot-answer",
            Animation::new(Duration::from_millis(900)).repeat(),
            |el, turn| el.child(arc(turn)),
        )
}

/// Three quarters of a circle, turned by a part of a full turn.
fn arc(turn: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width / 2. - px(1.);
            let mut path = PathBuilder::stroke(px(2.));
            for step in 0..=24 {
                let angle = (turn + 0.75 * step as f32 / 24.) * std::f32::consts::TAU;
                let at = point(center.x + radius * angle.sin(), center.y - radius * angle.cos());
                if step == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, c("msgServiceFg"));
            }
        },
    )
    .size_full()
}

pub fn inline_keyboard(message: &Message, width: f32, context: &RowContext) -> Div {
    let (chat, id, scale) = (context.chat, message.id, context.scale);
    let rows = message.buttons.iter().enumerate().map(|(y, row)| {
        div().flex().gap(px(BUTTON_SKIP)).children(row.iter().enumerate().map(|(x, button)| {
            let (press, view) = (button.press.clone(), context.view.clone());
            let waiting = matches!(&press, Press::Callback(data)
                if context.waiting.as_ref().is_some_and(|w| *w == (chat, id, data.clone())));
            let corner = match &press {
                Press::Url(_) | Press::Login { .. } => Some("inline_button_url"),
                Press::Copy(_) => Some("inline_button_copy"),
                Press::App(_) => Some("inline_button_web"),
                _ => None,
            };
            div()
                .id(("inline", (id as u64).wrapping_mul(1000) + (y * 10 + x) as u64))
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(BUTTON))
                .px(px(10.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(match button.look {
                    ButtonLook::Usual => crate::kit::backdrop::service_bg(),
                    ButtonLook::Primary => c("botKbInlinePrimaryBg"),
                    ButtonLook::Danger => c("botKbInlineDangerBg"),
                    ButtonLook::Success => c("botKbInlineSuccessBg"),
                })
                .text_color(c("msgServiceFg"))
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|s| s.opacity(0.85))
                .active(|s| s.opacity(0.6))
                .border_1()
                .border_color(if waiting { c("windowBgActive") } else { gpui::black().opacity(0.) })
                .child(crate::kit::anim::ripple_of("ripple", crate::kit::anim::Shape::Rounded(8.), "msgBotKbRippleBg"))
                .child(
                    div()
                        .min_w_0()
                        // The loading must not cover the text.
                        .when(waiting, |el| el.px(px(11.)))
                        .truncate()
                        .child(emoji::text(&button.text)),
                )
                .children(corner.map(|name| {
                    // msgBotKbIconPadding
                    icon(name, c("msgBotKbIconFg"), scale).absolute().right(px(4.)).top(px(4.))
                }))
                .when(waiting, |el| el.child(spinner()))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let press = press.clone();
                    let _ = view
                        .update(cx, |this, cx| this.press_button(chat, id, press, window, cx));
                })
        }))
    });
    div().w(px(width)).mt(px(BUTTON_SKIP)).flex().flex_col().gap(px(BUTTON_SKIP)).children(rows)
}

/// How reactions share the lines: the width of each, and the height and the
/// width of the last line of all.
pub struct Chips {
    widths: Vec<f32>,
    pub width: f32,
    pub last: f32,
    pub height: f32,
}

pub fn lay_chips(reactions: &[Reaction], max: f32, measure: Measure) -> Chips {
    let mut chips = Chips { widths: Vec::new(), width: 0., last: 0., height: 0. };
    for reaction in reactions {
        let count = measure(&short_count(reaction.count), FontWeight::SEMIBOLD);
        let width = 7. + 18. + 4. + count + 9.;
        if chips.last > 0. && chips.last + CHIP_SKIP + width <= max {
            chips.last += CHIP_SKIP + width;
        } else {
            chips.last = width;
            chips.height += CHIP + if chips.height > 0. { CHIP_SKIP } else { 0. };
        }
        chips.width = chips.width.max(chips.last);
        chips.widths.push(width);
    }
    chips
}

/// The reactions to a message. `plain` when they lie outside of the bubble.
pub fn chips(
    message: &Message,
    laid: &Chips,
    max: f32,
    plain: bool,
    accent: Hsla,
    context: &RowContext,
) -> Div {
    let (chat, id) = (context.chat, message.id);
    let items = message.reactions.iter().zip(&laid.widths).enumerate().map(|(i, (reaction, width))| {
        let (kind, view) = (reaction.kind.clone(), context.view.clone());
        let (bg, fg) = match (reaction.chosen, plain) {
            (true, _) => (c("msgFileInBg"), c("historyFileInIconFg")),
            (false, true) => (crate::kit::backdrop::service_bg(), c("msgServiceFg")),
            (false, false) => (accent.opacity(0.15), accent),
        };
        let symbol = match &reaction.kind {
            ReactionKind::Emoji(emoji) => emoji.clone(),
            ReactionKind::Custom(id) => {
                context.custom.get(id).map_or("❔".into(), |custom| custom.emoji.clone())
            }
            ReactionKind::Paid => "⭐".into(),
        };
        let own = match &reaction.kind {
            ReactionKind::Custom(id) => context.custom_picture(*id, 18.),
            _ => None,
        };
        let burst = context.burst.as_ref().filter(|burst| {
            (burst.chat, burst.message) == (chat, id) && burst.kind == reaction.kind
        });
        let sparks = burst.and_then(|burst| {
            let picture = match &reaction.kind {
                ReactionKind::Custom(id) => context.custom_frame(*id),
                _ => None,
            };
            let usual = || {
                let found = emoji::isolated(&symbol)?;
                Some(emoji::sprite(found[0], 18., context.scale))
            };
            burst.draw(picture.or_else(usual), context)
        });
        div()
            .id(("reaction", (id as u64).wrapping_mul(1000) + i as u64))
            .flex_none()
            .w(px(*width))
            .h(px(CHIP))
            .rounded(px(CHIP / 2.))
            .pl(px(7.))
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .bg(bg)
            .text_color(fg)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.opacity(0.85))
            .child(match emoji::isolated(&symbol) {
                _ if own.is_some() => div().children(own).into_any_element(),
                Some(found) => emoji::picture(found[0], 18., context.scale).into_any_element(),
                None => div().w(px(18.)).child(symbol).into_any_element(),
            })
            .child(short_count(reaction.count))
            .when(reaction.count >= 1000, |el| crate::kit::tooltip::tip_at_rest(el, reaction.count.to_string()))
            .relative()
            .children(sparks)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let kind = kind.clone();
                let _ = view.update(cx, |this, cx| this.react(chat, id, kind, cx));
            })
    });
    div().w(px(max)).flex().flex_wrap().gap(px(CHIP_SKIP)).children(items)
}

/// The way from a post to its comments, at the bottom of the bubble.
pub fn comments_bar(message: &Message, count: i32, accent: Hsla, context: &RowContext) -> Stateful<Div> {
    let (chat, id, view) = (context.chat, message.id, context.view.clone());
    div()
        .id(("comments", id as u64))
        .h(px(COMMENTS))
        .px(px(11.))
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .border_t_1()
        .border_color(accent.opacity(0.2))
        .text_color(accent)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.85))
        .child(icon("history_comments", accent, context.scale))
        .child(div().flex_1().min_w_0().truncate().child(comments_label(count)))
        .child(icon("history_comments_open", accent, context.scale))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.open_comments(chat, id, window, cx));
        })
}

pub fn comments_label(count: i32) -> String {
    match count {
        ..=0 => "Прокомментировать".into(),
        n => format!("{n} {}", plural(n, ["комментарий", "комментария", "комментариев"])),
    }
}

/// A poll below its message. The time goes into its last line.
/// `(out, selected)` tells whose message it is and whether it is chosen.
pub fn poll_view(
    message: &Message,
    poll: &Poll,
    (out, selected): (bool, bool),
    accent: Hsla,
    dim: Hsla,
    context: &RowContext,
) -> Div {
    // msgFileBg, and historyPollChoiceRight with historyPollChosen upon it
    let (filling, sign) = match (out, selected) {
        (true, false) => ("msgFileOutBg", "historyFileOutIconFg"),
        (true, true) => ("msgFileOutBgSelected", "historyFileOutIconFgSelected"),
        (false, false) => ("msgFileInBg", "historyFileInIconFg"),
        (false, true) => ("msgFileInBgSelected", "historyFileInIconFgSelected"),
    };
    let (chat, id, scale) = (context.chat, message.id, context.scale);
    let results = poll.shows_results();
    let picks = context.picks.get(&(chat, id));
    let kind = match (poll.closed, poll.quiz.is_some(), poll.anonymous) {
        (true, ..) => "Итоги опроса",
        (false, true, true) => "Анонимная викторина",
        (false, true, false) => "Викторина",
        (false, false, true) => "Анонимный опрос",
        (false, false, false) => "Опрос",
    };
    let options = poll.options.iter().enumerate().map(|(i, option)| {
        let view = context.view.clone();
        let picked = picks.is_some_and(|picks| picks.contains(&i));
        // Only quizzes know right from wrong.
        let right = poll.quiz.filter(|_| results).filter(|right| *right >= 0);
        let wrong = option.chosen && right.is_some_and(|right| right != i as i32);
        // Poll::Options::paintFilling: Incorrect, Correct and Default
        let correct = option.chosen && right == Some(i as i32) && !out;
        let (color, sign) = match (wrong, correct) {
            (true, _) => (c("boxTextFgError"), c("activeButtonFg")),
            (_, true) => (c("boxTextFgGood"), c("activeButtonFg")),
            _ => (c(filling), c(sign)),
        };
        let mark = match (results, right == Some(i as i32), option.chosen) {
            (true, true, _) => Some("poll_choice_right"),
            (true, false, true) if wrong => Some("poll_choice_wrong"),
            (true, false, true) => Some("poll_choice_right"),
            _ => None,
        };
        div()
            .id(("option", (id as u64).wrapping_mul(1000) + i as u64))
            .relative()
            .pl(px(38.))
            .pt(px(8.))
            .pb(px(if results { 12. } else { 10. }))
            .when(!results, |el| {
                el.cursor_pointer().child(
                    // historyPollRadio
                    div()
                        .absolute()
                        .left(px(2.))
                        .top(px(8.))
                        .size(px(18.))
                        .rounded(px(if poll.multiple { 4. } else { 9. }))
                        .border_2()
                        .border_color(if picked { accent } else { dim })
                        .when(picked, |el| el.bg(accent))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(picked, |el| {
                            el.child(icon("poll_select_check", sign, scale))
                        }),
                )
            })
            .when(results, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(8.))
                        .w(px(34.))
                        .flex()
                        .justify_end()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}%", option.percent)),
                )
                .child(
                    div().absolute().left(px(38.)).right(px(4.)).bottom(px(3.)).h(px(4.)).child(
                        div()
                            .h_full()
                            .min_w(px(4.)) // historyPollFillingMin
                            .w(gpui::relative(option.percent as f32 / 100.))
                            .rounded(px(2.))
                            .bg(color),
                    ),
                )
            })
            .children(mark.map(|name| {
                div()
                    .absolute()
                    .left(px(20.))
                    .bottom(px(-2.))
                    .size(px(14.))
                    .rounded_full()
                    .bg(color)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(name, sign, scale))
            }))
            .child(emoji::text(&option.text))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| this.choose(chat, id, i, cx));
            })
    });
    let ready = picks.is_some_and(|picks| !picks.is_empty());
    let voters = if poll.quiz.is_some() {
        ["ответ", "ответа", "ответов"]
    } else {
        ["голос", "голоса", "голосов"]
    };
    let total = match poll.total {
        0 => "Нет голосов".to_string(),
        n => format!("{n} {}", plural(n, voters)),
    };
    let view = context.view.clone();
    div()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&poll.question)))
        .child(div().mt(px(2.)).text_color(dim).child(kind))
        .children(options)
        .child(if poll.multiple && !results {
            div()
                .id(("vote", id as u64))
                .mt(px(4.))
                .text_color(if ready { accent } else { dim })
                .font_weight(FontWeight::SEMIBOLD)
                .when(ready, |el| {
                    el.cursor_pointer().on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = view.update(cx, |this, cx| this.submit_picks(chat, id, cx));
                    })
                })
                .child(if ready { "Проголосовать".to_string() } else { total })
                .into_any_element()
        } else {
            div().mt(px(4.)).text_color(dim).child(total).into_any_element()
        })
}

/// The reactions offered above the menu of a message.
pub fn reaction_strip(
    message: i64,
    offered: &[String],
    chosen: &[Reaction],
    scale: f32,
    cx: &mut Context<Rustgram>,
) -> Stateful<Div> {
    let items: Vec<_> = offered
        .iter()
        .filter_map(|symbol| Some((symbol.clone(), emoji::isolated(symbol)?[0])))
        .enumerate()
        .map(|(i, (symbol, picture))| {
            let kind = ReactionKind::Emoji(symbol);
            let mine = chosen.iter().any(|r| r.chosen && r.kind == kind);
            div()
                .id(("offer", i))
                .size(px(32.)) // reactStripSize
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(mine, |el| el.bg(c("windowBgActive")))
                .hover(|s| s.bg(c("windowBgOver")))
                .child(emoji::picture(picture, 24., scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(chat) = this.selected {
                        this.react(chat, message, kind.clone(), cx);
                    }
                }))
        })
        .collect();
    div()
        .id("offers")
        .px(px(6.))
        .pb(px(5.))
        .mb(px(5.))
        .flex()
        .border_b_1()
        .border_color(c("shadowFg"))
        .on_mouse_down(MouseButton::Left, |_, _, cx: &mut App| cx.stop_propagation())
        .children(items)
}

/// The day of the last visit is no use for a post; its place is taken by this.
pub fn story_time(date: i64) -> String {
    let age = (model::now() - date).max(0) / 60;
    match age {
        0 => "только что".into(),
        1..60 => format!("{age} {} назад", plural(age as i32, ["минуту", "минуты", "минут"])),
        _ => model::date_time(date),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_reach_the_browser() {
        assert_eq!(web_address("https://a.b/c").as_deref(), Some("https://a.b/c"));
        assert_eq!(web_address("example.com/x?y=1").as_deref(), Some("http://example.com/x?y=1"));
        assert_eq!(web_address("example.com:8080/x").as_deref(), Some("http://example.com:8080/x"));
        for bad in [
            "file:///C:/Windows/System32/calc.exe",
            "C:\\Windows\\calc.exe",
            "javascript:alert(1)",
            "ms-settings:a.b",
            "ms.settings:open",
            "\\\\host.example\\share",
            "",
            "https://a b",
            "calc",
        ] {
            let found = web_address(bad);
            assert!(found.is_none_or(|url| url.starts_with("http://")), "{bad}");
        }
        assert_eq!(web_address("file:///C:/a.exe"), None);
        assert_eq!(web_address("ms.settings:open"), None);
    }

    #[test]
    fn telegram_links_are_recognised() {
        for yes in ["https://t.me/durov", "t.me/a/5", "tg://resolve?domain=a", "http://TELEGRAM.me/x"] {
            assert!(is_telegram(yes), "{yes}");
        }
        for no in ["https://t.me.example.com/x", "https://example.com/t.me", "https://nott.me/x"] {
            assert!(!is_telegram(no), "{no}");
        }
    }

    #[test]
    fn counts_are_short() {
        assert_eq!(short_count(999), "999");
        assert_eq!(short_count(1000), "1K");
        assert_eq!(short_count(12_480), "12,4K");
        assert_eq!(short_count(2_500_000), "2,5M");
    }

    #[test]
    fn one_reaction_at_a_time() {
        let kind = |s: &str| ReactionKind::Emoji(s.into());
        let mut reactions = vec![Reaction { kind: kind("👍"), count: 3, chosen: true }];
        toggle_reaction(&mut reactions, kind("🔥"));
        assert_eq!((reactions[0].count, reactions[0].chosen), (2, false));
        assert_eq!((reactions[1].count, reactions[1].chosen), (1, true));
        toggle_reaction(&mut reactions, kind("🔥"));
        assert_eq!(reactions.len(), 1);
    }

    #[test]
    fn reactions_wrap() {
        let measure = |_: &str, _: FontWeight| 7.;
        let reaction = Reaction { kind: ReactionKind::Paid, count: 1, chosen: false };
        let laid = lay_chips(&vec![reaction; 3], 100., &measure);
        assert_eq!((laid.width, laid.last, laid.height), (94., 45., 56.));
    }
}
