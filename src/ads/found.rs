//! Chats that were paid for among those that are found:
//! api_peer_search.cpp and dialogs_inner_widget.cpp

use super::{Menu, Which, payer, whole};
use crate::{
    kit::{emoji, lang::t, theme::c},
    search::global::{found_row, hashtag},
    telegram::model::{Chat, ChatKind},
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, MouseButton, MouseDownEvent, Window, canvas, div, prelude::*, px,
};
use tdlib_rs::{enums::SponsoredChats, functions};

/// kMinSponsoredQueryLength
const SHORTEST: usize = 4;

pub struct Found {
    pub id: i64,
    pub chat: i64,
    pub payer: Vec<String>,
    /// Telegram is told once that it was on the screen.
    pub seen: bool,
}

#[derive(Default)]
pub struct State {
    list: Vec<Found>,
    /// For which search they are: `Global::number`
    number: u64,
}

impl State {
    pub fn drop(&mut self, id: i64) {
        self.list.retain(|ad| ad.id != id);
    }
}

/// Whether Telegram has ads for such a query
fn wants(query: &str) -> bool {
    query.chars().count() >= SHORTEST && hashtag(query).is_none()
}

impl Rustgram {
    /// Asks for the chats that were paid for with the other ones.
    pub fn ad_search(&mut self, cx: &mut Context<Self>) {
        let (query, number) = (self.global.query.clone(), self.global.number);
        self.ads.found = State { list: Vec::new(), number };
        if !wants(&query) {
            return;
        }
        let Some(client) = self.client() else {
            self.ads.found.list = super::demo::found();
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(SponsoredChats::SponsoredChats(found)) = functions::get_search_sponsored_chats(query, client).await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.ads.found.number == number && this.global.number == number {
                    let read = |ad: &tdlib_rs::types::SponsoredChat| Found {
                        id: ad.unique_id,
                        chat: ad.chat_id,
                        payer: payer(&ad.sponsor_info, &ad.additional_info),
                        seen: false,
                    };
                    this.ads.found.list = found.chats.iter().map(read).collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Those to show above the other chats of Telegram: not what is in the
    /// list of the user anyway
    pub fn ad_chats(&self, shown: &[i64]) -> Vec<(i64, &Chat)> {
        let found = Some(&self.ads.found).filter(|found| found.number == self.global.number);
        let list = found.iter().flat_map(|found| &found.list);
        let chats = list.filter_map(|ad| Some((ad.id, self.chat(ad.chat)?)));
        chats.filter(|(_, chat)| chat.lists.is_empty() && !shown.contains(&chat.id)).collect()
    }

    pub fn ad_row(&self, (ad, chat): (i64, &Chat), cx: &mut Context<Self>) -> AnyElement {
        let (id, view) = (chat.id, cx.weak_entity());
        let status = if chat.kind == ChatKind::Private && chat.status.is_empty() { t("own_user") } else { &chat.status };
        let ask = move |this: &mut Self, at, cx: &mut Context<Self>| {
            let found = this.ads.found.list.iter().find(|found| found.id == ad);
            let payer = found.map(|found| found.payer.clone()).unwrap_or_default();
            this.ads.menu = Some(Menu { at, which: Which::Found(ad), payer, reported: true, told: false, about: true });
            cx.notify();
        };
        let look = move |bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut App| {
            let seen = window.content_mask().bounds;
            let ends = |bounds: gpui::Bounds<gpui::Pixels>| (bounds.top().as_f32(), bounds.bottom().as_f32());
            if whole(ends(bounds), ends(seen)) {
                let _ = view.update(cx, |this, cx| this.ad_found_seen(ad, cx));
            }
        };
        let button = div()
            .id("ad-menu")
            .absolute()
            .top(px(9.))
            .right(px(10.))
            .h(px(20.))
            .px(px(8.))
            .rounded_full()
            .bg(c("lightButtonBgOver"))
            .text_color(c("windowActiveTextFg"))
            .text_size(px(12.))
            .line_height(px(20.))
            .child(t("lng_search_sponsored_button"))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                ask(this, event.position(), cx);
            }));
        let photo = avatar(id, &chat.title, chat.photo.as_ref(), 46.);
        found_row(("ad-found", ad as u64), None, &chat.title, None, emoji::text(status))
            .child(photo.absolute().left(px(10.)).top(px(8.)))
            .child(canvas(look, |_, _, _, _| {}).absolute().inset_0())
            .child(button)
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| ask(this, event.position, cx)))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(client) = this.client() {
                    cx.spawn(async move |_, _| functions::open_sponsored_chat(ad, client).await).detach();
                }
                this.add_recent(id, cx);
                this.open(id, window, cx);
            }))
            .into_any_element()
    }

    /// The whole row is on the screen.
    fn ad_found_seen(&mut self, ad: i64, cx: &mut Context<Self>) {
        if !self.ad_visible() {
            return;
        }
        let Some(found) = self.ads.found.list.iter_mut().find(|found| found.id == ad && !found.seen) else { return };
        found.seen = true;
        if let Some(client) = self.client() {
            cx.spawn(async move |_, _| functions::view_sponsored_chat(ad, client).await).detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_queries_and_hashtags_have_no_ads() {
        assert!(wants("rust") && wants("кофе рядом"));
        assert!(!wants("чай") && !wants("#кофейня") && !wants("$TONS"));
    }
}
