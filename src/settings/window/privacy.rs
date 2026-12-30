//! Who sees what, blocked people, sessions and sites.

use super::*;
use crate::{
    kit::backdrop::{self, Lines},
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::tf,
    telegram::model::{self},
    kit::theme::c,
    settings::account::Step,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, div, px,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{self, MessageSender},
    functions, types,
};

/// Options that the rows of the page depend on
const OPTIONS: [&str; 7] = [
    "disable_top_chats",
    "can_ignore_sensitive_content_restrictions",
    "ignore_sensitive_content_restrictions",
    "can_enable_paid_messages",
    "paid_message_star_count_max",
    "paid_message_earnings_per_mille",
    "thousand_star_to_usd_rate",
];

const STRANGERS: &str = "can_archive_and_mute_new_chats_from_unknown_users";

impl Rustgram {
    pub fn load_privacy(&mut self, cx: &mut Context<Self>) {
        self.load_guests(cx);
        self.load_options(&OPTIONS, cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.demo_privacy(cx);
            return;
        };
        for private in PRIVATE {
            self.load_rules(private, client, cx);
        }
        self.load_sessions(cx);
        self.load_sites(client, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(enums::ReadDatePrivacySettings::ReadDatePrivacySettings(found)) =
                functions::get_read_date_privacy_settings(client).await
            {
                let _ = this.update(cx, |this, cx| {
                    let show = Some(found.show_read_date);
                    this.change_settings(|settings| settings.read_date = show, cx)
                });
            }
        })
        .detach();
        self.load_archive_rules(cx);
        cx.spawn(async move |this, cx| {
            let password = functions::get_password_state(client).await;
            let blocked =
                functions::get_blocked_message_senders(enums::BlockList::Main, 0, 100, client).await;
            let _ = this.update(cx, |this, cx| {
                this.change_settings(
                    |settings| {
                        if let Ok(enums::PasswordState::PasswordState(state)) = password {
                            settings.password = Some(state);
                        }
                        if let Ok(enums::MessageSenders::MessageSenders(found)) = blocked {
                            let user = |sender: MessageSender| match sender {
                                MessageSender::User(user) => Some(user.user_id),
                                MessageSender::Chat(_) => None,
                            };
                            settings.blocked =
                                Some(found.senders.into_iter().filter_map(user).collect());
                        }
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    /// What goes to the archive and stays there. The first row is for those
    /// whom Telegram lets have it.
    pub fn load_archive_rules(&mut self, cx: &mut Context<Self>) {
        self.load_options(&[STRANGERS], cx);
        let Some(client) = self.client() else {
            return self.change_settings(|settings| _ = settings.archive.get_or_insert_default(), cx);
        };
        cx.spawn(async move |this, cx| {
            if let Ok(enums::ArchiveChatListSettings::ArchiveChatListSettings(found)) =
                functions::get_archive_chat_list_settings(client).await
            {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.archive = Some(found), cx)
                });
            }
        })
        .detach();
    }

    /// Asks Telegram for options that rows here show.
    pub fn load_options(&mut self, names: &'static [&'static str], cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.change_settings(
                |settings| {
                    for name in names {
                        // The numbers of the reference stand in for those of Telegram.
                        let on = types::OptionValueBoolean { value: name.starts_with("can_") };
                        settings.options.entry(name).or_insert(match *name {
                            "paid_message_star_count_max"
                            | "paid_message_earnings_per_mille"
                            | "thousand_star_to_usd_rate" => OptionValue::Empty,
                            _ => OptionValue::Boolean(on),
                        });
                    }
                },
                cx,
            );
        };
        cx.spawn(async move |this, cx| {
            for name in names {
                if let Ok(value) = functions::get_option(name.to_string(), client).await {
                    let _ = this.update(cx, |this, cx| {
                        this.change_settings(|settings| drop(settings.options.insert(name, value)), cx)
                    });
                }
            }
        })
        .detach();
    }

    /// Turns an option of Telegram on or off, and back if it refuses.
    pub fn set_option(&mut self, name: &'static str, on: bool, cx: &mut Context<Self>) {
        let value = OptionValue::Boolean(types::OptionValueBoolean { value: on });
        let mut old = None;
        self.change_settings(|settings| old = settings.options.insert(name, value.clone()), cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_option(name.to_string(), Some(value), client).await {
                let _ = this.update(cx, |this, cx| {
                    let old = old.unwrap_or(OptionValue::Empty);
                    this.change_settings(|settings| drop(settings.options.insert(name, old)), cx);
                    this.settings_failed(error, cx);
                });
            }
        })
        .detach();
    }

