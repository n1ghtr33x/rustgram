//! The parts of a message that answer to clicks: buttons of bots, polls and
//! the way to the comments. Also what their clicks and links do.

use crate::kit::lang::{t, word};
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::tf,
    telegram::model::{Button, ButtonLook, Message, Poll, Press, Reaction, ReactionKind},
    messages::reactions::{self, Face},
    messages::rich::Link,
    kit::theme::c,
    messages::polls::Counts,
    kit::anim::{STILL, span},
    ui::{RowContext, Rustgram, measure, menu_stop, popup_of},
    bots::webapp::{From, Launch},
};
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, ClipboardItem, Context, Div,
    FontWeight, Hsla, Pixels, Point, Stateful, Window,
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::sync::atomic::Ordering;

pub use crate::messages::reactions::Burst;

const BUTTON: f32 = 36.; // msgBotKbButton.height
const BUTTON_SKIP: f32 = 4.;
/// bubbleRadiusLarge and bubbleRadiusSmall
const LARGE: f32 = 16.;
const SMALL: f32 = 6.;
/// historyCommentsButtonHeight
pub const COMMENTS: f32 = 40.;

/// Signs that are not seen or turn the text around: "gpj.exe" would look like
/// "exe.jpg", and one site like another.
pub fn is_unseen(ch: char) -> bool {
    matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{61c}')
}

