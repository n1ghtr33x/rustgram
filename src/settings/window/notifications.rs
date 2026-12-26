//! Notifications by kinds of chats.

use super::*;
use crate::{
    telegram::model::ChatKind,
    ui::Rustgram,
};
use gpui::{
    AnyElement, Context,
};
use tdlib_rs::{
    enums::{
        self, NotificationSettingsScope,
    },
    functions, types,
};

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
        let kinds = [ChatKind::Private, ChatKind::Group, ChatKind::Channel];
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
            for kind in kinds {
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

    pub fn notifications_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let layout = &self.layout;
        let mut body = vec![
            head("На этом компьютере").into_any_element(),
            toggle("notify-all", "Показывать уведомления", !layout.quiet)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_notifications(cx)))
                .into_any_element(),
            toggle("notify-sound", "Звук", !layout.no_sound)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_sound = !layout.no_sound, cx)
                }))
                .into_any_element(),
            toggle("notify-text", "Показывать текст сообщений", !layout.no_preview)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_preview = !layout.no_preview, cx)
                }))
                .into_any_element(),
            gap().into_any_element(),
            head("Чаты").into_any_element(),
        ];
        for (id, label, kind) in [
            ("scope-private", "Личные чаты", ChatKind::Private),
            ("scope-groups", "Группы", ChatKind::Group),
            ("scope-channels", "Каналы", ChatKind::Channel),
        ] {
            let known = settings.scopes[kind as usize].as_ref();
            let on = known.is_some_and(|scope| scope.mute_for <= 0);
            body.push(
                toggle(id, label, on)
                    .when(known.is_none(), |el| el.opacity(0.5))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_scope(kind, cx)))
                    .into_any_element(),
            );
        }
        body.push(
            note("Действует на всех ваших устройствах. У отдельных чатов могут быть свои настройки.")
                .into_any_element(),
        );
        for (id, label, kind) in [
            ("tune-private", "Звук личных чатов", ChatKind::Private),
            ("tune-groups", "Звук групп", ChatKind::Group),
            ("tune-channels", "Звук каналов", ChatKind::Channel),
        ] {
            let now = self.scope_sound(kind);
            let name = now.map_or_else(|| "...".into(), |id| self.tunes.name(id));
            body.push(
                row(id, label, name)
                    .when(now.is_some(), |el| {
                        el.on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_tune(crate::settings::tunes::Whose::Kind(kind), window, cx)
                        }))
                    })
                    .into_any_element(),
            );
        }
        if let Some(now) = &self.reaction_alerts {
            for (id, label, source, story) in [
                ("react-messages", "Реакции на сообщения", &now.message_reaction_source, false),
                ("react-stories", "Реакции на истории", &now.story_reaction_source, true),
            ] {
                body.push(
                    row(id, label, crate::chats::greet::source_name(source).into())
                        .on_click(cx.listener(move |this, _, _, cx| this.turn_reactions(story, cx)))
                        .into_any_element(),
                );
            }
        }
        let apart = settings.apart.as_ref();
        let apart = apart.map(|ids| ids.iter().filter(|id| self.chat(**id).is_some()).count());
        body.push(
            row("notify-apart", "Исключения", apart.map_or("...".into(), |n| n.to_string()))
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Apart, window, cx)))
                .into_any_element(),
        );
        body
    }
}
