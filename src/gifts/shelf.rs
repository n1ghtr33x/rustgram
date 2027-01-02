//! What somebody has been given: the gifts of a profile with their filter,
//! order, collections and pinned ones. info_peer_gifts_widget.cpp

use super::{
    Page, Step,
    tile::{Tile, grid},
    view::{View, stickers, unique},
};
use crate::{
    kit::{
        boxes::checkbox,
        emoji,
        icons::icon,
        input::TextInput,
        lang::{t, tf},
        theme::c,
    },
    people::profile::{Profile, Section},
    stars::{sender, sender_id, sheet::Bill},
    ui::{Rustgram, menu_item},
};
use gpui::{AnyElement, ClickEvent, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, Render, Stateful, Window, div, prelude::*, px};
use std::{collections::HashSet, sync::atomic::{AtomicU64, Ordering}};
use tdlib_rs::{
    enums::{GiftCollection as OneCollection, GiftCollections, ReceivedGifts},
    functions, types,
};

/// Which ones are left out, in the order of the menu: unlimited, limited and
/// upgraded no further, upgradable, collectible; shown and hidden ones
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    skip: [bool; 6],
    by_price: bool,
}

const KINDS: [&str; 6] = [
    "lng_peer_gifts_filter_unlimited",
    "lng_peer_gifts_filter_limited",
    "lng_peer_gifts_filter_upgradable",
    "lng_peer_gifts_filter_unique",
    "lng_peer_gifts_filter_saved",
    "lng_peer_gifts_filter_unsaved",
];

impl Filter {
    /// One kind is wanted or not. Something is always left: fillMenu.
    fn turned(mut self, at: usize) -> Self {
        self.skip[at] = !self.skip[at];
        let [unlimited, limited, _, unique, saved, unsaved] = self.skip;
        let none = self.skip[..4].iter().all(|skip| *skip);
        match at {
            0 if unlimited && limited && unique => self.skip[1] = false,
            1..=3 if none => self.skip[0] = false,
            4 | 5 if saved && unsaved => self.skip[9 - at] = false,
            _ => {}
        }
        self
    }

    /// The same for the made-up gifts, which nobody else filters
    fn shows(&self, gift: &types::ReceivedGift) -> bool {
        let kind = match &gift.gift {
            tdlib_rs::enums::SentGift::Upgraded(_) => 3,
            tdlib_rs::enums::SentGift::Regular(one) if one.gift.overall_limits.is_none() => 0,
            _ if gift.can_be_upgraded => 2,
            _ => 1,
        };
        !self.skip[kind] && !self.skip[if gift.is_saved { 4 } else { 5 }]
    }
}

pub struct Shelf {
    pub peer: i64,
    pub gifts: Vec<types::ReceivedGift>,
    next: String,
    total: i32,
    loading: bool,
    /// Nothing was asked for yet.
    fresh: bool,
    /// Another number for every question about the gifts and for every one
    /// about the collections, so that a late answer to an older one changes
    /// nothing
    asked: u64,
    lists: u64,
    filter: Filter,
    /// The open collection, or zero for all the gifts
    pub open: i32,
    pub collections: Vec<types::GiftCollection>,
    /// Whether the administrators of a channel hear of new ones
    told: Option<bool>,
}

impl Shelf {
    fn new(peer: i64) -> Self {
        Self {
            peer,
            gifts: Vec::new(),
            next: String::new(),
            total: 0,
            loading: false,
            fresh: true,
            asked: 0,
            lists: number(),
            filter: Filter::default(),
            open: 0,
            collections: Vec::new(),
            told: None,
        }
    }
}

