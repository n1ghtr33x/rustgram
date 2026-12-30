//! The group where a channel is discussed: edit_discussion_link_box.cpp.

use super::*;
use crate::{
    kit::lang::tf,
    settings::window::{danger, gap, note, person_row, row},
};

/// The question before a group is taken. `history` is whether new members see
/// old messages in it already.
fn link_words(group: &str, channel: &str, open: (bool, bool), history: bool) -> String {
    let mut words = vec![tf("lng_manage_discussion_group_sure", &[("group", group), ("channel", channel)])];
    let (channel_open, group_open) = open;
    if !channel_open {
        words.push(t("lng_manage_linked_channel_private").into());
    }
    if !group_open {
        words.push(t("lng_manage_discussion_group_private").into());
        if !history {
            words.push(t("lng_manage_discussion_group_warning").replace("**", ""));
        }
    }
    words.join("\n\n")
}

impl Rustgram {
    pub fn discussion_page(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let linked = self.known.get(&chat).map_or(0, |known| known.extra.linked);
        let channel = self.is_channel(chat);
        let status = |id| match self.public_link(id) {
            name if !name.is_empty() => format!("@{name}"),
            _ if self.is_channel(id) => t("lng_manage_linked_channel_private_status").into(),
            _ => t("lng_manage_discussion_group_private_status").into(),
        };
        let about = |words: String| note(words).pt(px(0.));
        let posted = if channel { "lng_manage_discussion_group_posted" } else { "lng_manage_linked_channel_posted" };
        let posted = note(t(posted)).pt(px(10.));
        if linked != 0 {
            let name = self.chat_name(linked);
            let (words, unlink) = match channel {
                true => (
                    tf("lng_manage_discussion_group_about_chosen", &[("group", &name)]),
                    "lng_manage_discussion_group_unlink",
                ),
                false => (tf("lng_manage_linked_channel_about", &[("channel", &name)]), "lng_manage_linked_channel_unlink"),
            };
            let found = person_row("linked", self.speaker_face(linked, 42.), &name, status(linked)).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.close_boxes(window, cx);
                    this.open(linked, window, cx);
                }),
            );
            let unlink = danger("discussion-none", t(unlink))
                .on_click(cx.listener(move |this, _, window, cx| this.unlink_discussion(chat, window, cx)));
            return div().child(about(words)).child(gap()).child(found).child(unlink).child(gap()).child(posted);
        }
        let create = row("discussion-new", t("lng_manage_discussion_group_create"), String::new())
            .text_color(c("lightButtonFg"))
            .on_click(cx.listener(move |this, _, window, cx| this.ask_manage(chat, Page::NewGroup, window, cx)));
        let rows: Vec<_> = self
            .discussions
            .iter()
            .flatten()
            .map(|&group| {
                person_row(format!("group-{group}"), self.speaker_face(group, 42.), &self.chat_name(group), status(group))
                    .on_click(cx.listener(move |this, _, _, cx| this.ask_discussion(chat, group, cx)))
            })
            .collect();
        let wait = self.discussions.is_none().then(|| note(t("lng_contacts_loading")).pt(px(10.)));
        div()
            .child(about(t("lng_manage_discussion_group_about").into()))
            .child(gap())
            .child(create)
            .children(rows)
            .children(wait)
            .child(gap())
            .child(posted)
    }

    /// Controller::choose
    fn ask_discussion(&mut self, channel: i64, group: i64, cx: &mut Context<Self>) {
        if self.chat(group).is_some_and(|chat| chat.forum) {
            return self.notify_user(t("lng_forum_topics_no_discussion").replace("**", ""), cx);
        }
        let Some(number) = self.manage().map(|manage| manage.number) else { return };
        let ask = move |this: &mut Self, history: bool, cx: &mut Context<Self>| {
            let open = (!this.public_link(channel).is_empty(), !this.public_link(group).is_empty());
            let words = link_words(&this.chat_name(group), &this.chat_name(channel), open, history);
            this.manage_quest("", words, t("lng_manage_discussion_group_link"), cx, move |this, _, window, cx| {
                this.set_discussion(channel, group, window, cx)
            });
        };
        // A small group is raised, and then nobody new sees the old messages.
        let Some(client) = self.client().filter(|_| group < CHANNELS) else { return ask(self, false, cx) };
        cx.spawn(async move |this, cx| {
            let info = functions::get_supergroup_full_info(CHANNELS - group, client).await;
            let history = info.is_ok_and(|SupergroupFullInfo::SupergroupFullInfo(info)| info.is_all_history_available);
            let _ = this.update(cx, |this, cx| {
                if this.manage().is_some_and(|manage| manage.number == number) {
                    ask(this, history, cx);
                }
            });
        })
        .detach();
    }

    /// Both the channel and its group can end that they belong together.
    fn unlink_discussion(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_channel(chat) || self.td.is_none() {
            return self.set_discussion(chat, 0, window, cx);
        }
        let Some(client) = self.client() else { return };
        self.act("", Some(Page::Main), window, cx, async move {
            functions::set_chat_discussion_group(0, chat, client).await?;
            Ok(chat)
        });
    }

    /// Makes a group for a channel and takes it at once.
    pub fn make_discussion(&mut self, channel: i64, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let group = self.chats.iter().map(|chat| chat.id).max().unwrap_or(0) + 1;
            let mut made = model::Chat::new(group, ChatKind::Group, &title);
            (made.manages, made.power) = (true, Power::ALL);
            self.chats.push(made);
            self.rebuild();
            return self.set_discussion(channel, group, window, cx);
        };
        self.act("", Some(Page::Main), window, cx, async move {
            let enums::Chat::Chat(made) =
                functions::create_new_supergroup_chat(title, false, false, String::new(), None, 0, false, client).await?;
            // Everybody has to see the old messages there.
            functions::toggle_supergroup_is_all_history_available(CHANNELS - made.id, true, client).await?;
            functions::set_chat_discussion_group(channel, made.id, client).await?;
            Ok(channel)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_warns_about_what_becomes_seen() {
        let count = |open, history| link_words("Группа", "Канал", open, history).split("\n\n").count();
        assert_eq!(count((true, true), false), 1);
        assert_eq!(count((false, true), false), 2);
        assert_eq!(count((true, false), true), 2);
        assert_eq!(count((false, false), false), 4);
    }
}
