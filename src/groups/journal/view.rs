//! What the log looks like: its bar, its messages, the button of the filter
//! and the menu of a message. history_admin_log_section.cpp.

use super::*;
use crate::{
    groups::manage::{Page, Sure},
    kit::{anim, emoji, icons::icon, scroll::list_bar},
    messages::{history::round_button, reactions, translate::is_foreign},
    ui::{RowContext, RowMore, TOP_BAR, avatar, menu_item, message_row, plate, popup, service},
};
use gpui::{AnyElement, ClickEvent, KeyDownEvent, ListOffset, MouseButton, MouseDownEvent, Stateful, list};
use std::{collections::HashMap, path::PathBuf};

/// historyToDownShownAfter
const AWAY: f32 = 480.;

type Press = Box<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;

impl Rustgram {
    /// The log in the place of its chat. `base` is the column of the chat, and
    /// the messages are drawn with `context`.
    pub fn journal_view(&self, base: Div, context: RowContext, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(log) = self.log_shown() else { return base };
        let (chat, scale) = (log.chat, context.scale);
        // The keys come here, and not to the field of the chat, which is
        // not drawn now, nor to the window around both.
        let focused = window.focused(cx);
        let elsewhere = focused.is_none_or(|focused| {
            focused == self.composer.focus_handle(cx) || focused != log.focus && focused.contains(&log.focus, window)
        });
        if elsewhere && self.dialog.is_none() {
            cx.defer_in(window, |this, window, cx| {
                if let Some(log) = this.log_shown() {
                    window.focus(&log.focus.clone(), cx);
                }
            });
        }
        let empty = log.rows.is_empty() && log.end;
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .children(self.wall_layer(chat, &self.layout))
            .child(self.journal_list(log, context, cx))
            .child(list_bar(&log.list).history().moved(cx.listener(|this, _, _, cx| this.log_scrolled(cx))))
            .when(empty, |el| el.child(self.journal_empty(log)))
            .child(self.journal_down(log, scale, cx));
        let ask = div()
            .id("journal-filter-button")
            .relative()
            .flex_none()
            .h(px(46.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(c("historyComposeButtonBg"))
            .hover(|s| s.bg(c("historyComposeButtonBgOver")))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowActiveTextFg"))
            .child(t("lng_menu_settings"))
            .on_click(cx.listener(|this, _, window, cx| this.ask_filter(window, cx)))
            .child(
                div()
                    .id("journal-about")
                    .absolute()
                    .right_0()
                    .top_0()
                    .size(px(46.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(anim::ripple_of("journal-about-ripple", anim::Shape::Circle(20.), "windowBgOver"))
                    .child(icon("menu_faq", c("windowActiveTextFg"), scale))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let channel = this.is_channel(chat);
                        let key = if channel { "lng_admin_log_about_text_channel" } else { "lng_admin_log_about_text" };
                        this.ask(Dialog::Notice(t(key).into()), window, cx);
                    })),
            );
        base.track_focus(&log.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.journal_key(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(self.journal_bar(log, scale, cx))
            .child(body)
            .child(ask)
            .children(self.journal_menu_view(log, scale, cx))
    }

    fn journal_bar(&self, log: &Log, scale: f32, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, name: &'static str, width: f32| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .w(px(width))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, c("menuIconFg"), scale))
        };
        let photo = self.chat(log.chat).and_then(|chat| chat.photo.as_ref());
        let name = self.name_seen(log.chat);
        let about = t(if log.filtered() { "lng_admin_log_title_selected" } else { "lng_admin_log_title_all" });
        // BackButton: all of it leads back.
        let back = div()
            .id("journal-back")
            .size_full()
            .flex()
            .items_center()
            .cursor_pointer()
            // historyAdminLogTopBarLeft and historyAdminLogTopBarUserpicSkip
            .child(div().flex_none().w(px(54.)).pl(px(17.)).child(icon("info_back", c("lightButtonFg"), scale)))
            .child(avatar(log.chat, &name, photo, 42.).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(8.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("dialogsNameFg"))
                            .child(emoji::text(&name)),
                    )
                    .child(div().truncate().text_color(c("windowSubTextFg")).child(about)),
            )
            .on_click(cx.listener(|this, _, window, cx| this.journal_leave(window, cx)));
        let find = button("journal-find", "top_bar_search", 40.).cursor_pointer();
        let find = find.child(anim::ripple_of("journal-find-ripple", anim::Shape::Circle(19.), "windowBgOver"));
        let usual = div()
            .size_full()
            .flex()
            .pr(px(3.))
            .child(div().flex_1().min_w_0().h_full().child(back))
            .child(find.on_click(cx.listener(|this, _, window, cx| {
                this.journal_find(window, cx);
            })));
        let field = div()
            .size_full()
            .flex()
            .items_center()
            .bg(c("topBarBg"))
            .pl(px(17.))
            .pr(px(3.))
            .child(button("journal-loupe", "top_bar_search", 40.))
            .child(div().flex_1().min_w_0().child(log.find.clone()))
            .child(
                button("journal-close-find", "box_button_close", 40.)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.journal_find_back(window, cx))),
            );
        div()
            .flex_none()
            .h(px(TOP_BAR))
            .relative()
            .overflow_hidden()
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .map(|el| match log.finding {
                // historyAdminLogSearchSlideDuration
                true => el.child(anim::show("journal-find-in", 150, field, |el, t| el.opacity(t))),
                false => el.child(usual),
            })
    }

    fn journal_list(&self, log: &Log, context: RowContext, cx: &mut Context<Self>) -> Div {
        let mut faces: HashMap<i64, (String, Option<PathBuf>)> = HashMap::new();
        for row in log.rows.iter() {
            let Row::Message { message, last: true, .. } = row else { continue };
            faces.entry(message.sender_id).or_insert_with(|| {
                let person = self.people.get(&message.sender_id).and_then(|person| self.files.get(&person.photo));
                let photo = person.or(self.chat(message.sender_id).and_then(|chat| chat.photo.as_ref()));
                (message.sender.clone(), photo.cloned())
            });
        }
        let (rows, view) = (log.rows.clone(), cx.weak_entity());
        let more = RowMore::default();
        let messages = list(log.list.clone(), move |ix, window, _| {
            reactions::note_window(window);
            let Some(row) = rows.get(ix) else { return div().into_any_element() };
            let face = match row {
                Row::Day(label) => return day_row(label),
                Row::Message { message, last: true, .. } if message.service.is_none() => {
                    let (id, who) = (message.id, message.sender_id);
                    let (name, photo) = &faces[&who];
                    let (open, menu) = (view.clone(), view.clone());
                    let face = avatar(who, name, photo.as_ref(), 33.).id(("journal-face", id as u64)).cursor_pointer();
                    let face = face.on_click(move |_, _, cx| {
                        let _ = open.update(cx, |this, cx| this.open_profile(who, cx));
                    });
                    Some(face.on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
                        // The message under it has its own menu.
                        cx.stop_propagation();
                        let _ = menu.update(cx, |this, cx| this.journal_menu(event.position, id, Some(who), cx));
                    }))
                }
                _ => None,
            };
            div()
                .relative()
                .w_full()
                .child(message_row(row, &context, &more, window))
                // historyPhotoLeft, and msgMargin.bottom under it
                .children(face.map(|face| div().absolute().left(px(14.)).bottom(px(2.)).child(face)))
                .into_any_element()
        });
        div().relative().size_full().pb(px(8.)).child(messages.size_full())
    }

    /// InnerWidget::updateEmptyText and paintEmpty
    fn journal_empty(&self, log: &Log) -> Div {
        let (searched, filtered) = (!log.query.is_empty(), log.filtered());
        let title = if searched || filtered { "lng_admin_log_no_results_title" } else { "lng_admin_log_no_events_title" };
        let about = match (searched, filtered) {
            (true, _) => tf("lng_admin_log_no_results_search_text", &[("query", &log.query)]),
            (_, true) => t("lng_admin_log_no_results_text").into(),
            _ if self.is_channel(log.chat) => t("lng_admin_log_no_events_text_channel").into(),
            _ => t("lng_admin_log_no_events_text").into(),
        };
        let words = plate()
            .w(px(260.))
            .px(px(10.))
            .py(px(12.))
            .text_center()
            .child(t(title))
            .child(div().mt(px(18.)).font_weight(FontWeight::NORMAL).child(emoji::text(&about)));
        // A third of the free room is above it.
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .child(div().flex_1())
            .child(words)
            .child(div().flex_1())
            .child(div().flex_1())
    }

    /// The button that leads to the newest action
    fn journal_down(&self, log: &Log, scale: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = log.away() > AWAY || log.fresh > 0;
        let button = round_button("journal-down", "history_down_arrow", scale)
            .when(log.fresh > 0, |el| el.child(crate::messages::unread::count_above(log.fresh as i32)))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(log) = &mut this.log {
                    log.fresh = 0;
                    log.list.scroll_to(ListOffset { item_ix: log.rows.len(), offset_in_item: px(0.) });
                }
                cx.notify();
            }));
        let corner = div().absolute().inset_0();
        anim::follow("journal-down-in", [f32::from(shown)], 150, corner, move |el, [shown]| {
            el.when(shown > 0., |el| el.child(button.right(px(17.)).bottom(px(72. * shown - 57.))))
        })
    }

    /// Back to the chat
    fn journal_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.log = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Shows the field of the search. `false` if there is no log to search in.
    pub fn journal_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.log_shown().is_none() {
            return false;
        }
        if let Some(log) = &mut self.log {
            log.finding = true;
            let focus = log.find.focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
        true
    }

    /// FixedBar::cancelSearch: first the words go and then the field.
    fn journal_find_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = &mut self.log else { return };
        if log.find.read(cx).text().is_empty() {
            log.finding = false;
            window.focus(&log.focus.clone(), cx);
        } else {
            log.find.clone().update(cx, |find, cx| find.set("", cx));
            self.log_search(cx);
        }
        cx.notify();
    }

    fn journal_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = event.keystroke.modifiers;
        let Some(log) = self.log.as_mut().filter(|_| !(held.control || held.alt || held.platform)) else { return false };
        let page = log.list.viewport_bounds().size.height;
        match event.keystroke.key.as_str() {
            "escape" if log.menu.is_some() => log.menu = None,
            "escape" if log.finding => self.journal_find_back(window, cx),
            "escape" => self.journal_leave(window, cx),
            _ if log.menu.is_some() || log.finding => return false,
            "up" => log.list.scroll_by(px(-20.)),
            "down" => log.list.scroll_by(px(20.)),
            "pageup" => log.list.scroll_by(-page),
            "pagedown" => log.list.scroll_by(page),
            _ => return false,
        }
        self.log_scrolled(cx);
        true
    }

    /// The menu of a message, or of `who` in it. What stands under the mouse
    /// may be a link to somebody.
    pub fn journal_menu(&mut self, at: Point<Pixels>, message: i64, who: Option<i64>, cx: &mut Context<Self>) {
        let Some(chat) = self.log_shown().map(|log| log.chat) else { return };
        let who = who.or(match self.selecting.borrow().link((chat, message)) {
            Some(Link::User(id)) => Some(id),
            _ => None,
        });
        if let Some(log) = &mut self.log {
            log.menu = Some(Menu { at, message, who });
        }
        if let (Some(who), Some(client)) = (who.filter(|id| *id > 0), self.client()) {
            // Whether there is something to lift is known only by asking.
            cx.spawn(async move |this, cx| {
                let member = crate::groups::speakers::sender(who);
                let Ok(enums::ChatMember::ChatMember(found)) = functions::get_chat_member(chat, member, client).await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    if let Some(known) = this.known.get_mut(&chat) {
                        known.statuses.insert(who, found.status);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn journal_menu_view(&self, log: &Log, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Menu { at, message: id, who } = log.menu.clone()?;
        let chat = log.chat;
        let message = self.log_message(id)?;
        let deed = log.deeds.iter().flatten().find(|deed| deed.shown.iter().any(|message| message.id == id));
        let gone = deed.and_then(|deed| deed.gone);
        let mut items: Vec<Stateful<Div>> = Vec::new();
        let mut item = |id: &'static str, icon, label: String, bad: bool, press: Press| {
            let item = menu_item(id, icon, label, scale).when(bad, |el| el.text_color(c("attentionButtonFg")));
            items.push(item.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if let Some(log) = &mut this.log {
                    log.menu = None;
                }
                press(this, window, cx);
                cx.notify();
            })));
        };
        let words = |key: &str| tf(key, &[]);
        let copy = |text: String| -> Press { Box::new(move |this, _, cx| this.copy_text(text.clone(), cx)) };
        let translate = |text: String| -> Press {
            // By its words: Telegram does not know the number of the message.
            Box::new(move |this, window, cx| this.translate(0, text.clone(), true, window, cx))
        };
        match who {
            Some(who) => {
                let status = self.known.get(&chat).and_then(|known| known.statuses.get(&who));
                let power = self.chat(chat)?.power;
                // suggestRestrictParticipant: only in groups, and not those
                // whom others have made admins
                let safe = match status {
                    Some(Status::Creator(_)) => true,
                    Some(Status::Administrator(admin)) => !admin.can_be_edited,
                    _ => false,
                };
                if power.ban && who > 0 && who != self.me && !safe && !self.is_channel(chat) {
                    let label = words("lng_context_restrict_user");
                    item("journal-limit", "menu_permissions", label, false, Box::new(move |this, window, cx| {
                        this.ask_manage(chat, Page::Limit(who), window, cx)
                    }));
                    item("journal-ban", "menu_block", words("lng_context_ban_user"), true, Box::new(move |this, window, cx| {
                        this.manage_ban(chat, who, None, window, cx)
                    }));
                    // Only a message of that person can be reported.
                    if let Some((real, _)) = gone.filter(|_| message.sender_id == who && message.service.is_none()) {
                        let label = words("lng_report_and_ban");
                        item("journal-report", "menu_report", label, true, Box::new(move |this, window, cx| {
                            this.manage_ban(chat, who, Some(real), window, cx)
                        }));
                    }
                    if matches!(status, Some(Status::Banned(_) | Status::Restricted(_))) {
                        let label = words("lng_context_unban_user");
                        item("journal-unban", "menu_block", label, false, Box::new(move |this, window, cx| {
                            this.ask(Dialog::Sure(Sure::Unban { chat, user: who }), window, cx)
                        }));
                    }
                }
            }
            None => {
                if let Some((real, true)) = gone.filter(|_| message.service.is_none()) {
                    let label = words("lng_admin_log_antispam_menu_report");
                    item("journal-not-spam", "menu_false_positive", label, false, Box::new(move |this, _, cx| {
                        this.report_false(chat, real, cx)
                    }));
                }
                let state = self.selecting.borrow();
                let picked = state.picked((chat, id), &message.text);
                let link = state.link((chat, id)).as_ref().and_then(Link::address).filter(|link| !link.starts_with(PACK));
                match picked.filter(|_| !message.kept) {
                    Some(text) => {
                        item("journal-copy-part", "menu_copy", words("lng_context_copy_selected"), false, copy(text.clone()));
                        if is_foreign(&text) {
                            let label = words("lng_context_translate_selected");
                            item("journal-translate-part", "menu_translate", label, false, translate(text));
                        }
                    }
                    None if message.service.is_none() && !message.kept && link.is_none() && !message.text.is_empty() => {
                        item("journal-copy", "menu_copy", words("lng_context_copy_text"), false, copy(message.text.clone()));
                        if is_foreign(&message.text) {
                            let label = words("lng_context_translate");
                            item("journal-translate", "menu_translate", label, false, translate(message.text.clone()));
                        }
                    }
                    None => {}
                }
                if let Some(link) = link {
                    item("journal-copy-link", "menu_copy", words("lng_context_copy_link"), false, copy(link));
                }
                let picture = self.picture_file(message).filter(|_| !message.kept);
                if let Some(path) = picture.clone() {
                    let label = words("lng_context_copy_image");
                    item("journal-copy-picture", "menu_copy", label, false, Box::new(move |this, _, cx| {
                        this.copy_picture(path.clone(), cx)
                    }));
                }
                let media = message.media.as_ref().filter(|media| media.kind != MediaKind::Sticker);
                let film = media.and_then(|media| media.clip.map(|clip| clip.file));
                let file = film.or(message.card.as_ref().map(|card| card.file)).and_then(|id| self.files.get(&id));
                if let Some(path) = picture.or(file.filter(|_| !message.kept).cloned()) {
                    let label = words("lng_context_save_file");
                    item("journal-save", "menu_download", label, false, Box::new(move |this, _, cx| {
                        this.save_as(path.clone(), cx)
                    }));
                }
            }
        }
        if items.is_empty() {
            return None;
        }
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            if let Some(log) = &mut this.log {
                log.menu = None;
            }
            cx.notify();
        });
        Some(popup(at, items, close))
    }

    /// AntiSpamMenu::AntiSpamValidator: the spam filter was wrong.
    fn report_false(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        let link = t("lng_admin_log_antispam_menu_report_toast_link");
        let done = tf("lng_admin_log_antispam_menu_report_toast", &[("link", link)]);
        let forget = move |this: &mut Self| {
            let deeds = this.log.iter_mut().flat_map(|log| log.deeds.iter_mut().flatten());
            for deed in deeds.filter(|deed| deed.gone.is_some_and(|(id, _)| id == message)) {
                deed.gone = Some((message, false));
            }
        };
        let Some(client) = self.client() else {
            forget(self);
            return self.notify_user(done, cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::report_supergroup_anti_spam_false_positive(CHANNELS - chat, message, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(_) => {
                    forget(this);
                    this.notify_user(done, cx)
                }
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }
}

fn day_row(label: &str) -> AnyElement {
    let place = div().w_full().h(px(crate::messages::floating::ROW)).pt(px(10.));
    place.flex().justify_center().items_start().child(service(label.to_string())).into_any_element()
}
