//! Profiles, contacts, blocking and muting.

use crate::kit::lang::{say, t};
use crate::{people::profile::Profile, ui::Rustgram};
use gpui::Context;
use std::time::Instant;
use tdlib_rs::{
    enums::{BlockList, MessageSender},
    functions, types,
};

impl Rustgram {
    pub fn set_blocked(&mut self, user: i64, blocked: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(profile) = &mut self.profile {
                profile.blocked = blocked;
            }
            cx.notify();
            return;
        };
        let sender = MessageSender::User(types::MessageSenderUser { user_id: user });
        let list = blocked.then_some(BlockList::Main);
        cx.spawn(async move |this, cx| {
            let result = functions::set_message_sender_block_list(sender, list, client).await;
            let _ = this.update(cx, |this, cx| {
                let text = match result {
                    Ok(()) => {
                        if let Some(profile) = &mut this.profile
                            && profile.user == user
                        {
                            profile.blocked = blocked;
                        }
                        if blocked { t("own_the_user_is_blocked") } else { t("lng_context_unban_done") }
                            .to_string()
                    }
                    Err(error) => {
                        // The list in the settings has believed it already.
                        if this.settings.is_some() {
                            this.load_blocked(false, cx);
                        }
                        say("own_it_did_not_work", &[("message", &error.message)])
                    }
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    pub fn add_contact(
        &mut self,
        user: i64,
        first: String,
        last: String,
        share: bool,
        cx: &mut Context<Self>,
    ) {
        let phone = self.people.get(&user).map(|p| p.phone.clone()).unwrap_or_default();
        if let Some(td) = &self.td {
            let contact = types::ImportedContact {
                phone_number: phone,
                first_name: first,
                last_name: last,
                note: types::FormattedText::default(),
            };
            let request = functions::add_contact(user, contact, share, td.client);
            self.attempt(t("own_could_not_add_the"), cx, request);
        } else if let Some(person) = self.people.get_mut(&user) {
            person.contact = true;
        }
        cx.notify();
    }

    pub fn remove_contact(&mut self, user: i64, cx: &mut Context<Self>) {
        if let Some(td) = &self.td {
            let request = functions::remove_contacts(vec![user], td.client);
            self.attempt(t("own_could_not_delete_the_contact"), cx, request);
        } else if let Some(person) = self.people.get_mut(&user) {
            person.contact = false;
        }
        cx.notify();
    }

    pub fn set_muted(&mut self, id: i64, muted: bool, cx: &mut Context<Self>) {
        self.mute_for(id, if muted { crate::messages::later::FOREVER } else { 0 }, cx);
    }

    /// No notifications for so many seconds
    pub fn mute_for(&mut self, id: i64, seconds: i32, cx: &mut Context<Self>) {
        if let Some(td) = &self.td {
            let Some(settings) = td.notify.get(&id) else { return };
            let mut settings = settings.clone();
            settings.use_default_mute_for = false;
            settings.mute_for = seconds;
            let request = functions::set_chat_notification_settings(id, settings, td.client);
            self.request(cx, request);
        } else if let Some(chat) = self.chat_mut(id) {
            chat.muted = seconds > 0;
        }
        cx.notify();
    }

    /// Changes the open profile if it is still the one that was asked about.
    pub fn update_profile(
        this: &gpui::WeakEntity<Self>,
        since: Instant,
        cx: &mut gpui::AsyncApp,
        change: impl FnOnce(&mut Self, &mut Profile, &mut Context<Self>),
    ) -> bool {
        this.update(cx, |this, cx| {
            // The short card is one too.
            if let Some(mut card) = this.card.take_if(|card| card.profile.since == since) {
                change(this, &mut card.profile, cx);
                cx.notify();
                this.card = Some(card);
                return true;
            }
            let Some(mut profile) = this.profile.take() else { return false };
            let same = profile.since == since;
            if same {
                change(this, &mut profile, cx);
                cx.notify();
            }
            this.profile = Some(profile);
            same
        })
        .unwrap_or(false)
    }
}
