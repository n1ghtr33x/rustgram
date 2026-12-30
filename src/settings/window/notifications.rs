//! Notifications by kinds of chats.

use super::*;
use crate::{
    app::notify,
    kit::icons::icon,
    kit::lang::{t, tf, tn},
    kit::theme::c,
    settings::account::{Purpose, Step},
    settings::tunes,
    telegram::model::{self, Chat, ChatKind},
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Window, div, px,
};
use tdlib_rs::{
    enums::{
        self, NotificationSettingsScope,
    },
    functions, types,
};

pub const KINDS: [ChatKind; 3] = [ChatKind::Private, ChatKind::Group, ChatKind::Channel];
/// Telegram says that a contact has come, unless this option is on.
pub const JOINED: &str = "disable_contact_registered_notifications";

pub fn scope(kind: ChatKind) -> NotificationSettingsScope {
    match kind {
        ChatKind::Private => NotificationSettingsScope::PrivateChats,
        ChatKind::Group => NotificationSettingsScope::GroupChats,
        ChatKind::Channel => NotificationSettingsScope::ChannelChats,
    }
}

impl Rustgram {
    pub fn load_scopes(&mut self, cx: &mut Context<Self>) {
        self.load_tunes(cx);
        self.load_options(&[JOINED], cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(
                |settings| {
                    settings.scopes.iter_mut().for_each(|scope| {
                        let usual = crate::settings::tunes::USUAL;
                        let made_up = types::ScopeNotificationSettings { sound_id: usual, ..Default::default() };
                        *scope = Some(made_up);
                    })
                },
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            for kind in KINDS {
                let found = functions::get_scope_notification_settings(scope(kind), client).await;
                let _ = this.update(cx, |this, cx| match found {
                    Ok(enums::ScopeNotificationSettings::ScopeNotificationSettings(found)) => {
                        this.note_scope(kind, found, cx)
                    }
                    Err(error) => this.settings_failed(error, cx),
                });
            }
        })
        .detach();
    }

    /// Telegram told how a kind of chats notifies.
    pub fn note_scope(
        &mut self,
        kind: ChatKind,
        found: types::ScopeNotificationSettings,
        cx: &mut Context<Self>,
    ) {
        self.change_settings(|settings| settings.scopes[kind as usize] = Some(found), cx);
    }

    pub fn toggle_scope(&mut self, kind: ChatKind, cx: &mut Context<Self>) {
        let turn = |scope: &mut types::ScopeNotificationSettings| {
            scope.mute_for = if scope.mute_for > 0 { 0 } else { FOREVER }
        };
        self.change_scope(kind, turn, cx);
    }

    pub fn scope_sound(&self, kind: ChatKind) -> Option<i64> {
        Some(self.settings.as_ref()?.scopes[kind as usize].as_ref()?.sound_id)
    }

