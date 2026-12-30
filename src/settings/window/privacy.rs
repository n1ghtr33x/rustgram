//! Who sees what, and who is blocked.

use super::*;
use crate::{
    kit::backdrop::{self, Lines},
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf, tn},
    telegram::model::{self, ChatKind},
    kit::theme::c,
    settings::account::{Purpose, Step},
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, FontWeight, Pixels, Window, canvas, div, px,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{self, MessageSender, SessionType},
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
        self.load_blocked(false, cx);
        cx.spawn(async move |this, cx| {
            let password = functions::get_password_state(client).await;
            let _ = this.update(cx, |this, cx| {
                this.change_settings(
                    |settings| {
                        if let Ok(enums::PasswordState::PasswordState(state)) = password {
                            settings.password = Some(state);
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

    /// Telegram tells of new rules, whoever has made them.
    pub fn rules_changed(
        &mut self,
        setting: &enums::UserPrivacySetting,
        rules: &types::UserPrivacySettingRules,
        cx: &mut Context<Self>,
    ) {
        if let Some(private) = PRIVATE.into_iter().find(|private| private.setting() == *setting) {
            self.change_settings(|settings| drop(settings.rules.insert(private, Access::read(&rules.rules))), cx);
        }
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
        self.load_blocked(false, cx);
        self.change_settings(|settings| _ = settings.read_date.get_or_insert(true), cx);
        let session = |id, app: &str, device: &str, system: &str, kind, ago: i32| types::Session {
            id,
            is_current: id == 1,
            is_password_pending: id == 4,
            is_unconfirmed: false,
            can_accept_secret_chats: false,
            can_accept_calls: true,
            r#type: kind,
            api_id: 0,
            application_name: app.into(),
            application_version: "1.0".into(),
            is_official_application: id != 1,
            device_model: device.into(),
            platform: system.into(),
            system_version: String::new(),
            log_in_date: 0,
            last_active_date: model::now() as i32 - ago,
            ip_address: format!("203.0.113.{id}"),
            location: if id == 3 { String::new() } else { "Город, страна".into() },
        };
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
                settings.idle = HashMap::from([(Idle::Session, 180), (Idle::Account, 365), (Idle::Messages, 0)]);
                settings.sites = Some(vec![types::ConnectedWebsite {
                    id: 1,
                    domain_name: "example.org".into(),
                    bot_user_id: 120,
                    browser: "Браузер".into(),
                    platform: "Windows 11".into(),
                    ip_address: "203.0.113.7".into(),
                    location: "Город, страна".into(),
                    last_active_date: model::now() as i32 - 90_000,
                    ..Default::default()
                }]);
                settings.sessions = Some(vec![
                    session(1, "Rustgram", "Desktop", "Windows 11", SessionType::Windows, 0),
                    session(2, "Telegram Android", "Телефон", "Android 16", SessionType::Android, 3600),
                    session(3, "Telegram Web", "Браузер", "Windows 11", SessionType::Firefox, 300_000),
                    session(4, "Telegram iOS", "Планшет", "iPadOS 26", SessionType::Ipad, 7200),
                ]);
            },
            cx,
        );
    }

    /// How many are in a group.
    /// ponytail: read from the line below its name, the only place that keeps the number.
    pub fn crowd(&self, id: i64) -> usize {
        self.chat(id).and_then(|chat| chat.status.split(' ').next()?.parse().ok()).unwrap_or(1)
    }

    pub fn set_rule(&mut self, private: Private, wanted: Who, window: &mut Window, cx: &mut Context<Self>) {
        if self.rule_locked(private, wanted, cx) {
            return;
        }
        let old = self.settings.as_ref().and_then(|settings| settings.rules.get(&private));
        // Without the old rules the exceptions would be lost.
        let Some(old) = old.filter(|old| old.who != wanted) else { return };
        self.store_rules(private, old.with(wanted), window, cx);
    }

    /// Shows the new rules at once, and then those that Telegram has, whether
    /// it took them or not. If it did not, the old ones are back before that:
    /// nobody may think to be hidden who is not.
    pub fn store_rules(&mut self, private: Private, new: Access, window: &mut Window, cx: &mut Context<Self>) {
        // LastSeenPrivacyController::confirmSave: without Premium it goes both ways.
        let hides = private == Private::Status && (new.who != Who::All || !new.never.is_empty());
        let premium = || self.badges.get(&self.me).is_some_and(|badge| badge.premium);
        if hides && !self.layout.seen_warned && !premium() {
            return self.ask(Dialog::Sure(crate::groups::manage::Sure::HideSeen(new)), window, cx);
        }
        let mut old = None;
        self.change_settings(|settings| old = settings.rules.insert(private, new.clone()), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let rules = types::UserPrivacySettingRules { rules: new.rules() };
            let result =
                functions::set_user_privacy_setting_rules(private.setting(), rules, client).await;
            let _ = this.update(cx, |this, cx| {
                this.load_rules(private, client, cx);
                if let Err(error) = result {
                    let put_back = |settings: &mut Settings| {
                        // Others may have come since.
                        if settings.rules.get(&private) == Some(&new) {
                            settings.rules.remove(&private);
                            settings.rules.extend(old.map(|old| (private, old)));
                        }
                    };
                    this.change_settings(put_back, cx);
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
                count(settings.blocked.total),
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
            let value = settings.rules.get(&private).map_or("...".into(), |access| access.describe(private, |id| self.crowd(id)));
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
            Private::Photo if access.who != Who::All || !access.never.is_empty() => {
                body.extend(self.public_photo_rows(settings, cx))
            }
            _ => {}
        }
        body.push(gap().into_any_element());
        body.push(head(t("lng_edit_privacy_exceptions")).into_any_element());
        body.extend(self.except_rows(access, private, cx));
        let about = match (private, access.who) {
            (Private::Photo, Who::All) => t("lng_edit_privacy_forwards_exceptions_everyone").into(),
            (Private::Photo, Who::Nobody) => t("lng_edit_privacy_forwards_exceptions_nobody").into(),
            (Private::Gifts, _) => t("lng_edit_privacy_lastseen_exceptions").into(),
            _ => private.words("exceptions"),
        };
        body.push(note(about).into_any_element());
        match private {
            Private::Calls => {
                let value = settings.rules.get(&Private::Peer);
                let value = value.map_or("...".into(), |access| access.describe(Private::Peer, |id| self.crowd(id)));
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
            row.on_click(cx.listener(move |this, _, window, cx| this.set_rule(private, who, window, cx))).into_any_element()
        });
        rows.collect()
    }

    /// Who finds the user by the phone number, and the link that shows the
    /// user to those who know it: PhoneNumberPrivacyController
    fn phone_rows(&self, settings: &Settings, who: Who, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = Vec::new();
        let finding = settings.rules.get(&Private::Finding).filter(|_| who == Who::Nobody);
        let hidden = finding.is_some_and(|access| access.who != Who::All);
        let about = if hidden { "lng_edit_privacy_phone_number_contacts" } else { "lng_edit_privacy_phone_number_warning" };
        body.push(note(t(about)).into_any_element());
        let phone = self.people.get(&self.me).map(|me| me.phone.clone());
        if let Some(phone) = phone.filter(|phone| !hidden && !phone.is_empty()) {
            let link = format!("https://t.me/+{phone}");
            let text = format!("{}\n{link}", t("lng_username_link"));
            let copied = link.clone();
            let press = cx.listener(move |this, _, _, cx| {
                crate::app::hidden::copy(cx, gpui::ClipboardItem::new_string(copied.clone()));
                this.notify_user(t("lng_username_copied").into(), cx)
            });
            body.push(note_link("phone-link", text, &link, press).into_any_element());
        }
        if let Some(access) = finding {
            body.push(gap().into_any_element());
            body.push(head(Private::Finding.label()).into_any_element());
            body.extend(self.who_rows(access, Private::Finding, &[Who::All, Who::Contacts], scale, cx));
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

    /// The blocked ones that Telegram names first, or those after them
    pub fn load_blocked(&mut self, more: bool, cx: &mut Context<Self>) {
        /// The most that TDLib gives at once
        const PAGE: i32 = 100;
        let Some(client) = self.client() else {
            return self.change_settings(
                |settings| {
                    if settings.blocked.total.is_none() {
                        settings.blocked = Blocked { ids: vec![47, 101], total: Some(2), busy: false };
                    }
                },
                cx,
            );
        };
        let Some(blocked) = self.settings.as_mut().map(|settings| &mut settings.blocked) else { return };
        if std::mem::replace(&mut blocked.busy, true) && more {
            return;
        }
        let from = if more { blocked.ids.len() as i32 } else { 0 };
        cx.spawn(async move |this, cx| {
            let found = functions::get_blocked_message_senders(enums::BlockList::Main, from, PAGE, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::MessageSenders::MessageSenders(found)) => this.change_settings(
                    |settings| {
                        settings.blocked.busy = false;
                        let ids = found.senders.into_iter().map(|sender| match sender {
                            MessageSender::User(user) => user.user_id,
                            MessageSender::Chat(chat) => chat.chat_id,
                        });
                        settings.blocked.take(more, ids, found.total_count);
                    },
                    cx,
                ),
                // No more are asked for until the page is opened anew.
                Err(error) => this.settings_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn block_sender(&mut self, id: i64, block: bool, cx: &mut Context<Self>) {
        self.change_settings(
            |settings| {
                let Blocked { ids, total, .. } = &mut settings.blocked;
                let before = ids.len();
                ids.retain(|other| *other != id);
                if block {
                    ids.insert(0, id);
                }
                let known = total.unwrap_or_default() + ids.len();
                *total = total.map(|_| known.saturating_sub(before));
            },
            cx,
        );
        // Users have numbers above zero, groups and channels below.
        if id > 0 {
            return self.set_blocked(id, block, cx);
        }
        let Some(client) = self.client() else { return };
        let sender = MessageSender::Chat(types::MessageSenderChat { chat_id: id });
        let list = block.then_some(enums::BlockList::Main);
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_message_sender_block_list(sender, list, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.load_blocked(false, cx);
                    this.settings_failed(error, cx);
                });
            }
        })
        .detach();
    }

    pub fn blocked_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Blocked { ids, total: Some(total), .. } = &settings.blocked else {
            return vec![note(t("lng_contacts_loading")).pt(px(14.)).into_any_element()];
        };
        let mut body = vec![
            row("block-user", t("lng_blocked_list_add"), String::new())
                .text_color(c("windowActiveTextFg"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.choose_people(Purpose::Block, Exceptions::default(), window, cx)
                }))
                .into_any_element(),
            note(t("lng_blocked_list_about")).into_any_element(),
            gap().into_any_element(),
        ];
        if ids.is_empty() {
            let line = || div().flex_none().px(px(22.)).text_center();
            body.extend([
                line().pt(px(40.)).font_weight(FontWeight::SEMIBOLD).child(t("lng_blocked_list_empty_title")),
                line().pt(px(6.)).pb(px(40.)).text_color(c("windowSubTextFg")).child(t("lng_blocked_list_empty_description")),
            ].map(Div::into_any_element));
            return body;
        }
        body.push(head_named(tn("lng_blocked_list_subtitle", *total as i64, &[])).into_any_element());
        body.extend(ids.iter().map(|&id| {
            let name = self.chat_name(id);
            let about = match (self.people.get(&id), self.chat(id).map(|chat| chat.kind)) {
                (_, Some(ChatKind::Channel)) => t("lng_channel_status").into(),
                (_, Some(ChatKind::Group)) | (None, None) => t("lng_group_status").into(),
                (Some(person), _) if !person.phone.is_empty() => format!("+{}", person.phone),
                (Some(person), _) if !person.username.is_empty() => format!("@{}", person.username),
                (Some(person), _) if person.bot => t("lng_status_bot").into(),
                _ => t("lng_blocked_list_unknown_phone").into(),
            };
            let free = cx.listener(move |this, _, _, cx| this.block_sender(id, false, cx));
            person_row(format!("blocked-{id}"), avatar(id, &name, self.face_of(id), 42.), &name, about)
                .child(row_link(t("lng_blocked_list_unblock"), free))
                .into_any_element()
        }));
        if ids.len() < *total {
            // Seen near the lower edge, it asks for more.
            let this = cx.entity().downgrade();
            let near = move |area: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                if area.top() < window.viewport_size().height {
                    let this = this.clone();
                    cx.defer(move |cx| _ = this.update(cx, |this, cx| this.load_blocked(true, cx)));
                }
            };
            body.push(canvas(near, |_, _, _, _| {}).flex_none().h(px(40.)).into_any_element());
        }
        body
    }
}

/// Who is blocked, as far as it was asked for
#[derive(Clone, Default)]
pub struct Blocked {
    /// Users, groups and channels
    pub ids: Vec<i64>,
    /// How many there are in all, once Telegram has answered
    total: Option<usize>,
    busy: bool,
}

impl Blocked {
    /// An answer of Telegram: the first ones, or `more` of them
    fn take(&mut self, more: bool, found: impl Iterator<Item = i64>, total: i32) {
        if !more {
            self.ids.clear();
        }
        let before = self.ids.len();
        for id in found {
            if !self.ids.contains(&id) {
                self.ids.push(id);
            }
        }
        // Where nobody new is found the list ends, whatever was promised.
        let all = if self.ids.len() > before { total.max(0) as usize } else { 0 };
        self.total = Some(all.max(self.ids.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_the_blocked_grows_and_ends() {
        let mut blocked = Blocked::default();
        blocked.take(false, 1..=100, 103);
        assert_eq!((blocked.ids.len(), blocked.total), (100, Some(103)));
        // One has come twice, and Telegram has promised one too many.
        blocked.take(true, 100..=102, 103);
        assert_eq!((blocked.ids.len(), blocked.total), (102, Some(103)));
        blocked.take(true, std::iter::empty(), 103);
        assert_eq!(blocked.total, Some(102));
        blocked.take(false, std::iter::once(-5), 1);
        assert_eq!((blocked.ids, blocked.total), (vec![-5], Some(1)));
    }
}