/// No two questions have the same one, also those of a shelf that is gone.
fn number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Shelf {
    /// The next gifts are asked for: the number of that question, and from
    /// where. Nothing while an answer is on its way, or when all are here.
    fn ask(&mut self) -> Option<(u64, String)> {
        if self.loading || !self.fresh && self.next.is_empty() {
            return None;
        }
        (self.loading, self.fresh, self.asked) = (true, false, number());
        Some((self.asked, self.next.clone()))
    }

    /// All of it is asked for once more; what is on its way is not wanted.
    fn again(&mut self) {
        self.gifts.clear();
        self.next.clear();
        (self.loading, self.fresh, self.asked) = (false, true, 0);
    }

    /// An answer. Returns the gifts that are new, or nothing when it belongs
    /// to another question.
    fn take(&mut self, asked: u64, found: types::ReceivedGifts) -> Option<&[types::ReceivedGift]> {
        if asked != self.asked {
            return None;
        }
        self.loading = false;
        (self.next, self.total) = (found.next_offset, found.total_count);
        self.told = (self.peer < 0).then_some(found.are_notifications_enabled);
        let known: HashSet<_> = self.gifts.iter().map(|gift| gift.received_gift_id.clone()).collect();
        let had = self.gifts.len();
        let is_new = |gift: &types::ReceivedGift| gift.received_gift_id.is_empty() || !known.contains(&gift.received_gift_id);
        self.gifts.extend(found.gifts.into_iter().filter(is_new));
        Some(&self.gifts[had..])
    }
}

/// One page of the gifts of somebody
pub async fn received(
    owner: i64,
    collection: i32,
    filter: Filter,
    offset: String,
    limit: i32,
    client: i32,
) -> Result<types::ReceivedGifts, types::Error> {
    let [unlimited, limited, upgradable, unique, saved, unsaved] = filter.skip;
    let ReceivedGifts::ReceivedGifts(found) = functions::get_received_gifts(
        sender(owner, owner > 0),
        collection,
        unsaved,
        saved,
        unlimited,
        upgradable,
        limited,
        unique,
        false,
        false,
        filter.by_price,
        offset,
        limit,
        client,
    )
    .await?;
    Ok(found)
}

/// How a collection is changed
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A gift goes into one, or out of it.
    Put { gift: String, collection: i32, on: bool },
    Delete(i32),
    Order(Vec<i32>),
}

/// The name of a collection, a new one or one that is there
#[derive(Clone)]
pub struct Naming {
    pub owner: i64,
    pub field: Entity<TextInput>,
    /// Zero for a new one
    pub collection: i32,
    /// What goes into a new one
    pub gift: Option<String>,
}

/// A collection that is carried over another one
#[derive(Clone)]
struct Carried(i32, String);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(px(12.)).py(px(4.)).rounded_full().bg(c("windowBgActive")).text_color(c("windowFgActive")).child(emoji::text(&self.1))
    }
}

/// The longest name: TDLib takes 1 to 12 characters.
const NAME: usize = 12;

