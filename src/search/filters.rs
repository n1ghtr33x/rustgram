//! What narrows a search down: the kind of messages, where they are, when they
//! were sent and by whom.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, CardKind, ChatKind, MediaKind, Message},
    kit::theme::c,
    ui::{Rustgram, avatar, popup},
};
use gpui::{AnyElement, Context, Div, Pixels, Point, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{
        ChatMembers, MessageSender, SearchMessagesChatTypeFilter as TypeFilter,
        SearchMessagesFilter as Filter,
    },
    functions, types,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Any,
    Photo,
    Video,
    File,
    Music,
    Voice,
    Link,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Period {
    #[default]
    Any,
    Today,
    Week,
    Month,
    Year,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub kind: Kind,
    /// Only for all chats
    pub place: Option<ChatKind>,
    /// Without the chats of the archive; also only for all chats
    pub unarchived: bool,
    pub period: Period,
    /// Only inside a chat
    pub sender: Option<(i64, String)>,
}

/// One of the choices, as it stands in a menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Choice {
    Kind(Kind),
    Place(Option<ChatKind>),
    Period(Period),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Kind,
    Place,
    Period,
}

/// An open menu: whether it is for the search inside a chat, what and where.
pub type FilterMenu = (bool, Which, Point<Pixels>);

impl Choice {
    fn all(which: Which) -> Vec<Self> {
        match which {
            Which::Kind => {
                use Kind::*;
                [Any, Photo, Video, File, Music, Voice, Link].map(Self::Kind).to_vec()
            }
            Which::Place => {
                let kinds = [ChatKind::Private, ChatKind::Group, ChatKind::Channel];
                let mut all = vec![Self::Place(None)];
                all.extend(kinds.map(|kind| Self::Place(Some(kind))));
                all
            }
            Which::Period => {
                use Period::*;
                [Any, Today, Week, Month, Year].map(Self::Period).to_vec()
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Kind(Kind::Any) => t("own_any_messages"),
            Self::Kind(Kind::Photo) => t("lng_story_draft_photo"),
            Self::Kind(Kind::Video) => t("lng_group_call_video"),
            Self::Kind(Kind::File) => t("lng_all_files"),
            Self::Kind(Kind::Music) => t("lng_all_music"),
            Self::Kind(Kind::Voice) => t("lng_all_voice"),
            Self::Kind(Kind::Link) => t("lng_all_links"),
            Self::Place(None) => t("lng_filters_all"),
            Self::Place(Some(ChatKind::Private)) => t("own_private"),
            Self::Place(Some(ChatKind::Group)) => t("lng_bot_groups"),
            Self::Place(Some(ChatKind::Channel)) => t("lng_filters_include_channels"),
            Self::Period(Period::Any) => t("own_all_time"),
            Self::Period(Period::Today) => t("own_today"),
            Self::Period(Period::Week) => t("own_last_week"),
            Self::Period(Period::Month) => t("own_last_month"),
            Self::Period(Period::Year) => t("own_last_year"),
        }
    }
}

impl Filters {
    pub fn active(&self) -> bool {
        *self != Self::default()
    }

    fn get(&self, which: Which) -> Choice {
        match which {
            Which::Kind => Choice::Kind(self.kind),
            Which::Place => Choice::Place(self.place),
            Which::Period => Choice::Period(self.period),
        }
    }

    fn set(&mut self, choice: Choice) {
        match choice {
            Choice::Kind(kind) => self.kind = kind,
            Choice::Place(place) => self.place = place,
            Choice::Period(period) => self.period = period,
        }
    }

    pub fn kind(&self) -> Option<Filter> {
        Some(match self.kind {
            Kind::Any => return None,
            Kind::Photo => Filter::Photo,
            Kind::Video => Filter::Video,
            Kind::File => Filter::Document,
            Kind::Music => Filter::Audio,
            Kind::Voice => Filter::VoiceAndVideoNote,
            Kind::Link => Filter::Url,
        })
    }

    pub fn place(&self) -> Option<TypeFilter> {
        self.place.map(|kind| match kind {
            ChatKind::Private => TypeFilter::Private,
            ChatKind::Group => TypeFilter::Group,
            ChatKind::Channel => TypeFilter::Channel,
        })
    }

    pub fn sender(&self) -> Option<MessageSender> {
        let (id, _) = self.sender.as_ref()?;
        Some(if *id > 0 {
            MessageSender::User(types::MessageSenderUser { user_id: *id })
        } else {
            MessageSender::Chat(types::MessageSenderChat { chat_id: *id })
        })
    }

    /// The earliest time, or zero.
    pub fn since(&self, now: i64) -> i64 {
        const DAY: i64 = 86400;
        match self.period {
            Period::Any => 0,
            Period::Today => model::day(now) * DAY - model::utc_offset(),
            Period::Week => now - 7 * DAY,
            Period::Month => now - 30 * DAY,
            Period::Year => now - 365 * DAY,
        }
    }