/// An address that may be handed to the browser. Other programs are never
/// started from messages.
pub fn web_address(raw: &str) -> Option<String> {
    let coded = |ch: char| match is_unseen(ch) {
        true => ch.encode_utf8(&mut [0; 4]).bytes().map(|byte| format!("%{byte:02X}")).collect(),
        false => ch.to_string(),
    };
    let raw = &raw.trim().chars().map(coded).collect::<String>();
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
        self.notify_user(t("own_copied").into(), cx);
    }

    /// What is selected in the open chat.
    pub fn selected_text(&self) -> Option<String> {
        let state = self.selecting.borrow();
        let key = state.key();
        let Some(message) = self.message(key.0, key.1) else { return self.speech_picked() };
        state.picked(key, self.translated_text(key.0, message).unwrap_or(&message.text))
    }

    /// A click on a link that stands in no chat.
    pub fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_of(0, link, window, cx)
    }

    /// A click on a link in a message, or in what a bot or a person says about
    /// itself. `chat` is whose words these are: another one may be open.
    pub fn follow_of(&mut self, chat: i64, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        // What a link of the short card leads to would open under it.
        let leads = match &link {
            Link::Url(url) | Link::Hidden(url) => is_telegram(url),
            link => matches!(link, Link::User(_) | Link::Mention(_) | Link::Tag(_) | Link::Command(_)),
        };
        if leads && matches!(self.dialog, Some(Dialog::Card)) {
            self.close_boxes(window, cx);
        }
        if self.story.is_some() && self.story_link(&link, window, cx) || self.log_link(&link, cx) {
            return;
        }
        match link {
            Link::Url(url) if is_telegram(&url) => self.open_telegram_link(url, false, window, cx),
            // mayShowConfirmation: with Ctrl the user knows where it leads.
            Link::Hidden(url) if is_telegram(&url) => {
                let hidden = !window.modifiers().control;
                self.open_telegram_link(url, hidden, window, cx)
            }
            Link::Url(url) => self.open_address(&url, cx),
            Link::Hidden(url) if window.modifiers().control => self.open_address(&url, cx),
            // The words may promise something else than the address.
            Link::Hidden(url) => match web_address(&url) {
                Some(url) => self.ask(Dialog::Open(url), window, cx),
                None => self.notify_user(t("own_such_links_are_not").into(), cx),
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
            // BotCommandClickHandler: it goes to the chat that it stands in,
            // which is opened for that, and nowhere when there is none.
            Link::Command(command) => {
                // Only there: it may open later, or not at all.
                let send = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    if this.selected == Some(chat) && this.can_write() {
                        this.send_plain(command, cx);
                    }
                };
                match chat {
                    0 => {}
                    chat if self.selected == Some(chat) => send(self, window, cx),
                    chat => self.open_peer_then(chat, send, window, cx),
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
            None => self.notify_user(t("own_such_links_are_not").into(), cx),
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
            // Of the recent actions, where no bot answers
            Press::Callback(data) if message < 0 => self.follow(Link::Hidden(data), window, cx),
            Press::Callback(data) => self.call_back(chat, message, data, cx),
            Press::Secret(data) => {
                self.ask_form(crate::settings::account::Step::Press { chat, message, data }, window, cx)
            }
            Press::Text(text) => self.press_bot_words(chat, text, cx),
            Press::Suggest(choice) => self.suggest_press(chat, message, choice, window, cx),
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
            Press::Inline { question, to } => {
                let Some(message) = self.message(chat, message) else { return };
                // The message may have been written by somebody else through the bot.
                let via = self.people.iter().find(|(_, person)| {
                    !message.via.is_empty() && person.username == message.via
                });
                let bot = via.map_or(message.sender_id, |(id, _)| *id);
                match to {
                    Some(types) => self.ask_switch(bot, question, types, window, cx),
                    None => self.switch_inline(bot, question, true, window, cx),
                }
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
        self.react_from(chat, message, kind, None, cx);
    }

    /// The same for one that was chosen at `from` and flies from there.
    pub fn react_from(
        &mut self,
        chat: i64,
        message: i64,
        kind: ReactionKind,
        from: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if kind == ReactionKind::Paid {
            return self.star_ask_react_later(chat, message, cx);
        }
        let found = self.message(chat, message).map(|m| {
            m.reactions.iter().any(|reaction| reaction.kind == kind && reaction.chosen)
        });
        let Some(chosen) = found else { return };
        self.burst = (!chosen).then(|| Burst::new(chat, message, kind.clone(), from));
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
        self.bar.shown.counts.borrow_mut().entry(message).or_default().mine = !options.is_empty();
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

    /// The buttons that a bot offers instead of typing: BotKeyboard. `wide`
    /// is the width of the chat.
    pub fn reply_keyboard(&self, wide: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        const FONT: f32 = 15.; // botKbStyle
        let chat = self.selected.and_then(|id| self.chat(id))?;
        let keyboard = self.bot_keyboard().filter(|keyboard| !keyboard.hidden && !keyboard.rows.is_empty())?;
        let (id, message) = (chat.id, keyboard.message);
        let words = |button: &Button| measure(&button.text, 4000., FontWeight::SEMIBOLD, window).0 * FONT / 13.;
        // ReplyKeyboard::isEnoughSpace: four and more words in a row that do
        // not fit make all of the buttons small.
        let fits = keyboard.rows.iter().filter(|row| row.len() > 3).all(|row| {
            row.iter().map(words).sum::<f32>() + row.len() as f32 * 30. - 10. <= wide - 24.
        });
        // botKbButton and botKbTinyButton: height, margin and padding
        let (high, gap, pad) = if fits { (38., 10., 10.) } else { (25., 4., 3.) };
        // computeMaxFieldHeight and what the field leaves of it
        let field = self.composer.read(cx).scroll().bounds().size.height.as_f32().max(18.) + 28.;
        let most = window.viewport_size().height.as_f32() - crate::ui::title_height() - crate::ui::TOP_BAR - 16. - 49.;
        let most = (most.min(224.) - field).max(high + 12.);
        let high = crate::bots::keys::key_height(keyboard.rows.len(), high, gap, most - 13., keyboard.tall);
        let last = keyboard.rows.len().saturating_sub(1);
        let rows = keyboard.rows.iter().enumerate().map(|(y, row)| {
            div().flex_none().flex().gap(px(gap)).children(row.iter().enumerate().map(|(x, button)| {
                let press = button.press.clone();
                // kBotKeyboardRounding: only the corners of the whole are large.
                let (top, bottom) = (y == 0, y == last);
                let (left, right) = (x == 0, x + 1 == row.len());
                let round = |outer: bool| px(if outer { LARGE } else { SMALL });
                button_tip(div().id(("key", y * 100 + x)), button, pad, FONT)
                    .flex_1()
                    .min_w_0()
                    .h(px(high))
                    .px(px(pad))
                    .rounded_tl(round(top && left))
                    .rounded_tr(round(top && right))
                    .rounded_bl(round(bottom && left))
                    .rounded_br(round(bottom && right))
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
                    .relative()
                    .child(crate::kit::anim::ripple_of("ripple", crate::kit::anim::Shape::Rounded(SMALL), "botKbDownBg"))
                    .text_size(px(FONT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(match button.look {
                        ButtonLook::Usual => c("botKbColor"),
                        _ => gpui::white(),
                    })
                    .child(div().min_w_0().truncate().child(emoji::text(&button.text)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.press_button(id, message, press.clone(), window, cx)
                    }))
            }))
        });
        let keys = div()
                .id("keyboard")
                .flex_none()
                .max_h(px(most))
                .overflow_y_scroll()
                .bg(c("historyComposeAreaBg"))
                .border_t_1()
                .border_color(c("shadowFg"))
                .pl(px(10.))
                .pr(px(14.)) // botKbScroll
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(gap))
                .children(rows);
        let keys = crate::kit::scroll::scrolled("keyboard-scroll", keys, |bar| bar.solid());
        Some(div().flex_none().overflow_hidden().child(keys))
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
        let list = crate::kit::scroll::scrolled(
            "command-list-scroll",
            div()
                .id("command-list")
                .h(px(height))
                .overflow_y_scroll()
                .children(items),
            |bar| bar.solid(),
        );
        Some(popup_of(
            at,
            vec![div().id("commands").child(list)],
            cx.listener(|this, _, _, cx| {
                this.commands_open = None;
                cx.notify();
            }),
        ))
    }
}

/// Without Premium a message has one reaction of a person. Only the tags of
/// «Избранное» are several, and each is taken back by itself.
fn toggle_reaction(reactions: &mut Vec<Reaction>, kind: ReactionKind) {
    let chosen = reactions.iter().any(|r| r.kind == kind && r.chosen);
    for reaction in reactions.iter_mut().filter(|r| r.chosen && (!chosen || r.kind == kind)) {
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

/// KeyboardStyle::paintButtonLoading: until the bot answers, a light runs over
/// the button and along its edges, from the left of all the buttons to their
/// right. `wide` is their width. Without animations there is a clock.
fn loading(wide: f32, scale: f32) -> AnyElement {
    if STILL.load(Ordering::Relaxed) {
        // historySendingInvertedIcon with msgBotKbIconPadding
        let clock = icon("dialogs_dialogs_sending", c("historySendingInvertedIconFg"), scale);
        return clock.absolute().right(px(4.)).bottom(px(4.)).into_any_element();
    }
    // The light shows as much as the plate of the button does.
    let light = |most: f32| c("premiumButtonFg").opacity(most * crate::kit::backdrop::service_bg().a);
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
    };
    let run = move |id: &'static str, most: f32| {
        let (edge, middle) = (light(0.), light(most));
        let body = div().absolute().top_0().bottom_0().w(px(wide)).flex();
        body.child(half(edge, middle)).child(half(middle, edge)).with_animation(
            id,
            Animation::new(span(1100)).repeat(),
            move |el, t| el.left(px(wide * (2. * t - 1.))),
        )
    };
    let line = || div().absolute().left(px(SMALL)).right(px(SMALL)).h(px(1.)).overflow_hidden();
    div()
        .absolute()
        .inset(px(-1.)) // the border of the button
        .rounded(px(8.))
        .overflow_hidden()
        .child(run("bot-answer", 0.5)) // kMaxGlareOpaque
        .child(div().absolute().inset_0().rounded(px(8.)).border_1().border_color(light(0.5))) // kBgOutlineAlpha
        .child(line().top_0().child(run("bot-answer-top", 0.8))) // kFgOutlineAlpha
        .child(line().bottom_0().child(run("bot-answer-bottom", 0.8)))
        .into_any_element()
}

/// How much of a message lies under its bubble: the buttons, and one line of
/// reactions to what has no bubble.
pub fn below(message: &Message) -> f32 {
    let alone = crate::ui::alone_or_round(message, &crate::ui::lone_emoji(message));
    let chips = if alone && !message.reactions.is_empty() { 26. } else { 0. };
    message.buttons.len() as f32 * (BUTTON + BUTTON_SKIP) + chips
}

/// ReplyMarkupClickHandler::tooltip: the words that have no room in a button,
/// and the address that it opens. `pad` is what its sides take.
fn button_tip(element: Stateful<Div>, button: &Button, pad: f32, font: f32) -> Stateful<Div> {
    let (text, press) = (button.text.clone(), button.press.clone());
    crate::kit::tooltip::tip_where(element, move |bounds, _, window, _| {
        let url = match &press {
            Press::Copy(text) => return Some(tf("lng_bot_copy_text_tooltip", &[("text", text)]).into()),
            Press::Url(url) | Press::Login { url, .. } => url,
            _ => "",
        };
        let room = bounds.size.width.as_f32() - 2. * pad;
        let cut = measure(&text, 4000., FontWeight::SEMIBOLD, window).0 * font / 13. > room + 1.;
        let parts: Vec<&str> = [if cut { &text } else { "" }, url].into_iter().filter(|part| !part.is_empty()).collect();
        (!parts.is_empty()).then(|| parts.join("\n\n").into())
    })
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
            let place = div().id(("inline", (id as u64).wrapping_mul(1000) + (y * 10 + x) as u64));
            button_tip(place, button, 11., 13.)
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
                .border_color(gpui::black().opacity(0.))
                .child(crate::kit::anim::ripple_of("ripple", crate::kit::anim::Shape::Rounded(8.), "msgBotKbRippleBg"))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(emoji::text(&button.text)),
                )
                .children(corner.map(|name| {
                    // msgBotKbIconPadding
                    icon(name, c("msgBotKbIconFg"), scale).absolute().right(px(4.)).top(px(4.))
                }))
                .when(waiting, |el| el.child(loading(width, scale)))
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

/// The way from a post to its comments, at the bottom of the bubble:
/// Message::paintCommentsButton. `faces` are those who commented last, and
/// whether there is something new; `bg` is the colour of the bubble.
pub fn comments_bar(
    message: &Message,
    count: i32,
    (faces, fresh): &(Vec<Face>, bool),
    (accent, bg): (Hsla, Hsla),
    context: &RowContext,
) -> Stateful<Div> {
    let (chat, id, view) = (context.chat, message.id, context.view.clone());
    div()
        .id(("comments", id as u64))
        .h(px(COMMENTS))
        .pl(px(9.)) // historyCommentsSkipLeft
        .pr(px(8.)) // historyCommentsSkipRight
        .flex()
        .items_center()
        .gap(px(10.)) // historyCommentsSkipText
        .cursor_pointer()
        .border_t_1()
        .border_color(accent.opacity(0.2))
        .text_color(accent)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.85))
        .child(match faces.is_empty() {
            true => icon("history_comments", accent, context.scale).into_any_element(),
            // historyCommentsUserpics
            false => reactions::photos(faces, (25., 6.), bg).into_any_element(),
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .child(div().min_w_0().truncate().child(comments_label(count)))
                .when(*fresh, |el| {
                    // mediaUnreadSize, mediaUnreadSkip and mediaUnreadTop
                    el.child(div().flex_none().size(px(7.)).ml(px(5.)).mt(px(6.)).rounded_full().bg(c("msgFileInBg")))
                }),
        )
        .child(icon("history_comments_open", accent, context.scale))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.open_comments(chat, id, window, cx));
        })
}