    pub fn load_rules(&mut self, private: Private, client: i32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = functions::get_user_privacy_setting_rules(private.setting(), client).await;
            if let Ok(enums::UserPrivacySettingRules::UserPrivacySettingRules(found)) = found {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|s| drop(s.rules.insert(private, Access::read(&found.rules))), cx)
                });
            }
        })
        .detach();
    }

    pub fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_active_sessions(client).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(enums::Sessions::Sessions(mut found)) = found {
                    found.sessions.sort_by_key(|s| (!s.is_current, -s.last_active_date));
                    let days = found.inactive_session_ttl_days;
                    this.change_settings(
                        |s| {
                            s.idle.insert(Idle::Session, days);
                            s.sessions = Some(found.sessions);
                        },
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub fn load_sites(&mut self, client: i32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let ttl = functions::get_account_ttl(client).await;
            let sites = functions::get_connected_websites(client).await;
            let timer = functions::get_default_message_auto_delete_time(client).await;
            let _ = this.update(cx, |this, cx| {
                this.change_settings(
                    |settings| {
                        if let Ok(enums::AccountTtl::AccountTtl(ttl)) = ttl {
                            settings.idle.insert(Idle::Account, ttl.days);
                        }
                        if let Ok(enums::MessageAutoDeleteTime::MessageAutoDeleteTime(timer)) = timer {
                            settings.idle.insert(Idle::Messages, timer.time);
                        }
                        if let Ok(enums::ConnectedWebsites::ConnectedWebsites(found)) = sites {
                            settings.sites = Some(found.websites);
                        }
                    },
                    cx,
                )
            });
        })
        .detach();
    }

    pub fn leave_site(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let gone = |settings: &mut Settings| {
                if let Some(sites) = &mut settings.sites {
                    sites.retain(|site| site.id != id && id != 0);
                }
            };
            self.change_settings(gone, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = match id {
                0 => functions::disconnect_all_websites(client).await,
                _ => functions::disconnect_website(id, client).await,
            };
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.settings_failed(error, cx);
                }
                this.load_sites(client, cx);
            });
        })
        .detach();
    }

    pub fn set_idle(&mut self, idle: Idle, days: i32, cx: &mut Context<Self>) {
        let mut old = None;
        self.change_settings(|settings| old = settings.idle.insert(idle, days), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let result = match idle {
                Idle::Session => functions::set_inactive_session_ttl(days, client).await,
                Idle::Account => functions::set_account_ttl(types::AccountTtl { days }, client).await,
                Idle::Messages => {
                    let time = types::MessageAutoDeleteTime { time: days };
                    functions::set_default_message_auto_delete_time(time, client).await
                }
            };
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    if let Some(old) = old {
                        this.change_settings(|s| _ = s.idle.insert(idle, old), cx);
                    }
                    this.settings_failed(error, cx);
                });
            }
        })
        .detach();
    }

    pub fn idle_box(&self, idle: Idle, cx: &mut Context<Self>) -> Div {
        let now = self.settings.as_ref().and_then(|settings| settings.idle.get(&idle).copied());
        let text = match idle {
            Idle::Session => {
                "Если на устройстве не заходить в Telegram дольше этого срока, сеанс завершится сам."
            }
            Idle::Account => {
                "Если не заходить в Telegram дольше этого срока, аккаунт удалится вместе со всей перепиской."
            }
            Idle::Messages => {
                "Сообщения в новых личных чатах будут удаляться у всех через это время. Уже открытых чатов это не касается."
            }
        };
        let mut list = div().mt(px(8.)).mx(px(-24.));
        for days in idle.days().iter().copied() {
            let row = choice(format!("idle-{days}"), idle.name(days), now == Some(days));
            list = list.child(row.on_click(cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.set_idle(idle, days, cx);
            })));
        }
        div().child(div().text_color(c("windowSubTextFg")).child(text)).child(list)
    }

    pub fn sites_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = |text| vec![note(text).pt(px(14.)).into_any_element()];
        let Some(sites) = &settings.sites else { return empty("Загружаем...") };
        if sites.is_empty() {
            return empty("Здесь появятся сайты, на которых вы вошли через Telegram.");
        }
        let mut body = vec![
            danger("leave-sites", "Выйти на всех сайтах")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(Dialog::LeaveSite { id: 0, name: String::new() }, window, cx)
                }))
                .into_any_element(),
        ];
        for (i, site) in sites.iter().enumerate() {
            let (id, name) = (site.id, site.domain_name.clone());
            let when = model::list_date(site.last_active_date as i64);
            let about = format!("{} · {when}", site.browser);
            body.push(
                div()
                    .flex_none()
                    .px(px(22.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().truncate().font_weight(FontWeight::SEMIBOLD).child(name.clone()),
                            )
                            .child(
                                div().truncate().text_color(c("windowSubTextFg")).child(about),
                            ),
                    )
                    .child(
                        div()
                            .id(("leave-site", i))
                            .flex_none()
                            .cursor_pointer()
                            .text_color(c("attentionButtonFg"))
                            .child("Выйти")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.ask(Dialog::LeaveSite { id, name: name.clone() }, window, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        body
    }

    pub fn show_read_date(&mut self, show: bool, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.read_date = Some(show), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let wanted = types::ReadDatePrivacySettings { show_read_date: show };
            if let Err(error) = functions::set_read_date_privacy_settings(wanted, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.read_date = Some(!show), cx);
                    this.notify_user(format!("Не удалось изменить: {}", error.message), cx);
                });
            }
        })
        .detach();
    }

    /// Which chats go to the archive by themselves, and which leave it
    pub fn change_archive(
        &mut self,
        change: impl FnOnce(&mut types::ArchiveChatListSettings),
        cx: &mut Context<Self>,
    ) {
        let found = self.settings.as_mut().and_then(|settings| settings.archive.as_mut());
        let Some(archive) = found else { return };
        let old = archive.clone();
        change(archive);
        let wanted = archive.clone();
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let done = functions::set_archive_chat_list_settings(wanted, client).await;
            if let Err(error) = done {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.archive = Some(old), cx);
                    this.notify_user(format!("Не удалось изменить: {}", error.message), cx);
                });
            }
        })
        .detach();
    }

    pub fn demo_privacy(&mut self, cx: &mut Context<Self>) {
        self.load_archive_rules(cx);
        self.change_settings(|settings| _ = settings.read_date.get_or_insert(true), cx);
        let session = |id, app: &str, device: &str, place: &str, ago: i32| types::Session {
            id,
            is_current: id == 1,
            is_password_pending: false,
            is_unconfirmed: false,
            can_accept_secret_chats: false,
            can_accept_calls: true,
            r#type: enums::SessionType::Unknown,
            api_id: 0,
            application_name: app.into(),
            application_version: "1.0".into(),
            is_official_application: id != 1,
            device_model: device.into(),
            platform: String::new(),
            system_version: String::new(),
            log_in_date: 0,
            last_active_date: model::now() as i32 - ago,
            ip_address: String::new(),
            location: place.into(),
        };
        let blocked = vec![47];
        self.change_settings(
            |settings| {
                if settings.sessions.is_some() {
                    return;
                }
                let access = |who| Access::default().with(who);
                for private in PRIVATE {
                    settings.rules.insert(private, access(Who::All));
                }
                let never = Exceptions { people: vec![47, 48], ..Default::default() };
                settings.rules.insert(Private::Calls, access(Who::Contacts).with_exceptions(false, never));
                settings.rules.insert(Private::Phone, access(Who::Nobody));
                let always = Exceptions { premium: true, ..Default::default() };
                settings.rules.insert(Private::Invites, access(Who::Contacts).with_exceptions(true, always));
                settings.rules.insert(Private::Unpaid, access(Who::Nobody));
                settings.password = Some(types::PasswordState {
                    has_password: true,
                    ..Default::default()
                });
                settings.blocked = Some(blocked);
                settings.idle = HashMap::from([(Idle::Session, 180), (Idle::Account, 365), (Idle::Messages, 0)]);
                settings.sites = Some(vec![types::ConnectedWebsite {
                    id: 1,
                    domain_name: "example.org".into(),
                    browser: "Браузер".into(),
                    last_active_date: model::now() as i32 - 90_000,
                    ..Default::default()
                }]);
                settings.sessions = Some(vec![
                    session(1, "Rustgram", "Desktop", "Это устройство", 0),
                    session(2, "Telegram Android", "Телефон", "Город, страна", 3600),
                    session(3, "Telegram Web", "Браузер", "Город, страна", 300_000),
                ]);
            },
            cx,
        );
    }

    pub fn set_rule(&mut self, private: Private, wanted: Who, cx: &mut Context<Self>) {
        if self.rule_locked(private, wanted, cx) {
            return;
        }
        let old = self.settings.as_ref().and_then(|settings| settings.rules.get(&private));
        // Without the old rules the exceptions would be lost.
        let Some(old) = old.filter(|old| old.who != wanted) else { return };
        self.store_rules(private, old.with(wanted), cx);
    }

    /// Shows the new rules at once, and the old ones again if Telegram refuses.
    pub fn store_rules(&mut self, private: Private, new: Access, cx: &mut Context<Self>) {
        let old = self.settings.as_ref().and_then(|settings| settings.rules.get(&private).cloned());
        let Some(old) = old else { return };
        self.change_settings(|settings| drop(settings.rules.insert(private, new.clone())), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let rules = types::UserPrivacySettingRules { rules: new.rules() };
            let result =
                functions::set_user_privacy_setting_rules(private.setting(), rules, client).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.load_rules(private, client, cx),
                Err(error) => {
                    this.change_settings(|s| drop(s.rules.insert(private, old)), cx);
                    this.settings_failed(error, cx);
                }
            });
        })
        .detach();
    }

    /// Ends one session, or all others.
    pub fn end_session(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(
                |settings| {
                    if let Some(sessions) = &mut settings.sessions {
                        sessions.retain(|s| s.is_current || id.is_some_and(|id| s.id != id));
                    }
                },
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = match id {
                Some(id) => functions::terminate_session(id, client).await,
                None => functions::terminate_all_other_sessions(client).await,
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.notify_user("Сеанс завершён".into(), cx),
                    Err(error) => this.settings_failed(error, cx),
                }
                this.load_sessions(cx);
            });
        })
        .detach();
    }

    pub fn privacy_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = |count: Option<usize>| count.map_or("...".into(), |count| count.to_string());
        let mut body = vec![head("Безопасность").into_any_element()];
        for (id, label, value, page) in [
            (
                "privacy-blocked",
                "Чёрный список",
                count(settings.blocked.as_ref().map(Vec::len)),
                Page::Blocked,
            ),
            (
                "privacy-sessions",
                "Устройства",
                count(settings.sessions.as_ref().map(Vec::len)),
                Page::Sessions,
            ),
            (
                "privacy-sites",
                "Сайты",
                count(settings.sites.as_ref().map(Vec::len)),
                Page::Sites,
            ),
        ] {
            body.push(
                row(id, label, value)
                    .on_click(cx.listener(move |this, _, window, cx| this.turn_to(page, window, cx)))
                    .into_any_element(),
            );
        }
        let password = match settings.password.as_ref().map(|state| state.has_password) {
            None => "...",
            Some(true) => "Включён",
            Some(false) => "Выключен",
        };
        body.push(
            row("privacy-password", "Облачный пароль", password.into())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.turn_to(Page::Password, window, cx)
                }))
                .into_any_element(),
        );
        let code = if self.layout.lock.is_some() { "Включён" } else { "Выключен" };
        body.push(
            row("privacy-code", "Код-пароль", code.into())
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Code, window, cx)))
                .into_any_element(),
        );
        body.push(gap().into_any_element());
        body.push(head("Конфиденциальность").into_any_element());
        for private in PRIVATE[..ROWS].iter().copied() {
            let value = settings.rules.get(&private).map_or("...".into(), |access| access.describe(private));
            body.push(
                row(format!("privacy-{private:?}"), private.label(), value)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.turn_to(Page::Rule(private), window, cx)
                    }))
                    .into_any_element(),
            );
            if private == Private::Voices {
                let value = settings.newcomers.as_ref().map_or("...", |now| {
                    match (now.incoming_paid_message_star_count, now.allow_new_chats_from_unknown_users) {
                        (1.., _) => t("lng_edit_privacy_paid"),
                        (_, true) => t("lng_edit_privacy_everyone"),
                        (_, false) => t("lng_edit_privacy_contacts_and_premium"),
                    }
                });
                body.push(
                    row("privacy-messages", Page::Messages.title(), value.into())
                        .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Messages, window, cx)))
                        .into_any_element(),
                );
            }
        }
        body.push(gap().into_any_element());
        body.push(
            row("close-friends", "Близкие друзья для историй", "Изменить".into())
                .on_click(cx.listener(|this, _, window, cx| this.ask_friends(window, cx)))
                .into_any_element(),
        );
        let timer = settings.idle.get(&Idle::Messages).map_or("...".into(), |time| match time {
            0 => t("lng_settings_ttl_after_off").into(),
            time => super::timer::period(*time),
        });
        body.push(
            row("default-timer", Page::Timer.title(), timer)
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Timer, window, cx)))
                .into_any_element(),
        );
        let ttl = settings.idle.get(&Idle::Account).map_or("...".into(), |days| idle_name(*days));
        body.push(
            row("account-ttl", "Удалить аккаунт, если не заходить", ttl)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(Dialog::Idle(Idle::Account), window, cx)
                }))
                .into_any_element(),
        );
        if let Some(on) = settings.read_date {
            body.push(gap().into_any_element());
            body.push(
                toggle("read-date", "Показывать время прочтения", on)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_read_date(!on, cx)))
                    .into_any_element(),
            );
            let words = "Если выключить, вы тоже не увидите, когда прочитали ваши сообщения. С Premium увидите.";
            body.push(note(words).into_any_element());
        }
        if let Some(archive) = settings.archive.as_ref().filter(|_| settings.on(STRANGERS) == Some(true)) {
            let on = archive.archive_and_mute_new_chats_from_unknown_users;
            body.push(gap().into_any_element());
            body.push(
                toggle("hide-unknown", "Незнакомых сразу в архив", on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_archive(|archive| archive.archive_and_mute_new_chats_from_unknown_users = !on, cx)
                    }))
                    .into_any_element(),
            );
            let words = "Новые чаты от людей не из контактов попадут в архив без уведомлений.";
            body.push(note(words).into_any_element());
        }
        body.push(gap().into_any_element());
        body.push(head(t("lng_settings_security_bots")).into_any_element());
        body.push(
            row("forget-payments", t("lng_settings_clear_payment_info"), String::new())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask_form(Step::Forget { shipping: true, payment: true, sure: false }, window, cx)
                }))
                .into_any_element(),
        );
        // The option turns the list off, and the row turns it on.
        for (id, option, title, label, about, flip) in [
            (
                "top-people",
                "disable_top_chats",
                "lng_settings_top_peers_title",
                "lng_settings_top_peers_suggest",
                "lng_settings_top_peers_about",
                true,
            ),
            (
                "sensitive",
                "ignore_sensitive_content_restrictions",
                "lng_settings_sensitive_title",
                "lng_settings_sensitive_disable_filtering",
                "lng_settings_sensitive_about",
                false,
            ),
        ] {
            let may = flip || settings.on("can_ignore_sensitive_content_restrictions") == Some(true);
            let Some(set) = settings.on(option).filter(|_| may) else { continue };
            body.push(gap().into_any_element());
            body.push(head(t(title)).into_any_element());
            body.push(
                toggle(id, t(label), set != flip)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_option(option, !set, cx)))
                    .into_any_element(),
            );
            body.push(note(t(about)).into_any_element());
        }
        body
    }

    /// Which chats come out of the archive when something new comes:
    /// ArchiveSettingsBox of settings_chat.cpp
    pub fn archive_rows(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(archive) = &settings.archive else { return Vec::new() };
        let (unmuted, folders) = (archive.keep_unmuted_chats_archived, archive.keep_chats_from_folders_archived);
        let mut body = vec![
            gap().into_any_element(),
            head(t("lng_settings_archive_title")).into_any_element(),
            toggle("archive-unmuted", t("lng_settings_unmuted_chats"), unmuted)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_archive(|archive| archive.keep_unmuted_chats_archived = !unmuted, cx)
                }))
                .into_any_element(),
            note(t("lng_settings_unmuted_chats_about")).into_any_element(),
        ];
        // The first one covers these chats as well.
        if !unmuted {
            body.extend([
                toggle("archive-folders", t("lng_settings_chats_from_folders"), folders)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_archive(|archive| archive.keep_chats_from_folders_archived = !folders, cx)
                    }))
                    .into_any_element(),
                note(t("lng_settings_chats_from_folders_about")).into_any_element(),
            ]);
        }
        body
    }

    pub fn rule_page(
        &self,
        settings: &Settings,
        private: Private,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut body = Vec::new();
        let Some(access) = settings.rules.get(&private) else {
            return vec![note("Загружаем...").pt(px(14.)).into_any_element()];
        };
        match private {
            Private::Forwards => body.push(self.forward_sample(access.who, scale).into_any_element()),
            Private::Gifts => body.extend(self.gifts_above(settings, cx)),
            _ => {}
        }
        body.push(head_named(private.words("header")).into_any_element());
        body.extend(self.who_rows(access, private, &[Who::All, Who::Contacts, Who::Nobody], scale, cx));
        match private {
            Private::Phone => body.extend(self.phone_rows(settings, access.who, scale, cx)),
            Private::Status | Private::Forwards => body.push(note(private.words("warning")).into_any_element()),
            Private::Peer => body.push(note(t("lng_settings_peer_to_peer_about")).into_any_element()),
            _ => {}
        }
        body.push(gap().into_any_element());
        body.push(head(t("lng_edit_privacy_exceptions")).into_any_element());
        body.extend(self.except_rows(access, private, cx));
        let about = match (private, access.who) {
            (Private::Photo, Who::All) => t("lng_edit_privacy_forwards_exceptions_everyone").into(),
            (Private::Photo, Who::Nobody) => t("lng_edit_privacy_forwards_exceptions_nobody").into(),
            _ => private.words("exceptions"),
        };
        body.push(note(about).into_any_element());
        match private {
            Private::Photo if access.who != Who::All || !access.never.is_empty() => {
                body.extend(self.public_photo_rows(settings, cx))
            }
            Private::Calls => {
                let value = settings.rules.get(&Private::Peer);
                let value = value.map_or("...".into(), |access| access.describe(Private::Peer));
                body.extend([
                    gap().into_any_element(),
                    head(t("lng_settings_calls_peer_to_peer_title")).into_any_element(),
                    row("privacy-peer", t("lng_settings_calls_peer_to_peer_button"), value)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.turn_to(Page::Rule(Private::Peer), window, cx)
                        }))
                        .into_any_element(),
                ]);
            }
            Private::Gifts => body.extend(self.gifts_below(settings, cx)),
            _ => {}
        }
        body
    }

    fn who_rows(
        &self,
        access: &Access,
        private: Private,
        all: &[Who],
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let premium = private != Private::Voices || self.may_have_status();
        let rows = all.iter().copied().map(|who| {
            let (id, label) = (format!("who-{private:?}-{who:?}"), who.label(private));
            let row = match premium || who == Who::All {
                true => choice(id, label, access.who == who),
                false => locked_choice(id, label, scale),
            };
            row.on_click(cx.listener(move |this, _, _, cx| this.set_rule(private, who, cx))).into_any_element()
        });
        rows.collect()
    }

    /// Who finds the user by the phone number, and the link that shows the
    /// user to those who know it: PhoneNumberPrivacyController
    fn phone_rows(&self, settings: &Settings, who: Who, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = Vec::new();
        let finding = settings.rules.get(&Private::Finding).filter(|_| who == Who::Nobody);
        if let Some(access) = finding {
            body.push(gap().into_any_element());
            body.push(head(Private::Finding.label()).into_any_element());
            body.extend(self.who_rows(access, Private::Finding, &[Who::All, Who::Contacts], scale, cx));
        }
        if finding.is_some_and(|access| access.who != Who::All) {
            body.push(note(t("lng_edit_privacy_phone_number_contacts")).into_any_element());
            return body;
        }
        body.push(note(t("lng_edit_privacy_phone_number_warning")).into_any_element());
        let phone = self.people.get(&self.me).map(|me| me.phone.clone()).filter(|phone| !phone.is_empty());
        if let Some(phone) = phone {
            let link = format!("https://t.me/+{phone}");
            let text = format!("{}\n{link}", t("lng_username_link"));
            let copied = link.clone();
            let press = cx.listener(move |this, _, _, cx| {
                crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(copied.clone()));
                this.notify_user(t("lng_username_copied").into(), cx)
            });
            body.push(note_link("phone-link", text, &link, press).into_any_element());
        }
        body
    }

    /// What a message looks like when others pass it on, and what a click on
    /// the name does: ForwardsPrivacyController::setupAboveWidget
    fn forward_sample(&self, who: Who, scale: f32) -> Div {
        let hint = t(match who {
            Who::All => "lng_edit_privacy_forwards_sample_everyone",
            Who::Contacts => "lng_edit_privacy_forwards_sample_contacts",
            Who::Nobody => "lng_edit_privacy_forwards_sample_nobody",
        });
        let from = tf("lng_forwarded", &[("user", &self.brief_name())]);
        let bubble = div()
            .relative()
            .flex_none()
            .max_w(px(300.))
            .px(px(11.))
            .py(px(8.))
            .rounded(px(16.))
            .rounded_bl(px(0.))
            .bg(c("msgInBg"))
            .text_color(c("historyTextInFg"))
            .text_size(px(13.))
            .line_height(px(18.))
            .child(div().truncate().text_color(c("msgInServiceFg")).child(emoji::text(&from)))
            .child(t("lng_edit_privacy_forwards_sample_message"))
            .child(icon("bubble_tail", c("msgInBg"), scale).absolute().bottom_0().left(px(-6.)));
        let tip = div()
            .flex_none()
            .px(px(12.))
            .py(px(7.))
            .rounded(px(6.))
            .bg(c("importantTooltipBg"))
            .text_color(c("importantTooltipFg"))
            .text_size(px(12.))
            .child(hint);
        self.over_paper("forward-sample", 130.).child(
            div()
                .relative()
                .size_full()
                .pl(px(24.))
                .flex()
                .flex_col()
                .items_start()
                .justify_center()
                .gap(px(8.))
                .child(tip)
                .child(bubble),
        )
    }

    /// The common background of the chats, for something to be shown on it
    pub fn over_paper(&self, id: &'static str, height: f32) -> Div {
        let paper = backdrop::common(&self.layout);
        div()
            .relative()
            .flex_none()
            .h(px(height))
            .overflow_hidden()
            .child(backdrop::layer(id, 0, paper.as_ref(), 0, false, Lines::Tall(480)))
    }

    pub fn blocked_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(blocked) = &settings.blocked else {
            return vec![note("Загружаем...").pt(px(14.)).into_any_element()];
        };
        if blocked.is_empty() {
            return vec![note("Никто не заблокирован").pt(px(14.)).into_any_element()];
        }
        let person = |&id: &i64| {
            let person = self.people.get(&id).cloned().unwrap_or_default();
            let unblock = div()
                .id(("unblock", id as u64))
                .flex_none()
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .child("Разблокировать")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_blocked(id, false, cx);
                    this.change_settings(
                        |settings| {
                            if let Some(blocked) = &mut settings.blocked {
                                blocked.retain(|other| *other != id);
                            }
                        },
                        cx,
                    );
                }));
            div()
                .flex_none()
                .h(px(56.))
                .px(px(22.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(avatar(id, &person.name, self.files.get(&person.photo), 40.))
                .child(div().flex_1().min_w_0().truncate().child(emoji::text(&person.name)))
                .child(unblock)
                .into_any_element()
        };
        blocked.iter().map(person).collect()
    }

    pub fn sessions_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(sessions) = &settings.sessions else {
            return vec![note("Загружаем...").pt(px(14.)).into_any_element()];
        };
        let mut body = Vec::new();
        for (i, session) in sessions.iter().enumerate() {
            if session.is_current {
                body.push(head("Это устройство").into_any_element());
            } else if i == 1 || (i == 0 && !session.is_current) {
                body.push(gap().into_any_element());
                body.push(head("Активные сеансы").into_any_element());
            }
            let id = session.id;
            let device = format!(
                "{} {} {}",
                session.device_model, session.platform, session.system_version
            );
            let when = if session.is_current {
                "в сети".to_string()
            } else {
                model::list_date(session.last_active_date as i64)
            };
            let place = [session.location.as_str(), when.as_str()];
            let place: Vec<&str> = place.into_iter().filter(|part| !part.is_empty()).collect();
            let sub = |text: String| div().truncate().text_color(c("windowSubTextFg")).child(text);
            body.push(
                div()
                    .flex_none()
                    .px(px(22.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(format!(
                                "{} {}",
                                session.application_name, session.application_version
                            )))
                            .child(div().truncate().child(device.trim().to_string()))
                            .child(sub(place.join(" · ")))
                            .child(div().flex().gap(px(14.)).children(
                                [
                                    ("Звонки", true, session.can_accept_calls),
                                    ("Секретные чаты", false, session.can_accept_secret_chats),
                                ]
                                .map(|(label, calls, on)| {
                                    let mark = if on { "вкл." } else { "выкл." };
                                    div()
                                        .id((label, i))
                                        .cursor_pointer()
                                        .text_color(c(if on {
                                            "windowActiveTextFg"
                                        } else {
                                            "windowSubTextFg"
                                        }))
                                        .child(format!("{label}: {mark}"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.allow_session(id, calls, !on, cx)
                                        }))
                                }),
                            )),
                    )
                    .when(!session.is_current, |el| {
                        el.child(
                            div()
                                .id(("end-session", i))
                                .flex_none()
                                .cursor_pointer()
                                .text_color(c("attentionButtonFg"))
                                .child("Завершить")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ask(Dialog::EndSession { id: Some(id) }, window, cx)
                                })),
                        )
                    })
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        let ttl = settings.idle.get(&Idle::Session).map_or("...".into(), |days| idle_name(*days));
        body.push(
            row("session-ttl", "Завершать неактивные через", ttl)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(Dialog::Idle(Idle::Session), window, cx)
                }))
                .into_any_element(),
        );
        if sessions.iter().any(|session| !session.is_current) {
            body.push(gap().into_any_element());
            body.push(
                danger("end-sessions", "Завершить все другие сеансы")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask(Dialog::EndSession { id: None }, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        body
    }
}
