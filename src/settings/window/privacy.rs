//! Who sees what, blocked people, sessions and sites.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    telegram::model::{self},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, div, px,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{
        self, MessageSender, UserPrivacySettingRule as Rule,
    },
    functions, types,
};

impl Rustgram {
    pub fn load_privacy(&mut self, cx: &mut Context<Self>) {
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
        cx.spawn(async move |this, cx| {
            let name = "can_archive_and_mute_new_chats_from_unknown_users".to_string();
            let may = functions::get_option(name, client).await;
            if !matches!(may, Ok(enums::OptionValue::Boolean(may)) if may.value) {
                return;
            }
            if let Ok(enums::ArchiveChatListSettings::ArchiveChatListSettings(found)) =
                functions::get_archive_chat_list_settings(client).await
            {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.archive = Some(found), cx)
                });
            }
        })
        .detach();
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

    pub fn load_rules(&mut self, private: Private, client: i32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = functions::get_user_privacy_setting_rules(private.setting(), client).await;
            if let Ok(enums::UserPrivacySettingRules::UserPrivacySettingRules(found)) = found {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|s| drop(s.rules.insert(private, found.rules)), cx)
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

    /// New chats with unknown people go to the archive, or come as usual.
    pub fn hide_unknown(&mut self, on: bool, cx: &mut Context<Self>) {
        let found = self.settings.as_mut().and_then(|settings| settings.archive.as_mut());
        let Some(archive) = found else { return };
        archive.archive_and_mute_new_chats_from_unknown_users = on;
        let wanted = archive.clone();
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let done = functions::set_archive_chat_list_settings(wanted, client).await;
            if let Err(error) = done {
                let _ = this.update(cx, |this, cx| {
                    let back = this.settings.as_mut().and_then(|settings| settings.archive.as_mut());
                    if let Some(archive) = back {
                        archive.archive_and_mute_new_chats_from_unknown_users = !on;
                    }
                    this.notify_user(format!("Не удалось изменить: {}", error.message), cx);
                });
            }
        })
        .detach();
    }

    pub fn demo_privacy(&mut self, cx: &mut Context<Self>) {
        self.change_settings(
            |s| {
                s.archive.get_or_insert_default();
                s.read_date.get_or_insert(true);
            },
            cx,
        );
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
                for private in PRIVATE {
                    settings.rules.insert(private, vec![Rule::AllowAll]);
                }
                let never = types::UserPrivacySettingRuleRestrictUsers { user_ids: vec![47, 48] };
                let calls = vec![Rule::RestrictUsers(never), Rule::AllowContacts, Rule::RestrictAll];
                settings.rules.insert(Private::Calls, calls);
                settings.rules.insert(Private::Phone, vec![Rule::RestrictAll]);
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
        let old = self.settings.as_ref().and_then(|settings| settings.rules.get(&private).cloned());
        // Without the old rules the exceptions would be lost.
        let Some(old) = old.filter(|old| who(old) != wanted) else { return };
        self.store_rules(private, changed(&old, wanted), cx);
    }

    /// Shows the new rules at once, and the old ones again if Telegram refuses.
    pub fn store_rules(&mut self, private: Private, new: Vec<Rule>, cx: &mut Context<Self>) {
        let old = self.settings.as_ref().and_then(|settings| settings.rules.get(&private).cloned());
        let Some(old) = old else { return };
        self.change_settings(|settings| drop(settings.rules.insert(private, new.clone())), cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let rules = types::UserPrivacySettingRules { rules: new };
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
        for private in PRIVATE {
            let value = settings.rules.get(&private).map_or("...".into(), |rules| describe(rules));
            body.push(
                row(format!("privacy-{private:?}"), private.label(), value)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.turn_to(Page::Rule(private), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        body.push(
            row("close-friends", "Близкие друзья для историй", "Изменить".into())
                .on_click(cx.listener(|this, _, window, cx| this.ask_friends(window, cx)))
                .into_any_element(),
        );
        let timer =
            settings.idle.get(&Idle::Messages).map_or("...".into(), |time| Idle::Messages.name(*time));
        body.push(
            row("default-timer", "Автоудаление в новых чатах", timer)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(Dialog::Idle(Idle::Messages), window, cx)
                }))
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
        if let Some(archive) = &settings.archive {
            let on = archive.archive_and_mute_new_chats_from_unknown_users;
            body.push(gap().into_any_element());
            body.push(
                toggle("hide-unknown", "Незнакомых сразу в архив", on)
                    .on_click(cx.listener(move |this, _, _, cx| this.hide_unknown(!on, cx)))
                    .into_any_element(),
            );
            let words = "Новые чаты от людей не из контактов попадут в архив без уведомлений.";
            body.push(note(words).into_any_element());
        }
        body
    }

    pub fn rule_page(
        &self,
        settings: &Settings,
        private: Private,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut body = vec![head(private.question()).into_any_element()];
        let Some(rules) = settings.rules.get(&private) else {
            body.push(note("Загружаем...").into_any_element());
            return body;
        };
        for wanted in [Who::All, Who::Contacts, Who::Nobody] {
            body.push(
                choice(format!("who-{wanted:?}"), wanted.label(), who(rules) == wanted)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_rule(private, wanted, cx)))
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        body.push(head("Исключения").into_any_element());
        body.extend(self.except_rows(rules, private, cx));
        body.push(note("Для этих людей и групп выбор выше не действует.").into_any_element());
        body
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
