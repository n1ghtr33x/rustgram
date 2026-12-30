//! The bots that stand in the menu of the paper clip and in the main menu:
//! their icons, and how the user lets them go. MakeAttachBotsMenu and
//! SetupMenuBots.

use super::{
    asks::Goal,
    webapp::{From, Launch, named_user},
};
use crate::{
    kit::{emoji, icons::icon, lang::t, theme::c},
    telegram::{model::ChatKind, requests::wait_for_chat},
    ui::Rustgram,
};
use gpui::{
    AnyElement, AsyncWindowContext, Context, Div, FontWeight, MouseButton, Stateful, WeakEntity, Window, div,
    prelude::*, px, svg,
};
use tdlib_rs::{
    enums::{self, InternalLinkType, TargetChat},
    functions,
    types::{self, AttachmentMenuBot},
};

/// PeerMatchesTypes: whether a bot of the menu works in a chat. `robot` is
/// for a chat with another bot.
pub fn works_in(bot: &AttachmentMenuBot, kind: ChatKind, own: bool, robot: bool) -> bool {
    match kind {
        ChatKind::Private if own => bot.supports_self_chat,
        ChatKind::Private if robot => bot.supports_bot_chats,
        ChatKind::Private => bot.supports_user_chats,
        ChatKind::Group => bot.supports_group_chats,
        ChatKind::Channel => bot.supports_channel_chats,
    }
}

/// Follows a link to what a bot has in the menu of the paper clip: in the
/// chat that is open, in one that the user chooses, or in one that the link
/// names.
pub async fn follow_menu_link(
    this: &WeakEntity<Rustgram>,
    link: types::InternalLinkTypeAttachmentMenuBot,
    hidden: bool,
    client: i32,
    cx: &mut AsyncWindowContext,
) {
    let types::InternalLinkTypeAttachmentMenuBot { target_chat, bot_username, url } = link;
    let told = |words: &'static str, cx: &mut AsyncWindowContext| {
        let _ = this.update(cx, |this, cx| this.notify_user(t(words).into(), cx));
    };
    let Some(bot) = named_user(bot_username, client).await else { return told("own_bot_not_found", cx) };
    let chat = match target_chat {
        TargetChat::Current => None,
        TargetChat::Chosen(chosen) => {
            let goal = Goal::Menu { bot, url, types: chosen.types, hidden };
            let _ = this.update_in(cx, |this, window, cx| this.ask_goal(goal, window, cx));
            return;
        }
        TargetChat::InternalLink(place) => {
            let found = match place.link {
                InternalLinkType::PublicChat(link) => functions::search_public_chat(link.chat_username, client).await,
                InternalLinkType::UserPhoneNumber(link) => {
                    match functions::search_user_by_phone_number(link.phone_number, false, client).await {
                        Ok(enums::User::User(user)) => functions::create_private_chat(user.id, false, client).await,
                        Err(error) => Err(error),
                    }
                }
                _ => return told("lng_bot_menu_not_supported", cx),
            };
            let Ok(enums::Chat::Chat(chat)) = found else { return told("own_bot_not_found", cx) };
            if !wait_for_chat(this, chat.id, cx).await {
                return;
            }
            Some(chat.id)
        }
    };
    let _ = this.update_in(cx, |this, window, cx| {
        let chat = chat.or(this.selected).unwrap_or(bot);
        this.open_menu_bot(chat, bot, url, hidden, window, cx)
    });
}

impl Rustgram {
    /// updateAttachmentMenuBots
    pub fn on_menu_bots(&mut self, bots: Vec<AttachmentMenuBot>, cx: &mut Context<Self>) {
        let icons: Vec<i32> = bots.iter().filter_map(|bot| Some(bot.default_icon.as_ref()?.id)).collect();
        self.attaching.bots = bots;
        self.want_files(&icons, cx);
    }

    /// Opens a bot of the paper clip's menu in a chat.
    pub(super) fn open_menu_bot(
        &mut self,
        chat: i64,
        bot: i64,
        url: String,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected != Some(chat) && self.chat(chat).is_some() {
            self.section_forward();
            self.open(chat, window, cx);
        }
        self.launch_from(Launch { chat, bot, from: From::Attach { url } }, hidden, window, cx);
    }

    /// MenuBotIcon: the picture of the bot in the colour of the menu, or the
    /// usual one until it has come.
    pub fn menu_bot_icon(&self, bot: i64, scale: f32) -> AnyElement {
        let known = self.attaching.bots.iter().find(|known| known.bot_user_id == bot);
        let file = known.and_then(|known| known.default_icon.as_ref()).and_then(|file| self.files.get(&file.id));
        match file {
            Some(path) => svg()
                .external_path(path.to_string_lossy().into_owned())
                .flex_none()
                .size(px(24.))
                .text_color(c("menuIconFg"))
                .into_any_element(),
            None => icon("menu_bot", c("menuIconFg"), scale).into_any_element(),
        }
    }

    /// A row of the paper clip's menu. The right button lets the bot go.
    pub fn attach_bot_row(
        &self,
        index: usize,
        (chat, bot): (i64, i64),
        name: String,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("attach-bot", index))
            .relative()
            .pl(px(54.)) // as in ui::menu_item
            .pr(px(17.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(crate::kit::anim::ripple("ripple", None))
            .child(div().absolute().left(px(15.)).top(px(5.)).child(self.menu_bot_icon(bot, scale)))
            .child(emoji::text(&name))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.attach_close();
                let from = From::Attach { url: String::new() };
                this.launch(Launch { chat, bot, from }, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.attach_close();
                    this.ask_drop_bot(bot, false, window, cx)
                }),
            )
    }

    /// The bots of the main menu, as its other rows look
    pub fn side_bot_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let bots = self.attaching.bots.iter().filter(|bot| bot.show_in_side_menu);
        let row = |bot: &AttachmentMenuBot| {
            let (id, name) = (bot.bot_user_id, bot.name.clone());
            div()
                .id(("menu-bot", id as u64))
                .relative()
                .h(px(40.))
                .pl(px(61.))
                .pr(px(17.))
                .pt(px(11.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowBoldFg"))
                .child(div().absolute().left(px(21.)).top(px(8.)).child(self.menu_bot_icon(id, scale)))
                .child(div().truncate().child(emoji::text(&name)))
                .on_click(cx.listener(move |this, _, window, cx| this.press_side_bot(id, window, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        this.drawer = false;
                        this.ask_drop_bot(id, true, window, cx)
                    }),
                )
        };
        bots.map(row).collect()
    }

    fn press_side_bot(&mut self, bot: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        self.launch(Launch { chat: bot, bot, from: From::Side }, window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_of_the_menu_works_where_it_says() {
        let bot = AttachmentMenuBot { supports_self_chat: true, supports_group_chats: true, ..Default::default() };
        assert!(works_in(&bot, ChatKind::Private, true, false) && works_in(&bot, ChatKind::Group, false, false));
        assert!(!works_in(&bot, ChatKind::Private, false, false) && !works_in(&bot, ChatKind::Private, false, true));
        assert!(!works_in(&bot, ChatKind::Channel, false, false));
    }
}
