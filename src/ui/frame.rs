//! The whole window: its columns and everything that lies over them.

use super::*;
use crate::{
    kit::anim,
    app::keys::{Key, Keys, typed, typing},
    app::login::Login,
    calls::group_view::STRIP,
    media::attach::Source,
    kit::icons::icon,
    kit::input::{Copy, Paste},
    app::layout::{folders_aside, is_single},
    telegram::model::{ALL, ARCHIVE, ChatKind},
    people::profile::{NARROW, WIDE},
    kit::theme::c,
};
use gpui::{
    Animation, AnimationExt, ClipboardItem, Context, Deferred, DispatchPhase, Div, ExternalPaths, Focusable, Hsla,
    KeyDownEvent, KeyUpEvent, Keystroke, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    NavigationDirection, Render, Window, WindowControlArea, canvas, deferred, div, px,
};
use std::time::{Duration, Instant};

impl Render for Rustgram {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.room_step(window, cx);
        self.columns_step(window);
        self.follow_search(window, cx);
        self.follow_keys(window, cx);
        let scale = window.scale_factor();
        let now = Instant::now();
        self.dress_composer(cx);
        self.autoplay_look(cx);
        if self.view_is_over() {
            cx.defer_in(window, |this, window, cx| this.close_viewer(window, cx));
        }
        let single = is_single(window);
        // Whether there is a list of chats beside the chat
        let listed = !single && !self.windows.is_alone();
        let (left_end, mut main) = self.columns(window);
        let mut left = left_end;
        if listed {
            let state = u8::from(self.layout.collapsed);
            let moving;
            // mainwidget.cpp: universalDuration along easeOutCirc
            let (ms, curve) = (anim::UNIVERSAL_DURATION, anim::ease_out_circ);
            (left, moving) = self.column.step_as(left_end, state, !self.layout.is_dragging(), now, ms, curve);
            main += left_end - left;
            if moving {
                window.request_animation_frame();
            }
        }
        // Beside the chat if there is room, otherwise instead of it. The panel
        // of emoji and stickers is only there with room for both.
        let panel_beside = self.panel_step(main, window, cx);
        let side_end = match &self.profile {
            None if !panel_beside => 0.,
            _ if self.room_of_media() => main,
            _ if main >= BESIDE => self.layout.third.unwrap_or(WIDE).min(main - 380.).clamp(NARROW, WIDE),
            _ => main,
        };
        self.sections_step(self.profile.is_some() && side_end >= main, window);
        let state = u8::from(self.profile.is_some() || panel_beside);
        let (side, moving) = self.side.step(side_end, state, main >= BESIDE, now);
        if moving {
            window.request_animation_frame();
        }
        macro_rules! draw {
            ($field:expr, $ghost:ident, $draw:expr) => {{
                let last = self.ghosts.$ghost.step($field.as_ref(), now);
                let seen = last.as_ref().map(|(_, seen)| *seen);
                if let Some((last, _)) = last {
                    window.request_animation_frame();
                    $field = Some(last);
                }
                let drawn = anim::with_seen(seen, || $draw);
                if seen.is_some() {
                    $field = None;
                }
                drawn
            }};
        }
        let panel = self.ghosts.panel.step_for(self.panel.open.then_some(&()), now, anim::FADE_WRAP_DURATION);
        self.panel_seen = panel.map(|(_, seen)| seen);
        if self.panel_seen.is_some() {
            window.request_animation_frame();
        }
        let body = match &self.login {
            Some(_) => self.render_login(window, cx).into_any_element(),
            None => div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(folders_aside(), |el| el.child(self.folders(scale, cx)))
                .when(listed, |el| el.child(self.list_column(left, left_end, false, scale, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(anim::fold(
                            "player-in",
                            35., // mediaPlayerHeight
                            c("mediaPlayerBg"),
                            self.player_bar(main, scale, cx),
                        ))
                        .child(anim::fold("export-in", crate::export::BAR, c("mediaPlayerBg"), self.export_bar(main, cx)))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .when(side < main, |el| {
                                    let chat = if single && self.selected.is_none() {
                                        self.list_column(main, main, true, scale, cx)
                                    } else {
                                        self.history(main - side, scale, window, cx).into_any_element()
                                    };
                                    el.child(self.sections_draw(chat))
                                })
                                .when(side > 0., |el| {
                                    let peer = self.profile.as_ref().map_or(0, |p| p.peer);
                                    let covers = side_end >= main;
                                    let profile = self.render_profile(side_end, covers, scale, cx).map(|profile| {
                                        match &self.sections.profile.slide {
                                            Some(slide) => slide.draw(None, profile),
                                            None => profile,
                                        }
                                    });
                                    let column = div().flex_none().w(px(side)).h_full().overflow_hidden().bg(c("windowBg"));
                                    let panel = self.panel_column(panel_beside, side.max(NARROW), scale, window, cx);
                                    match profile {
                                        Some(profile) if covers => el.child(self.sections_draw(profile)),
                                        profile => el.child(column.children(panel).children(profile.map(|profile| {
                                            let id = ("profile-in", peer as u64);
                                            anim::show(id, anim::USUAL, profile, |el, t| el.opacity(t))
                                        }))),
                                    }
                                }),
                        ),
                )
                .when(listed, |el| el.relative().child(self.edge(left, cx)))
                .when(side_end > 0. && side_end < main, |el| el.relative().child(self.edge_third(side, cx)))
                .into_any_element(),
        };
        // A profile over the chat takes the keys from the field under it.
        let hides = self.profile.is_some() && side_end >= main;
        let composes = self.can_write() && !self.may_start() && !hides;
        let field = self.composer.focus_handle(cx);
        if !composes && field.is_focused(window) {
            window.focus(&self.root_focus, cx);
        }
        let hid = std::mem::replace(&mut self.sections.hides, hides);
        if hid && composes && self.root_focus.is_focused(window) {
            window.focus(&field, cx);
        }
        let menu = draw!(self.menu, menu, self.menu.as_ref().map(|menu| {
            message_menu(
                menu,
                self.selected.and_then(|id| self.chat(id)).map_or(ChatKind::Private, |chat| chat.kind),
                self.can_write(),
                self.message_file(&menu.message),
                self.picture_file(&menu.message),
                scale,
                cx,
            )
        }));
        let member_menu =
            draw!(self.member_menu, member, self.render_member_menu(scale, cx));
        let send_menu = draw!(self.send_menu, send, self.render_send_menu(scale, cx));
        let commands = draw!(self.commands_open, commands, self.commands_menu(cx));
        let topic_menu = draw!(self.forums.menu, topic, self.render_topic_menu(scale, cx));
        let chat_menu = draw!(self.chat_menu, chat, self.render_chat_menu(scale, cx));
        let folder_menu = draw!(self.folder_menu, folder, self.render_folder_menu(scale, cx));
        let profile_menu = draw!(self.profile_menu, profile, {
            self.profile_menu.and_then(|at| self.render_profile_menu(at, scale, cx))
        });
        self.star_price_falls(cx);
        let mut photos = {
            let current = Some(&self.photos).filter(|photos| !photos.is_empty());
            let last = self.ghosts.photos.step(current, now);
            let seen = last.as_ref().map(|(_, seen)| *seen);
            if let Some((last, _)) = last {
                window.request_animation_frame();
                self.photos = last;
            }
            let drawn = (!self.photos.is_empty()).then(|| {
                anim::with_seen(seen, || {
                    let photos = self.render_photo_box(scale, cx).children(anim::shield());
                    anim::show("photos-in", anim::QUICK, photos, |el, t| {
                        el.opacity(t).pt(px(30. * (1. - t)))
                    })
                })
            });
            if seen.is_some() {
                self.photos.clear();
            }
            drawn
        };
        let drawer = self.ghosts.drawer.step(self.drawer.then_some(&()), now);
        let drawer_seen = drawer.map(|(_, seen)| seen);
        if drawer_seen.is_some() {
            window.request_animation_frame();
        }
        let drawer = ((self.drawer || drawer_seen.is_some()) && self.login.is_none()).then(|| {
            anim::with_seen(drawer_seen, || {
                let too_large = crate::kit::scale::too_large(window, cx);
                let drawer = self.render_drawer(too_large, scale, cx).children(anim::shield());
                anim::show("drawer-in", anim::USUAL, drawer, |el, t| {
                    // The menu slides in from the left while the shade darkens.
                    el.bg(c("layerBg").opacity(t)).left(px(-274. * (1. - t)))
                })
            })
        });
        let article = self.render_article(window, scale, cx).map(|article| {
            anim::show("article-in", anim::QUICK, article, |el, t| el.opacity(t))
        });
        let settings = draw!(self.settings, settings, {
            self.render_settings(window, scale, cx).map(|settings| {
                let settings = settings.children(anim::shield());
                anim::show("settings-in", anim::QUICK, settings, |el, t| el.opacity(t))
            })
        });
        let viewer = if self.windows.viewer.is_some() {
            // It is drawn there, and nothing of it leaves this window.
            self.ghosts.viewer = Default::default();
            self.render_viewer(window, cx)
        } else {
            draw!(self.viewer, viewer, {
                self.render_viewer(window, cx).map(|viewer| anim::cover("viewer-in", viewer).into_any_element())
            })
        };
        let story = draw!(self.story, story, {
            self.render_story(window, cx).map(|story| anim::cover("story-in", story))
        });
        // What a call asks and tells is in its window.
        let asks = self.call_asks();
        let dialog = if asks { None } else { self.render_boxes(scale, now, window, cx) };
        // A sticker that is held in a box. The panel draws its own.
        let look = dialog.is_some().then(|| self.panel_look_layer(window)).flatten();
        let told = asks || self.windows.told.is_some() && self.windows.told == self.notice_number();
        let notice = if told { None } else { self.render_notice() };
        // What the picture of a section that leaves would have in it
        let above = dialog.is_some() || viewer.is_some() || story.is_some() || folder_menu.is_some();
        let covered = above
            || [menu.is_some(), commands.is_some(), topic_menu.is_some(), chat_menu.is_some(), profile_menu.is_some()].contains(&true)
            || [photos.is_some(), send_menu.is_some(), member_menu.is_some(), drawer.is_some(), self.has_corner_menu()].contains(&true)
            || article.is_some()
            || settings.is_some();
        let strip = self.call_strip(scale, cx);
        // Under the title and the strips of the calls
        let waves = self.room_waves(title_height() + STRIP * if strip.is_some() { 2. } else { 1. }, cx);
        let frame = div()
            .track_focus(&self.root_focus)
            .size_full()
            .flex()
            .flex_col()
            .font_family(FONT)
            .text_size(px(13.))
            .line_height(px(LINE))
            .text_color(c("windowFg"))
            .bg(c("chatBg"))
            .relative()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.story_key(event, window, cx) || this.viewer_key(event, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                let keystroke = &event.keystroke;
                let held = keystroke.modifiers;
                // Keys with Ctrl or Alt are rows of the table in `app/keys.rs`.
                if held.control || held.alt || held.platform {
                    return;
                }
                if keystroke.key == "escape" {
                    this.key_escape(window, cx);
                } else if this.window_key(&keystroke.key, held.shift, window, cx)
                    || this.key_type_away(keystroke, window, cx)
                {
                    cx.stop_propagation();
                } else if keystroke.key_char.as_deref() == Some("?") && !typing(window) {
                    // HandleKeysLegendHotkey looks at the sign that the press
                    // writes and not at its key, so this is the one key that
                    // is not told by its place: in the Russian layout it is
                    // Shift+7. A text field keeps its question mark, also the
                    // field that the sign has just been sent to, and a key
                    // that is held does not open and close it again.
                    if !event.is_held {
                        this.toggle_legend(cx);
                    }
                    cx.stop_propagation();
                }
            }))
            // A key that is held does most commands only once.
            .on_key_up(cx.listener(|_, _: &KeyUpEvent, _, cx| Keys::released(cx)))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                Keys::released(cx);
                // Ctrl is let go: the switcher opens the chat that it is at.
                if !event.modifiers.control {
                    this.switcher_release(window, cx);
                }
            }))
            // The keys of `app/keys.rs` come here before the listener above.
            .on_action(cx.listener(|this, key: &Key, window, cx| {
                if !this.run(&key.0, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if this.viewer_covers() {
                    this.copy_shot(cx);
                } else if this.proxies_key(false, cx) {
                } else if !this.chosen.ids.is_empty() {
                    // copySelectedText: the chosen messages are copied whole.
                    this.copy_chosen(cx);
                } else if let Some(text) = this.selected_text() {
                    // The words may be of another chat than the open one.
                    let (chat, message) = this.selecting.borrow().key();
                    if this.is_kept_in(chat, message) {
                        return this.tell_kept(cx);
                    }
                    crate::app::hidden::copy(cx, ClipboardItem::new_string(text));
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, window, cx| this.key_paste_away(window, cx)))
            // More files for the box that is open. A chat has its own places for them.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if this.photos.is_empty() {
                    return cx.notify();
                }
                let sources = paths.paths().iter().cloned().map(Source::File).collect();
                this.attach(sources, window, cx);
            }))
            // What a click opens belongs to this window.
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                Keys::turn_to(window, cx);
                this.windows.asks &= this.dialog.is_some();
            }))
            // The button for recording may be released anywhere.
            .on_mouse_move(cx.listener(|this, event, window, cx| {
                this.move_record(event, cx);
                this.move_edge(event, window, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                this.release_record(cx);
                this.release_edge(cx);
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.release_record(cx)))
            .child(self.mouse_back(cx))
            .children((title_height() > 0.).then(|| title_bar(window, scale)))
            .children(strip)
            .children(self.room_strip(scale, cx))
            .child(body)
            .children(waves)
            .child(self.round_float(cx))
            .children(menu)
            .children(commands)
            .children(topic_menu)
            .children(chat_menu)
            .children(profile_menu)
            .children(photos.take_if(|_| self.story.is_none()))
            .children(send_menu)
            .children(self.render_filter_menu(scale, cx))
            .children(self.ad_menu(scale, cx))
            .children(self.suggest_menu(scale, cx))
            .children(member_menu)
            .children(self.render_thing_menu(scale, cx))
            .children(self.render_frequent_menu(scale, cx))
            .children(self.render_story_menu(scale, cx))
            .children(drawer)
            .children(article)
            .children(settings)
            .children(folder_menu)
            .children(self.render_set_menu(scale, cx))
            .children(viewer)
            .children(self.once_layer(window, cx))
            .children(story)
            // What answers a story lies over it.
            .children(photos)
            .children(self.invited_panel(scale, cx))
            .children(dialog)
            .children(self.face_menu(scale, cx))
            .children(self.card_menu(scale, cx))
            .children(self.programs_menu(scale, cx))
            // That of a photo to be sent is drawn with its box.
            .children(if self.photos.is_empty() { self.editor_layer() } else { None })
            .children(look)
            .children(self.render_legend(window, scale, cx))
            .children(self.render_switcher(window, scale, cx))
            .children(notice)
            .children(self.star_undo_toast(cx).filter(|_| !above));
        self.sections.covered = (covered, above);
        // Only now is it known whether the frame has a menu.
        self.key_leave_menu(window, cx);
        frame
    }
}

