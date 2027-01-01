//! What can be done with a message that was found, and the grid of the
//! photos and videos of all chats: info_global_media_inner_widget.cpp

use crate::{
    app::accounts::Ask,
    app::rooms::{Kind as Rooms, room_item},
    kit::boxes::Dialog,
    kit::lang::{t, tf},
    kit::particles,
    kit::theme::c,
    media::viewer::shots,
    messages::{forward::Parcel, thumb},
    search::filters::Kind,
    telegram::model::{self, ARCHIVE, Message},
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, Stateful, Window, canvas,
    div, img, prelude::*, px,
};
use tdlib_rs::{enums::MessageProperties, functions, types};

/// The menu of a message that was found
pub struct Menu {
    at: Point<Pixels>,
    chat: i64,
    id: i64,
    /// What Telegram allows with it, once it has said so
    may: Option<types::MessageProperties>,
}

/// The month and the year of a time
fn month(date: i64) -> (i64, u32) {
    let (year, month, _) = model::civil(model::day(date));
    (year, month)
}

impl Rustgram {
    /// The right button on a message that was found
    pub fn found_ask(&mut self, chat: i64, id: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_chat_menu(chat, at, cx);
        self.global.menu = Some(Menu { at, chat, id, may: None });
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_message_properties(chat, id, client).await;
            let Ok(MessageProperties::MessageProperties(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(menu) = this.global.menu.as_mut().filter(|menu| (menu.chat, menu.id) == (chat, id)) {
                    menu.may = Some(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The menu of a chat that was opened at `at` over a found message:
    /// fillSearchResultMenu for media, and fillFoundMessageMenu.
    pub fn found_menu(&self, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.global.menu.as_ref().filter(|menu| menu.at == at)?;
        let (id, message) = (menu.chat, menu.id);
        let chat = self.chat(id)?;
        let mut items = Vec::new();
        type Act = Box<dyn Fn(&mut Rustgram, &mut gpui::Window, &mut Context<Rustgram>)>;
        let mut add = |item: Stateful<Div>, act: Act| {
            items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                this.chat_menu = None;
                act(this, window, cx);
                cx.notify();
            })));
        };
        let entry = |key, icon, words| menu_item(key, icon, t(words), scale);
        if self.global.filters.kind != Kind::Any {
            let show = entry("found-show", "menu_show_in_chat", "lng_context_to_msg");
            add(show, Box::new(move |this, window, cx| this.show_message(id, message, window, cx)));
            // The example has nobody who could say no.
            let demo = self.td.is_none();
            let may = |right: fn(&types::MessageProperties) -> bool| menu.may.as_ref().map_or(demo, right);
            if may(|may| may.can_get_link) {
                let link = entry("found-link", "menu_link", "lng_context_copy_message_link");
                add(link, Box::new(move |this, _, cx| this.copy_link_of(id, message, false, cx)));
            }
            if may(|may| may.can_be_forwarded) {
                let copy = may(|may| may.can_be_copied);
                add(entry("found-forward", "menu_forward", "lng_context_forward_msg"), Box::new(move |this, window, cx| {
                    let Some(message) = this.global.message(id, message).cloned() else { return };
                    let parcel = Parcel { from: id, messages: vec![message], nameless: false, may_hide: copy, at: None };
                    this.ask_forward(parcel, window, cx);
                }));
            }
            let (alone, all) = (may(|may| may.can_be_deleted_only_for_self), may(|may| may.can_be_deleted_for_all_users));
            if alone || all {
                let delete = entry("found-delete", "menu_delete", "lng_context_delete_msg");
                add(delete.text_color(c("attentionButtonFg")), Box::new(move |this, window, cx| {
                    let choice = alone && all;
                    this.ask(Dialog::Delete { chat: id, messages: vec![message], revoke: !alone, choice }, window, cx)
                }));
            }
        } else {
            add(room_item("found-window", scale), Box::new(move |this, window, cx| {
                let kind = Rooms::Chat(id);
                match this.windows.kind == Some(kind) {
                    true => this.show_message(id, message, window, cx),
                    false => cx.emit(Ask::Window(this.number, kind, message)),
                }
            }));
            // fillSearchResultMenuActions
            if !chat.lists.is_empty() {
                let archived = chat.lists.contains_key(&ARCHIVE);
                let (icon, words) =
                    if archived { ("menu_unarchive", "lng_archived_remove") } else { ("menu_archive", "lng_archived_add") };
                if id != self.me && id != crate::chats::chat_menu::SERVICE {
                    add(entry("found-archive", icon, words), Box::new(move |this, _, cx| this.archive_chat(id, !archived, cx)));
                }
                if id != self.me && chat.muted {
                    let sound = entry("found-mute", "menu_unmute", "lng_context_unmute");
                    add(sound, Box::new(move |this, _, cx| this.set_muted(id, false, cx)));
                } else if id != self.me {
                    let sound = entry("found-mute", "menu_mute", "own_mute_notifications");
                    items.push(sound.on_click(cx.listener(move |this, _, _, cx| this.mute_open((id, None), at, cx))));
                }
                if !archived {
                    let folders = entry("found-folder", "menu_add_to_folder", "own_folders");
                    items.push(folders.on_click(
                        cx.listener(move |this, _, window, cx| this.ask(Dialog::ToFolder { chat: id }, window, cx)),
                    ));
                }
            }
        }
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.chat_menu = None;
            cx.notify();
        })))
    }

    /// The photos or the videos that were found, by months: Media::ListWidget
    pub fn found_grid(&self, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // infoMediaLeft 3, infoMediaSkip 2 and infoMediaMinGridSize 90
        let columns = ((width - 6. + 2.) / 92.).floor().max(1.);
        let side = ((width - 7. - (columns - 1.) * 2.) / columns).floor();
        let mut parts = Vec::new();
        for part in self.global.hits().chunk_by(|a, b| month(a.date) == month(b.date)) {
            let (year, month) = month(part[0].date);
            let words = t(crate::people::strangers::MONTHS[month as usize - 1]);
            let head = div()
                .h(px(28.)) // infoMediaHeaderHeight
                .pl(px(14.)) // infoMediaHeaderPosition
                .pt(px(6.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowFg"))
                .child(tf("lng_month_year", &[("month", words), ("year", &year.to_string())]));
            let tiles: Vec<_> = part
                .iter()
                .filter_map(|hit| self.found_tile(hit.chat, &hit.message, side, cx))
                .collect();
            let tiles = div().px(px(3.)).flex().flex_wrap().gap(px(2.)).children(tiles);
            parts.push(div().flex_none().pt(px(6.)).child(head).child(tiles).into_any_element());
        }
        parts
    }

    fn found_tile(&self, chat: i64, message: &Message, side: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (id, media) = (message.id, message.media.as_ref()?);
        let hidden = thumb::of(message).is_some_and(|(_, hidden)| hidden);
        let layer = |image: gpui::Img| image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Cover);
        let picture = self.files.get(&media.thumb).or_else(|| self.files.get(&media.file)).filter(|_| !hidden).cloned();
        let small = media.preview.as_ref().map(|small| if hidden { thumb::soft(small) } else { small.clone() });
        let mist = |bounds: gpui::Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            particles::cover(&[bounds], bounds.origin, Default::default(), None, window, cx)
        };
        let tile = div()
            .id(("found-tile", (chat ^ id) as u64))
            .relative()
            .flex_none()
            .size(px(side))
            .overflow_hidden()
            .bg(c("windowBgOver"))
            .cursor_pointer()
            .children(small.map(|small| layer(img(small))))
            .children(picture.map(|path| layer(img(path))))
            .when(hidden, |el| el.child(canvas(|_, _, _| (), mist).absolute().inset_0()))
            .children(media.clip.map(|clip| {
                div()
                    .absolute()
                    .left(px(4.))
                    .bottom(px(4.))
                    .px(px(5.))
                    .rounded(px(9.))
                    .bg(c("msgDateImgBg"))
                    .text_color(c("msgDateImgFg"))
                    .text_size(px(12.))
                    .child(model::duration(clip.seconds))
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.found_ask(chat, id, event.position, cx)
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                // Numbers of messages are not alone in the world, only in their chat.
                let hits = this.global.hits().iter().rev().filter(|hit| hit.id != id || hit.chat == chat);
                let found = hits.flat_map(|hit| shots(hit.chat, std::slice::from_ref(&hit.message))).collect();
                this.view(found, id, window, cx);
            }));
        Some(tile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_has_a_part_for_every_month() {
        let day = 86400;
        // The first two are of one January, the last one of the year before.
        // At noon it is the same day everywhere.
        let dates = [30 * day, 0, -day].map(|date| date + 3652 * day + day / 2);
        let parts: Vec<_> = dates.chunk_by(|a, b| month(*a) == month(*b)).map(<[_]>::len).collect();
        assert_eq!(parts, [2, 1]);
    }
}
