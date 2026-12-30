//! Which reactions a chat allows, standard and custom ones, and how many a
//! message may have: edit_peer_reactions.cpp.

use super::*;
use crate::{
    kit::{emoji, toggles::radio},
    kit::lang::{tf, tn},
    people::contacts::toggle as turn,
    settings::window::{gap, head, note, note_link, slider, toggle},
    stickers::{
        custom::custom_cell,
        panel::{EMOJI_COLUMNS, EmojiRow},
        panel_find::want,
    },
    telegram::{
        model::{Reaction, ReactionKind},
        requests::{reaction_kind, reaction_type},
    },
};
use gpui::list;
use tdlib_rs::enums::ChatAvailableReactions as Reactions;

/// Reactions that everybody has, in Telegram's spelling
const REACTIONS: [&str; 32] = [
    "👍", "👎", "❤", "🔥", "🥰", "👏", "😁", "🤔", "🤯", "😱", "🤬", "😢", "🎉", "🤩", "🤮", "💩",
    "🙏", "👌", "🕊", "🤡", "🥱", "🥴", "😍", "🐳", "🌚", "🌭", "💯", "🤣", "⚡", "🍌", "🏆", "💔",
];
/// UniqueReactionsLimit
const MOST: i32 = 11;
/// kDisabledEmojiOpacity
const OFF: f32 = 0.4;
/// The box without the space at its sides, and the height of a row
const WIDE: f32 = WIDTH - 2. * 22.;
const ROW: f32 = 36.;

/// Which reactions a chat allows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Allowed {
    /// All that there are, in a channel all standard ones
    all: bool,
    some: Vec<ReactionKind>,
    /// Those for stars, in a channel
    paid: bool,
    /// How many different ones a message may have
    most: i32,
}

fn standard() -> impl Iterator<Item = ReactionKind> {
    REACTIONS.iter().map(|emoji| ReactionKind::Emoji(emoji.to_string()))
}

impl Allowed {
    pub fn read(allowed: &Reactions) -> Self {
        match allowed {
            Reactions::All(all) => Self { all: true, most: all.max_reaction_count, ..Self::default() },
            Reactions::Some(some) => {
                let kinds: Vec<_> = some.reactions.iter().map(reaction_kind).collect();
                let paid = kinds.contains(&ReactionKind::Paid);
                let some_kinds = kinds.into_iter().filter(|kind| *kind != ReactionKind::Paid).collect();
                Self { all: false, some: some_kinds, paid, most: some.max_reaction_count }
            }
        }
    }

    /// What Telegram gets. In a channel all standard ones are the usual choice.
    fn write(self, channel: bool) -> Reactions {
        let max_reaction_count = self.most;
        let usual = self.some.len() == REACTIONS.len() && standard().all(|kind| self.some.contains(&kind));
        if self.all || (channel && usual && !self.paid) {
            return Reactions::All(types::ChatAvailableReactionsAll { max_reaction_count });
        }
        let paid = (channel && self.paid).then_some(ReactionKind::Paid);
        let reactions = paid.into_iter().chain(self.some).map(reaction_type).collect();
        Reactions::Some(types::ChatAvailableReactionsSome { reactions, max_reaction_count })
    }

    /// The word beside the row that leads here
    pub fn word(&self) -> String {
        match self.some.len() {
            _ if self.all => t("lng_manage_peer_reactions_on").into(),
            0 if self.paid => "1".into(),
            0 => t("lng_manage_peer_reactions_off").into(),
            some => some.to_string(),
        }
    }

    fn customs(&self) -> i32 {
        self.some.iter().filter(|kind| matches!(kind, ReactionKind::Custom(_))).count() as i32
    }

    fn off(&self) -> bool {
        !self.all && self.some.is_empty() && !self.paid
    }

    /// A press on one of the reactions. All of them are listed first if they
    /// were allowed together.
    fn turn(&mut self, kind: ReactionKind) {
        if std::mem::take(&mut self.all) {
            self.some = standard().collect();
        }
        turn(&mut self.some, kind);
    }
}

impl Rustgram {
    fn reactions_change(&mut self, change: impl FnOnce(&mut Allowed), cx: &mut Context<Self>) {
        if let Some(manage) = self.manage() {
            manage.error = None;
            change(&mut manage.reactions);
            let chosen: Vec<_> = manage.reactions.some.iter().map(|kind| Reaction { kind: kind.clone(), count: 0, chosen: false }).collect();
            self.want_custom(&chosen, cx);
        }
        cx.notify();
    }

