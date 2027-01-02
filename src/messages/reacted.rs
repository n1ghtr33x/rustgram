//! Who has reacted to a message of a group: the row of its menu
//! (who_reacted_context_action.cpp) and the list with tabs
//! (history_view_reactions_list.cpp, history_view_reactions_tabs.cpp).

use crate::{
    kit::{anim, boxes::Dialog, emoji, icons::icon, lang::{t, tn}, theme::c},
    messages::{about::{Crowd, who}, reactions::Face, seen::Seen},
    telegram::{
        model::{self, ChatKind, ReactionKind},
        requests::{reaction_kind, reaction_type},
    },
    ui::{Menu, Row, Rustgram, avatar},
};
use gpui::{AnyElement, Context, Div, FontWeight, ScrollHandle, Stateful, Window, canvas, div, prelude::*, px};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
};
use tdlib_rs::{enums::AddedReactions, functions};

/// kPerPageFirst and kPerPage
const FIRST: i32 = 20;
const PAGE: i32 = 100;
/// WhoReadParticipant::kMaxSmallUserpics, and defaultWhoRead.userpics
const FACES: usize = 3;
const FACE: f32 = 18.;
const FACE_STEP: f32 = 13.;

#[derive(Clone, Debug, PartialEq)]
enum Tab {
    All,
    Of(ReactionKind),
    /// Those who have only read it
    Read,
}

#[derive(Clone)]
pub struct Reacted {
    chat: i64,
    message: i64,
    tabs: Vec<(Tab, i32)>,
    tab: Tab,
    /// Who, with what, and when; nothing until Telegram has answered
    people: Option<Vec<(i64, Option<ReactionKind>, i64)>>,
    /// Who has read it
    readers: Vec<(i64, i64)>,
    /// Where the next people begin; empty when there are no more
    next: String,
    /// The number of the question that is not answered yet, or zero. The
    /// answer to any other is about another tab or another message.
    asked: u64,
    scroll: ScrollHandle,
}

/// CreateTabs: who has read it, all reactions, and each of them, the most
/// frequent one first.
fn tabs(reactions: &[model::Reaction], readers: usize) -> Vec<(Tab, i32)> {
    let mut sorted: Vec<_> = reactions.iter().map(|one| (Tab::Of(one.kind.clone()), one.count)).collect();
    sorted.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let all = sorted.iter().map(|(_, count)| count).sum();
    let read = (readers > 0).then_some((Tab::Read, readers as i32));
    read.into_iter().chain([(Tab::All, all)]).chain(sorted).collect()
}

/// Action::refreshText. `one` is the only person it is about.
fn label(reacted: i32, readers: i32, one: Option<&str>) -> String {
    match one {
        Some(name) => name.into(),
        // FormatReactedString: how many of those who have read it
        None if reacted <= readers => {
            let count = format!("{reacted}/{readers}");
            tn("lng_context_seen_reacted", reacted.into(), &[]).replacen(&reacted.to_string(), &count, 1)
        }
        None => tn("lng_context_seen_reactions_count", reacted.into(), &[]),
    }
}