    pub fn change_scope(
        &mut self,
        kind: ChatKind,
        change: impl FnOnce(&mut types::ScopeNotificationSettings),
        cx: &mut Context<Self>,
    ) {
        let Some(old) = self.settings.as_ref().and_then(|s| s.scopes[kind as usize].clone()) else {
            return;
        };
        let mut new = old.clone();
        change(&mut new);
        self.note_scope(kind, new.clone(), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let result = functions::set_scope_notification_settings(scope(kind), new, client).await;
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    this.note_scope(kind, old, cx);
                    this.settings_failed(error, cx);
                });
            }
        })
        .detach();
    }

    // The page

    pub fn notifications_page(&self, settings: &Settings, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let layout = &self.layout;
        let mut body = Vec::new();
        if self.has_neighbours() {
            body.extend([
                head(t("lng_settings_show_from")).into_any_element(),
                toggle("notify-accounts", t("lng_settings_notify_all"), !layout.one_account)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_layout(|layout| layout.one_account = !layout.one_account, cx)
                    }))
                    .into_any_element(),
                gap().into_any_element(),
            ]);
        }
        body.extend([
            head(t("lng_settings_notify_global")).into_any_element(),
            toggle("notify-all", t("lng_settings_desktop_notify"), !layout.quiet)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_notifications(cx)))
                .into_any_element(),
            toggle("notify-flash", t("lng_settings_alert_windows"), !layout.no_flash)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_flash = !layout.no_flash, cx)
                }))
                .into_any_element(),
            toggle("notify-sound", t("lng_settings_sound_allowed"), !layout.no_sound)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_sound = !layout.no_sound, cx)
                }))
                .into_any_element(),
            head(t("lng_settings_master_volume_notifications")).into_any_element(),
            self.volume_row("notify-volume", None, cx).into_any_element(),
        ]);
        body.push(match layout.quiet {
            true => gap().into_any_element(),
            false => self.alert_sample(scale, cx).into_any_element(),
        });
        body.push(head(t("lng_settings_notify_title")).into_any_element());
        for (id, kind) in [
            ("scope-private", ChatKind::Private),
            ("scope-groups", ChatKind::Group),
            ("scope-channels", ChatKind::Channel),
        ] {
            let known = settings.scopes[kind as usize].as_ref();
            let on = known.is_some_and(|scope| scope.mute_for <= 0);
            let apart = self.alert_exceptions(kind).count() as i64;
            let about = match apart {
                0 => t("lng_notification_click_to_change").to_string(),
                _ => {
                    let words = tn("lng_notification_exceptions", apart, &[]);
                    let key = if on { "lng_notification_on" } else { "lng_notification_off" };
                    tf(key, &[("exceptions", &words)])
                }
            };
            let turn = cx.listener(move |this, _, window, cx| this.ask_scope(kind, window, cx));
            let page = Page::Kind(kind as u8);
            body.push(
                split_row(id, page.title(), about, on, turn)
                    .when(known.is_none(), |el| el.opacity(0.5))
                    .on_click(cx.listener(move |this, _, window, cx| this.turn_to(page, window, cx)))
                    .into_any_element(),
            );
        }
        let apart = settings.apart.as_ref();
        let apart = apart.map(|ids| ids.iter().filter(|id| self.chat(**id).is_some()).count());
        body.push(
            row("notify-apart", t("lng_notification_exceptions_title"), apart.map_or("...".into(), |n| n.to_string()))
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Apart, window, cx)))
                .into_any_element(),
        );
        if let Some(now) = &self.reaction_alerts {
            let sender = now.show_preview;
            body.extend([gap().into_any_element(), head(t("lng_notification_reactions_title")).into_any_element()]);
            for (id, label, source, story) in [
                ("react-messages", t("own_reactions_to_messages"), &now.message_reaction_source, false),
                ("react-stories", t("lng_stats_overview_mean_story_reactions_count"), &now.story_reaction_source, true),
            ] {
                body.push(
                    row(id, label, crate::chats::greet::source_name(source).into())
                        .on_click(cx.listener(move |this, _, _, cx| this.turn_reactions(story, cx)))
                        .into_any_element(),
                );
            }
            body.push(
                toggle("react-sender", t("lng_notification_reactions_show_sender"), sender)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_reaction_sender(!sender, cx)))
                    .into_any_element(),
            );
        }
        body.extend([gap().into_any_element(), head(t("lng_settings_events_title")).into_any_element()]);
        if let Some(silent) = settings.on(JOINED) {
            body.push(
                toggle("event-joined", t("lng_settings_events_joined"), !silent)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_option(JOINED, !silent, cx)))
                    .into_any_element(),
            );
        }
        let pinned = settings.scopes.iter().flatten().any(|scope| !scope.disable_pinned_message_notifications);
        body.push(
            toggle("event-pinned", t("lng_settings_events_pinned"), pinned)
                .on_click(cx.listener(move |this, _, _, cx| {
                    for kind in KINDS {
                        this.change_scope(kind, |scope| scope.disable_pinned_message_notifications = pinned, cx);
                    }
                }))
                .into_any_element(),
        );
        body.extend([
            gap().into_any_element(),
            head(t("lng_settings_badge_title")).into_any_element(),
            toggle("unread-muted", t("lng_settings_include_muted"), layout.count_muted)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.count_muted = !layout.count_muted, cx)
                }))
                .into_any_element(),
        ]);
        if self.folders.iter().any(|folder| folder.id != model::ALL) {
            let row = toggle("unread-folders", t("lng_settings_include_muted_folders"), !layout.folders_no_muted);
            let turn = cx.listener(|this, _, _, cx| {
                this.change_layout(|layout| layout.folders_no_muted = !layout.folders_no_muted, cx)
            });
            body.push(row.on_click(turn).into_any_element());
        }
        body.extend([
            toggle("unread-messages", t("lng_settings_count_unread"), layout.count_messages)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.count_messages = !layout.count_messages, cx)
                }))
                .into_any_element(),
            gap().into_any_element(),
            head(t("lng_settings_native_title")).into_any_element(),
            toggle("notify-focus", t("lng_settings_skip_in_focus"), layout.focus_assist)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.focus_assist = !layout.focus_assist, cx)
                }))
                .into_any_element(),
        ]);
        body.extend(self.place_rows(scale, cx));
        body
    }

    /// The screen, the corner and the number of notifications
    fn place_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let place = &self.layout.place;
        let mut body = Vec::new();
        let screens = notify::screens(cx);
        if screens.len() > 1 {
            body.extend([gap().into_any_element(), head(t("lng_settings_notifications_display")).into_any_element()]);
            // The main one stands for a screen that is not there any more.
            let known = screens.iter().any(|(id, _)| place.display.as_ref() == Some(id));
            let usual = (None, t("lng_settings_notifications_display_default").to_string());
            let screens = screens.into_iter().enumerate().map(|(i, (id, (wide, tall)))| {
                let number = (i + 1).to_string();
                let size = format!("{wide}×{tall}");
                (Some(id), tf("own_screen", &[("number", &number), ("size", &size)]))
            });
            for (i, (id, label)) in std::iter::once(usual).chain(screens).enumerate() {
                let on = if known { place.display == id } else { id.is_none() };
                body.push(
                    choice(format!("screen-{i}"), label, on)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_place(|place| place.display = id.clone(), cx)
                        }))
                        .into_any_element(),
                );
            }
        }
        let count = place.count;
        let numbers = (1..=notify::MOST).map(|n| {
            let (line, words) = match n == count {
                true => ("windowBgActive", "windowActiveTextFg"),
                false => ("sliderBgInactive", "windowSubTextFg"),
            };
            let tab = div().id(("notify-count", n)).flex_1().cursor_pointer().child(
                div().h(px(3.)).mx(px(1.)).rounded(px(1.5)).bg(c(line)),
            );
            crate::ui::key_stop(tab, "windowBgOver")
                .child(div().py(px(6.)).text_center().text_color(c(words)).child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| this.change_place(|place| place.count = n, cx)))
        });
        let numbers: Vec<_> = numbers.collect();
        body.extend([
            gap().into_any_element(),
            head(t("lng_settings_notifications_position")).into_any_element(),
            self.corner_choice(scale, cx).into_any_element(),
            head(t("lng_settings_notifications_count")).into_any_element(),
            div().flex_none().flex().px(px(21.)).pt(px(6.)).pb(px(12.)).children(numbers).into_any_element(),
        ]);
        body
    }

    fn change_place(&mut self, change: impl FnOnce(&mut notify::Place), cx: &mut Context<Self>) {
        self.change_layout(|layout| change(&mut layout.place), cx);
        self.show_sample_toast(cx);
    }

    /// A small screen with what the notifications look like in its corners:
    /// NotificationsCount
    fn corner_choice(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        const SCREEN: (f32, f32) = (280., 160.); // notificationsBoxScreenSize
        const SAMPLE: (f32, f32) = (64., 16.); // notificationSampleSize
        let place = &self.layout.place;
        // prepareNotificationSampleSmall
        let sample = || {
            let line = |top: f32, wide: f32, color| {
                div().absolute().left(px(16.)).top(px(top)).w(px(wide)).h(px(2.)).rounded(px(1.)).bg(c(color))
            };
            div()
                .relative()
                .w(px(SAMPLE.0))
                .h(px(SAMPLE.1))
                .bg(c("notificationBg"))
                .child(
                    div()
                        .absolute()
                        .left(px(2.))
                        .top(px(2.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(c("notificationSampleUserpicFg")),
                )
                .child(line(3., 16., "notificationSampleNameFg"))
                .child(line(7., 42., "notificationSampleTextFg"))
                .child(line(11., 42., "notificationSampleTextFg"))
                .child(div().absolute().right(px(2.)).top(px(2.)).size(px(2.)).bg(c("notificationSampleCloseFg")))
        };
        let corners = notify::Corner::ALL.map(|(corner, id)| {
            let chosen = corner == place.corner;
            let samples = (0..if chosen { place.count } else { 1 }).map(|_| sample());
            let corner_area = div()
                .id(id)
                .absolute()
                // A third of the screen hears the mouse.
                .w(px(SCREEN.0 / 3.))
                .h(px(SCREEN.1 / if chosen { 1. } else { 3. }))
                .p(px(5.))
                .flex()
                .gap(px(2.))
                .map(|el| if corner.is_top() { el.top_0().flex_col() } else { el.bottom_0().flex_col_reverse() })
                .map(|el| if corner.is_left() { el.left_0().items_start() } else { el.right_0().items_end() })
                .when(!chosen, |el| el.opacity(0.5).cursor_pointer().hover(|s| s.opacity(0.8)))
                .children(samples);
            corner_area.on_click(cx.listener(move |this, _, _, cx| {
                if this.layout.place.corner != corner {
                    this.change_place(|place| place.corner = corner, cx)
                }
            }))
        });
        let screen = div()
            .absolute()
            .top(px(10.)) // notificationsBoxScreenTop
            .left(px(10.))
            .w(px(SCREEN.0))
            .h(px(SCREEN.1))
            .bg(c("notificationsBoxScreenBg"));
        // The chosen corner is as high as the screen, so it lies below the others.
        let (chosen, others): (Vec<_>, Vec<_>) =
            corners.into_iter().zip(notify::Corner::ALL).partition(|(_, (corner, _))| *corner == place.corner);
        div().flex_none().flex().justify_center().pt(px(6.)).pb(px(12.)).child(
            div()
                .relative()
                .child(icon("settings_monitor", c("notificationsBoxMonitorFg"), scale))
                .child(screen.children(chosen.into_iter().chain(others).map(|(corner, _)| corner))),
        )
    }

    /// How loud something is, and the line that changes it
    fn volume_row(&self, id: &'static str, kind: Option<ChatKind>, cx: &mut Context<Self>) -> Div {
        let now = self.layout.volume(kind);
        let at = kind.map_or(0, |kind| kind as usize + 1);
        div()
            .flex_none()
            .px(px(14.))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(slider(
                id,
                now as f32 / 100.,
                cx.listener(move |this, (part, done): &(f32, bool), _, cx| {
                    let loud = ((part * 100.).round() as u32).max(1);
                    this.layout.loud[at] = loud;
                    if *done {
                        this.change_layout(|_| (), cx);
                        let sound = kind.and_then(|kind| this.scope_sound(kind)).unwrap_or(tunes::USUAL);
                        this.play_tune(sound, loud, cx);
                    }
                    cx.notify();
                }),
            ))
            .child(div().w(px(44.)).text_color(c("windowSubTextFg")).child(format!("{now}%")))
    }

    /// What a notification tells, and what it does not: SetupNotifyViewOptions
    fn alert_sample(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let (name, text) = (!self.layout.no_names, !self.layout.no_preview && !self.layout.no_names);
        let title = if name { t("lng_notification_preview_title") } else { "Rustgram" };
        let words = t(if text { "lng_notification_preview_text" } else { "lng_notification_preview" });
        let bubble = div()
            .flex_none()
            .h(px(58.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .rounded(px(8.))
            .bg(c("msgInBg"))
            .text_color(c("historyTextInFg"))
            // The dinosaur of the reference has no name here that says more.
            .child(avatar(if name { 5 } else { 0 }, title, None, 36.))
            .child(
                div()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().truncate().child(crate::kit::emoji::text(words))),
            );
        let pills = div()
            .flex()
            .justify_center()
            .gap(px(12.))
            .child(pill("notify-name", t("lng_notification_show_name"), name, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.cover_toasts(name, cx);
                    this.change_layout(
                        |layout| {
                            layout.no_names = name;
                            // Without a name there is no text either.
                            layout.no_preview |= name;
                        },
                        cx,
                    )
                },
            )))
            .child(pill("notify-text", t("lng_notification_show_text"), text, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.cover_toasts(text, cx);
                    this.change_layout(
                        |layout| {
                            layout.no_preview = text;
                            layout.no_names &= text;
                        },
                        cx,
                    )
                },
            )));
        self.over_paper("notify-sample", 136.)
            .child(
                div()
                    .relative()
                    .size_full()
                    .px(px(40.)) // notifyPreviewMargins
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(14.))
                    .child(bubble)
                    .child(pills),
            )
    }

    /// Notifications that say more than they may from now on go, those that
    /// still wait too.
    fn cover_toasts(&self, less: bool, cx: &mut Context<Self>) {
        if less {
            self.toaster.all.clear(cx);
        }
    }

    fn show_reaction_sender(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(now) = &mut self.reaction_alerts else { return };
        now.show_preview = on;
        let wanted = now.clone();
        cx.notify();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_reaction_notification_settings(wanted, client).await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(now) = &mut this.reaction_alerts {
                        now.show_preview = !on;
                    }
                    this.settings_failed(error, cx)
                });
            }
        })
        .detach();
    }

    // One kind of chats

    /// The chats of a kind that do not notify as the others do. Telegram has
    /// been asked for them when the page was opened.
    fn alert_exceptions(&self, kind: ChatKind) -> impl Iterator<Item = &Chat> {
        let apart = |chat: &Chat| match &self.td {
            Some(td) => td.notify.get(&chat.id).is_some_and(|own| !own.use_default_mute_for),
            None => chat.muted,
        };
        self.chats.iter().filter(move |chat| chat.kind == kind && chat.peer != self.me && apart(chat))
    }

    /// Turns a kind of chats on or off. If some do not follow it, that is
    /// said first.
    fn ask_scope(&mut self, kind: ChatKind, window: &mut Window, cx: &mut Context<Self>) {
        match self.alert_exceptions(kind).count() {
            0 => self.toggle_scope(kind, cx),
            count => self.ask_form(Step::Scope { kind, count: count as i64 }, window, cx),
        }
    }

    pub fn kind_page(&self, settings: &Settings, kind: ChatKind, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(now) = settings.scopes[kind as usize].as_ref() else {
            return vec![note(t("own_loading")).pt(px(14.)).into_any_element()];
        };
        let (title, volume) = match kind {
            ChatKind::Private => ("lng_notification_title_private_chats", "lng_notification_volume_private_chats"),
            ChatKind::Group => ("lng_notification_title_groups", "lng_notification_volume_groups"),
            ChatKind::Channel => ("lng_notification_title_channels", "lng_notification_volume_channel"),
        };
        let (on, sound) = (now.mute_for <= 0, now.sound_id != 0);
        let mut body = vec![
            head(t(title)).into_any_element(),
            toggle("kind-on", t("lng_notification_enable"), on)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_scope(kind, cx)))
                .into_any_element(),
        ];
        if on {
            body.push(
                toggle("kind-sound", t("lng_notification_sound"), sound)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = if sound { 0 } else { tunes::USUAL };
                        this.change_scope(kind, |scope| scope.sound_id = id, cx)
                    }))
                    .into_any_element(),
            );
        }
        if on && sound {
            body.extend([
                row("kind-tone", t("lng_notification_tone"), self.tunes.name(now.sound_id))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_tune(tunes::Whose::Kind(kind), window, cx)
                    }))
                    .into_any_element(),
                head(t(volume)).into_any_element(),
                self.volume_row("kind-volume", Some(kind), cx).into_any_element(),
            ]);
        }
        body.push(gap().into_any_element());
        body.push(
            row("kind-add", t("lng_notification_exceptions_add"), String::new())
                .text_color(c("windowActiveTextFg"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_people(Purpose::Alerts(kind), Exceptions::default(), window, cx)
                }))
                .into_any_element(),
        );
        let mut apart: Vec<&Chat> = self.alert_exceptions(kind).collect();
        apart.sort_by_key(|chat| chat.title.to_lowercase());
        let several = apart.len() > 1;
        body.extend(apart.into_iter().map(|chat| {
            let (id, muted) = (chat.id, chat.muted);
            let mut about = t(match muted {
                true => "lng_notification_exceptions_muted",
                false => "lng_notification_exceptions_unmuted",
            })
            .to_string();
            if let Some(tune) = self.chat_tune(id) {
                about += &format!(", {}", tf("own_with_sound", &[("name", &self.tunes.name(tune))]));
            }
            let face = avatar(chat.peer, &chat.title, chat.photo.as_ref(), 40.);
            let remove = cx.listener(move |this, _, _, cx| this.follow_kind(vec![id], cx));
            person_row(format!("kind-{id}"), face, &chat.title, about)
                .child(row_link(t("lng_notification_exceptions_remove"), remove))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    let at = event.position();
                    this.open_chat_menu(id, at, cx);
                    this.mute_open((id, None), at, cx);
                }))
                .into_any_element()
        }));
        if several {
            body.push(
                danger("kind-clear", t("lng_notification_exceptions_clear"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_form(Step::ClearAlerts { kind }, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        body
    }

    /// The chosen chats do the opposite of the others of their kind.
    pub fn add_alerts(&mut self, kind: ChatKind, chats: Vec<i64>, cx: &mut Context<Self>) {
        let scope = self.settings.as_ref().and_then(|settings| settings.scopes[kind as usize].as_ref());
        let Some(on) = scope.map(|scope| scope.mute_for <= 0) else { return };
        for chat in chats {
            self.set_muted(chat, on, cx);
        }
    }

    pub fn clear_alerts(&mut self, kind: ChatKind, cx: &mut Context<Self>) {
        let chats = self.alert_exceptions(kind).map(|chat| chat.id).collect();
        self.follow_kind(chats, cx);
    }

    /// The chats notify as all others of their kind: resetToDefault
    fn follow_kind(&mut self, chats: Vec<i64>, cx: &mut Context<Self>) {
        for id in &chats {
            if let Some(td) = &self.td {
                let Some(mut own) = td.notify.get(id).cloned() else { continue };
                own.use_default_mute_for = true;
                own.use_default_sound = true;
                own.use_default_show_preview = true;
                let request = functions::set_chat_notification_settings(*id, own, td.client);
                self.attempt(t("own_could_not_change_the_notifications"), cx, request);
            } else if let Some(chat) = self.chat_mut(*id) {
                chat.muted = false;
            }
        }
        self.change_settings(
            |settings| {
                if let Some(apart) = &mut settings.apart {
                    apart.retain(|id| !chats.contains(id));
                }
            },
            cx,
        );
    }
}