impl Rustgram {
    /// Esc closes one thing at a time, from the top.
    pub fn key_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search.focus_handle(cx).is_focused(window);
        crate::app::carry_out::forget();
        if self.faces.shut()
            || self.card_menu_shut()
            || self.programs_shut(cx)
            || self.menu_back()
            || self.chips_key("escape", window, cx)
            || self.take_hints()
            || self.take_inline()
            || self.close_room_menus()
            || self.close_corner_menu()
            || self.send_menu.take().is_some()
            || self.filter_menu.take().is_some()
            || self.member_menu.take().is_some()
            || self.thing_menu.take().is_some()
            || self.recent.menu.take().is_some()
            || self.albums.menu.take().is_some()
            || self.sets.menu.take().is_some()
            || self.gifts.menu.take().is_some()
            || self.business.bars.menu.take().is_some()
            || self.panel_escape(window, cx)
            || self.forums.menu.take().is_some()
            || self.folder_menu.take().is_some()
            || self.account_menu.take().is_some()
            || self.chat_list.archive_menu.take().is_some()
            || self.when_shut()
            || self.close_shortcut_menu(cx)
            || self.close_legend(cx)
        {
            cx.notify();
        } else if self.photos.is_empty() && self.editor_back(window, cx) {
            // The editor of a story lies over its box.
        } else if self.dialog.is_some() {
            // PeerListBox::keyPressEvent: Esc first empties the field that
            // filters the list.
            if !self.clear_dialog_query(cx) && !self.manage_escape(window, cx) && !self.checkout_escape(window, cx) {
                self.close_dialog(window, cx);
            }
        } else if self.settings.is_some() {
            // That of an exception of the notifications
            match self.chat_menu.take() {
                Some(_) => cx.notify(),
                None => self.settings_back(window, cx),
            }
        } else if !self.articles.is_empty() {
            if !self.article_found_shut(window, cx) {
                self.leave_article(window, cx);
            }
        } else if !self.photos.is_empty() {
            if !self.editor_back(window, cx) {
                self.cancel_photos(window, cx);
            }
        } else if self.login.is_some() {
            // intro_widget.cpp: a step back, from every step.
            self.intro_back(cx);
        } else if self.recordings.current.is_some() {
            self.record_escape(window, cx);
        } else if self.menu.is_none()
            && self.chat_menu.is_none()
            && !self.chosen.ids.is_empty()
        {
            self.chosen = Default::default();
            cx.notify();
        } else if self.menu.is_none()
            && self.profile_menu.is_none()
            && self.chat_menu.is_none()
            && self.editing.is_some()
        {
            // EditTextChanged: what was changed is not thrown away unasked.
            let written = self.composer.read(cx).text();
            match self.editing.as_ref().is_some_and(|message| message.text != written) {
                true => self.ask(Dialog::CancelEdit, window, cx),
                false => self.cancel_edit(cx),
            }
        } else if self.menu.take().is_some()
            || self.commands_open.take().is_some()
            || self.profile_menu.take().is_some()
            || self.chat_menu.take().is_some()
            || std::mem::take(&mut self.drawer)
            || std::mem::take(&mut self.panel.open)
            || self.reply_to.take().is_some()
            || self.suggest_escape(window, cx)
            || self.profile_back()
        {
            cx.notify();
        } else if self.finder.open {
            self.close_finder(window, cx);
        } else if !self.recent_chats().is_empty() && self.search.read(cx).text().is_empty() {
            self.recent = self.recent.closed();
            window.focus(&self.root_focus, cx);
        } else if self.clear_search(cx) {
            // Widget::escape of dialogs_widget.cpp: the search goes first.
        } else if self.selected.is_some() && !search {
            // HistoryWidget::escape: with nothing else to close, the chat.
            // From the comments it is the way back to their post.
            self.go_back(window, cx);
            if self.selected.is_none() {
                window.focus(&self.root_focus, cx);
            }
        } else if self.forums.open.take().is_some() {
            cx.notify();
        } else if self.folder == ARCHIVE {
            self.folder = ALL;
            cx.notify();
        } else if self.selected.is_some() {
            // dialogsCancelled: back to the open chat.
            let field = if self.can_write() { self.composer.focus_handle(cx) } else { self.root_focus.clone() };
            window.focus(&field, cx);
        } else if let Some(first) = self.folders.first().map(|folder| folder.id).filter(|id| *id != self.folder) {
            self.folder = first;
            cx.notify();
        }
    }

    /// The key that leads back: out of what lies over the chats, and then
    /// out of the chat. Returns whether there was a way back.
    pub fn key_step_out(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if menu_shown(window, cx) || self.keys_covered(cx) {
            self.key_escape(window, cx);
        } else if self.profile_back() {
            cx.notify();
        } else if self.selected.is_some() {
            self.go_back(window, cx);
        } else {
            return false;
        }
        true
    }

    fn mouse_step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A profile that has a column of its own has no part in this.
        let over = self.profile.as_ref().filter(|_| self.columns(window).1 < BESIDE);
        let (stacked, chat) = (self.sections.root(), self.selected);
        let root = stacked.or(chat).or(over.map(|profile| profile.peer));
        let archived = |id| self.chat(id).is_some_and(|chat| chat.lists.contains_key(&ARCHIVE));
        let listed = !is_single(window) || chat.is_none() && over.is_none();
        match behind(
            over.is_some_and(|profile| profile.section.is_some()),
            self.forums.open,
            self.folder == ARCHIVE && listed,
            stacked.is_some() || over.is_some() && chat.is_some(),
            root.map(|id| (id, archived(id))),
        ) {
            Behind::Forum => self.forums.open = None,
            Behind::Archive => self.folder = ALL,
            Behind::Section => drop(self.profile_back()),
            Behind::Chat if over.is_some() => drop(self.profile_back()),
            Behind::Chat if chat.is_some() => self.go_back(window, cx),
            Behind::Chat => {}
        }
    }

    /// The button of the mouse that leads back, wherever the pointer is:
    /// eventFilter of mainwidget.cpp.
    fn mouse_back(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Navigate(NavigationDirection::Back) {
                        return;
                    }
                    cx.stop_propagation();
                    this.update(cx, |this, cx| {
                        if this.viewer_covers() {
                            this.close_viewer(window, cx);
                        } else if this.story.is_some() {
                            this.close_story(window, cx);
                        } else if this.search.focus_handle(cx).is_focused(window) && !this.keys_covered(cx) && this.clear_search(cx) {
                            // cancelSearchByMouseBack
                            cx.notify();
                        } else if menu_shown(window, cx) || this.keys_covered(cx) {
                            // closeLayerByBackButton
                            this.key_escape(window, cx);
                        } else {
                            this.mouse_step_back(window, cx);
                        }
                        cx.notify();
                    });
                });
            },
        )
    }

    /// The field that is meant while nothing has the focus: the message, or
    /// without a chat the search
    fn field_away(&self, window: &Window) -> Option<Entity<TextInput>> {
        match self.selected {
            // The narrow list has no field.
            None => (!self.layout.collapsed || is_single(window)).then(|| self.search.clone()),
            Some(_) if self.log_shown().is_some() => None,
            // A profile over the chat hides the field too.
            Some(_) => (self.can_write() && !self.may_start() && !self.sections.hides).then(|| self.composer.clone()),
        }
    }

    /// A letter that is typed while nothing has the focus goes to `field_away`.
    fn key_type_away(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(text) = typed(keystroke) else { return false };
        // While something is recorded, the bar of the recording stands in
        // the place of the field.
        let busy = self.recordings.current.is_some() || self.keys_covered(cx);
        if !self.root_focus.is_focused(window) || busy {
            return false;
        }
        let Some(field) = self.field_away(window) else { return false };
        window.focus(&field.focus_handle(cx), cx);
        // redirectKeyToSearch: the space bar leads to the search and writes nothing.
        if self.selected.is_some() || text != " " {
            field.update(cx, |field, cx| field.insert(text, window, cx));
        }
        true
    }

    /// Ctrl+V while nothing has the focus pastes where a letter would go.
    fn key_paste_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.proxies_key(true, cx) {
            return;
        }
        let busy = self.recordings.current.is_some() || menu_shown(window, cx) || self.keys_covered(cx);
        let nowhere = !self.root_focus.is_focused(window) || busy;
        let Some(field) = self.field_away(window).filter(|_| !nowhere) else { return cx.propagate() };
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.paste(window, cx));
    }

    /// Keys of the settings and of the pages for signing in: Tab and the
    /// arrows go from one row or button to the next, and GPUI presses the one
    /// with the focus when Enter or the space bar goes up.
    pub fn page_key(&mut self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let writing = typing(window);
        // The keys stay among the rows of the settings, or in a box that they
        // have opened: what lies under it has stops too. A page for signing in
        // has the window to itself.
        let page = self.media_box_focus(window).or_else(|| self.settings.is_some().then(|| page_focus(cx)));
        let line = crate::kit::scroll::stop_step(key, window).filter(|_| page.is_some() && !writing);
        let steps = match key {
            _ if line.is_some() => line.unwrap_or_default(),
            "tab" if shift => -1,
            "tab" => 1,
            // From the field that looks through a page they go to its rows:
            // ForwardListNavigation. What comes here the field has no use for.
            "down" | "pagedown" if writing && page.is_some() => 1,
            "up" | "pageup" if writing && page.is_some() => -1,
            // In a field the arrows belong to its text.
            _ if writing => return false,
            // Rows::keyPressEvent of language_box.cpp
            "home" | "end" if let Some(page) = &page => {
                window.focus(page, cx);
                step_focus(key == "home", page, window, cx);
                cx.notify();
                return true;
            }
            "down" => 1,
            "up" => -1,
            // kPageSkip of settings_key_navigation.cpp
            "pagedown" => 5,
            "pageup" => -5,
            // intro_widget.cpp: Enter and the space bar go on to the next step.
            "enter" | "space" if self.root_focus.is_focused(window) => {
                match &self.login {
                    // The main button of the step, of the cover too.
                    Some(Login::Qr(_) | Login::Entry(_) | Login::Password { .. }) => self.intro_next(window, cx),
                    Some(Login::NeedConfig(_)) => self.connect(cx),
                    _ => return false,
                }
                return true;
            }
            _ => return false,
        };
        for _ in 0..i32::abs(steps) {
            let before = window.focused(cx);
            match &page {
                Some(page) => {
                    let past = step_focus(steps > 0, page, window, cx);
                    let before = before.filter(|before| past && key.starts_with("page") && page.contains(before, window));
                    // A whole page of rows ends at the last one: KeyNavigation::select.
                    if let Some(before) = before {
                        window.focus(&before, cx);
                        break;
                    }
                }
                None if steps > 0 => window.focus_next(cx),
                None => window.focus_prev(cx),
            }
        }
        cx.notify();
        true
    }
}

