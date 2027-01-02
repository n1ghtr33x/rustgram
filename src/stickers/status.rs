//! Choosing the emoji after the user's own name: what Telegram offers, the
//! user's own sets, a search among all of them, and for how long it stays.

use super::{
    custom::custom_cell,
    panel::{EMOJI_COLUMNS, EmojiRow, header},
    panel_find::{langs, made_up_custom, want},
    sets::Menu,
};
use crate::{
    kit::{
        field::search,
        boxes::Dialog,
        input::{InputEvent, TextInput},
        lang::{t, tf, tn},
        theme::c,
    },
    messages::later::small,
    telegram::{
        model::{self, StickerItem},
        td,
    },
    ui::{Rustgram, menu_item},
};
use gpui::{Context, Div, Entity, ListAlignment, ListState, MouseButton, Stateful, Window, div, list, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{
    enums::{EmojiStatusCustomEmojis, EmojiStatusType, EmojiStatuses, StickerType, Stickers},
    functions, types,
};

/// getCustomEmojiStickers takes no more at once.
const MOST: usize = 200;
/// kSearchRequestDelay
const PAUSE: Duration = Duration::from_millis(400);
/// The box without its padding, and the height of a row
const WIDE: f32 = 320. - 2. * 24.;
const ROW: f32 = 38.;
const HOUR: i64 = 3600;

/// The box where an emoji is chosen
#[derive(Clone)]
pub struct Statuses {
    /// What Telegram offers; nothing while it loads
    offered: Option<Vec<StickerItem>>,
    /// The own gifts that can be worn: they come first among what is offered.
    gifts: Vec<types::EmojiStatusTypeUpgradedGift>,
    pub find: Entity<TextInput>,
    query: String,
    /// What the words have found, or nothing while it is looked for
    found: Option<Vec<StickerItem>>,
    list: ListState,
}

fn cells(items: &[StickerItem]) -> impl Iterator<Item = EmojiRow> {
    items.chunks(EMOJI_COLUMNS).map(|row| EmojiRow::Custom(row.to_vec()))
}

/// The four times of fillEmojiStatusMenu, with their names
fn terms() -> [(i64, String); 4] {
    [
        (HOUR, tn("lng_hours", 1, &[])),
        (8 * HOUR, tn("lng_hours", 8, &[])),
        (24 * HOUR, tn("lng_days", 1, &[])),
        (7 * 24 * HOUR, tn("lng_days", 7, &[])),
    ]
}

/// The emoji with these numbers, in their order
pub async fn custom_items(ids: &[i64], client: i32) -> Vec<StickerItem> {
    let found = functions::get_custom_emoji_stickers(ids.to_vec(), client).await;
    let mut items = found.map_or(Vec::new(), |Stickers::Stickers(found)| td::sticker_items(&found.stickers));
    items.sort_by_key(|item| ids.iter().position(|id| *id == item.custom));
    items
}

impl Rustgram {
    fn statuses(&mut self) -> Option<&mut Statuses> {
        self.open_box(|dialog| if let Dialog::Status(statuses) = dialog { Some(statuses) } else { None })
    }

    pub fn ask_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.box_field(t("own_find_emoji"), "", window, cx);
        cx.subscribe(&find, |this, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                this.status_find(cx);
            }
        })
        .detach();
        let list = ListState::new(0, ListAlignment::Top, px(200.));
        let client = self.client();
        // More than one row, to have something to choose from in the made-up chats
        let offered: Option<Vec<StickerItem>> = client.is_none().then(|| made_up_custom().into_iter().cycle().take(12).collect());
        let first = offered.as_ref().and_then(|items| items.first());
        let gifts = first.map(|item| crate::gifts::demo::status(item.custom)).into_iter().collect();
        let statuses = Statuses { offered, gifts, find, query: String::new(), found: None, list };
        self.ask(Dialog::Status(statuses), window, cx);
        // The user's own sets are those of the panel.
        self.panel_load(cx);
        let Some(client) = client else { return };
        cx.spawn(async move |this, cx| {
            let gifts = functions::get_upgraded_gift_emoji_statuses(client).await;
            let gifts = gifts.map_or(Vec::new(), |EmojiStatuses::EmojiStatuses(found)| {
                let gift = |status: types::EmojiStatus| match status.r#type {
                    EmojiStatusType::UpgradedGift(gift) => Some(gift),
                    EmojiStatusType::CustomEmoji(_) => None,
                };
                found.emoji_statuses.into_iter().filter_map(gift).collect()
            });
            let mut ids: Vec<i64> = gifts.iter().map(|gift: &types::EmojiStatusTypeUpgradedGift| gift.model_custom_emoji_id).collect();
            if let Ok(EmojiStatuses::EmojiStatuses(found)) = functions::get_recent_emoji_statuses(client).await {
                ids.extend(found.emoji_statuses.iter().filter_map(|status| match &status.r#type {
                    EmojiStatusType::CustomEmoji(emoji) => Some(emoji.custom_emoji_id),
                    EmojiStatusType::UpgradedGift(_) => None,
                }));
            }
            let themed = functions::get_themed_emoji_statuses(client).await;
            let usual = functions::get_default_emoji_statuses(client).await;
            for found in [themed, usual].into_iter().flatten() {
                let EmojiStatusCustomEmojis::EmojiStatusCustomEmojis(found) = found;
                ids.extend(found.custom_emoji_ids);
            }
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| seen.insert(*id));
            ids.truncate(MOST);
            let items = custom_items(&ids, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(statuses) = this.statuses() {
                    (statuses.offered, statuses.gifts) = (Some(items), gifts);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The field over the emoji has changed.
    fn status_find(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(statuses) = self.statuses() else { return };
        let query = statuses.find.read(cx).text().trim().to_lowercase();
        if query == statuses.query {
            return;
        }
        (statuses.query, statuses.found) = (query.clone(), None);
        statuses.list.reset(0);
        cx.notify();
        if query.is_empty() {
            return;
        }
        let Some(client) = client else {
            let known = super::panel_find::WORDS.iter().any(|(word, _)| word.starts_with(&query));
            statuses.found = Some(if known { made_up_custom() } else { Vec::new() });
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let same = |this: &mut Self| this.statuses().is_some_and(|statuses| statuses.query == query);
            if !this.update(cx, |this, _| same(this)).unwrap_or(false) {
                return;
            }
            let kind = StickerType::CustomEmoji;
            let found =
                functions::search_stickers(kind, String::new(), query.clone(), langs(), 0, 100, client).await;
            let found = found.map_or(Vec::new(), |Stickers::Stickers(found)| td::sticker_items(&found.stickers));
            let _ = this.update(cx, |this, cx| {
                if same(this)
                    && let Some(statuses) = this.statuses()
                {
                    statuses.found = Some(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Puts an emoji after the user's name, or takes it away. It goes by itself
    /// at `until`, a Unix time, or stays if that is zero.
    pub fn put_status(&mut self, id: Option<i64>, until: i64, cx: &mut Context<Self>) {
        self.put_status_then(id, until, |_, _| {}, cx);
    }

    /// The same, and says what has gone wrong, if anything.
    pub fn put_status_then(
        &mut self,
        id: Option<i64>,
        until: i64,
        then: impl FnOnce(&mut Self, Option<String>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let status = id.map(|custom_emoji_id| types::EmojiStatus {
            r#type: EmojiStatusType::CustomEmoji(types::EmojiStatusTypeCustomEmoji { custom_emoji_id }),
            expiration_date: until as i32,
        });
        let words = if id.is_some() { "lng_emoji_status_set_done" } else { "lng_emoji_status_remove_done" };
        let Some(client) = self.client() else {
            self.set_status_emoji(self.me, status.as_ref(), cx);
            then(self, None);
            return self.notify_user(tf(words, &[("link", "")]).trim_end().into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let error = functions::set_emoji_status(status, client).await.err().map(|error| error.message);
            let _ = this.update(cx, |this, cx| {
                if let Some(error) = &error {
                    this.notify_user(format!("{}: {error}", t("own_could_not_set_the")), cx);
                }
                then(this, error);
            });
        })
        .detach();
    }

    /// fillEmojiStatusMenu: for how long
    pub fn status_menu(&self, id: i64, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let mut items: Vec<Stateful<Div>> = terms()
            .into_iter()
            .map(|(term, name)| {
                let words = tf("lng_emoji_status_menu_duration_any", &[("duration", &name)]);
                menu_item(("status-term", term as usize), "menu_timer", words, scale).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.sets.menu = None;
                        this.close_dialog(window, cx);
                        this.put_status(Some(id), model::now() + term, cx);
                    },
                ))
            })
            .collect();
        let other = t("lng_manage_messages_ttl_after_custom");
        items.push(
            menu_item("status-other", "menu_calendar", other, scale)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.sets.menu = None;
                    this.ask_when_then(
                        t("lng_emoji_status_for_title"),
                        move |this, until, window, cx| {
                            this.close_dialog(window, cx);
                            this.put_status(Some(id), until, cx);
                        },
                        window,
                        cx,
                    );
                })),
        );
        items
    }

    pub fn status_box(&self, statuses: &Statuses, scale: f32, cx: &mut Context<Self>) -> Div {
        let quiet = |text: &'static str| div().text_color(c("windowSubTextFg")).child(text);
        let now = self.badges.get(&self.me).and_then(|badge| badge.emoji);
        // ponytail: the rows are made anew for every frame while the box is
        // open; to be kept as in the panel if somebody has hundreds of sets.
        let mut rows: Vec<EmojiRow> = Vec::new();
        if statuses.query.is_empty() {
            rows.extend(cells(statuses.offered.as_deref().unwrap_or_default()));
            rows.extend(self.panel.custom_rows(true));
        } else {
            rows.extend(cells(statuses.found.as_deref().unwrap_or_default()));
        }
        // The sets come one after another: what is on the screen stays there.
        let known = statuses.list.item_count();
        if rows.len() < known {
            statuses.list.reset(rows.len());
        } else {
            statuses.list.splice(known..known, rows.len() - known);
        }
        let nothing = rows.is_empty().then(|| match (&statuses.offered, &statuses.found, statuses.query.is_empty()) {
            (_, Some(_), false) => t("lng_emoji_nothing_found"),
            (_, None, false) | (None, _, true) => t("own_loading"),
            _ => "",
        });
        let (packs, files, view) = (self.panel.packs.clone(), self.files.clone(), cx.weak_entity());
        let motions = self.motions.of(crate::media::power::EMOJI_PANEL);
        let bar = crate::kit::scroll::list_bar(&statuses.list).solid().edges();
        let gifts = statuses.gifts.clone();
        let rows = list(statuses.list.clone(), move |ix, _, cx| {
            want(rows.get(ix), &files, &view, cx);
            let items = match &rows[ix] {
                EmojiRow::Custom(items) => items,
                EmojiRow::Set(at) => {
                    let title = packs.get(*at).map_or("", |(part, _)| part.title.as_str());
                    return header(title).into_any_element();
                }
                _ => return div().into_any_element(),
            };
            let cells = items.iter().enumerate().map(|(column, item)| {
                let (id, side) = (item.custom, (WIDE / EMOJI_COLUMNS as f32, ROW));
                let [view, asked] = [(); 2].map(|_| view.clone());
                let gift = gifts.iter().find(|gift| gift.model_custom_emoji_id == id).cloned();
                let worn = gift.is_some();
                custom_cell(("status", ix * EMOJI_COLUMNS + column), item, side, scale, (&files, &motions), &view)
                    .when(now == Some(id), |el| el.bg(c("windowBgOver")))
                    .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                        // A gift stays until it is taken off.
                        if worn {
                            return;
                        }
                        let _ = asked.update(cx, |this, cx| {
                            this.sets.menu = Some((Menu::Status(id), event.position));
                            cx.notify();
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if !this.panel_looked() {
                                this.close_dialog(window, cx);
                                let Some(gift) = gift.clone() else { return this.put_status(Some(id), 0, cx) };
                                let words = tf("lng_gift_wear_start_toast", &[("name", &gift.gift_title)]);
                                this.gift_put_status(this.me, Some(gift), words, cx);
                            }
                        });
                    })
            });
            div().flex().children(cells).into_any_element()
        })
        .size_full();
        div()
            .child(quiet(t("own_everyone_will_see_it")))
            .child(div().mt(px(10.)).mx(px(-24.)).child(search(&statuses.find)))
            .child(div().mt(px(10.)).h(px(300.)).child(match nothing {
                Some(words) => quiet(words).text_center().pt(px(40.)).into_any_element(),
                None => div().size_full().child(rows).child(bar).into_any_element(),
            }))
            .when(now.is_some(), |el| {
                el.child(small("no-status", t("lng_emoji_status_remove"), "attentionButtonFg").mt(px(12.)).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.put_status(None, 0, cx)
                    }),
                ))
            })
    }
}
