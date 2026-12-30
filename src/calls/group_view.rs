//! What the user sees of the calls of groups; they themselves are in `group_call`.

use crate::{
    kit::anim,
    kit::boxes::Dialog,
    kit::emoji,
    calls::call_video::{OWN, THEIRS},
    calls::call_view::{call_button, call_circle},
    calls::group_call::{Film, Group, Info, Member, begins},
    calls::loudness::{self, Bar, Tone},
    kit::icons::icon,
    kit::lang::{t, tn},
    calls::link_call::Step,
    kit::theme::c,
    ui::{Rustgram, avatar, menu_item, popup},
};
use gpui::{
    Animation, AnimationExt as _, AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton,
    Focusable as _, ObjectFit, RenderImage, Stateful, Window, div, img, prelude::*, px,
};
use std::{sync::Arc, time::Duration};

/// titleHeight
const TITLE: f32 = 24.;
/// The list beside a film
const LIST: f32 = 300.;
/// A window this wide has room for both.
const WIDE: f32 = 760.;

/// callBarHeight
pub const STRIP: f32 = 38.;

/// How loud it is in the call
fn room_level(group: &Group) -> f32 {
    loudness::loudest(&group.own.borrow(), group.heard.values())
}

/// BarStateFromMuteState
fn room_bar_state(group: &Group) -> Bar {
    match (group.connected, group.forbidden(), group.silent()) {
        (false, ..) => Bar::Connecting,
        (_, true, _) => Bar::Forced,
        (_, _, true) => Bar::Muted,
        _ => Bar::Live,
    }
}

/// Viewport::countWide: whether so many films of 16 by 9 lie in columns, and
/// how many of them in each. It leaves the least black.
fn slices(count: usize, width: f32, height: f32) -> (bool, Vec<usize>) {
    let number = (count as f32).sqrt().ceil() as usize;
    let mut left = count;
    let parts: Vec<usize> = (0..number)
        .map(|at| {
            let part = (left as f32 / (number - at) as f32).round() as usize;
            left -= part;
            part
        })
        .collect();
    let black = |width: f32, height: f32| width * height - (width / 16.).min(height / 9.).powi(2) * 144.;
    let across = (width / number.max(1) as f32, height / number.max(1) as f32);
    let columns: f32 = parts.iter().map(|part| *part as f32 * black(across.0, height / *part as f32)).sum();
    let rows: f32 = parts.iter().map(|part| *part as f32 * black(width / *part as f32, across.1)).sum();
    (columns < rows, parts)
}

/// kVolumeStickedValues: the slider holds on at quarters, and longer at the
/// usual loudness.
fn sticks(percent: f32) -> i32 {
    let near = |to: &i32| (percent - *to as f32).abs() < if *to == 100 { 10. } else { 2. };
    [25, 50, 75, 100, 125, 150, 175].into_iter().find(near).unwrap_or(percent.round() as i32)
}

fn people(count: i32) -> String {
    tn("lng_group_call_members", count.into(), &[])
}

/// What is written under a name, and in which colour
fn state(member: &Member) -> (String, &'static str) {
    let (text, color) = match member {
        m if m.silenced => ("звук выключен для вас", "windowSubTextFg"),
        m if m.hand => ("хочет говорить", "windowActiveTextFg"),
        m if m.speaks() => ("говорит", "windowActiveTextFg"),
        m if !m.about.is_empty() => (m.about.as_str(), "windowSubTextFg"),
        _ => ("слушает", "windowSubTextFg"),
    };
    match member.volume {
        0 | 10_000 => (text.into(), color),
        volume => (format!("{}%, {text}", volume / 100), color),
    }
}

impl Rustgram {
    pub fn member_name(&self, id: i64) -> String {
        match self.people.get(&id) {
            Some(person) => person.name.clone(),
            None => self.chat_name(id),
        }
    }

    fn room_name(&self, group: &Group) -> String {
        match (self.rooms.get(&group.room), group.chat) {
            (Some(info), _) if !info.title.is_empty() => info.title.clone(),
            (_, 0) => self.room_word(0).into(),
            (_, chat) => self.chat_name(chat),
        }
    }

