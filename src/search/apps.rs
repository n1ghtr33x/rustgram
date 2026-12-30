//! The tab of the mini apps in the search: the bots whose apps the user has
//! opened and the ones that earn most. RecentAppsController and
//! PopularAppsController of dialogs_suggestions.cpp

use crate::{
    bots::webapp::{From, Launch},
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::{t, tf},
    kit::theme::c,
    search::global::{found_row, header},
    telegram::model::ChatKind,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, Context, div, prelude::*, px};
use tdlib_rs::{
    enums::{Chat, Chats, FoundUsers, TopChatCategory},
    functions,
};

/// kCollapsedAppsCount
const FEW: usize = 5;

#[derive(Clone, Default)]
pub struct Apps {
    /// Chats with the bots whose apps the user opens
    used: Vec<i64>,
    popular: Vec<i64>,
    /// Whether all that are used are shown
    wide: bool,
}

/// Those of `used` that are shown: a few until the rest is asked for
fn folded(used: Vec<i64>, wide: bool) -> Vec<i64> {
    let few = if wide { used.len() } else { FEW };
    used.into_iter().take(few).collect()
}

impl Rustgram {
    pub fn load_apps(&mut self, cx: &mut Context<Self>) {
        if self.global.mini.is_some() {
            return;
        }
        let Some(client) = self.client() else {
            let apps: Vec<i64> = self.chats.iter().filter(|chat| chat.main_app).map(|chat| chat.id).collect();
            let (used, popular) = apps.split_at(apps.len().min(1));
            self.global.mini = Some(Apps { used: used.to_vec(), popular: popular.to_vec(), wide: false });
            return;
        };
        self.global.mini = Some(Apps::default());
        cx.spawn(async move |this, cx| {
            let used = functions::get_top_chats(TopChatCategory::WebAppBots, 30, client).await;
            let used = used.map(|Chats::Chats(found)| found.chat_ids).unwrap_or_default();
            let mut popular = Vec::new();
            if let Ok(FoundUsers::FoundUsers(found)) = functions::get_grossing_web_app_bots(String::new(), 100, client).await {
                for user in found.user_ids {
                    // This only tells about the chat, nobody else notices.
                    if let Ok(Chat::Chat(chat)) = functions::create_private_chat(user, false, client).await {
                        popular.push(chat.id);
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                let wide = this.global.mini.as_ref().is_some_and(|apps| apps.wide);
                this.global.mini = Some(Apps { used, popular, wide });
                cx.notify();
            });
        })
        .detach();
    }

    /// What the tab shows. With words in the field it is what they find.
    pub fn app_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(apps) = &self.global.mini else { return Vec::new() };
        let query = self.global.query.to_lowercase();
        let fits = |id: &i64| self.chat(*id).is_some_and(|chat| chat.title.to_lowercase().contains(&query));
        let mut used: Vec<i64> = apps.used.iter().copied().filter(fits).collect();
        if !query.is_empty() {
            let bots = self.global.names().filter(|id| self.chat(*id).is_some_and(|chat| chat.main_app));
            for id in bots.collect::<Vec<_>>() {
                if !used.contains(&id) {
                    used.push(id);
                }
            }
        }
        // _filterOut
        let popular: Vec<i64> = apps.popular.iter().copied().filter(|id| query.is_empty() && !apps.used.contains(id)).collect();
        let mut rows = Vec::new();
        if !used.is_empty() {
            let more = (used.len() > FEW).then(|| {
                let words = if apps.wide { "lng_channels_your_less" } else { "lng_channels_your_more" };
                div().id("apps-more").cursor_pointer().hover(|s| s.underline()).child(t(words)).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(apps) = &mut this.global.mini {
                            apps.wide = !apps.wide;
                        }
                        cx.notify();
                    },
                ))
            });
            let head = header(t("lng_bot_apps_your").into());
            rows.push(head.pr(px(10.)).flex().justify_between().children(more).into_any_element());
        }
        rows.extend(folded(used, apps.wide).into_iter().filter_map(|id| self.app_row(id, true, cx)));
        if !popular.is_empty() {
            rows.push(header(t("lng_bot_apps_popular").into()).into_any_element());
            rows.extend(popular.iter().filter_map(|id| self.app_row(*id, false, cx)));
            let about = div()
                .id("apps-which")
                .p(px(12.))
                .cursor_pointer()
                .text_color(c("windowSubTextFg"))
                .child(tf("lng_bot_apps_which", &[("link", t("lng_bot_apps_which_link"))]))
                .on_click(cx.listener(|this, _, window, cx| {
                    // ShowPopularAppsAbout
                    let bot = ("bot", t("lng_popular_apps_info_bot"));
                    let words = tf("lng_popular_apps_info_text", &[bot, ("link", t("lng_popular_apps_info_here"))]);
                    this.ask(Dialog::Notice(words.replace("**", "")), window, cx);
                }));
            rows.push(about.into_any_element());
        }
        rows
    }

    /// An app that is `used` opens, another one tells about itself.
    fn app_row(&self, id: i64, used: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat(id).filter(|chat| chat.kind == ChatKind::Private)?;
        let (bot, app) = (chat.peer, chat.main_app);
        let name = self.people.get(&bot).map(|person| person.username.clone()).filter(|name| !name.is_empty());
        let status = name.map_or(chat.status.clone(), |name| format!("@{name}"));
        let row = found_row(("app", id as u64), None, &chat.title, None, emoji::text(&status));
        let photo = avatar(id, &chat.title, chat.photo.as_ref(), 46.);
        let row = row.child(photo.absolute().left(px(10.)).top(px(8.)));
        Some(
            row.on_click(cx.listener(move |this, _, window, cx| match (used, app) {
                (true, true) => {
                    let from = From::Main { start: String::new() };
                    this.launch(Launch { chat: id, bot, from }, window, cx)
                }
                (true, false) => this.open(id, window, cx),
                (false, _) => this.open_profile(id, cx),
            }))
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_apps_are_shown_at_first() {
        assert_eq!(folded((0..9).collect(), false).len(), FEW);
        assert_eq!(folded((0..9).collect(), true).len(), 9);
        assert_eq!(folded(vec![1], false), [1]);
    }
}