impl Rustgram {
    /// The gifts of the open profile are asked for anew.
    pub fn gift_shelf_open(&mut self, peer: i64, cx: &mut Context<Self>) {
        self.gifts.shelf = Some(Shelf::new(peer));
        let Some(client) = self.client() else {
            if let Some(shelf) = &mut self.gifts.shelf {
                shelf.collections = self.gifts.demo.collections.clone();
                shelf.told = (peer < 0).then_some(true);
            }
            return;
        };
        let lists = self.gifts.shelf.as_ref().map(|shelf| shelf.lists);
        cx.spawn(async move |this, cx| {
            let found = functions::get_gift_collections(sender(peer, peer > 0), client).await;
            let Ok(GiftCollections::GiftCollections(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(shelf) = this.gifts.shelf.as_mut().filter(|shelf| Some(shelf.lists) == lists) {
                    shelf.collections = found.collections;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Loads the next gifts when the section with them is open. Returns whether it is.
    pub fn gift_load(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.profile.as_ref().filter(|profile| profile.section == Some(Section::Gifts));
        let Some(peer) = open.map(|profile| profile.user) else { return false };
        if self.gifts.shelf.as_ref().is_none_or(|shelf| shelf.peer != peer) {
            self.gift_shelf_open(peer, cx);
        }
        let client = self.client();
        let Some(shelf) = &mut self.gifts.shelf else { return true };
        let Some((asked, from)) = shelf.ask() else { return true };
        let (filter, open) = (shelf.filter, shelf.open);
        let Some(client) = client else {
            let all = self.gifts.demo.of(peer);
            shelf.gifts = all.into_iter().filter(|gift| filter.shows(gift) && (open == 0 || gift.collection_ids.contains(&open))).collect();
            shelf.gifts.sort_by_key(|gift| !gift.is_pinned);
            shelf.loading = false;
            return true;
        };
        cx.spawn(async move |this, cx| {
            let found = received(peer, open, filter, from, 50, client).await;
            let _ = this.update(cx, |this, cx| {
                // Somebody else's gifts are shown by now, or others of these,
                // or the same ones were asked for once more.
                let Some(shelf) = this.gifts.shelf.as_mut().filter(|shelf| shelf.asked == asked) else { return };
                match found {
                    Ok(found) => {
                        let new = shelf.take(asked, found).unwrap_or_default();
                        let pictures: Vec<_> = new.iter().flat_map(|gift| stickers(&gift.gift)).cloned().collect();
                        for sticker in &pictures {
                            this.gift_fetch(sticker, cx);
                        }
                    }
                    Err(error) => {
                        shelf.loading = false;
                        shelf.next.clear();
                        this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// The same gifts once more: another filter, or something has changed.
    pub(super) fn gift_shelf_again(&mut self, cx: &mut Context<Self>) {
        if let Some(shelf) = &mut self.gifts.shelf {
            shelf.again();
        }
        self.gift_load(cx);
        cx.notify();
    }

    fn gift_filter(&mut self, change: impl Fn(Filter) -> Filter, cx: &mut Context<Self>) {
        self.profile_menu = None;
        if let Some(shelf) = &mut self.gifts.shelf {
            shelf.filter = change(shelf.filter);
        }
        self.gift_shelf_again(cx);
    }

    fn gift_collection_open(&mut self, collection: i32, cx: &mut Context<Self>) {
        if let Some(shelf) = &mut self.gifts.shelf {
            shelf.open = collection;
        }
        self.gift_shelf_again(cx);
    }

    /// `channel` tells of new gifts, or does not: toggleChatGiftNotifications
    fn gift_tell_of_new(&mut self, channel: i64, on: bool, cx: &mut Context<Self>) {
        let put = move |this: &mut Self, on: bool| {
            if let Some(shelf) = this.gifts.shelf.as_mut().filter(|shelf| shelf.peer == channel) {
                shelf.told = Some(on);
            }
        };
        put(self, on);
        cx.notify();
        if on {
            self.notify_user(t("lng_peer_gifts_notify_enabled").into(), cx);
        }
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Err(error) = functions::toggle_chat_gift_notifications(channel, on, client).await else { return };
            let _ = this.update(cx, |this, cx| {
                put(this, !on);
                this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
            });
        })
        .detach();
    }

    // Collections

    pub(super) fn gift_name_collection(
        &mut self,
        (collection, gift): (i32, Option<String>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shelf) = &self.gifts.shelf else { return };
        let old = shelf.collections.iter().find(|one| one.id == collection).map_or(String::new(), |one| one.name.clone());
        let owner = shelf.peer;
        let field = self.box_field(t("lng_gift_collection_new_ph"), &old, window, cx);
        self.gift_open(Page::Name(Naming { owner, field, collection, gift }), window, cx);
    }

    /// The button of the box with a name
    pub(super) fn gift_named(&mut self, serial: u64, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        let name = naming.field.read(cx).text().trim().to_string();
        if name.is_empty() || name.chars().count() > NAME {
            return self.star_tell(serial, t("own_gift_collection_name").into(), cx);
        }
        let (owner, id) = (naming.owner, naming.collection);
        let done = move |this: &mut Self, found: types::GiftCollection, window: &mut Window, cx: &mut Context<Self>| {
            this.star_close(serial, window, cx);
            if let Some(shelf) = this.gifts.shelf.as_mut().filter(|shelf| shelf.peer == owner) {
                match shelf.collections.iter_mut().find(|one| one.id == found.id) {
                    Some(one) => *one = found,
                    None => shelf.collections.push(found),
                }
                this.gifts.demo.collections = this.gifts.shelf.as_ref().map_or(Vec::new(), |shelf| shelf.collections.clone());
            }
            this.gift_shelf_again(cx);
        };
        let Some(client) = self.client() else {
            let free = self.gifts.demo.collections.iter().map(|one| one.id).max().unwrap_or(0) + 1;
            let found = types::GiftCollection { id: if id == 0 { free } else { id }, name, icon: None, gift_count: 0 };
            if let Some(gift) = naming.gift {
                self.gift_demo_put(&gift, found.id, true);
            }
            return done(self, found, window, cx);
        };
        let gifts: Vec<String> = naming.gift.into_iter().collect();
        let request = async move {
            let owner = sender(owner, owner > 0);
            match id {
                0 => functions::create_gift_collection(owner, name, gifts, client).await,
                _ => functions::set_gift_collection_name(owner, id, name, client).await,
            }
        };
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(OneCollection::GiftCollection(found)) => done(this, found, window, cx),
            Err(error) => this.star_tell(serial, tf("own_did_not_work", &[("reason", &error.message)]), cx),
        });
    }

    pub(super) fn gift_collection_change(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(shelf) = &mut self.gifts.shelf else { return };
        let peer = shelf.peer;
        match &change {
            Change::Delete(id) => {
                shelf.collections.retain(|one| one.id != *id);
                shelf.open = 0;
            }
            Change::Order(order) => {
                shelf.collections.sort_by_key(|one| order.iter().position(|id| *id == one.id));
            }
            Change::Put { .. } => {}
        }
        cx.notify();
        let Some(client) = self.client() else {
            self.gifts.demo.collections = shelf_collections(&self.gifts.shelf);
            if let Change::Put { gift, collection, on } = change {
                self.gift_demo_put(&gift, collection, on);
            }
            return self.gift_shelf_again(cx);
        };
        cx.spawn(async move |this, cx| {
            let owner = sender(peer, peer > 0);
            let done = match change {
                Change::Put { gift, collection, on: true } => {
                    functions::add_gift_collection_gifts(owner, collection, vec![gift], client).await.map(|_| ())
                }
                Change::Put { gift, collection, .. } => {
                    functions::remove_gift_collection_gifts(owner, collection, vec![gift], client).await.map(|_| ())
                }
                Change::Delete(id) => functions::delete_gift_collection(owner, id, client).await,
                Change::Order(order) => functions::reorder_gift_collections(owner, order, client).await,
            };
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                }
                // What is there now is what Telegram says, also after an error.
                let open = this.gifts.shelf.as_ref().filter(|shelf| shelf.peer == peer).map(|shelf| shelf.open);
                if let Some(open) = open {
                    this.gift_shelf_open(peer, cx);
                    this.gift_collection_open(open, cx);
                }
            });
        })
        .detach();
    }

    /// A collection was dropped over another one and takes its place.
    fn gift_collection_carry(&mut self, from: i32, to: i32, cx: &mut Context<Self>) {
        let Some(shelf) = &self.gifts.shelf else { return };
        let order: Vec<i32> = shelf.collections.iter().map(|one| one.id).collect();
        let order = carried(order, from, to);
        self.gift_collection_change(Change::Order(order), cx);
    }

    // What it looks like

    /// What the dots over the gifts open: fillMenu
    pub fn gift_shelf_menu(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let Some(shelf) = &self.gifts.shelf else { return Vec::new() };
        let mine = self.gift_mine(shelf.peer);
        let mut items = Vec::new();
        if shelf.open == 0 {
            let (sign, words) = match shelf.filter.by_price {
                true => ("menu_calendar", "lng_peer_gifts_filter_by_date"),
                false => ("menu_earn", "lng_peer_gifts_filter_by_value"),
            };
            items.push(menu_item("gift-order", sign, t(words), scale).on_click(cx.listener(|this, _, _, cx| {
                this.gift_filter(|filter| Filter { by_price: !filter.by_price, ..filter }, cx)
            })));
        } else if mine {
            let open = shelf.open;
            let words = t("lng_gift_collection_edit");
            items.push(menu_item("gift-rename", "menu_edit", words, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.profile_menu = None;
                this.gift_name_collection((open, None), window, cx)
            })));
            let words = t("lng_gift_collection_delete");
            items.push(menu_item("gift-uncollect", "menu_delete", words, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.profile_menu = None;
                    this.gift_open(Page::Drop(open), window, cx);
                },
            )));
        }
        for (at, words) in KINDS.iter().enumerate().take(if mine { 6 } else { 4 }) {
            let check = (!shelf.filter.skip[at])
                .then(|| icon("player_player_check", c("windowActiveTextFg"), scale).absolute().left(px(18.)).top(px(5.)));
            items.push(menu_item(("gift-kind", at), "", t(words), scale).children(check).on_click(cx.listener(
                move |this, _, _, cx| this.gift_filter(|filter| filter.turned(at), cx),
            )));
        }
        items
    }

    /// The names of the collections over the gifts: a click opens one, and
    /// one's own are carried to another place.
    fn gift_tabs(&self, shelf: &Shelf, mine: bool, cx: &mut Context<Self>) -> Option<Div> {
        if shelf.collections.is_empty() && !(mine && !shelf.gifts.is_empty()) {
            return None;
        }
        let tab = |id: i32, words: &str, on: bool| {
            // collectionSubTabs: padding 8 and 2, the chosen one on a ground
            div()
                .id(("gift-tab", id as usize))
                .flex_none()
                .h(px(24.))
                .px(px(10.))
                .rounded_full()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.))
                .map(|el| match on {
                    true => el.bg(c("windowBgRipple")).text_color(c("windowBoldFg")),
                    false => el.text_color(c("windowSubTextFg")).hover(|s| s.bg(c("windowBgOver"))),
                })
                .child(emoji::text(words))
        };
        let open = shelf.open;
        let all = tab(0, t("lng_gift_collection_all"), open == 0).on_click(cx.listener(|this, _, _, cx| this.gift_collection_open(0, cx)));
        let tabs: Vec<_> = shelf
            .collections
            .iter()
            .map(|one| {
                let id = one.id;
                let carried = Carried(id, one.name.clone());
                tab(id, &one.name, open == id)
                    .on_click(cx.listener(move |this, _, _, cx| this.gift_collection_open(id, cx)))
                    .when(mine, |el| {
                        el.on_drag(carried, |one, _, _, cx| cx.new(|_| one.clone()))
                            .drag_over::<Carried>(|el, _, _, _| el.bg(c("windowBgRipple")))
                            .on_drop(cx.listener(move |this, one: &Carried, _, cx| this.gift_collection_carry(one.0, id, cx)))
                    })
            })
            .collect();
        let new = mine.then(|| {
            tab(i32::MAX, &format!("+ {}", t("lng_gift_collection_add")), false)
                .on_click(cx.listener(|this, _, window, cx| this.gift_name_collection((0, None), window, cx)))
        });
        Some(div().px(px(11.)).pt(px(8.)).pb(px(4.)).flex().flex_wrap().gap(px(2.)).child(all).children(tabs).children(new))
    }

