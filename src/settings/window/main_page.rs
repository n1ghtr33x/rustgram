//! The first page, chats, folders, and the frame around every page.

use super::*;
use crate::{
    chats::{archive, swipe::Goal},
    kit::anim,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    media::viewer::Shot,
    telegram::model,
    kit::theme::c,
    ui::{Rustgram, title_height, active_button, avatar, menu_item, popup},
};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString,
    Window, canvas, div, px,
};
use tdlib_rs::{enums::ChatPhotos, functions};

/// infoLayerTopBarHeight
const BAR: f32 = 56.;

impl Rustgram {
    pub fn render_settings(
        &self,
        window: &Window,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let settings = self.settings.as_ref()?;
        let page = settings.page;
        let scroll = settings.scrolls.get(&page).cloned().unwrap_or_default();
        begin_page(&scroll);
        let body = match page {
            Page::Business(Area::Reply(_)) => self.business_reply_page(window, cx),
            _ => self.settings_body(page, settings, scale, cx),
        };
        let field = match page {
            Page::Search => settings.find.clone(),
            Page::Interface | Page::TranslateTo | Page::TranslateSkip | Page::Palette => settings.narrow.clone(),
            _ => None,
        };
        let field = field.map(|field| self.search_field(field, scale, cx));
        let field_height = if field.is_some() { search::FIELD } else { 0. };
        let (footer_height, footer) = self.business_footer(page, cx).unzip();
        // infoLayerTopBarBack, infoLayerTopBarClose
        let button = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .size(px(40.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(icon(name, c("menuIconFg"), scale))
        };
        let area = window.viewport_size();
        // Info::LayerWidget: MinimalSupportedWidth, and MaxVisibleSize for how
        // far the layer stays away from the edges.
        let whole = area.width.as_f32() < 324. + 2. * 48.;
        let high = area.height.as_f32() - title_height();
        let top = (high / 24.).clamp(20., 40.);
        let room = high - 2. * top;
        settings.layer.window.set(high);
        // infoLayerTopBarHeight, the page, and boxRadius under it
        let full = BAR + field_height + settings.layer.content.get() + footer_height.unwrap_or(8.);
        let passed = -scroll.offset().y.as_f32();
        // scrollTillBottom: the layer goes on to the edge of the window until
        // the end of the page is near.
        let more = if whole { 0. } else { (full - room - passed).clamp(0., top) };
        let layer = settings.layer.clone();
        let bar = div()
            .relative()
            .flex_none()
            .h(px(BAR))
            .flex()
            .items_center()
            .pl(px(if page == Page::Main { 24. } else { 6. }))
            .pr(px(8.))
            .when(page != Page::Main, |el| {
                el.child(button("settings-back", "info_back").mr(px(14.)).on_click(cx.listener(
                    |this, _, window, cx| this.settings_back(window, cx),
                )))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.)) // boxTitleFont
                    // The usual line is for smaller letters and cuts the ends of these off.
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.business_reply_title().unwrap_or_else(|| page.title().into())),
            )
            .when(page == Page::Main && self.login.is_none(), |el| {
                el.child(button("settings-search", "top_bar_search").on_click(cx.listener(
                    |this, _, window, cx| this.turn_to(Page::Search, window, cx),
                )))
                .child(button("settings-menu", "title_menu_dots").on_click(cx.listener(
                    |this, event: &ClickEvent, _, cx| {
                        let menu = Some((event.position(), Menu::Main));
                        this.change_settings(|settings| settings.menu = menu, cx)
                    },
                )))
            })
            .when(self.business_reply_dots(), |el| {
                el.child(button("business-reply-dots", "title_menu_dots").on_click(cx.listener(
                    |this, event: &ClickEvent, _, cx| {
                        this.business_menu_at(crate::business::Menu::Reply, event.position(), cx)
                    },
                )))
            })
            .child(button("settings-close", "info_close").on_click(cx.listener(
                |this, _, window, cx| this.close_settings(window, cx),
            )))
            // _topShadow is there only above a page that is scrolled.
            .child(anim::follow(
                "settings-shadow",
                [if passed > 0. { 1. } else { 0. }],
                anim::FADE_WRAP_DURATION,
                div().absolute().bottom_0().left_0().w_full().h(px(1.)).bg(c("shadowFg")),
                |el, [seen]| el.opacity(seen),
            ));
        let content = canvas(
            move |area, window, _| {
                if layer.content.replace(area.size.height.as_f32()) != area.size.height.as_f32() {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| (),
        );
        let list = div()
            .id(SharedString::from(format!("settings-{page:?}")))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(body)
                    .child(content.absolute().top_0().left_0().size_full()),
            )
            // The page can be scrolled as far as when the layer is not so high.
            .child(div().h(px(more)))
            .child(crate::kit::scroll::bar(&scroll));
        let body = div()
            // Tab and the arrows stay among the rows of the page; a click
            // gives this focus nothing.
            .track_focus(&crate::ui::page_focus(cx))
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(field)
            .child(div().flex_1().min_h_0().child(list))
            .children(footer);
        let body = match &self.sections.settings.slide {
            Some(slide) => slide.draw((!whole).then(|| settings.layer.before.get()), body),
            None => body,
        };
        let layer = settings.layer.clone();
        let panel = div()
            .relative()
            .overflow_hidden()
            .bg(c("windowBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body)
            .child(self.swipe_area("settings", Goal::Back, true, cx))
            .children(self.settings_menu(settings, scale, cx))
            .child(
                canvas(move |area, _, _| layer.shown.set(area.size.height.as_f32()), |_, _, _, _| ())
                    .absolute()
                    .size_full(),
            );
        let panel = match whole {
            true => panel.size_full().into_any_element(),
            // Nothing is known of the page before it is drawn for the first time.
            false if settings.layer.content.get() == 0. => panel.w(px(WIDTH)).h(px(room)).into_any_element(),
            // _heightAnimation
            false => anim::follow("settings-height", [full], anim::SLIDE_DURATION, panel, move |el, [full]| {
                el.w(px(WIDTH)).h(px(full.min(room) + more)).rounded_t(px(8.)).when(more < top, |el| el.rounded_b(px(8.)))
            })
            .into_any_element(),
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .bg(c("layerBg"))
                .pt(px(if whole { title_height() } else { title_height() + top }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
                )
                .child(panel),
        )
    }

    pub fn settings_body(
        &self,
        page: Page,
        settings: &Settings,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match page {
            Page::Main => self.main_page(scale, cx),
            Page::Account => self.account_page(settings, cx),
            Page::Notifications => self.notifications_page(settings, scale, cx),
            Page::Kind(kind) => self.kind_page(settings, KINDS[kind as usize], cx),
            Page::Apart => self.apart_page(settings, cx),
            Page::Downloads => self.downloads_page(settings, scale, cx),
            Page::Privacy => self.privacy_page(settings, cx),
            Page::Rule(private) => self.rule_page(settings, private, scale, cx),
            Page::Messages => self.messages_page(settings, scale, cx),
            Page::Timer => self.timer_page(settings, cx),
            Page::Blocked => self.blocked_page(settings, cx),
            Page::Sessions => self.sessions_page(settings, cx),
            Page::Sites => self.sites_page(settings, cx),
            Page::Password => self.password_page(settings, cx),
            Page::Passkeys => self.passkeys_page(scale, cx),
            Page::Code => self.code_page(cx),
            Page::Chats => self.chats_page(scale, cx),
            Page::Stickers => self.stickers_page(cx),
            Page::Data => self.data_page(settings, cx),
            Page::Folders => self.folders_page(scale, cx),
            Page::System => self.system_page(settings.autostart, cx),
            Page::Quick => self.quick_page(scale, cx),
            Page::Palette => self.palette_page(scale, cx),
            Page::Language => self.language_page(cx),
            Page::Interface => self.interface_page(scale, cx),
            Page::TranslateTo => self.tongues_page(false, cx),
            Page::TranslateSkip => self.tongues_page(true, cx),
            Page::Shortcuts => self.shortcuts_page(scale, cx),
            Page::Stars { ton } => self.star_page(ton, cx),
            Page::Premium => self.premium_rows(cx),
            Page::Business(area) => self.business_rows(area, cx),
            Page::Search => self.search_page(scale, cx),
        }
    }

    /// The menu under the three dots of settings_main.cpp, and the small ones
    /// of the right button
    fn settings_menu(&self, settings: &Settings, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, menu) = settings.menu.clone()?;
        let shut = |this: &mut Self| _ = this.settings.as_mut().and_then(|settings| settings.menu.take());
        let mut items = Vec::new();
        match menu {
            Menu::Main => {
                // A test takes every name in such a call for the name of an icon.
                let (add, edit, leave) =
                    (t("lng_menu_add_account"), t("lng_settings_information"), t("lng_settings_logout"));
                items.push(menu_item("settings-add", "menu_add", add, scale).on_click(cx.listener(
                    move |this, _, _, cx| {
                        shut(this);
                        cx.emit(crate::app::accounts::Ask::Add);
                        cx.notify();
                    },
                )));
                items.push(menu_item("settings-edit", "menu_edit", edit, scale).on_click(cx.listener(
                    |this, _, window, cx| this.turn_to(Page::Account, window, cx),
                )));
                items.push(
                    menu_item("settings-leave", "menu_leave", leave, scale)
                        .text_color(c("attentionButtonFg"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            shut(this);
                            this.ask(Dialog::LogOut, window, cx)
                        })),
                );
            }
            Menu::Copy(label, text) => {
                items.push(menu_item("settings-copy", "menu_copy", label, scale).on_click(cx.listener(
                    move |this, _, _, cx| {
                        shut(this);
                        this.copy_text(text.clone(), cx)
                    },
                )));
            }
            Menu::Business(menu) => items = self.business_menu(&menu, scale, cx),
            Menu::Found { link, recent } => {
                let (copy, forget) = (t("lng_context_copy_link"), t("lng_recent_remove"));
                items.extend(link.map(|link| {
                    menu_item("found-copy", "menu_link", copy, scale).on_click(cx.listener(move |this, _, _, cx| {
                        shut(this);
                        crate::app::hidden::copy(cx, ClipboardItem::new_string(link.clone()));
                        this.notify_user(t("lng_channel_public_link_copied").into(), cx);
                    }))
                }));
                items.extend(recent.map(|id| {
                    menu_item("found-forget", "menu_delete", forget, scale).on_click(cx.listener(move |this, _, _, cx| {
                        shut(this);
                        this.change_layout(|layout| layout.recent_settings.retain(|other| *other != *id), cx);
                    }))
                }));
            }
        }
        let close = cx.listener(move |this, _: &MouseDownEvent, _, cx| {
            shut(this);
            cx.notify();
        });
        Some(popup(at, items, close))
    }

    /// The photos of one's own profile over the whole window
    fn view_own_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (me, title) = (self.me, self.brief_name());
        let Some(client) = self.client() else {
            return self.view(crate::media::viewer_more::made_up_photos(me, &title), -1, window, cx);
        };
        let place = |this: &Self| (this.whereabouts(), this.settings.as_ref().map(|settings| settings.page));
        let asked = place(self);
        cx.spawn_in(window, async move |this, cx| {
            // All of them, 50 at a time: the first ones are shown at once.
            let mut from = 0;
            loop {
                let found = functions::get_user_profile_photos(me, from as i32, 50, client).await;
                let Ok(ChatPhotos::ChatPhotos(found)) = found else { return };
                let shot = |(at, photo): (usize, &tdlib_rs::types::ChatPhoto)| {
                    Some(Shot {
                        vanishes: false,
                        chat: me,
                        message: -((from + at) as i64) - 1,
                        title: title.clone(),
                        date: photo.added_date as i64,
                        caption: String::new(),
                        media: crate::telegram::td::photo_media(&photo.sizes, &photo.minithumbnail)?.0,
                    })
                };
                let shots: Vec<Shot> = found.photos.iter().enumerate().filter_map(shot).collect();
                let goes_on = this.update_in(cx, |this, window, cx| match shots.first().map(|shot| shot.message) {
                    // The user may be elsewhere by now.
                    Some(first) if from == 0 => {
                        let wanted = place(this) == asked;
                        if wanted {
                            this.view(shots, first, window, cx);
                        }
                        wanted
                    }
                    _ => this.viewer_adds_photos(me, shots),
                });
                from += found.photos.len();
                if found.photos.is_empty() || !from.is_multiple_of(50) || !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// CreateIntroSettings: what can be chosen before signing in
    fn before_login_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let [language, connection, system, faq] =
            [t("lng_settings_language"), t("lng_settings_connection_type"), t("own_system"), t("lng_settings_faq")];
        let mut body = vec![
            page_row("settings-language", "menu_translate", language, self.interface_name(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Interface, window, cx)))
                .into_any_element(),
            page_row("proxies", "menu_network", connection, self.connection_type(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx)))
                .into_any_element(),
            page_row("settings-system", "menu_settings", system, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::System, window, cx)))
                .into_any_element(),
            gap().into_any_element(),
        ];
        body.extend(self.scale_rows(scale, cx));
        body.extend([
            gap().into_any_element(),
            head(t("lng_settings_themes")).into_any_element(),
            self.theme_tiles(cx).into_any_element(),
        ]);
        // SetupAnimations: only while they are turned off
        if crate::kit::anim::STILL.load(std::sync::atomic::Ordering::Relaxed) {
            body.extend([
                gap().into_any_element(),
                row("moving", t("lng_settings_power_menu"), String::new())
                    .on_click(cx.listener(|this, _, window, cx| this.open_power_box(window, cx)))
                    .into_any_element(),
            ]);
        }
        body.extend([
            gap().into_any_element(),
            page_row("settings-faq", "menu_faq", faq, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.open_faq(window, cx)))
                .into_any_element(),
            div().children(self.media_box(cx)).into_any_element(),
        ]);
        body
    }

    pub fn main_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.login.is_some() {
            return self.before_login_page(scale, cx);
        }
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        // Cover of settings_main.cpp
        let line = |top: f32| div().absolute().left(px(112.)).right(px(64.)).top(px(top)).truncate();
        let link = (!me.username.is_empty()).then(|| format!("https://t.me/{}", me.username));
        let (named, told) = match &link {
            Some(_) => (format!("@{}", me.username), t("lng_username_copied")),
            None => (t("lng_settings_username_add").to_string(), ""),
        };
        let copied = link.clone();
        let [copy_name, copy_phone] = [
            Menu::Copy(t("lng_profile_copy_fullname"), me.name.clone()),
            Menu::Copy(t("lng_profile_copy_phone"), format!("+{}", me.phone)),
        ]
        .map(|menu| {
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let menu = Some((event.position, menu.clone()));
                this.change_settings(|settings| settings.menu = menu, cx)
            })
        });
        let face = div()
            .relative()
            .flex_none()
            .h(px(8. + 72. + 16.))
            .child(
                avatar(self.me, &me.name, self.files.get(&me.photo), 72.)
                    .id("settings-photo")
                    .absolute()
                    .left(px(22.))
                    .top(px(8.))
                    .when(me.photo != 0 || self.client().is_none(), |el| {
                        el.cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| this.view_own_photos(window, cx)))
                    }),
            )
            .child(
                line(12.)
                    .text_size(px(16.))
                    .line_height(px(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowBoldFg"))
                    .child(emoji::text(&me.name))
                    .on_mouse_down(MouseButton::Right, copy_name),
            )
            .when(!me.phone.is_empty(), |el| {
                el.child(
                    line(37.).child(format!("+{}", me.phone)).on_mouse_down(MouseButton::Right, copy_phone),
                )
            })
            .child(
                line(58.)
                    .id("settings-username")
                    .cursor_pointer()
                    .text_color(c("windowSubTextFg"))
                    .hover(|s| s.underline())
                    .child(named)
                    .on_click(cx.listener(move |this, _, window, cx| match &copied {
                        Some(link) => {
                            crate::app::hidden::copy(cx, ClipboardItem::new_string(link.clone()));
                            this.notify_user(told.into(), cx);
                        }
                        None => this.turn_to(Page::Account, window, cx),
                    })),
            )
            .children(link.map(|link| {
                // infoProfileLabeledButtonQr
                div()
                    .id("settings-qr")
                    .absolute()
                    .right(px(15.))
                    .top(px(31.))
                    .size(px(34.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(icon("menu_qr_code", c("windowActiveTextFg"), scale))
                    .on_click(cx.listener(move |this, _, window, cx| this.ask(Dialog::Qr(link.clone()), window, cx)))
            }));
        let mut body = vec![face.into_any_element(), gap().into_any_element()];
        body.extend(self.suggestion_card(cx));
        let link = |id, name, label, value: String, page: Page| {
            page_row(id, name, label, value, scale)
                .on_click(cx.listener(move |this, _, window, cx| this.turn_to(page, window, cx)))
                .into_any_element()
        };
        let quiet = if self.layout.quiet { t("own_off_2") } else { "" };
        let folders = self.folders.iter().filter(|folder| folder.id != model::ALL).count();
        let folders = if folders > 0 { folders.to_string() } else { String::new() };
        body.extend([
            link("settings-account", "menu_profile", t("lng_settings_my_account"), String::new(), Page::Account),
            link(
                "settings-notifications",
                "menu_info_notifications",
                t("lng_settings_section_notify"),
                quiet.into(),
                Page::Notifications,
            ),
            link("settings-privacy", "menu_lock", t("lng_settings_section_privacy"), String::new(), Page::Privacy),
            link("settings-chats", "menu_chats", t("lng_settings_section_chat_settings"), String::new(), Page::Chats),
            link("settings-folders", "menu_add_to_folder", t("lng_filters_title"), folders, Page::Folders),
            link("settings-stickers", "menu_stickers", t("own_sticker_sets"), String::new(), Page::Stickers),
            link("settings-data", "menu_storage", t("lng_settings_data_storage"), String::new(), Page::Data),
            link("settings-system", "menu_settings", t("own_system"), String::new(), Page::System),
            link("settings-shortcuts", "menu_shortcut", t("lng_settings_shortcuts"), String::new(), Page::Shortcuts),
        ]);
        let words = t("lng_settings_section_devices");
        body.push(
            page_row(
                "settings-devices",
                "menu_sound_enable",
                words,
                String::new(),
                scale,
            )
            .on_click(cx.listener(|this, _, window, cx| this.ask_devices(window, cx)))
            .into_any_element(),
        );
        let language = self.interface_name();
        body.push(link("settings-language", "menu_translate", t("lng_settings_language"), language, Page::Language));
        body.push(gap().into_any_element());
        // BuildPremiumSection
        if self.has_premium() || self.premium_offered() {
            body.push(link("settings-premium", "menu_star", t("lng_premium_summary_title"), String::new(), Page::Premium));
            body.push(link("settings-business", "menu_shop", t("lng_business_title"), String::new(), Page::Business(Area::Home)));
        }
        let own = |own: Option<crate::stars::Amount>| own.filter(|own| !own.is_zero());
        let (stars, ton) = (own(self.stars.own), own(self.stars.ton));
        let stars = stars.map(|own| own.text()).unwrap_or_default();
        body.push(link("settings-stars", "menu_star", t("lng_settings_credits"), stars, Page::Stars { ton: false }));
        if let Some(ton) = ton {
            body.push(link("settings-ton", "menu_earn", t("lng_settings_currency"), ton.text(), Page::Stars { ton: true }));
        }
        let gift = t("lng_settings_gift_premium");
        body.push(
            page_row("settings-gift", "menu_gift_premium", gift, String::new(), scale)
                .on_click(cx.listener(|this, _, window, cx| this.gift_choose(crate::gifts::shop::For::Shop, window, cx)))
                .into_any_element(),
        );
        body.push(gap().into_any_element());
        body.extend(self.scale_rows(scale, cx));
        body.push(gap().into_any_element());
        body.extend(self.help_rows(scale, cx));
        body.push(gap().into_any_element());
        body.push(self.about_line(cx));
        body
    }

    pub fn chats_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let backdrop = self.backdrop_rows(cx);
        let (tiles, accents, auto_night) = (self.theme_tiles(cx), self.theme_accents(cx), self.theme_auto_row(scale, cx));
        let (system_accent, font) = (self.theme_system_accent_row(scale, cx), self.font_row(scale, cx));
        let quick_action = self.quick_action_rows(scale, cx);
        let (theme_file, palette) = (self.theme_file_row(scale, cx), self.palette_row(scale, cx));
        let layout = &self.layout;
        let size = layout.text_size();
        let step = |id: &'static str, label: &'static str, to: u32| {
            div()
                .id(id)
                .size(px(30.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(18.))
                .map(|el| {
                    if SIZES.contains(&to) {
                        el.cursor_pointer()
                            .text_color(c("windowActiveTextFg"))
                            .hover(|s| s.bg(c("windowBgOver")))
                    } else {
                        el.text_color(c("windowSubTextFg"))
                    }
                })
                .child(label)
        };
        let sizes = div()
            .flex_none()
            .px(px(22.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(step("text-smaller", "−", size - 1).on_click(cx.listener(move |this, _, _, cx| {
                this.set_text_size(size - 1, cx)
            })))
            .child(div().w(px(24.)).flex().justify_center().child(size.to_string()))
            .child(step("text-larger", "+", size + 1).on_click(cx.listener(move |this, _, _, cx| {
                this.set_text_size(size + 1, cx)
            })));
        // What is behind the messages: a white message is not seen on a white page.
        let sample = div()
            .flex_none()
            .mx(px(22.))
            .mt(px(8.))
            .mb(px(14.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(c("chatBg"))
            .flex()
            .child(
                div()
                    .px(px(11.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .bg(c("msgInBg"))
                    .text_color(c("historyTextInFg"))
                    .text_size(px(size as f32))
                    .line_height(px(crate::messages::rich::line_height()))
                    .child(t("own_this_is_how_messages")),
            );
        let double = |id: &'static str, label, quick: bool| {
            choice(id, label, layout.quick == quick)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(|layout| layout.quick = quick, cx)
                }))
                .into_any_element()
        };
        let quick = match self.quick_reaction() {
            model::ReactionKind::Emoji(symbol) => emoji::text(&symbol),
            _ => emoji::text("⭐"),
        };
        let send = |id: &'static str, label, ctrl: bool| {
            choice(id, label, layout.ctrl_enter == ctrl).on_click(cx.listener(move |this, _, _, cx| {
                this.change_layout(|layout| layout.ctrl_enter = ctrl, cx)
            }))
        };
        // SetupSilentSendToggle: between both rows, so a part of it is above
        // the second one.
        // ponytail: the reference says on hover what the bell does, here a click does.
        let silent = layout.silent;
        let bell = div()
            .id("send-silent")
            .absolute()
            .right(px(16.))
            .top(px(-20.))
            .size(px(40.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(icon(if silent { "chat_input_silent_on" } else { "chat_input_silent" }, c("boxTitleCloseFg"), scale))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.change_layout(|layout| layout.silent = !silent, cx);
                let words = if silent { "lng_settings_send_silent_off" } else { "lng_settings_send_silent_on" };
                this.notify_user(t(words).into(), cx)
            }));
        let bell = crate::ui::key_stop(bell, "windowBgOver");
        let mut body = vec![
            head(t("lng_settings_themes")).into_any_element(),
            tiles.into_any_element(),
        ];
        body.extend(accents.map(IntoElement::into_any_element));
        body.extend(system_accent.map(IntoElement::into_any_element));
        // BuildThemeSettingsSection
        body.extend([
            gap().into_any_element(),
            head(t("lng_settings_theme_settings")).into_any_element(),
            auto_night.into_any_element(),
            theme_file.into_any_element(),
            palette.into_any_element(),
            font.into_any_element(),
            gap().into_any_element(),
            head(t("lng_settings_section_background")).into_any_element(),
        ]);
        body.extend(backdrop);
        body.extend([
            gap().into_any_element(),
            head(t("own_text_size_of_messages")).into_any_element(),
            sizes.into_any_element(),
            sample.into_any_element(),
            gap().into_any_element(),
            head(t("lng_admin_log_banned_send_messages")).into_any_element(),
            send("send-enter", t("own_enter_new_line_shift"), false).into_any_element(),
            send("send-ctrl", t("own_ctrl_enter_new_line"), true).child(bell).into_any_element(),
            gap().into_any_element(),
            head(t("own_double_click_on_a")).into_any_element(),
            double("double-reply", t("lng_context_reply_msg"), false),
            double("double-react", t("own_set_a_reaction"), true),
            row("quick-reaction", t("lng_settings_chat_reactions_title"), String::new())
                .child(quick)
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Quick, window, cx)))
                .into_any_element(),
            toggle("adaptive-wide", t("lng_settings_adaptive_wide"), !layout.no_wide)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_wide = !layout.no_wide, cx)
                }))
                .into_any_element(),
            toggle("corner-reply", t("lng_settings_chat_corner_reply"), !layout.no_corner_reply)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_corner_reply = !layout.no_corner_reply, cx)
                }))
                .into_any_element(),
            toggle("corner-reaction", t("lng_settings_chat_corner_reaction"), !layout.no_corner)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_corner = !layout.no_corner, cx)
                }))
                .into_any_element(),
        ]);
        body.extend(quick_action);
        body.extend([
            gap().into_any_element(),
            row("archive-settings", t("lng_context_archive_settings"), String::new())
                .on_click(cx.listener(|this, _, window, cx| this.archive_open(archive::Page::Settings, window, cx)))
                .into_any_element(),
            row("moving", t("lng_settings_power_menu"), String::new())
                .on_click(cx.listener(|this, _, window, cx| this.open_power_box(window, cx)))
                .into_any_element(),
            div().children(self.media_box(cx)).into_any_element(),
        ]);
        body
    }

    pub fn set_text_size(&mut self, size: u32, cx: &mut Context<Self>) {
        if SIZES.contains(&size) {
            self.change_layout(|layout| layout.text = Some(size), cx);
        }
    }

    pub fn folders_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = vec![head(t("lng_filters_subtitle")).into_any_element()];
        for folder in self.folders.iter().filter(|folder| folder.id != model::ALL) {
            let id = folder.id;
            let count = self.chats.iter().filter(|chat| chat.lists.contains_key(&id)).count();
            // ComputeCountString
            let count = match count {
                0 => t("lng_filters_no_chats").to_string(),
                count => tn("lng_filters_chats_count", count as i64, &[]),
            };
            // FilterRowButton: a folder is there until the page is left, and
            // can be brought back so long.
            let removed = self.chat_list.shared.dropped.iter().any(|(other, _)| *other == id);
            let end = match removed {
                true => active_button("folder-restore", t("lng_filters_restore"))
                    .flex_none()
                    .h(px(26.)) // settingsFilterAddRecommended
                    .px(px(16.))
                    .rounded_full()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.chat_list.shared.dropped.retain(|(other, _)| *other != id);
                        cx.notify();
                    })),
                false => div()
                    .id("folder-remove")
                    .relative()
                    .flex_none()
                    .size(px(40.)) // stickersRemove
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgRipple"))
                    .child(icon("info_media_delete", c("menuIconFg"), scale))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.folder_drop_ask(id, window, cx);
                    })),
            };
            body.push(
                plain_row(format!("settings-folder-{id}"))
                    .h(px(58.)) // defaultPeerListItem
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .min_w_0()
                            .when(removed, |el| el.opacity(0.4)) // stickersRowDisabledOpacity
                            .child(icon(folder.icon, c("menuIconFg"), scale))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(emoji::text(&folder.name)),
                                    )
                                    .child(div().text_color(c("windowSubTextFg")).child(count)),
                            ),
                    )
                    .child(end)
                    .when(!removed, |el| {
                        el.on_click(cx.listener(move |this, _, window, cx| this.edit_folder(id, window, cx)))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    this.open_folder_menu(id, event.position, cx)
                                }),
                            )
                    })
                    .into_any_element(),
            );
        }
        body.push(
            plain_row("settings-new-folder")
                .text_color(c("windowActiveTextFg"))
                .child(t("own_create_a_folder"))
                .on_click(cx.listener(|this, _, window, cx| this.new_folder(None, window, cx)))
                .into_any_element(),
        );
        body.push(
            note(t("own_right_click_a_folder")).into_any_element(),
        );
        body.push(gap().into_any_element());
        body.extend(self.folder_look_rows(cx));
        body.push(gap().into_any_element());
        body.push(
            toggle("folder-tags", t("own_folder_tags_in_the"), self.folder_tags)
                .on_click(cx.listener(|this, _, _, cx| this.turn_folder_tags(cx)))
                .into_any_element(),
        );
        body.push(note(t("own_they_work_only_with")).into_any_element());
        let offers = self.settings.as_ref().map_or(&[][..], |settings| &settings.offers);
        if !offers.is_empty() {
            body.push(gap().into_any_element());
            body.push(head(t("own_recommended")).into_any_element());
        }
        for (at, offer) in offers.iter().enumerate() {
            let folder = offer.folder.clone();
            body.push(
                plain_row(format!("settings-offer-{at}"))
                    .child(
                        div()
                            .min_w_0()
                            .child(div().truncate().child(emoji::text(&folder.name.text.text)))
                            .child(
                                div()
                                    .text_color(c("windowSubTextFg"))
                                    .child(offer.description.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowActiveTextFg"))
                            .child(t("lng_chatbots_add")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store_folder(None, folder.clone(), cx);
                        this.change_settings(
                            |settings| settings.offers.retain(|offer| offer.folder != folder),
                            cx,
                        );
                    }))
                    .into_any_element(),
            );
        }
        body
    }
}