/// The row at the end of the menu, in place of the one for the readers.
pub fn entry(menu: &Menu, scale: f32, cx: &mut Context<Rustgram>) -> Option<Stateful<Div>> {
    let reactions = &menu.speaker().reactions;
    let total: i32 = reactions.iter().map(|one| one.count).sum();
    if total == 0 {
        return None;
    }
    let readers = if let Seen::By(people) = &menu.seen { people.clone() } else { Vec::new() };
    let count = readers.len() as i32;
    // The names and the photos of the people are known when it is laid out.
    let view = cx.weak_entity();
    let inner = canvas(
        move |bounds, window, cx| {
            let row = view.update(cx, |this, _| this.reacted_row(total, count)).ok()?;
            let mut row = row.into_any_element();
            row.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            Some(row)
        },
        |_, row: Option<AnyElement>, window, cx| {
            if let Some(mut row) = row {
                row.paint(window, cx);
            }
        },
    );
    // The reaction itself when there is only one, else a sign for all.
    let alone = match &reactions[..] {
        [model::Reaction { kind: ReactionKind::Emoji(symbol), .. }] => emoji::isolated(symbol),
        _ => None,
    };
    let sign = match alone {
        Some(found) => emoji::picture(found[0], 18., scale).absolute().left(px(18.)).top(px(8.)),
        None => icon("menu_read_reactions", c("windowBoldFg"), scale).absolute().left(px(15.)).top(px(5.)),
    };
    let faces = FACE_STEP * (FACES as f32 - 1.) + FACE;
    Some(
        div()
            .id("reacted")
            .relative()
            .pl(px(54.))
            .pr(px(17.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(anim::ripple("ripple", None))
            .child(sign)
            .child(
                div()
                    .relative()
                    .min_w(px(110.))
                    .child(div().invisible().pr(px(faces + 8.)).child(label(total, count, None)))
                    .child(inner.absolute().inset_0()),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_reacted(readers.clone(), window, cx))),
    )
}

impl Rustgram {
    /// The menu of a message opens: who has reacted to it.
    pub fn want_reacted(&mut self, menu: &Menu, cx: &mut Context<Self>) {
        self.effects.reacted = None;
        // Only the menu in a group has a row for them.
        let group = |id: &i64| self.chat(*id).is_some_and(|chat| chat.kind == ChatKind::Group);
        let of = menu.speaker();
        let some = !of.reactions.is_empty();
        let Some(chat) = self.selected.filter(group).filter(|_| some) else { return };
        self.effects.reacted = Some(Reacted {
            chat,
            message: of.id,
            tabs: tabs(&of.reactions, 0),
            tab: Tab::All,
            people: None,
            readers: Vec::new(),
            next: String::new(),
            asked: 0,
            scroll: ScrollHandle::new(),
        });
        self.load_reacted(FIRST, cx);
    }

    /// Asks for the next people of the tab that is open.
    fn load_reacted(&mut self, count: i32, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(reacted) = &mut self.effects.reacted else { return };
        if reacted.asked != 0 {
            return;
        }
        let (chat, message, tab, from) = (reacted.chat, reacted.message, reacted.tab.clone(), reacted.next.clone());
        let kind = match &tab {
            Tab::All => None,
            Tab::Of(kind) => Some(kind.clone()),
            Tab::Read => {
                reacted.people = Some(reacted.readers.iter().map(|(id, date)| (*id, None, *date)).collect());
                return cx.notify();
            }
        };
        let Some(client) = client else {
            // As many made-up people as there are reactions
            let given = reacted.tabs.iter().filter_map(|(tab, count)| match tab {
                Tab::Of(one) if kind.as_ref().is_none_or(|kind| kind == one) => Some((one, *count)),
                _ => None,
            });
            let each = given.flat_map(|(kind, count)| std::iter::repeat_n(kind.clone(), count as usize));
            let people = each.enumerate().map(|(i, kind)| ([21, 33, 47, 3, 13][i % 5], Some(kind), model::now() - 60 * i as i64));
            reacted.people = Some(people.collect());
            return cx.notify();
        };
        static ASKED: AtomicU64 = AtomicU64::new(1);
        let number = ASKED.fetch_add(1, Ordering::Relaxed);
        reacted.asked = number;
        cx.spawn(async move |this, cx| {
            let kind = kind.map(reaction_type);
            let asked = functions::get_message_added_reactions(chat, message, kind, from, count, client).await;
            let _ = this.update(cx, |this, cx| {
                let same = |one: &&mut Reacted| one.asked == number;
                let Some(reacted) = this.effects.reacted.as_mut().filter(same) else { return };
                reacted.asked = 0;
                let people = reacted.people.get_or_insert_default();
                match asked {
                    Ok(AddedReactions::AddedReactions(found)) => {
                        people.extend(found.reactions.iter().map(|one| {
                            (who(&one.sender_id), Some(reaction_kind(&one.r#type)), one.date.into())
                        }));
                        reacted.next = found.next_offset;
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        reacted.next.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The people whose photos stand in the open chat beside reactions and
    /// before the number of comments. The photos that are missing are asked for.
    pub fn reacted_faces(&self, cx: &mut Context<Self>) -> HashMap<i64, Face> {
        let ids = self.rows.iter().filter_map(|row| match row {
            Row::Message { message, album, .. } => Some(std::iter::once(message).chain(album)),
            _ => None,
        });
        let ids = ids.flatten().flat_map(|message| {
            let prizes = message.raffle.iter().flat_map(|raffle| raffle.peers());
            message.repliers.iter().chain(message.given.iter().flat_map(|(_, given)| given)).chain(prizes)
        });
        let faces: HashMap<i64, Face> = ids.map(|id| (*id, self.reacted_face(*id))).collect();
        let bare = faces.values().filter(|face| face.photo.is_none());
        let missing: Vec<i32> = bare.filter_map(|face| Some(self.people.get(&face.id)?.photo)).collect();
        if !missing.is_empty() {
            let view = cx.entity();
            cx.defer(move |cx| view.update(cx, |this, cx| this.want_files(&missing, cx)));
        }
        faces
    }

    fn reacted_face(&self, id: i64) -> Face {
        let (person, chat) = (self.people.get(&id), self.chat(id));
        let name = person.map(|p| p.name.clone()).or(chat.map(|chat| chat.title.clone()));
        let photo = person.and_then(|p| self.files.get(&p.photo));
        let photo = photo.or(chat.and_then(|chat| chat.photo.as_ref()));
        Face { id, name: name.unwrap_or_else(|| t("own_a_member_2").into()), photo: photo.cloned() }
    }

    /// The words and the photos in the row of the menu.
    fn reacted_row(&self, total: i32, readers: i32) -> Div {
        let people = self.effects.reacted.iter().flat_map(|reacted| reacted.people.iter().flatten());
        let faces: Vec<Face> = people.take(FACES).map(|(id, ..)| self.reacted_face(*id)).collect();
        let one = faces.first().filter(|_| total == 1 && readers < 2).map(|face| face.name.as_str());
        let words = label(total, readers, one);
        div()
            .size_full()
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().truncate().child(emoji::text(&words)))
            .child(div().flex().flex_none().children(faces.iter().enumerate().map(|(i, face)| {
                let photo = avatar(face.id, &face.name, face.photo.as_ref(), FACE);
                div().when(i > 0, |el| el.ml(px(FACE_STEP - FACE))).child(photo)
            })))
    }

    fn open_reacted(&mut self, readers: Vec<(i64, i64)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reacted) = &mut self.effects.reacted else { return };
        let total: i32 = reacted.tabs.iter().filter(|(tab, _)| *tab == Tab::All).map(|(_, count)| count).sum();
        if let (1, true, Some([(person, ..)])) = (total, readers.len() < 2, reacted.people.as_deref()) {
            let person = *person;
            self.menu = None;
            return self.open_profile(person, cx);
        }
        if !readers.is_empty() {
            reacted.tabs.insert(0, (Tab::Read, readers.len() as i32));
        }
        reacted.readers = readers;
        self.ask(Dialog::Crowd(Crowd::reacted()), window, cx);
    }

    /// The list with its tabs, in the box for people.
    pub fn reacted_box(&self, cx: &mut Context<Self>) -> Div {
        let Some(reacted) = &self.effects.reacted else { return div() };
        let scale = crate::messages::reactions::pixels();
        let tabs = reacted.tabs.iter().enumerate().map(|(i, (tab, count))| {
            let on = *tab == reacted.tab;
            let color = c(if on { "activeButtonFg" } else { "windowFg" });
            let sign = match tab {
                Tab::Of(kind) => div().children(self.reaction_icon(kind, 18., false, scale)),
                Tab::All => div().child(icon("menu_read_reactions", color, scale)),
                Tab::Read => div().child(icon("menu_read_ticks", color, scale)),
            };
            let tab = tab.clone();
            // defaultMultiSelectItem and reactionsTabIconSkip
            div()
                .id(("reacted-tab", i))
                .flex()
                .items_center()
                .h(px(32.))
                .pr(px(12.))
                .rounded(px(16.))
                .cursor_pointer()
                .bg(c(if on { "activeButtonBg" } else { "contactsBgOver" }))
                .text_color(color)
                .font_weight(FontWeight::SEMIBOLD)
                .child(sign.ml(px(3.)).size(px(32.)).flex().items_center().justify_center())
                .child(div().ml(px(3.)).child(count.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(reacted) = &mut this.effects.reacted else { return };
                    if reacted.tab != tab {
                        (reacted.tab, reacted.people, reacted.asked) = (tab.clone(), None, 0);
                        (reacted.next, reacted.scroll) = (String::new(), ScrollHandle::new());
                        this.load_reacted(FIRST, cx);
                        cx.notify();
                    }
                }))
        });
        let tabs: Vec<_> = tabs.collect();
        let rows = reacted.people.iter().flatten().enumerate().map(|(i, (id, kind, date))| {
            let face = self.reacted_face(*id);
            let mark = match kind {
                Some(_) => ("menu_read_react_s", kind),
                None => ("menu_read_ticks_s", kind),
            };
            let id = *id;
            div()
                .id(("reacted-row", i))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(id, &face.name, face.photo.as_ref(), 36.).flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&face.name)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .text_color(c("windowSubTextFg"))
                                .child(icon(mark.0, c("windowSubTextFg"), scale).ml(px(-7.)))
                                .child(model::date_time(*date)),
                        ),
                )
                .children(kind.as_ref().and_then(|kind| self.reaction_icon(kind, 20., false, scale)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_boxes(window, cx);
                    this.open_profile(id, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let empty = reacted.people.as_ref().is_none_or(Vec::is_empty).then(|| {
            let words = if reacted.people.is_none() { "lng_context_seen_loading" } else { "lng_context_seen_reacted_none" };
            div().px(px(24.)).py(px(6.)).text_color(c("windowSubTextFg")).child(t(words))
        });
        let list = div()
            .id("reacted-list")
            .h(px(320.))
            .overflow_y_scroll()
            .track_scroll(&reacted.scroll)
            .on_scroll(cx.listener(|this, _, _, cx| {
                let Some(reacted) = &this.effects.reacted else { return };
                let left = reacted.scroll.max_offset().y + reacted.scroll.offset().y;
                if !reacted.next.is_empty() && left < px(320.) {
                    this.load_reacted(PAGE, cx);
                }
            }))
            .children(empty)
            .children(rows)
            .child(crate::kit::scroll::bar(&reacted.scroll).solid().edges());
        // The padding of reactionsTabs, in a box with 24 at its sides
        let tabs = div().px(px(12.)).pb(px(10.)).flex().flex_wrap().gap(px(8.)).children(tabs);
        div().mx(px(-24.)).child(tabs).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_frequent_reaction_is_the_first_tab() {
        let one = |emoji: &str, count| model::Reaction { kind: ReactionKind::Emoji(emoji.into()), count, chosen: false };
        let found = tabs(&[one("👍", 2), one("🔥", 5)], 3);
        let counts: Vec<i32> = found.iter().map(|(_, count)| *count).collect();
        assert_eq!(counts, [3, 7, 5, 2]);
        assert_eq!((&found[0].0, &found[1].0), (&Tab::Read, &Tab::All));
        assert_eq!(tabs(&[one("👍", 2)], 0).len(), 2);
    }

    #[test]
    fn the_row_tells_how_many() {
        assert_eq!(label(1, 0, Some("Аня")), "Аня");
        assert!(label(7, 0, None).starts_with("7 "));
        assert!(label(3, 5, None).starts_with("3/5 "));
    }
}