    /// The section itself
    pub fn gift_shelf(&self, profile: &Profile, base: Stateful<Div>, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(shelf) = self.gifts.shelf.as_ref().filter(|shelf| shelf.peer == profile.user) else {
            return base.into_any_element();
        };
        let mine = self.gift_mine(shelf.peer);
        let (columns, side) = grid(width, 92.);
        let tiles: Vec<Stateful<Div>> = shelf
            .gifts
            .iter()
            .enumerate()
            .map(|(at, gift)| {
                let price = unique(gift).and_then(super::deal::resale).and_then(super::deal::Sum::text);
                let tile = Tile {
                    words: price.unwrap_or_default(),
                    ribbon: match &gift.gift {
                        tdlib_rs::enums::SentGift::Regular(one) => one.gift.overall_limits.as_ref().map(|limits| {
                            (super::words::limited(limits.total_count), "windowActiveTextFg")
                        }),
                        _ => None,
                    },
                    face: gift.sender_id.as_ref().filter(|_| unique(gift).is_none()).map_or(0, sender_id),
                    hidden: mine && !gift.is_saved,
                    pinned: gift.is_pinned,
                    chosen: None,
                };
                self.gift_tile(("gift-of", at), &gift.gift, &tile, (side, 108.))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.gift_shelf_click(at, window, cx)))
                    .when(mine && !gift.received_gift_id.is_empty(), |el| {
                        el.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if let Some(profile) = &mut this.profile {
                                profile.media.gift_menu(at);
                                this.profile_menu = Some(event.position);
                            }
                            cx.notify();
                        }))
                    })
            })
            .collect();
        let mut tiles = tiles.into_iter();
        let mut rows = Vec::new();
        loop {
            let row: Vec<_> = tiles.by_ref().take(columns).collect();
            if row.is_empty() {
                break;
            }
            rows.push(div().flex().gap(px(10.)).children(row));
        }
        let empty = shelf.gifts.is_empty() && !shelf.loading;
        let note = |words: String| div().px(px(24.)).py(px(16.)).text_center().text_color(c("windowSubTextFg")).child(words);
        let about = match () {
            _ if shelf.loading => t("lng_contacts_loading").to_string(),
            _ if empty && shelf.open != 0 => t("lng_gift_collection_empty_text").into(),
            _ if empty => t("lng_peer_gifts_empty_search").into(),
            _ if mine && shelf.peer > 0 => t("lng_peer_gifts_about_mine").into(),
            _ if mine => String::new(),
            _ => tf("lng_peer_gifts_about", &[("user", &self.gift_peer_name(shelf.peer))]),
        };
        let peer = shelf.peer;
        let told = shelf.told.filter(|_| mine).map(|on| {
            div().px(px(20.)).pb(px(12.)).child(
                checkbox("gift-told", t("lng_peer_gifts_notify").into(), on, crate::messages::reactions::pixels())
                    .on_click(cx.listener(move |this, _, _, cx| this.gift_tell_of_new(peer, !on, cx))),
            )
        });
        let more = !shelf.loading && !shelf.next.is_empty();
        let bar = crate::kit::scroll::bar(profile.media.scrolled());
        base.children(self.gift_tabs(shelf, mine, cx))
            .child(div().px(px(11.)).pt(px(6.)).flex().flex_col().gap(px(8.)).children(rows))
            .when(!about.is_empty(), |el| el.child(note(about)))
            .children(told)
            .when(more, |el| {
                el.child(self.when_near(cx, |this, cx| {
                    this.gift_load(cx);
                }))
            })
            .child(bar)
            .into_any_element()
    }

    fn gift_shelf_view(&self, at: usize) -> Option<View> {
        let shelf = self.gifts.shelf.as_ref()?;
        let gift = shelf.gifts.get(at)?.clone();
        Some(View { gift, owner: shelf.peer, mine: self.gift_mine(shelf.peer), sent: false, to: 0 })
    }

    fn gift_shelf_click(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.gift_shelf_view(at) {
            self.gift_show(view, window, cx);
        }
    }

    /// The menu of one of the gifts: what its card offers, and the collections
    pub fn gift_one_menu(&self, at: usize, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let (Some(view), Some(shelf)) = (self.gift_shelf_view(at), &self.gifts.shelf) else { return Vec::new() };
        let quick = |step: &Step| matches!(step, Step::Pin(_) | Step::Link | Step::Show(_) | Step::Wear(_));
        let steps = super::view::steps(&view, self.gift_worn(view.owner)).into_iter().filter(quick);
        let id = view.gift.received_gift_id.clone();
        let mut items: Vec<Stateful<Div>> = steps
            .enumerate()
            .map(|(at, step)| {
                let (sign, words) = super::view::look_of(&step);
                let view = view.clone();
                menu_item(("gift-one", at), sign, words, scale).on_click(cx.listener(move |this, _, window, cx| {
                    this.profile_menu = None;
                    this.gift_act(0, view.clone(), step.clone(), window, cx)
                }))
            })
            .collect();
        for one in &shelf.collections {
            let on = view.gift.collection_ids.contains(&one.id);
            let (gift, collection) = (id.clone(), one.id);
            let words = format!("{}: {}", t(if on { "lng_gift_collection_remove_from" } else { "lng_gift_collection_add_to" }), one.name);
            items.push(menu_item(("gift-into", one.id as usize), if on { "menu_delete" } else { "menu_add_to_folder" }, words, scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.profile_menu = None;
                    this.gift_collection_change(Change::Put { gift: gift.clone(), collection, on: !on }, cx)
                }),
            ));
        }
        let new = t("lng_gift_collection_add");
        items.push(menu_item("gift-into-new", "menu_add_to_folder", new, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.profile_menu = None;
                this.gift_name_collection((0, Some(id.clone())), window, cx)
            },
        )));
        items
    }

    pub(super) fn gift_name_box(&self, bill: &Bill, naming: &Naming, cx: &mut Context<Self>) -> Div {
        let (head, words, button) = match naming.collection {
            0 => ("lng_gift_collection_new_title", t("lng_gift_collection_new_text"), "lng_gift_collection_new_create"),
            _ => ("lng_gift_collection_edit", "", "lng_settings_save"),
        };
        self.star_plain(bill, t(head), cx)
            .when(!words.is_empty(), |el| el.child(div().px(px(24.)).pb(px(12.)).text_color(c("windowSubTextFg")).child(words)))
            .child(div().px(px(24.)).child(naming.field.clone()))
            .child(self.star_button(bill, t(button), cx))
    }

    pub(super) fn gift_drop_box(&self, bill: &Bill, cx: &mut Context<Self>) -> Div {
        self.star_plain(bill, t("lng_gift_collection_delete"), cx)
            .child(div().px(px(24.)).pb(px(6.)).child(t("lng_gift_collection_delete_sure")))
            .child(self.star_button(bill, t("lng_gift_collection_delete_button"), cx))
    }
}

