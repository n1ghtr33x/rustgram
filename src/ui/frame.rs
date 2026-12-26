//! The whole window: its columns and everything that lies over them.

use super::*;
use crate::{
    kit::anim,
    media::attach::Source,
    kit::icons::icon,
    kit::input::Copy,
    app::layout::is_single,
    telegram::model::ChatKind,
    people::profile::{NARROW, WIDE},
    kit::theme::c,
};
use gpui::{
    ClipboardItem, Context, Div, ExternalPaths, Focusable, Hsla,
    KeyDownEvent, MouseButton, Render, Window, WindowControlArea, div, px,
};
use std::time::Instant;

impl Render for Rustgram {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_search(window, cx);
        let scale = window.scale_factor();
        let now = Instant::now();
        self.dress_composer(cx);
        if self.view_is_over() {
            cx.defer_in(window, |this, window, cx| this.close_viewer(window, cx));
        }
        let single = is_single(window);
        let (left_end, mut main) = self.columns(window);
        let mut left = left_end;
        if !single {
            let state = u8::from(self.layout.collapsed);
            let moving;
            (left, moving) = self.column.step(left_end, state, !self.layout.is_dragging(), now);
            main += left_end - left;
            if moving {
                window.request_animation_frame();
            }
        }
        // Beside the chat if there is room, otherwise instead of it.
        let side_end = match &self.profile {
            None => 0.,
            Some(_) if main >= BESIDE => (main - 380.).clamp(NARROW, WIDE),
            Some(_) => main,
        };
        let state = u8::from(self.profile.is_some());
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
        let panel = self.ghosts.panel.step(self.panel.open.then_some(&()), now);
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
                .when(!single, |el| {
                    el.child(self.folders(scale, cx)).child(self.list_column(left, left_end, false, scale, cx))
                })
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
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .when(side < main, |el| {
                                    el.child(if single && self.selected.is_none() {
                                        self.list_column(main, main, true, scale, cx)
                                    } else if single {
                                        let chat = self.history(main, scale, window, cx);
                                        anim::show("page-in", anim::USUAL, chat, |el, t| {
                                            el.left(px(60. * (1. - t)))
                                        })
                                        .into_any_element()
                                    } else {
                                        self.history(main - side, scale, window, cx)
                                            .into_any_element()
                                    })
                                })
                                .when(side > 0., |el| {
                                    let peer = self.profile.as_ref().map_or(0, |p| p.peer);
                                    let profile =
                                        self.render_profile(side_end, side_end >= main, scale, cx);
                                    el.child(
                                        div()
                                            .flex_none()
                                            .w(px(side))
                                            .h_full()
                                            .overflow_hidden()
                                            .bg(c("windowBg"))
                                            .children(profile.map(|profile| {
                                                let id = ("profile-in", peer as u64);
                                                anim::show(id, anim::USUAL, profile, |el, t| {
                                                    el.opacity(t)
                                                })
                                            })),
                                    )
                                }),
                        ),
                )
                .when(!single, |el| el.relative().child(self.edge(left, cx)))
                .into_any_element(),
        };
        let composes = self.can_write() && !self.may_start();
        if !composes && self.composer.focus_handle(cx).is_focused(window) {
            window.focus(&self.root_focus, cx);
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
        let field_menu = draw!(self.field_menu, field, self.render_field_menu(cx));
        let topic_menu = draw!(self.forums.menu, topic, self.render_topic_menu(scale, cx));
        let chat_menu = draw!(self.chat_menu, chat, self.render_chat_menu(scale, cx));
        let folder_menu = draw!(self.folder_menu, folder, self.render_folder_menu(scale, cx));
        let profile_menu = draw!(self.profile_menu, profile, {
            self.profile_menu.and_then(|at| self.render_profile_menu(at, scale, cx))
        });
        let photos = {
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
                let drawer = self.render_drawer(scale, cx).children(anim::shield());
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
        let viewer = draw!(self.viewer, viewer, {
            self.render_viewer(window, cx).map(|viewer| anim::cover("viewer-in", viewer))
        });
        let story = draw!(self.story, story, {
            self.render_story(window, cx).map(|story| anim::cover("story-in", story))
        });
        let dialog = draw!(self.dialog, dialog, self.render_dialog(scale, cx).map(|dialog| {
            let dialog = dialog.children(anim::shield());
            anim::show("dialog-in", anim::QUICK, dialog, |el, t| {
                el.opacity(t).pt(px(30. * (1. - t)))
            })
        }));
        let notice = draw!(self.notice, notice, self.notice.as_ref().map(|(text, number)| {
            let toast = div()
                .max_w(px(420.))
                .px(px(16.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(c("toastBg"))
                .text_color(c("toastFg"))
                .child(text.clone());
            let line = div().absolute().left_0().right_0().flex().justify_center().child(toast);
            anim::show(("notice-in", *number as u64), anim::USUAL, line, |el, t| {
                el.opacity(t).bottom(px(64. - 16. * (1. - t)))
            })
        }));
        div()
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
                if this.chat_key(event, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                let keystroke = &event.keystroke;
                // The same key gives another letter in the Russian layout.
                if keystroke.modifiers.control && matches!(keystroke.key.as_str(), "f" | "а") {
                    if this.dialog.is_none() && this.settings.is_none() && this.photos.is_empty() {
                        this.open_finder(window, cx);
                    }
                    return;
                }
                if event.keystroke.key != "escape" {
                    return;
                }
                // One thing at a time, from the top.
                if this.take_hints()
                    || this.take_inline()
                    || this.close_room_menus()
                    || this.field_menu.take().is_some()
                    || this.send_menu.take().is_some()
                    || this.filter_menu.take().is_some()
                    || this.member_menu.take().is_some()
                    || this.thing_menu.take().is_some()
                    || this.recent.menu.take().is_some()
                    || this.albums.menu.take().is_some()
                    || this.sets.menu.take().is_some()
                    || this.forums.menu.take().is_some()
                    || this.folder_menu.take().is_some()
                {
                    cx.notify();
                } else if this.dialog.is_some() {
                    this.close_dialog(window, cx);
                } else if this.settings.is_some() {
                    this.settings_back(window, cx);
                } else if !this.articles.is_empty() {
                    this.leave_article(window, cx);
                } else if !this.photos.is_empty() {
                    this.cancel_photos(window, cx);
                } else if this.recordings.current.is_some() {
                    this.cancel_recording(cx);
                } else if this.menu.is_none()
                    && this.chat_menu.is_none()
                    && !this.chosen.ids.is_empty()
                {
                    this.chosen = Default::default();
                    cx.notify();
                } else if this.menu.is_none()
                    && this.profile_menu.is_none()
                    && this.chat_menu.is_none()
                    && this.editing.is_some()
                {
                    this.cancel_edit(cx);
                } else if this.menu.take().is_some()
                    || this.commands_open.take().is_some()
                    || this.profile_menu.take().is_some()
                    || this.chat_menu.take().is_some()
                    || std::mem::take(&mut this.drawer)
                    || std::mem::take(&mut this.panel.open)
                    || this.reply_to.take().is_some()
                    || this.profile.take().is_some()
                {
                    cx.notify();
                } else if this.finder.open {
                    this.close_finder(window, cx);
                } else if !this.recent_chats().is_empty() && this.search.read(cx).text().is_empty() {
                    this.recent = this.recent.closed();
                    window.focus(&this.root_focus, cx);
                } else if this.forums.open.take().is_some() {
                    cx.notify();
                } else {
                    this.clear_search(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if this.viewer.is_some() {
                    this.copy_shot(cx);
                } else if let Some(text) = this.selected_text() {
                    crate::app::hidden::copy(cx, ClipboardItem::new_string(text));
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let sources = paths.paths().iter().cloned().map(Source::File).collect();
                this.attach(sources, window, cx);
            }))
            // The button for recording may be released anywhere.
            .on_mouse_move(cx.listener(|this, event, _, cx| {
                this.move_record(event, cx);
                this.move_edge(event, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                this.release_record(cx);
                this.release_edge(cx);
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.release_record(cx)))
            .child(title_bar(window, scale))
            .children(self.call_strip(scale, cx))
            .children(self.room_strip(scale, cx))
            .child(body)
            .children(menu)
            .children(commands)
            .children(field_menu)
            .children(topic_menu)
            .children(chat_menu)
            .children(profile_menu)
            .children(photos)
            .children(send_menu)
            .children(self.render_filter_menu(scale, cx))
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
            .children(story)
            .children(self.call_panel(scale, cx))
            .children(self.room_panel(scale, window, cx))
            .children(self.room_menu(scale, cx))
            .children(self.invited_panel(scale, cx))
            .children(dialog)
            .children(notice)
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