/// What the button of the mouse leads out of
#[derive(Debug, PartialEq)]
enum Behind {
    Section,
    Forum,
    Archive,
    Chat,
}

/// handleHistoryBack of mainwidget.cpp. `section` tells of one inside of a
/// profile, `forum` and `archive` of what the list shows, `stacked` of a chat
/// under the open one. `root` is the lowest chat, and whether it is archived.
fn behind(section: bool, forum: Option<i64>, archive: bool, stacked: bool, root: Option<(i64, bool)>) -> Behind {
    if section {
        Behind::Section
    } else if forum.is_some() && !stacked && root.map(|(id, _)| id) != forum {
        Behind::Forum
    } else if archive && !root.is_some_and(|(_, archived)| archived) {
        Behind::Archive
    } else {
        Behind::Chat
    }
}

impl Rustgram {
    pub fn notice_number(&self) -> Option<u64> {
        self.notice.as_ref().map(|(_, number, _)| *number)
    }

    /// toast.cpp: in the middle of the window, where it only fades in and
    /// out. It times itself.
    pub fn render_notice(&self) -> Option<Deferred> {
        let (text, number, since) = self.notice.as_ref()?;
        // durationFadeIn, what is left of kDefaultDuration after it, durationFadeOut
        let (come, go) = (anim::span(200), anim::span(1000));
        let stay = Duration::from_millis(1500).saturating_sub(come).max(Duration::from_millis(1));
        // The window of a call would begin anew with what was told long ago.
        let begun = since.get().unwrap_or_else(Instant::now);
        since.set(Some(begun));
        if begun.elapsed() > come + stay + go {
            return None;
        }
        // defaultMultilineToast
        let toast = div()
            .min_w(px(160.))
            .max_w(px(360.))
            .px(px(19.))
            .pt(px(13.))
            .pb(px(12.))
            .rounded(px(8.))
            .bg(c("toastBg"))
            .text_color(c("toastFg"))
            .child(text.clone());
        let line = div().absolute().inset_0().top(px(title_height())).flex().items_center().justify_center();
        let steps = vec![Animation::new(come), Animation::new(stay).with_steps(1), Animation::new(go)];
        let shown = line.child(toast).with_animations(("notice-in", *number), steps, |el, step, t| {
            el.opacity(match step {
                0 => t,
                1 => 1.,
                _ => 1. - t,
            })
        });
        // Above the menus and the date that floats over the messages
        Some(deferred(shown).with_priority(3))
    }
}