fn shelf_collections(shelf: &Option<Shelf>) -> Vec<types::GiftCollection> {
    shelf.as_ref().map_or(Vec::new(), |shelf| shelf.collections.clone())
}

/// The order after one of them was dropped over another
fn carried(mut order: Vec<i32>, from: i32, to: i32) -> Vec<i32> {
    let at = |order: &[i32], id| order.iter().position(|one| *one == id);
    if let (Some(from), Some(to)) = (at(&order, from), at(&order, to)) {
        let one = order.remove(from);
        order.insert(to, one);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_never_hides_everything() {
        // The last kind that is shown goes away, and another one comes back.
        let only_unique = Filter { skip: [true, true, true, false, false, false], by_price: false };
        assert_eq!(only_unique.turned(3).skip, [false, true, true, true, false, false]);
        let hidden = Filter::default().turned(4);
        assert_eq!(hidden.skip, [false, false, false, false, true, false]);
        assert_eq!(hidden.turned(5).skip, [false, false, false, false, false, true]);
        for at in 0..6 {
            let filter = Filter::default().turned(at);
            assert!(filter.skip[..4].contains(&false) && filter.skip[4..].contains(&false));
        }
    }

    #[test]
    fn a_late_answer_does_not_fill_the_shelf_twice() {
        let found = |ids: &[&str], next: &str| types::ReceivedGifts {
            total_count: 9,
            gifts: ids
                .iter()
                .map(|id| {
                    let gift = tdlib_rs::enums::SentGift::Upgraded(types::SentGiftUpgraded { gift: super::super::demo::unique(7) });
                    types::ReceivedGift { received_gift_id: id.to_string(), ..super::super::view::bare(gift) }
                })
                .collect(),
            are_notifications_enabled: false,
            next_offset: next.into(),
        };
        let mut shelf = Shelf::new(5);
        let (first, from) = shelf.ask().unwrap();
        assert_eq!((from.as_str(), shelf.ask()), ("", None));
        // Something has changed, and the same is asked for once more.
        shelf.again();
        let (second, _) = shelf.ask().unwrap();
        assert!(shelf.take(first, found(&["old", ""], "x")).is_none());
        assert!(shelf.gifts.is_empty() && shelf.ask().is_none());
        assert_eq!(shelf.take(second, found(&["a", ""], "y")).map(<[_]>::len), Some(2));
        // The next part, and one that was there already
        let (third, from) = shelf.ask().unwrap();
        assert_eq!(from, "y");
        assert_eq!(shelf.take(third, found(&["a", "b"], "")).map(<[_]>::len), Some(1));
        assert_eq!(shelf.ask(), None);
        // The shelf of somebody else has other numbers.
        assert!(Shelf::new(5).ask().unwrap().0 > third);
    }

    #[test]
    fn a_collection_takes_the_place_of_another() {
        assert_eq!(carried(vec![1, 2, 3, 4], 1, 3), [2, 3, 1, 4]);
        assert_eq!(carried(vec![1, 2, 3, 4], 4, 1), [4, 1, 2, 3]);
        assert_eq!(carried(vec![1, 2], 9, 1), [1, 2]);
    }
}