pub fn comments_label(count: i32) -> String {
    match count {
        ..=0 => t("lng_comments_open_none").into(),
        n => format!("{n} {}", word(n, "own_word_comments")),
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
    counts: &Counts,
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
    let (now, moves) = counts.borrow_mut().entry(message.id).or_default().step(poll);
    // How much of the results has come in
    let come = now.first().map_or(0., |now| now.shown);
    let picks = context.picks.get(&(chat, id));
    let kind = match (poll.closed, poll.quiz.is_some(), poll.anonymous) {
        (true, ..) => t("own_poll_results"),
        (false, true, true) => t("lng_polls_anonymous_quiz"),
        (false, true, false) => t("lng_polls_public_quiz"),
        (false, false, true) => t("lng_polls_anonymous"),
        (false, false, false) => t("lng_context_poll_message_tab"),
    };
    let options = poll.options.iter().zip(now).enumerate().map(|(i, (option, now))| {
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
            .pb(px(10. + 2. * come))
            .when(!results, |el| el.cursor_pointer())
            .when(come < 1., |el| {
                el.child(
                    // historyPollRadio
                    div()
                        .absolute()
                        .opacity(1. - come)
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
            .when(come > 0., |el| {
                el.child(
                    div()
                        .opacity(come)
                        .absolute()
                        .left_0()
                        .top(px(8.))
                        .w(px(34.))
                        .flex()
                        .justify_end()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}%", now.percent as i32)),
                )
                .child(
                    div()
                        .opacity(come)
                        .absolute()
                        .left(px(38.))
                        .right(px(4.))
                        .bottom(px(3.))
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(color.opacity(0.15)) // historyPollFillingBgOpacity
                        .child(
                            div()
                                .h_full()
                                .min_w(px(4.)) // historyPollFillingMin
                                .w(gpui::relative(now.line))
                                .rounded(px(2.))
                                .bg(color),
                        ),
                )
            })
            .children(mark.map(|name| {
                div()
                    .opacity(come)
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
        "own_word_answers"
    } else {
        "own_word_votes"
    };
    let total = match poll.total {
        0 => t("lng_polls_votes_none").to_string(),
        n => format!("{n} {}", word(n, voters)),
    };
    let view = context.view.clone();
    div()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&poll.question)))
        .child(div().mt(px(2.)).text_color(dim).child(kind))
        .children(options)
        .when(moves, |el| {
            el.child(canvas(|_, _, _| (), |_, _, window, _| window.request_animation_frame()).absolute().size_0())
        })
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
                .child(if ready { t("lng_polls_submit_votes").to_string() } else { total })
                .into_any_element()
        } else {
            div().mt(px(4.)).text_color(dim).child(total).into_any_element()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_reach_the_browser() {
        assert_eq!(web_address("https://a.b/c").as_deref(), Some("https://a.b/c"));
        assert_eq!(web_address("https://a.b/\u{202e}c").as_deref(), Some("https://a.b/%E2%80%AEc"));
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
}
