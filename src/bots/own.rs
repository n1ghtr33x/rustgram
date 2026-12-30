//! What the owner of a bot can change here: its name, its picture, its links
//! and the words about it. EditBotInfoBox. The commands and the settings are kept by @BotFather, and
//! the box leads to the right place there, as in Telegram Desktop.

use crate::{
    bots::asks::Goal,
    kit::{
        input::TextInput,
        lang::{t, tf},
        scroll,
        theme::c,
    },
    messages::later::small,
    people::names::Names,
    settings::window::toggle_named,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// How long Telegram lets them be: kBotInfoFields
const LONGEST: [usize; 3] = [64, 120, 512];
/// The bot that keeps all bots
const FATHER: &str = "botfather";

#[derive(Clone)]
pub struct Own {
    bot: i64,
    pub name: Entity<TextInput>,
    about: Entity<TextInput>,
    intro: Entity<TextInput>,
    /// What they were
    old: [String; 3],
    /// Its links as they are to be, and as they were
    names: [Names; 2],
}

impl Own {
    fn fields(&self) -> [&Entity<TextInput>; 3] {
        [&self.name, &self.about, &self.intro]
    }
}

/// Which of the texts are to be written, or nothing if one is not right
fn changes(old: &[String; 3], new: &[String; 3]) -> Option<Vec<usize>> {
    let right = !new[0].is_empty() && std::iter::zip(new, LONGEST).all(|(text, most)| text.chars().count() <= most);
    right.then(|| (0..3).filter(|at| old[*at] != new[*at]).collect())
}

impl Rustgram {
    pub fn ask_own_bot(&mut self, bot: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let old = [self.chat_name(bot), "Погода на каждый день".into(), "Пришлите город, и я расскажу о погоде.".into()];
            let list = |all: &[&str]| all.iter().map(|name| name.to_string()).collect();
            let names = Names { active: list(&["cooking_bot", "recipes_bot"]), idle: list(&["kitchen_bot"]) };
            return self.show_own_bot(bot, old, names, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let text = |found: Result<enums::Text, types::Error>| found.map(|enums::Text::Text(text)| text.text);
            let found = async {
                let usual = String::new;
                let enums::User::User(user) = functions::get_user(bot, client).await?;
                let texts = [
                    text(functions::get_bot_name(bot, usual(), client).await)?,
                    text(functions::get_bot_info_short_description(bot, usual(), client).await)?,
                    text(functions::get_bot_info_description(bot, usual(), client).await)?,
                ];
                Ok::<_, types::Error>((texts, user.usernames.as_ref().map(Names::read).unwrap_or_default()))
            };
            let found = found.await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok((old, names)) => this.show_own_bot(bot, old, names, window, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    fn show_own_bot(
        &mut self,
        bot: i64,
        old: [String; 3],
        names: Names,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.box_field(t("lng_bot_info_name_placeholder"), &old[0], window, cx);
        let mut long = |hint, text: &str| {
            cx.new(|cx| {
                let mut field = TextInput::new(hint, cx).multiline();
                field.set(text, cx);
                field
            })
        };
        let about = long(t("lng_bot_info_about_placeholder"), &old[1]);
        let intro = long(t("lng_bot_info_intro_placeholder"), &old[2]);
        self.ask_goal(Goal::Own(Own { bot, name, about, intro, old, names: [names.clone(), names] }), window, cx);
    }

    pub(super) fn own_box(&self, own: &Own, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let words = [
            ("lng_bot_info_name", ""),
            ("lng_bot_info_about", "lng_bot_info_about_caption"),
            ("lng_bot_info_intro", "lng_bot_info_intro_caption"),
        ];
        let rows = std::iter::zip(own.fields(), words).zip(LONGEST).map(|((field, (title, note)), most)| {
            let left = most as i64 - field.read(cx).text().chars().count() as i64;
            let title = div()
                .flex()
                .justify_between()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg")).child(t(title)))
                // Only when it matters: LimitedField
                .when(left < 20, |el| {
                    let color = if left < 0 { "attentionButtonFg" } else { "windowSubTextFg" };
                    el.child(div().text_color(c(color)).child(left.to_string()))
                });
            let line = div()
                .py(px(6.))
                .max_h(px(110.))
                .overflow_hidden()
                .border_b_1()
                .border_color(c("inputBorderFg"))
                .child(field.clone());
            div().pb(px(14.)).child(title).child(line).when(!note.is_empty(), |el| {
                el.child(div().pt(px(4.)).text_color(c("windowSubTextFg")).child(t(note)))
            })
        });
        let bot = own.bot;
        // Links that a bot has more than one of: UsernamesBox
        let names = own.names[0].many().then(|| {
            let [names, _] = &own.names;
            let on = names.active.iter().enumerate().map(|(at, name)| (Some(at), name));
            let all = on.chain(names.idle.iter().map(|name| (None, name)));
            let rows: Vec<Div> = all
                .map(|(at, name)| {
                    let (turned, raised) = (name.clone(), name.clone());
                    let change = move |this: &mut Self, change: &dyn Fn(&mut Names), cx: &mut Context<Self>| {
                        if let Some(Goal::Own(own)) = this.goal() {
                            change(&mut own.names[0]);
                        }
                        cx.notify();
                    };
                    let raise = at.is_some_and(|at| at > 0).then(|| {
                        small(format!("own-raise-{name}"), t("own_name_first"), "windowActiveTextFg").on_click(
                            cx.listener(move |this, _, _, cx| change(this, &|names| names.first(&raised), cx)),
                        )
                    });
                    let row = toggle_named(format!("own-name-{name}"), format!("@{name}"), at.is_some());
                    let row = row.on_click(cx.listener(move |this, _, _, cx| {
                        change(this, &|names| _ = names.turn(&turned), cx)
                    }));
                    div().child(row).children(raise.map(|raise| div().px(px(22.)).pb(px(6.)).flex().child(raise)))
                })
                .collect();
            let title = div().font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg"));
            let title = title.child(t("lng_manage_peer_bot_public_links"));
            div().pb(px(10.)).child(title).child(div().mx(px(-22.)).children(rows))
        });
        let photo = div()
            .id("own-photo")
            .py(px(4.))
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|el| el.underline())
            .child(t("lng_profile_set_photo_for"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.pick_picture(bot, window, cx);
            }));
        let link = |id, words, more: &'static str| {
            div()
                .id(id)
                .py(px(4.))
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .hover(|el| el.underline())
                .child(t(words))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // toggleBotManager
                    let name = this.td.as_ref().and_then(|td| td.usernames.get(&bot)).cloned();
                    this.close_dialog(window, cx);
                    match name {
                        Some(name) => this.open_public(FATHER.into(), Some(format!("{name}{more}")), window, cx),
                        None if this.td.is_some() => this.notify_user(t("own_bot_without_name").into(), cx),
                        None => this.notify_user(t("own_demo_choice").into(), cx),
                    }
                }))
        };
        let links = [
            link("own-commands", "lng_manage_peer_bot_edit_commands", "-commands"),
            link("own-intro", "lng_manage_peer_bot_edit_intro", "-intro"),
            link("own-settings", "lng_manage_peer_bot_edit_settings", ""),
        ];
        let all = div().id("own-all").max_h(px(350.)).overflow_y_scroll().px(px(24.));
        let all = all.children(rows).children(names).child(photo).children(links);
        let body = div().mx(px(-24.)).child(scroll::scrolled("own-scroll", all, |bar| bar.solid().edges()));
        (t("lng_edit_bot_title"), body, t("lng_settings_save"))
    }

    pub(super) fn save_own(&mut self, own: Own, cx: &mut Context<Self>) {
        let new = own.fields().map(|field| field.read(cx).text().trim().to_string());
        let Some(changed) = changes(&own.old, &new) else {
            return self.notify_user(t("own_bot_texts_wrong").into(), cx);
        };
        let Some(client) = self.client() else { return self.notify_user(t("lng_bot_info_saved").into(), cx) };
        let bot = own.bot;
        cx.spawn(async move |this, cx| {
            let saved = async {
                for at in changed {
                    let text = new[at].clone();
                    match at {
                        0 => functions::set_bot_name(bot, String::new(), text, client).await?,
                        1 => functions::set_bot_info_short_description(bot, String::new(), text, client).await?,
                        _ => functions::set_bot_info_description(bot, String::new(), text, client).await?,
                    };
                }
                let [names, had] = own.names;
                // First those that go: there is a limit of active ones.
                let gone = names.idle.iter().filter(|name| !had.idle.contains(name)).map(|name| (name, false));
                let back = names.active.iter().filter(|name| !had.active.contains(name)).map(|name| (name, true));
                for (name, on) in gone.chain(back) {
                    functions::toggle_bot_username_is_active(bot, name.clone(), on, client).await?;
                }
                if names.active != had.active {
                    functions::reorder_bot_active_usernames(bot, names.active, client).await?;
                }
                Ok::<_, types::Error>(())
            };
            let words = match saved.await {
                Ok(()) => t("lng_bot_info_saved").into(),
                Err(error) => tf("own_did_not_work", &[("reason", &error.message)]),
            };
            let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_has_changed_is_written() {
        let texts = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
        let old = texts("Бот", "о нём", "");
        assert_eq!(changes(&old, &old), Some(vec![]));
        assert_eq!(changes(&old, &texts("Бот", "", "Привет")), Some(vec![1, 2]));
        assert_eq!(changes(&old, &texts("", "о нём", "")), None);
        assert_eq!(changes(&old, &texts("Бот", &"я".repeat(121), "")), None);
        assert_eq!(changes(&old, &texts("Бот", &"я".repeat(120), "")), Some(vec![1]));
    }
}
