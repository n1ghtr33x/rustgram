//! The lines of a profile: the phone, the names, what is said there, and the
//! channel of the person with its last post. info_profile_actions.cpp.

use crate::{
    kit::{
        boxes::Dialog,
        emoji,
        icons::icon,
        lang::t,
        theme::c,
    },
    messages::rich::{self, Kind},
    people::{
        loading::{post_line, shared_link},
        profile::{PERSONAL, Profile},
    },
    telegram::{model, written::Written},
    ui::{Rustgram, avatar},
};
use gpui::{
    ClipboardItem, Context, Div, FontWeight, MouseButton, SharedString, Stateful, div, prelude::*, px,
};

/// The lines that hold what the person, bot, group or channel says there
const SAID: [&str; 2] = ["lng_bio_placeholder", "own_description"];

impl Rustgram {
    pub fn copy_field(&mut self, text: String, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(text));
        self.notify_user(t("own_copied").into(), cx);
    }

    pub fn profile_fields(&self, profile: &Profile, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let id = (profile.user.to_string(), "ID");
        let lines = profile.lines.iter().cloned().chain([id]).enumerate();
        lines.map(|(at, (value, what))| self.profile_field(profile, at, value, what, scale, cx)).collect()
    }

    fn profile_field(
        &self,
        profile: &Profile,
        at: usize,
        value: String,
        what: &'static str,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let link = shared_link(&value, what);
        let said = SAID.iter().any(|said| t(said) == what);
        let words = match said {
            true => self.profile_said((profile.peer, &profile.about), &value, scale, cx),
            false => div().child(emoji::text(&value)),
        };
        // The other names are links too, after the first one.
        let others = self.profile_names(profile).iter().filter(|_| link.is_some()).enumerate().map(|(at, name)| {
            let link = format!("https://t.me/{name}");
            div()
                .id(("other-name", at))
                .text_color(c("windowActiveTextFg"))
                .hover(|s| s.underline())
                .child(format!("@{name}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.copy_field(link.clone(), cx)
                }))
        });
        let others: Vec<_> = others.collect();
        let label = div().mt(px(3.)).text_color(c("windowSubTextFg"));
        let label = match others.is_empty() {
            true => label.child(what),
            false => label
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .child(format!("{what},"))
                .child(t("lng_info_usernames_label"))
                .children(others),
        };
        let button = |id: &'static str, name: &'static str, right: f32| {
            div()
                .id(id)
                .absolute()
                .right(px(right))
                .top(px(10.))
                .size(px(34.)) // infoProfileLabeledButtonQr
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(c("windowBgRipple")))
                .child(icon(name, c("windowActiveTextFg"), scale))
        };
        let copied = value.clone();
        div()
            .id(("line", at))
            .relative()
            .pl(px(23.)) // infoProfileLabeledPadding
            .pr(px(if link.is_some() { 94. } else { 20. }))
            .pt(px(9.))
            .pb(px(7.))
            .hover(|s| s.bg(c("windowBgOver")))
            .child(words.when(link.is_some(), |el| el.text_color(c("windowActiveTextFg"))))
            .child(label)
            // Words with links are chosen by the mouse, so a click does nothing.
            .when(!said, |el| {
                let copied = copied.clone();
                el.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.copy_field(copied.clone(), cx)))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.copy_field(copied.clone(), cx)))
            .when_some(link, |el, link| {
                let sent = link.clone();
                el.child(button("profile-share", "menu_share", 49.).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.ask(Dialog::SendText(Written::new(sent.clone(), &[])), window, cx);
                })))
                .child(button("profile-qr", "menu_qr_code", 15.).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.ask(Dialog::Qr(link.clone()), window, cx);
                })))
            })
    }

    /// The text about oneself, where links, names and tags work as they do in
    /// a message
    pub fn profile_said(
        &self,
        (peer, about): (i64, &[rich::Entity]),
        text: &str,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = rich::Look {
            text: c("windowFg"),
            link: c("windowActiveTextFg"),
            mono: c("msgInMonoFg"),
            bar: c("windowActiveTextFg"),
            selection: c("msgInBgSelected"),
        };
        let own = |entity: &rich::Entity| {
            let Kind::Custom(id) = entity.kind else { return None };
            let file = self.custom.get(&id)?.media.as_ref()?.motion?;
            let frame = self.motions.show(file, self.files.get(&file)?, (18. * scale, 18. * scale))?;
            Some((entity.range.clone(), frame))
        };
        let pictures = about.iter().filter_map(own).collect();
        // No message has such a number, so its selection is its own.
        let key = (peer, i64::MIN);
        rich::draw(key, text, about, pictures, vec![], None, &[], look, scale, &self.selecting, &cx.weak_entity())
    }

    /// lng_profile_open_app: the button that begins the main app of a bot
    pub fn profile_app(&self, profile: &Profile, cx: &mut Context<Self>) -> Option<Div> {
        let (chat, bot) = (profile.peer, profile.user);
        self.chat(chat).filter(|chat| chat.main_app)?;
        let button = div()
            .id("profile-app")
            .mx(px(18.))
            .mt(px(12.))
            .mb(px(4.))
            .h(px(36.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(c("activeButtonBg"))
            .hover(|s| s.bg(c("activeButtonBgOver")))
            .text_color(c("activeButtonFg"))
            .font_weight(FontWeight::SEMIBOLD)
            .child(t("lng_profile_open_app"))
            .on_click(cx.listener(move |this, _, window, cx| {
                let from = crate::bots::webapp::From::Main { start: String::new() };
                this.launch(crate::bots::webapp::Launch { chat, bot, from }, window, cx)
            }));
        Some(div().child(button))
    }

    /// The channel of the person, with the last thing said there
    pub fn profile_channel(&self, profile: &Profile, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let id = Some(profile.personal).filter(|id| *id != 0)?;
        let chat = self.chat(id)?;
        let line = |top: f32| div().absolute().left(px(83.)).right(px(16.)).top(px(top)).flex().gap(px(8.));
        let last = profile.post.as_ref();
        let date = last.map(|post| model::date_time(post.date)).unwrap_or_default();
        let words = last.map(post_line).unwrap_or_else(|| chat.status.clone());
        // channelLabelFactory: with the number of subscribers when it is known
        let head = match chat.status.starts_with(|ch: char| ch.is_ascii_digit()) {
            true => format!("{} • {}", t(PERSONAL), chat.status),
            false => t(PERSONAL).to_string(),
        };
        Some(
            div()
                .id("profile-channel")
                .relative()
                .h(px(95.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(id, &chat.title, chat.photo.as_ref(), 46.).absolute().left(px(22.)).top(px(37.)))
                .child(
                    line(39.)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("windowBoldFg"))
                                .child(emoji::text(&chat.title)),
                        )
                        .child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(SharedString::from(date))),
                )
                .child(
                    div().absolute().left(px(23.)).top(px(9.)).text_color(c("windowActiveTextFg")).font_weight(FontWeight::SEMIBOLD).child(head),
                )
                .child(line(63.).child(
                    div().flex_1().min_w_0().truncate().text_color(c("windowSubTextFg")).child(emoji::text(&words)),
                ))
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.modifiers().control {
                        return this.room_ask_chat(id, window, cx);
                    }
                    this.section_forward();
                    this.open_far(id, window, cx)
                }))
                .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.is_middle_click() {
                        this.room_ask_chat(id, window, cx);
                    }
                })),
        )
    }
}