pub fn title_bar(window: &Window, scale: f32) -> Div {
    let active = window.is_window_active();
    let (bg, fg) = if active {
        (c("titleBgActive"), c("titleButtonFgActive"))
    } else {
        (c("titleBg"), c("titleButtonFg"))
    };
    let button = |id: &'static str, area, over: Hsla| {
        let name = match id {
            "min" => "title_button_minimize",
            "max" if window.is_maximized() => "title_button_restore",
            "max" => "title_button_maximize",
            _ => "title_button_close",
        };
        div()
            .id(id)
            .w(px(36.)) // windowTitleButtonWidth
            .h(px(TITLE))
            .hover(move |s| s.bg(over))
            .window_control_area(area)
            .child(icon(name, fg, scale))
    };
    div()
        .flex_none()
        .flex()
        .h(px(TITLE))
        .w_full()
        .bg(bg)
        .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
        .child(button("min", WindowControlArea::Min, c("titleButtonBgActiveOver")))
        .child(button("max", WindowControlArea::Max, c("titleButtonBgActiveOver")))
        .child(button("close", WindowControlArea::Close, c("titleButtonCloseBgActiveOver")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_of_the_mouse_leads_out_of_the_nearest() {
        let (usual, kept) = (Some((1, false)), Some((2, true)));
        assert_eq!(behind(true, Some(3), true, false, usual), Behind::Section);
        // The list of topics goes before a chat from elsewhere, not before
        // its own topic, and not while there are chats under the open one.
        assert_eq!(behind(false, Some(3), false, false, usual), Behind::Forum);
        assert_eq!(behind(false, Some(3), false, false, None), Behind::Forum);
        assert_eq!(behind(false, Some(3), false, false, Some((3, false))), Behind::Chat);
        assert_eq!(behind(false, Some(3), false, true, usual), Behind::Chat);
        // The archive goes before a chat that is not in it.
        assert_eq!(behind(false, None, true, false, usual), Behind::Archive);
        assert_eq!(behind(false, None, true, false, None), Behind::Archive);
        assert_eq!(behind(false, None, true, true, kept), Behind::Chat);
        assert_eq!(behind(false, None, false, false, usual), Behind::Chat);
    }
}