    pub fn reactions_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let allowed = &manage.reactions;
        let channel = self.is_channel(manage.chat);
        // DefaultSelected
        let first = || standard().take(2).collect::<Vec<_>>();
        let top = if channel {
            let on = !allowed.off();
            let enable = toggle("reactions-on", t("lng_manage_peer_reactions_enable"), on).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.reactions_change(|now| *now = Allowed { all: !on, most: now.most, ..Allowed::default() }, cx)
                },
            ));
            div().child(enable).child(note(t("lng_manage_peer_reactions_about_channel")))
        } else {
            let now = match (allowed.all, allowed.off()) {
                (true, _) => 0,
                (_, true) => 2,
                _ => 1,
            };
            let option = |at: usize, name: &'static str, about: &'static str| {
                let row = div().id(name).flex().gap(px(12.)).px(px(22.)).pb(px(12.)).cursor_pointer();
                row.child(radio(("reactions", at), now == at))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(t(name))
                            .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(t(about))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reactions_change(
                            |now| {
                                let some = if at == 1 { first() } else { Vec::new() };
                                *now = Allowed { all: at == 0, some, paid: false, most: now.most };
                            },
                            cx,
                        )
                    }))
            };
            div()
                .child(option(0, "lng_manage_peer_reactions_all", "lng_manage_peer_reactions_all_about"))
                .child(option(1, "lng_manage_peer_reactions_some", "lng_manage_peer_reactions_some_about"))
                .child(option(2, "lng_manage_peer_reactions_none", "lng_manage_peer_reactions_none_about"))
        };
        let list = if channel { !allowed.off() } else { !allowed.all && !allowed.off() };
        div()
            .child(top)
            .when(list, |el| el.child(gap()).child(self.reactions_list(manage, channel, cx)))
            .when(list && channel, |el| el.child(self.reactions_limits(manage, cx)))
    }

    /// All reactions, where those that are not allowed are pale
    fn reactions_list(&self, manage: &Manage, channel: bool, cx: &mut Context<Self>) -> Div {
        let allowed = &manage.reactions;
        let scale = self.chat_list.scale;
        let rows = self.panel.custom_rows(true);
        let known = |kind: &ReactionKind| match kind {
            ReactionKind::Custom(id) => rows.iter().any(|row| match row {
                EmojiRow::Custom(items) => items.iter().any(|item| item.custom == *id),
                _ => false,
            }),
            kind => standard().any(|other| other == *kind),
        };
        // Also those that are allowed but not in the lists here
        let more = allowed.some.iter().filter(|kind| !known(kind)).cloned();
        let motions = self.motions.of(crate::media::power::EMOJI_PANEL);
        let cells: Vec<_> = standard()
            .chain(more)
            .enumerate()
            .filter_map(|(at, kind)| {
                let picture = match &kind {
                    ReactionKind::Emoji(symbol) => {
                        emoji::picture(*emoji::isolated(symbol)?.first()?, 24., scale).into_any_element()
                    }
                    ReactionKind::Custom(id) => match {
                        crate::ui::custom_picture(*id, 24., scale, &self.custom, &self.files, &motions)
                    } {
                        Some(picture) => picture.into_any_element(),
                        None => div().into_any_element(),
                    },
                    ReactionKind::Paid => return None,
                };
                let on = allowed.all || allowed.some.contains(&kind);
                Some(
                    div()
                        .id(("allow", at))
                        .w(px(WIDE / EMOJI_COLUMNS as f32))
                        .h(px(ROW))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .when(!on, |el| el.opacity(OFF))
                        .child(picture)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.reactions_change(|now| now.turn(kind.clone()), cx)
                        })),
                )
            })
            .collect();
        let title = if channel { "lng_manage_peer_reactions_available" } else { "lng_manage_peer_reactions_some_title" };
        // A set is named above the first row of its emoji.
        let names = rows.iter().skip(1).map(|row| match row {
            EmojiRow::Custom(items) => items.first().and_then(|item| self.panel.set_of(item.set)),
            _ => None,
        });
        let names: Vec<String> = names.map(|set| set.map(|(_, part)| part.title.clone()).unwrap_or_default()).collect();
        let sets = (!rows.is_empty()).then(|| {
            if manage.grid.item_count() != rows.len() {
                manage.grid.reset(rows.len());
            }
            let some = allowed.some.clone();
            let (files, view) = (self.files.clone(), cx.weak_entity());
            let motions = self.motions.of(crate::media::power::EMOJI_PANEL);
            let bar = crate::kit::scroll::list_bar(&manage.grid).solid().edges();
            let rows = list(manage.grid.clone(), move |ix, _, cx| {
                want(rows.get(ix), &files, &view, cx);
                let items = match &rows[ix] {
                    EmojiRow::Custom(items) => items,
                    _ => {
                        let name = names.get(ix).cloned().unwrap_or_default();
                        let head = div().px(px(6.)).pt(px(8.)).pb(px(4.)).font_weight(gpui::FontWeight::SEMIBOLD);
                        return head.text_color(c("windowSubTextFg")).child(name).into_any_element();
                    }
                };
                let cells = items.iter().enumerate().map(|(column, item)| {
                    let (kind, view) = (ReactionKind::Custom(item.custom), view.clone());
                    let id = ("allow-custom", ix * EMOJI_COLUMNS + column);
                    custom_cell(id, item, (WIDE / EMOJI_COLUMNS as f32, ROW), scale, (&files, &motions), &view)
                        .when(!some.contains(&kind), |el| el.opacity(OFF))
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                if !this.panel_looked() {
                                    this.reactions_change(|now| now.turn(kind.clone()), cx)
                                }
                            });
                        })
                });
                div().flex().children(cells).into_any_element()
            });
            let grid = div().relative().mt(px(6.)).h(px(200.)).child(rows.size_full()).child(bar);
            // One that is held is shown large until the mouse lets go.
            grid.capture_any_mouse_up(cx.listener(|this, _, _, cx| this.panel_release(cx)))
                .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.panel_release(cx)))
        });
        div()
            .child(head(t(title)))
            .child(div().px(px(22.)).child(div().flex().flex_wrap().children(cells)).children(sets))
    }

    /// What only channels have: the level that custom emoji need, how many
    /// reactions a post has, and those for stars
    fn reactions_limits(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let allowed = &manage.reactions;
        let known = self.known.get(&manage.chat);
        let (chat, customs) = (manage.chat, allowed.customs());
        let short = customs > known.map_or(0, |known| known.customs);
        let need = short.then(|| {
            let count = customs.to_string();
            let words = tn("lng_manage_peer_reactions_level", customs as i64, &[("same_count", &count)]);
            let view = cx.weak_entity();
            let word = t("lng_manage_peer_reactions_boost_link");
            let link = note_link(
                "reactions-boost",
                tf("lng_manage_peer_reactions_boost", &[("link", word)]),
                word,
                move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| this.ask_boosts(chat, window, cx));
                },
            );
            div().pt(px(10.)).child(note(marked(&words))).child(link)
        });
        let most = if allowed.most == 0 { MOST / 2 } else { allowed.most.clamp(1, MOST) };
        let end = |at: i32| {
            let color = if at == most { "windowActiveTextFg" } else { "windowSubTextFg" };
            div().text_color(c(color)).child(at.to_string())
        };
        let words = tn("lng_manage_peer_reactions_max_slider", most as i64, &[]);
        let line = slider("reactions-most", (most - 1) as f32 / (MOST - 1) as f32, cx.listener(|this, (part, _): &(f32, bool), _, cx| {
            let most = 1 + (part * (MOST - 1) as f32).round() as i32;
            this.reactions_change(|now| now.most = most, cx)
        }));
        let line = div()
            .px(px(22.))
            .pb(px(8.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(end(1))
                    .child(div().text_color(c("windowActiveTextFg")).child(words))
                    .child(end(MOST)),
            )
            .child(div().flex().child(line));
        let may = self.td.is_none() || allowed.paid || known.is_some_and(|known| known.extra.may_paid);
        let paid = may.then(|| {
            let row = toggle("reactions-paid", t("lng_manage_peer_reactions_paid"), allowed.paid)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.reactions_change(
                        |now| {
                            // Those for stars go with a list of the others.
                            if std::mem::take(&mut now.all) {
                                now.some = standard().collect();
                            }
                            now.paid = !now.paid;
                        },
                        cx,
                    )
                }));
            let word = t("lng_manage_peer_reactions_paid_link");
            let about = note_link(
                "reactions-paid-about",
                tf("lng_manage_peer_reactions_paid_about", &[("link", word)]),
                word,
                |_, _, cx| cx.open_url("https://telegram.org/tos/stars"),
            );
            div().child(gap()).child(row).child(about)
        });
        div()
            .children(need)
            .child(gap())
            .child(head(t("lng_manage_peer_reactions_max_title")))
            .child(line)
            .child(note(t("lng_manage_peer_reactions_max_about")))
            .children(paid)
    }

    pub fn save_reactions(&mut self, chat: i64, allowed: Allowed, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.is_channel(chat);
        let customs = allowed.customs();
        if channel && customs > self.known.get(&chat).map_or(0, |known| known.customs) {
            let count = customs.to_string();
            let words = tn("lng_manage_peer_reactions_level", customs as i64, &[("same_count", &count)]);
            return self.manage_failed(words.replace("**", ""), cx);
        }
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.extra.reactions = Allowed::read(&allowed.write(channel));
            }
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        let new = allowed.write(channel);
        self.act("", Some(Page::Main), window, cx, async move {
            functions::set_chat_available_reactions(chat, new, client).await?;
            Ok(chat)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_reactions_survive_telegram() {
        let some = |some: Vec<ReactionKind>, paid| Allowed { all: false, some, paid, most: 5 };
        let own = some(vec![ReactionKind::Custom(7), ReactionKind::Emoji("👍".into())], true);
        assert_eq!(Allowed::read(&own.clone().write(true)), own);
        // A group has none for stars.
        assert!(!Allowed::read(&own.write(false)).paid);
        let all = some(standard().collect(), false);
        assert!(Allowed::read(&all.clone().write(true)).all && !Allowed::read(&all.write(false)).all);
        assert!(some(Vec::new(), false).off() && !some(Vec::new(), true).off());
    }

    #[test]
    fn one_is_taken_from_all() {
        let mut allowed = Allowed { all: true, ..Allowed::default() };
        assert_eq!(allowed.word(), t("lng_manage_peer_reactions_on"));
        allowed.turn(ReactionKind::Emoji("👍".into()));
        assert!(!allowed.all && allowed.some.len() == REACTIONS.len() - 1);
        assert_eq!(allowed.word(), "31");
    }
}