    /// The strip under the head of a chat that has a call
    pub fn room_bar(&self, chat: i64, cx: &mut Context<Self>) -> Option<Div> {
        let (room, info) = self.room_of(chat)?;
        if self.group.as_ref().is_some_and(|group| group.room == room) {
            return None;
        }
        let word = self.room_word(chat);
        let (about, action) = match (info.start, info.manages) {
            (0, _) => (people(info.count), "Присоединиться"),
            (date, true) => (begins(date), "Начать"),
            (date, false) if info.remind => (begins(date), "Не напоминать"),
            (date, false) => (begins(date), "Напомнить"),
        };
        let waits = info.start != 0;
        Some(
            div()
                .flex_none()
                .h(px(crate::messages::pinned::HEIGHT))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_height(px(18.))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("windowActiveTextFg"))
                                .child(if info.title.is_empty() {
                                    word.to_string()
                                } else {
                                    info.title.clone()
                                }),
                        )
                        .child(div().truncate().text_color(c("windowSubTextFg")).child(about)),
                )
                .child(
                    div()
                        .id("room-join")
                        .flex_none()
                        .h(px(28.))
                        .px(px(14.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .bg(c("windowBgActive"))
                        .text_color(c("windowFgActive"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.opacity(0.88))
                        .child(action)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if waits { this.await_room(room, cx) } else { this.join_room(chat, cx) }
                        })),
                ),
        )
    }

    /// The strip over the chats while the panel is put away
    pub fn room_strip(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let group = self.group.as_ref().filter(|group| group.small)?;
        let small = |id, name, cx: &mut Context<Self>, action: fn(&mut Self, &mut Context<Self>)| {
            div()
                .id(id)
                .flex_none()
                .size(px(38.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(name, c("windowFgActive"), scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    action(this, cx)
                }))
        };
        let microphone = match (group.forbidden(), group.silent()) {
            (true, _) => "calls_group_calls_raised_hand",
            (_, true) => "calls_call_record_muted",
            _ => "calls_call_record_active",
        };
        Some(
            div()
                .id("room-strip")
                .flex_none()
                .w_full()
                .h(px(STRIP))
                .relative()
                .child(loudness::ground(&group.own, room_bar_state(group)))
                .text_color(c("windowFgActive"))
                .flex()
                .items_center()
                .cursor_pointer()
                .child(small("room-strip-mute", microphone, cx, Self::toggle_room_microphone))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&self.room_name(group))),
                )
                .child(div().flex_none().px(px(10.)).child(self.room_status(group)))
                .child(small("room-strip-end", "calls_call_discard", cx, |this, cx| {
                    this.leave_room(None, cx)
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(group) = &mut this.group {
                        group.small = false;
                    }
                    cx.notify();
                })),
        )
    }

    /// The waves that hang from that strip over what is `top` below the upper
    /// edge of the window. The mouse goes through them.
    pub fn room_waves(&self, top: f32, cx: &mut Context<Self>) -> Option<Div> {
        let group = self.group.as_ref().filter(|group| group.small)?;
        let level = room_level(group);
        let shown = group.connected && (self.active || crate::app::hidden::on());
        let waves = loudness::waves(&group.own, room_bar_state(group), shown, level)?;
        if level == 0. && group.own.borrow_mut().rests() {
            // What comes in while the call is small draws nothing, so the
            // waves look for a voice themselves: kBlobUpdateInterval.
            let own = group.own.clone();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    let quiet = this.read_with(cx, |this, _| {
                        this.group.as_ref().is_some_and(|group| group.small && room_level(group) == 0.)
                    });
                    if !quiet.unwrap_or(false) {
                        break;
                    }
                }
                own.borrow_mut().heard();
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(loudness::REACH))
                .child(waves.size_full()),
        )
    }

    fn room_status(&self, group: &Group) -> String {
        if !group.connected {
            return "Соединение...".into();
        }
        // Telegram counts a little later than people come.
        let known = self.rooms.get(&group.room).map_or(0, |info| info.count);
        people(known.max(group.members.len() as i32))
    }

    fn member_row(&self, member: &Member, group: &Group, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = member.id;
        let mut name = self.member_name(id);
        if name.is_empty() {
            name = "Неизвестный участник".into();
        }
        let photo = match self.people.get(&id) {
            Some(person) => self.files.get(&person.photo),
            None => self.chat(id).and_then(|chat| chat.photo.as_ref()),
        };
        let (heard, speaking) = (group.heard.get(&id), member.speaks());
        let (about, color) = state(member);
        let label = if member.me { format!("{name} (вы)") } else { name.clone() };
        let films = [("room-screen", &member.screen), ("room-camera", &member.camera)];
        let films: Vec<_> = films
            .into_iter()
            .filter_map(|(key, film)| Some((key, film.clone()?)))
            .filter(|_| !member.me)
            .map(|(key, film)| {
                let on = group.watching.iter().any(|old| old.name == film.name);
                let name =
                    if key == "room-screen" { "calls_video_mini_screencast" } else { "calls_video_mini_video" };
                div()
                    .id((key, id as u64))
                    .flex_none()
                    .size(px(26.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(c(if on { "windowBgActive" } else { "windowBgOver" }))
                    .child(icon(name, c(if on { "windowFgActive" } else { "windowSubTextFg" }), scale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.pin_film(&film.name, cx)
                    }))
            })
            .collect();
        let (sound, sound_color) = match member {
            m if m.hand => ("calls_group_calls_raised_hand", "windowActiveTextFg"),
            _ if speaking => ("calls_call_record_active", "windowActiveTextFg"),
            m if m.muted => ("calls_call_record_muted", "windowSubTextFg"),
            _ => ("calls_call_record_active", "windowSubTextFg"),
        };
        div()
            .id(("room-member", id as u64))
            .flex_none()
            .h(px(52.))
            .pl(px(12.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(11.))
            .hover(|s| s.bg(c("windowBgOver")))
            .cursor_pointer()
            .child(loudness::photo(heard, speaking, member.silenced, |size| avatar(id, &name, photo, size)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(18.))
                    .child(
                        div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&label)),
                    )
                    .child(div().truncate().text_color(c(color)).child(emoji::text(&about))),
            )
            .children(films)
            .child(
                div()
                    .flex_none()
                    .w(px(36.))
                    .flex()
                    .justify_center()
                    .child(icon(sound, c(sound_color), scale)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if let Some(group) = &mut this.group {
                    group.menu = Some((id, event.position()));
                }
                cx.notify();
            }))
    }

    fn room_buttons(&self, group: &Group, info: &Info, scale: f32, cx: &mut Context<Self>) -> Div {
        let round = |id, name, color, label| call_button(id, call_circle(name, color, scale), label);
        let (camera, screen) = (group.showing.is_some(), group.sharing.is_some());
        let color = |on| if on { "windowBgActive" } else { "windowBgOver" };
        let raised = group.me().is_some_and(|me| me.hand);
        let (microphone, tone, label) = match (group.forbidden(), group.silent()) {
            (true, _) if raised => ("calls_group_calls_raised_hand", Tone::Forced, "Опустить руку"),
            (true, _) => ("calls_group_calls_raised_hand", Tone::Forced, "Поднять руку"),
            (_, true) => ("calls_call_record_muted", Tone::Muted, "Включить"),
            _ => ("calls_call_record_active", Tone::Live, "Микрофон"),
        };
        let camera_icon = if camera { "calls_call_camera_active" } else { "calls_call_camera_muted" };
        div()
            .flex_none()
            .h(px(87.)) // callBottomControlsHeight
            .flex()
            .justify_center()
            .when(info.films, |el| {
                el.child(round("room-film", camera_icon, color(camera), "Камера").on_click(cx.listener(
                    move |this, _, _, cx| {
                        let source = (!camera).then(|| this.camera());
                        this.show_in_room(source, cx)
                    },
                )))
                .child(round("room-share", "calls_group_calls_share", color(screen), "Экран").on_click(
                    cx.listener(move |this, _, window, cx| {
                        if screen { this.share_in_room(None, cx) } else { this.offer_screens(window, cx) }
                    }),
                ))
            })
            .when(!info.stream, |el| {
                let fg = if group.connected { "windowFgActive" } else { "windowBoldFg" };
                let microphone = icon(microphone, c(fg), scale);
                let circle = loudness::button(&group.own, group.connected, tone, microphone);
                let button = call_button("room-mute", circle, label)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_room_microphone(cx)));
                el.child(match group.silent() && !group.forbidden() {
                    true => crate::kit::tooltip::tip(button, t("lng_group_call_unmute_sub")),
                    false => button,
                })
            })
            .child(
                round("room-leave", "calls_call_discard", "callHangupBg", "Выйти")
                    .on_click(cx.listener(|this, _, _, cx| this.leave_room(None, cx))),
            )
    }

    /// Everything that the others show, each film in its own part, with a click
    /// that pins it or lets it go
    fn room_films(&self, group: &Group, stream: bool, size: (f32, f32), scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let picture = |name: &str| {
            let image = group.shown.get(name)?;
            let image = img(image.clone()).size_full().object_fit(ObjectFit::Contain);
            Some(div().absolute().inset_0().child(image))
        };
        if stream {
            return picture(THEIRS).map(|picture| div().relative().size_full().child(picture));
        }
        let tile = |(at, film): (usize, &Film)| {
            let whose = group.members.iter().find(|m| m.films().any(|other| other.name == film.name));
            let caption = whose.map(|member| {
                div()
                    .absolute()
                    .left(px(8.))
                    .bottom(px(8.))
                    .max_w(gpui::relative(0.9))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(gpui::black().opacity(0.55))
                    .text_color(c("windowFgActive"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(group.pinned.as_ref() == Some(&film.name), |el| {
                        el.child(icon("calls_video_over_pin", c("windowFgActive"), scale))
                    })
                    .child(div().truncate().child(emoji::text(&self.member_name(member.id))))
            });
            let name = film.name.clone();
            let shown = picture(&film.name);
            div()
                .id(("room-tile", at))
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .bg(gpui::black())
                .cursor_pointer()
                .when(shown.is_none(), |el| {
                    el.flex()
                        .items_center()
                        .justify_center()
                        .text_color(c("windowFgActive"))
                        .child("Ждём картинку...")
                })
                .children(shown)
                .children(caption)
                .on_click(cx.listener(move |this, _, _, cx| this.pin_film(&name, cx)))
        };
        let (columns, parts) = slices(group.watching.len(), size.0, size.1);
        let mut tiles = group.watching.iter().enumerate().map(tile);
        let slice = |part: usize| {
            let line = div().flex_1().min_w_0().min_h_0().flex().gap(px(4.));
            line.when(columns, |el| el.flex_col()).children(tiles.by_ref().take(part).collect::<Vec<_>>())
        };
        let slices: Vec<_> = parts.into_iter().map(slice).collect();
        // groupCallVideoLargeSkip
        let all = div().size_full().flex().gap(px(4.)).when(!columns, |el| el.flex_col());
        (!slices.is_empty()).then(|| all.children(slices))
    }

    /// validateRecordingMark: a red dot that comes and goes, and says on a
    /// click what it is
    fn room_recorded(&self, group: &Group, info: &Info, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let text = match self.chat(group.chat).map(|chat| chat.kind) {
            Some(crate::telegram::model::ChatKind::Channel) => "lng_group_call_is_recorded_channel",
            _ if info.filmed => "lng_group_call_is_recorded_video",
            _ => "lng_group_call_is_recorded",
        };
        let dot = div().size(px(6.)).rounded_full().bg(c("attentionButtonFg")); // groupCallRecordingMark
        let dot = if anim::STILL.load(std::sync::atomic::Ordering::Relaxed) {
            dot.into_any_element()
        } else {
            // kRecordingAnimationDuration there and back, kRecordingOpacity
            let turns = Animation::new(Duration::from_millis(2400)).repeat();
            let seen = |t: f32| 1. - 0.6 * (1. - (t * 2. - 1.).abs());
            dot.with_animation("room-recorded", turns, move |el, t| el.opacity(seen(t))).into_any_element()
        };
        info.recorded.then(|| {
            div()
                .id("room-recorded")
                .flex_none()
                .p(px(6.)) // groupCallRecordingMarkSkip
                .cursor_pointer()
                .child(dot)
                .on_click(cx.listener(move |this, _, _, cx| this.notify_user(t(text).into(), cx)))
        })
    }

    pub fn room_panel(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let group = self.group.as_ref().filter(|group| !group.small)?;
        let info = self.rooms.get(&group.room).cloned().unwrap_or_default();
        let picture = |image: &Arc<RenderImage>| {
            img(image.clone()).size_full().object_fit(ObjectFit::Contain)
        };
        let own = group.shown.get(OWN);
        let stream = info.stream && group.shown.contains_key(THEIRS);
        let filmed = own.is_some() || stream || !group.watching.is_empty();
        let size = window.viewport_size();
        let wide = f32::from(size.width) >= WIDE;
        let title = self.room_name(group);
        let head = div()
            .flex_none()
            .h(px(56.))
            .pl(px(18.))
            .pr(px(8.))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(19.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&title)),
                            )
                            .children(self.room_recorded(group, &info, cx)),
                    )
                    .child(
                        div().truncate().text_color(c("windowSubTextFg")).child(self.room_status(group)),
                    ),
            )
            .child(
                div()
                    .id("room-more")
                    .flex_none()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon("title_menu_dots", c("menuIconFg"), scale))
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        if let Some(group) = &mut this.group {
                            group.more = Some(event.position());
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("room-shrink")
                    .flex_none()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .text_color(c("windowActiveTextFg"))
                    .child("Свернуть")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(group) = &mut this.group {
                            group.small = true;
                        }
                        cx.notify();
                    })),
            );
        let rows: Vec<_> = group
            .members
            .iter()
            .map(|member| self.member_row(member, group, scale, cx))
            .collect();
        // Who has the keys can hear everything and has to be seen.
        let others = info.keys.iter().filter(|id| group.members.iter().all(|m| m.id != **id));
        let others: Vec<_> = others
            .map(|id| {
                let member = Member {
                    id: *id,
                    about: "есть доступ к звонку".into(),
                    muted: true,
                    me: *id == self.me,
                    volume: 10_000,
                    ..Member::default()
                };
                self.member_row(&member, group, scale, cx)
            })
            .collect();
        let rows: Vec<_> = rows.into_iter().chain(others).collect();
        let secret = (!info.emojis.is_empty()).then(|| {
            div()
                .flex_none()
                .pb(px(10.))
                .flex()
                .flex_col()
                .items_center()
                .child(div().text_size(px(22.)).line_height(px(30.)).child(emoji::text(&info.emojis.join(" "))))
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(11.))
                        .text_color(c("windowSubTextFg"))
                        .child("Если у всех те же эмодзи, звонок защищён"),
                )
        });
        let empty = rows.is_empty().then(|| {
            div().p(px(18.)).text_center().text_color(c("windowSubTextFg")).child(
                if group.connected { "Список участников пока пуст" } else { "Подключаемся..." },
            )
        });
        let list = div()
            .id("room-members")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(empty)
            .children(rows);
        let list = crate::kit::scroll::scrolled("room-members-scroll", list, |bar| bar.solid().edges());
        let buttons = self.room_buttons(group, &info, scale, cx);
        let words = self.room_words(info.may_write, scale, cx);
        let side =
            div().flex().flex_col().min_h_0().child(head).children(secret).child(list).children(words);
        // The space bar is for the call and not for a field below the panel.
        let taken = self.dialog.is_some() || group.menu.is_some() || group.more.is_some();
        let (root, field) = (self.root_focus.clone(), group.field.clone());
        let keys = gpui::canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if !taken && !root.is_focused(window) && !field.focus_handle(cx).is_focused(window) {
                    window.focus(&root, cx);
                }
            },
        )
        .absolute()
        .size_0();
        let panel = if filmed {
            let list_width = if wide && group.column { LIST } else { 0. };
            let room = (
                f32::from(size.width) - list_width,
                if wide { f32::from(size.height) - TITLE - 87. } else { f32::from(size.height) * 0.36 },
            );
            let films = self.room_films(group, stream, room, scale, cx);
            // The user sees themselves large while there is nobody else to see.
            let (large, corner) = if films.is_some() { (None, own) } else { (own, None) };
            let above = |id, name| {
                div()
                    .id(id)
                    .size(px(30.))
                    .rounded_full()
                    .bg(gpui::black().opacity(0.55))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(name, c("windowFgActive"), scale))
            };
            let close = (!group.watching.is_empty()).then(|| {
                above("room-film-close", "box_button_close")
                    .on_click(cx.listener(|this, _, _, cx| this.close_films(cx)))
            });
            let column = group.column;
            let fold = wide.then(|| {
                let name = if column { "calls_navbar_column_filled" } else { "calls_navbar_column" };
                above("room-column-fold", name).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(group) = &mut this.group {
                        group.column = !group.column;
                    }
                    cx.notify();
                }))
            });
            let above = div().absolute().right(px(10.)).top(px(10.)).flex().gap(px(8.)).children(close).children(fold);
            let film = div()
                .relative()
                .overflow_hidden()
                .bg(gpui::black())
                .when(wide, |el| el.flex_1().min_w_0().h_full())
                .when(!wide, |el| el.flex_none().w_full().h(size.height * 0.36))
                .children(large.map(|image| div().absolute().inset_0().child(picture(image))))
                .children(films)
                .children(corner.map(|image| {
                    div()
                        .absolute()
                        .right(px(12.))
                        .bottom(px(12.))
                        .w(px(160.))
                        .h(px(90.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(gpui::black())
                        .child(picture(image))
                }))
                .child(above);
            let base = div()
                .absolute()
                .top(px(TITLE))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .bg(c("boxBg"))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(keys);
            if wide {
                // toggleMembersColumn: easeOutCirc on the way in is easeInCirc on the way out.
                let side = side.flex_none().w(px(LIST)).h_full();
                let beside = div().flex_none().h_full().overflow_hidden();
                let beside = anim::follow("room-column", [column as u8 as f32], 200, beside, |el, [t]| {
                    el.w(px(LIST * anim::ease_out_circ(t))).child(side)
                });
                base.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(film)
                        .child(beside),
                )
                .child(buttons)
            } else {
                base.child(film).child(side.flex_1()).child(buttons)
            }
            .into_any_element()
        } else {
            let card = div()
                .w(px(380.).min(size.width))
                .h(px(560.).min(size.height - px(TITLE + 16.)))
                .rounded(px(12.))
                .overflow_hidden()
                .bg(c("boxBg"))
                .shadow(crate::kit::shadow::layer())
                .flex()
                .flex_col()
                .child(side.flex_1())
                .child(buttons);
            let shade = div()
                .absolute()
                .top(px(TITLE))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(c("layerBg"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(keys)
                .child(card);
            anim::show_as(("room-in", group.room as u64), anim::QUICK, anim::linear, shade, |el, t| el.opacity(t))
                .into_any_element()
        };
        Some(panel)
    }

    /// The menu of a member or of the whole call
    pub fn room_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let group = self.group.as_ref().filter(|group| !group.small)?;
        let mut items = Vec::new();
        let at = if let Some((id, at)) = group.menu {
            let member = group.members.iter().find(|member| member.id == id)?;
            if !member.me {
                items.push(self.volume_item(member, scale, cx));
            }
            let mut add = |key, icon, label: &'static str, act: Box<dyn Fn(&mut Self, &mut Context<Self>)>| {
                items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                    move |this, _, _, cx| act(this, cx),
                )));
            };
            let [mute, allow, hush, hear] = member.may;
            if !member.me {
                if member.muted && allow && !member.free {
                    add("room-allow", "menu_unmute", "Разрешить говорить", Box::new(move |this, cx| {
                        this.mute_member(id, false, cx)
                    }));
                } else if !member.muted && mute {
                    add("room-hush", "menu_mute", "Выключить микрофон", Box::new(move |this, cx| {
                        this.mute_member(id, true, cx)
                    }));
                } else if hush && !member.silenced {
                    add("room-deaf", "menu_mute", "Не слышать", Box::new(move |this, cx| {
                        this.mute_member(id, true, cx)
                    }));
                } else if hear && member.silenced {
                    add("room-hear", "menu_unmute", "Снова слышать", Box::new(move |this, cx| {
                        this.mute_member(id, false, cx)
                    }));
                }
                let kinds = [
                    ("room-pin-screen", &member.screen, "lng_group_call_context_pin_screen", "lng_group_call_context_unpin_screen"),
                    ("room-pin-camera", &member.camera, "lng_group_call_context_pin_camera", "lng_group_call_context_unpin_camera"),
                ];
                for (key, film, pin, unpin) in kinds {
                    let Some(name) = film.as_ref().map(|film| film.name.clone()) else { continue };
                    let pinned = group.pinned.as_ref() == Some(&name);
                    let (picture, words) = if pinned { ("menu_unpin", unpin) } else { ("menu_pin", pin) };
                    add(key, picture, t(words), Box::new(move |this, cx| this.pin_film(&name, cx)));
                }
            }
            let owned = self.rooms.get(&group.room).is_some_and(|info| info.owned);
            let (me, room) = (member.me, group.room);
            add("room-profile", "menu_profile", "Показать профиль", Box::new(move |this, cx| {
                if let Some(group) = &mut this.group {
                    (group.menu, group.small) = (None, true);
                }
                this.open_profile(id, cx)
            }));
            if owned && !me {
                items.push(menu_item("room-kick", "menu_remove", "Удалить из звонка", scale).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.close_room_menus();
                        this.ask(Dialog::LinkCall(Step::Remove { room, user: id }), window, cx)
                    }),
                ));
            }
            at
        } else {
            let at = group.more?;
            let info = self.rooms.get(&group.room)?;
            items.push(
                menu_item("room-link", "menu_link", "Скопировать ссылку", scale)
                    .on_click(cx.listener(|this, _, window, cx| this.take_room_link(false, window, cx))),
            );
            let share = t("lng_group_invite_share");
            items.push(
                menu_item("room-share-link", "menu_share", share, scale)
                    .on_click(cx.listener(|this, _, window, cx| this.take_room_link(true, window, cx))),
            );
            if group.way.is_none() {
                let room = group.room;
                items.push(menu_item("room-call-in", "menu_invite", "Позвать участников", scale).on_click(
                    cx.listener(|this, _, window, cx| this.ask_people_in(window, cx)),
                ));
                if info.manages {
                    items.push(menu_item("room-name", "menu_edit", "Название звонка", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.close_room_menus();
                            this.ask_form(crate::settings::account::Step::Room { room }, window, cx)
                        }),
                    ));
                }
            }
            if group.way.is_some() {
                let room = group.room;
                items.push(menu_item("room-invite", "menu_invite", "Позвать людей", scale).on_click(
                    cx.listener(|this, _, window, cx| this.ask_people_in(window, cx)),
                ));
                if info.owned {
                    items.push(menu_item("room-new-link", "menu_link", "Сменить ссылку", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.close_room_menus();
                            this.ask(Dialog::LinkCall(Step::NewLink { room }), window, cx)
                        }),
                    ));
                }
            }
            items.push(menu_item("room-devices", "menu_settings", "Звук и камера", scale).on_click(
                cx.listener(|this, _, window, cx| {
                    if let Some(group) = &mut this.group {
                        group.more = None;
                    }
                    this.ask_devices(window, cx)
                }),
            ));
            if info.may_quiet {
                let (icon, label) = if info.quiet {
                    ("menu_unmute", "Новым можно говорить")
                } else {
                    ("menu_mute", "Новые только слушают")
                };
                items.push(
                    menu_item("room-quiet", icon, label, scale)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_room_quiet(cx))),
                );
            }
            if info.may_words {
                let label = if info.words { "Запретить сообщения" } else { "Разрешить сообщения" };
                items.push(
                    menu_item("room-words-may", "menu_reply", label, scale)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_room_words(cx))),
                );
            }
            if info.manages || info.owned {
                let (chat, room) = (group.chat, group.room);
                items.push(menu_item("room-end", "menu_block", "Завершить для всех", scale).on_click(
                    cx.listener(move |this, _, window, cx| {
                        if let Some(group) = &mut this.group {
                            group.more = None;
                        }
                        this.ask(Dialog::EndRoom { chat, room }, window, cx)
                    }),
                ));
            }
            at
        };
        let close = cx.listener(|this, _, _, cx| {
            this.close_room_menus();
            cx.notify();
        });
        Some(popup(at, items, close).into_any_element())
    }

    /// MenuVolumeItem: how loud a member is for the user, from 0 to 200 %
    fn volume_item(&self, member: &Member, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = member.id;
        let percent = if member.silenced { 0 } else { member.volume / 100 };
        let name = if percent == 0 { "menu_mute" } else { "menu_unmute" };
        let slide = crate::settings::window::slider(
            "room-volume-slider",
            percent as f32 / 200.,
            cx.listener(move |this, (part, done): &(f32, bool), _, cx| {
                this.set_member_volume(id, sticks(part * 200.), *done, cx)
            }),
        );
        div()
            .id("room-volume")
            .relative()
            .w(px(250.))
            .h(px(34.))
            .pl(px(54.))
            .pr(px(15.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(name, c("menuIconFg"), scale).absolute().left(px(15.)).top(px(5.)))
            .child(div().flex_1().h(px(20.)).child(slide))
            .child(div().flex_none().w(px(38.)).text_color(c("windowSubTextFg")).child(format!("{percent}%")))
    }

    /// Returns whether one was open.
    pub fn close_room_menus(&mut self) -> bool {
        let Some(group) = &mut self.group else { return false };
        group.menu.take().is_some() | group.more.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn films_leave_little_black() {
        assert_eq!(slices(1, 800., 450.), (false, vec![1]));
        // Two of them are beside each other in a wide place, and else below.
        assert_eq!(slices(2, 1600., 450.), (true, vec![1, 1]));
        assert_eq!(slices(2, 500., 700.), (false, vec![1, 1]));
        assert_eq!(slices(3, 800., 450.).1, [2, 1]);
        assert_eq!(slices(4, 800., 450.).1, [2, 2]);
        assert!(slices(0, 800., 450.).1.is_empty());
    }

    #[test]
    fn the_volume_sticks_to_quarters() {
        assert_eq!([0., 1.2, 48.5, 91., 109., 111., 199.7].map(sticks), [0, 1, 50, 100, 100, 111, 200]);
    }

    #[test]
    fn states_of_members() {
        let member = Member { volume: 10_000, ..Member::default() };
        assert_eq!(state(&member).0, "слушает");
        let hand = Member { hand: true, muted: true, ..member.clone() };
        assert_eq!(state(&hand).0, "хочет говорить");
        // Who is muted does not speak, whatever came last.
        let muted = Member { speaking: true, muted: true, ..member.clone() };
        assert_eq!(state(&muted).0, "слушает");
        let loud = Member { speaking: true, volume: 15_000, ..member };
        assert_eq!(state(&loud).0, "150%, говорит");
        assert_eq!(people(22), "22 участника");
    }
}