    /// The same choice among messages that are already here.
    pub fn fits(&self, message: &Message, now: i64) -> bool {
        let media = message.media.as_ref().map(|media| media.kind);
        let card = message.card.as_ref().map(|card| &card.kind);
        let kind = match self.kind {
            Kind::Any => true,
            Kind::Photo => media == Some(MediaKind::Photo),
            Kind::Video => media == Some(MediaKind::Video),
            Kind::File => matches!(card, Some(CardKind::Document { .. })),
            Kind::Music => matches!(card, Some(CardKind::Song { .. })),
            Kind::Voice => {
                media == Some(MediaKind::Circle) || matches!(card, Some(CardKind::Voice { .. }))
            }
            Kind::Link => message.text.contains("://") || message.text.contains("t.me/"),
        };
        let sender = self.sender.as_ref().is_none_or(|(id, _)| *id == message.sender_id);
        kind && sender && message.date >= self.since(now)
    }
}

/// A round button that shows what is chosen.
fn chip(id: &'static str, label: String, on: bool, lists: bool, scale: f32) -> Stateful<Div> {
    let (bg, fg) = if on {
        (c("windowBgActive"), c("windowFgActive"))
    } else {
        (c("filterInputInactiveBg"), c("windowSubTextFg"))
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .min_w_0()
        .h(px(26.))
        .pl(px(10.))
        .pr(px(if lists { 3. } else { 10. }))
        .rounded(px(13.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(div().min_w_0().truncate().child(emoji::text(&label)))
        .when(lists, |el| el.child(icon("history_down_arrow", fg, scale * 0.6).flex_none().size(px(18.))))
        // The search field keeps the focus.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
}

impl Rustgram {
    fn filters(&self, inside: bool) -> &Filters {
        if inside { &self.finder.filters } else { &self.global.filters }
    }

    /// Searches again with another choice.
    pub fn use_filters(&mut self, inside: bool, filters: Filters, cx: &mut Context<Self>) {
        self.filter_menu = None;
        cx.notify();
        if *self.filters(inside) == filters {
            return;
        }
        if inside {
            self.finder.filters = filters;
            self.search_inside(cx);
        } else {
            self.global.filters = filters;
            self.search_everywhere(cx);
        }
    }

    fn filter_chip(
        &self,
        inside: bool,
        which: Which,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choice = self.filters(inside).get(which);
        let unarchived = which == Which::Place && self.filters(inside).unarchived;
        let on = unarchived || choice != Filters::default().get(which);
        let id = match which {
            Which::Kind => "filter-kind",
            Which::Place => "filter-place",
            Which::Period => "filter-period",
        };
        let label = match choice {
            Choice::Kind(Kind::Any) => t("lng_sr_chat_column_type"),
            Choice::Place(None) if unarchived => t("lng_search_filter_non_archived"),
            Choice::Place(None) => t("lng_export_state_chats"),
            Choice::Period(Period::Any) => t("lng_sr_chat_column_time"),
            choice => choice.label(),
        };
        chip(id, label.into(), on, true, scale).on_click(cx.listener(
            move |this, event: &gpui::ClickEvent, _, cx| {
                this.filter_menu = Some((inside, which, event.position()));
                cx.notify();
            },
        ))
    }

    fn filter_reset(&self, inside: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.filters(inside).active().then(|| {
            crate::messages::later::small("filter-reset", t("lng_background_reset_default"), "windowActiveTextFg")
                .flex_none()
                .text_size(px(12.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.use_filters(inside, Filters::default(), cx)
                }))
        })
    }

    /// Below the field above the chat list.
    pub fn global_filters(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let inside = self.global.inside;
        let whole = [Which::Place, Which::Period].map(|which| self.filter_chip(false, which, scale, cx));
        // ThisPeer: the open chat only
        let here = self.selected.and_then(|id| self.chat(id));
        let here = here.map(|chat| {
            let words = match chat.kind {
                ChatKind::Private => "lng_search_tab_this_chat",
                ChatKind::Group => "lng_search_tab_this_group",
                ChatKind::Channel => "lng_search_tab_this_channel",
            };
            let id = chat.id;
            chip("search-here", t(words).into(), false, false, scale)
                .on_click(cx.listener(move |this, _, window, cx| this.search_in_chat(id, window, cx)))
        });
        // Telegram has no filters for public posts, and the names have none.
        // Nor does the search in one chat take any.
        let plain = self.global.posts || self.global.channels || inside.is_some() || self.search.read(cx).text().trim().is_empty();
        let chips = (!plain).then(|| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(7.))
                .children(here)
                .children(whole)
                .children(self.filter_reset(false, cx))
        });
        // The tabs are about all chats: updateSuggestions with inChat
        let tabs = inside.is_none().then(|| self.search_tabs(cx));
        div().flex_none().children(tabs).children(self.search_in_plate(scale, cx)).children(chips)
    }

    /// Below the field of the search inside a chat.
    pub fn finder_filters(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let channel = self.selected.is_some_and(|id| self.is_kind(id, ChatKind::Channel));
        self.finder.open.then(|| {
            let sender = self.finder.filters.sender.as_ref();
            let label = sender.map_or(t("own_from_whom").into(), |(_, name)| name.clone());
            div()
                .flex_none()
                .h(px(40.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(self.filter_chip(true, Which::Kind, scale, cx))
                .when(!channel, |el| {
                    el.child(chip("filter-sender", label, sender.is_some(), true, scale).on_click(
                        cx.listener(|this, _, window, cx| this.ask_sender(window, cx)),
                    ))
                })
                .children(self.filter_reset(true, cx))
        })
    }

    pub fn render_filter_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (inside, which, at) = self.filter_menu?;
        let chosen = self.filters(inside).get(which);
        let item = |ix: usize, label: &'static str, on: bool| {
            div()
                .id(("filter", ix))
                .relative()
                .pl(px(17.))
                .pr(px(44.))
                .py(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(label)
                .when(on, |el| {
                    let mark = icon("history_sent", c("windowActiveTextFg"), scale);
                    el.child(mark.absolute().right(px(14.)).top(px(10.)))
                })
        };
        let archive = (which == Which::Place && !inside).then(|| {
            let on = !self.global.filters.unarchived;
            item(99, t("lng_search_filter_from_archive"), on).on_click(cx.listener(|this, _, _, cx| {
                let mut filters = this.global.filters.clone();
                filters.unarchived = !filters.unarchived;
                this.use_filters(false, filters, cx);
            }))
        });
        let choices = Choice::all(which).into_iter().enumerate().map(|(ix, choice)| {
            item(ix, choice.label(), choice == chosen).on_click(cx.listener(move |this, _, _, cx| {
                let mut filters = this.filters(inside).clone();
                filters.set(choice);
                this.use_filters(inside, filters, cx);
            }))
        });
        let items = archive.into_iter().chain(choices).collect();
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.filter_menu = None;
                cx.notify();
            }),
        ))
    }

    /// Opens the list of people whose messages can be looked for.
    fn ask_sender(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let (id, group) = (chat.id, chat.kind == ChatKind::Group);
        let mut people = vec![(self.me, t("lng_from_you").to_string())];
        if !group {
            people.push((chat.peer, chat.title.clone()));
        }
        for message in chat.messages.iter().rev().filter(|m| !m.out && m.sender_id != 0) {
            if people.iter().all(|(known, _)| *known != message.sender_id) {
                people.push((message.sender_id, message.sender.clone()));
            }
        }
        people.dedup_by_key(|(id, _)| *id);
        self.ask(Dialog::Sender { people }, window, cx);
        let Some(client) = self.td.as_ref().map(|td| td.client).filter(|_| group) else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::search_chat_members(id, String::new(), 200, None, client).await;
            let Ok(ChatMembers::ChatMembers(list)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                let known = &this.people;
                let Some(Dialog::Sender { people }) = &mut this.dialog else { return };
                for member in &list.members {
                    if let MessageSender::User(user) = &member.member_id
                        && let Some(person) = known.get(&user.user_id)
                        && people.iter().all(|(id, _)| *id != user.user_id)
                    {
                        people.push((user.user_id, person.name.clone()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sender_box(&self, people: &[(i64, String)], cx: &mut Context<Self>) -> Div {
        let rows = people.iter().enumerate().map(|(at, (id, name))| {
            let person = self.people.get(id);
            let photo = person.and_then(|person| self.files.get(&person.photo));
            let who = (*id, name.clone());
            div()
                .id(("sender", at))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(*id, name, photo, 36.))
                .child(div().min_w_0().truncate().child(emoji::text(name)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_dialog(window, cx);
                    let mut filters = this.finder.filters.clone();
                    filters.sender = Some(who.clone());
                    this.use_filters(true, filters, cx);
                }))
        });
        div().child(
            crate::kit::scroll::scrolled("senders-scroll", div().id("senders").mx(px(-24.)).max_h(px(360.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_chosen_by_kind_time_and_author() {
        let now = 1_800_000_000;
        let message = Message {
            sender_id: 5,
            text: "https://example.com".into(),
            date: now - 3 * 86400,
            ..Message::default()
        };
        let any = Filters::default();
        assert!(!any.active() && any.fits(&message, now));
        assert!(Filters { kind: Kind::Link, ..any.clone() }.fits(&message, now));
        assert!(!Filters { kind: Kind::Photo, ..any.clone() }.fits(&message, now));
        assert!(Filters { period: Period::Week, ..any.clone() }.fits(&message, now));
        assert!(!Filters { period: Period::Today, ..any.clone() }.fits(&message, now));
        assert!(Filters { sender: Some((5, String::new())), ..any.clone() }.fits(&message, now));
        assert!(!Filters { sender: Some((6, String::new())), ..any }.fits(&message, now));
    }

    #[test]
    fn a_choice_is_kept() {
        for which in [Which::Kind, Which::Place, Which::Period] {
            for choice in Choice::all(which) {
                let mut filters = Filters::default();
                filters.set(choice);
                assert_eq!(filters.get(which), choice);
            }
            // The first one means that nothing is chosen.
            assert_eq!(Choice::all(which)[0], Filters::default().get(which));
        }
    }
}
