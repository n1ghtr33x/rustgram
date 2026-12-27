//! The first page, chats, folders, and the frame around every page.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    app::layout::is_single,
    telegram::model::{self, plural},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Window, div, px,
};

impl Rustgram {
    pub fn render_settings(
        &self,
        window: &Window,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let settings = self.settings.as_ref()?;
        let page = settings.page;
        let title = match page {
            Page::Main => "Настройки",
            Page::Account => "Мой аккаунт",
            Page::Notifications => "Уведомления и звуки",
            Page::Apart => "Исключения",
            Page::Downloads => "Загрузки",
            Page::Privacy => "Конфиденциальность",
            Page::Rule(private) => private.label(),
            Page::Blocked => "Чёрный список",
            Page::Sessions => "Устройства",
            Page::Sites => "Сайты",
            Page::Password => "Облачный пароль",
            Page::Code => "Код-пароль",
            Page::Chats => "Настройки чатов",
            Page::Stickers => "Наборы стикеров",
            Page::Data => "Данные и память",
            Page::Folders => "Папки с чатами",
            Page::System => "Система",
            Page::Shortcuts => t("lng_settings_shortcuts"),
        };
        let body = match page {
            Page::Main => self.main_page(scale, cx),
            Page::Account => self.account_page(settings, cx),
            Page::Notifications => self.notifications_page(settings, cx),
            Page::Apart => self.apart_page(settings, cx),
            Page::Downloads => self.downloads_page(settings, scale, cx),
            Page::Privacy => self.privacy_page(settings, cx),
            Page::Rule(private) => self.rule_page(settings, private, cx),
            Page::Blocked => self.blocked_page(settings, cx),
            Page::Sessions => self.sessions_page(settings, cx),
            Page::Sites => self.sites_page(settings, cx),
            Page::Password => self.password_page(settings, cx),
            Page::Code => self.code_page(cx),
            Page::Chats => self.chats_page(scale, cx),
            Page::Stickers => self.stickers_page(cx),
            Page::Data => self.data_page(settings, cx),
            Page::Folders => self.folders_page(scale, cx),
            Page::System => self.system_page(settings.autostart, cx),
            Page::Shortcuts => self.shortcuts_page(scale, cx),
        };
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
        let whole = is_single(window);
        let panel = div()
            .map(|el| if whole { el.size_full() } else { el.w(px(WIDTH)).h_full().max_h(px(680.)).rounded(px(8.)) })
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(c("windowBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .h(px(54.)) // infoTopBarHeight
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .when(page != Page::Main, |el| {
                        el.child(button("settings-back", "info_back").on_click(cx.listener(
                            |this, _, window, cx| this.settings_back(window, cx),
                        )))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(page == Page::Main, |el| el.pl(px(14.)))
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(button("settings-close", "info_close").on_click(cx.listener(
                        |this, _, window, cx| this.close_settings(window, cx),
                    ))),
            )
            .child(
                // A new page starts at its top; defaultScrollArea draws its bar.
                crate::kit::scroll::scrolled(
                    SharedString::from(format!("settings-scroll-{page:?}")),
                    div()
                        .id(SharedString::from(format!("settings-{page:?}")))
                        // Tab and the arrows stay among the rows of the page; a
                        // click gives this focus nothing.
                        .track_focus(&crate::ui::page_focus(cx))
                        .on_any_mouse_down(|_, window, _| window.prevent_default())
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(body),
                    |bar| bar,
                ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(c("layerBg"))
                .when(!whole, |el| el.py(px(40.)))
                .when(whole, |el| el.pt(px(crate::ui::TITLE)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
                )
                .child(panel),
        )
    }

    pub fn main_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        let mut under = Vec::new();
        if !me.phone.is_empty() {
            under.push(format!("+{}", me.phone));
        }
        if !me.username.is_empty() {
            under.push(format!("@{}", me.username));
        }
        let face = div()
            .flex_none()
            .p(px(20.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(avatar(self.me, &me.name, self.files.get(&me.photo), 64.))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(emoji::text(&me.name)),
                    )
                    .child(
                        div().truncate().text_color(c("windowSubTextFg")).child(under.join(" · ")),
                    ),
            );
        let link = |id, name, label, value: String, page: Page| {
            page_row(id, name, label, value, scale)
                .on_click(cx.listener(move |this, _, window, cx| this.turn_to(page, window, cx)))
                .into_any_element()
        };
        let quiet = if self.layout.quiet { "Выкл." } else { "" };
        let folders = self.folders.iter().filter(|folder| folder.id != model::ALL).count();
        let folders = if folders > 0 { folders.to_string() } else { String::new() };
        let mut body = vec![face.into_any_element(), gap().into_any_element()];
        body.extend([
            link("settings-account", "menu_profile", "Мой аккаунт", String::new(), Page::Account),
            link(
                "settings-notifications",
                "menu_info_notifications",
                "Уведомления и звуки",
                quiet.into(),
                Page::Notifications,
            ),
            link("settings-privacy", "menu_lock", "Конфиденциальность", String::new(), Page::Privacy),
            link("settings-chats", "menu_chats", "Настройки чатов", String::new(), Page::Chats),
            link("settings-folders", "menu_add_to_folder", "Папки с чатами", folders, Page::Folders),
            link("settings-stickers", "menu_stickers", "Стикеры", String::new(), Page::Stickers),
            link("settings-data", "menu_storage", "Данные и память", String::new(), Page::Data),
            link("settings-system", "menu_settings", "Система", String::new(), Page::System),
            link("settings-shortcuts", "menu_shortcut", t("lng_settings_shortcuts"), String::new(), Page::Shortcuts),
        ]);
        body.push(
            page_row(
                "settings-devices",
                "menu_sound_enable",
                "Звук и камера",
                String::new(),
                scale,
            )
            .on_click(cx.listener(|this, _, window, cx| this.ask_devices(window, cx)))
            .into_any_element(),
        );
        body.push(gap().into_any_element());
        body.push(note(format!("Rustgram {}", env!("CARGO_PKG_VERSION"))).pt(px(10.)).into_any_element());
        body
    }

    pub fn chats_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let backdrop = self.backdrop_rows(cx);
        let (tiles, accents, auto_night) = (self.theme_tiles(cx), self.theme_accents(cx), self.theme_auto_row(scale, cx));
        let (system_accent, font) = (self.theme_system_accent_row(scale, cx), self.font_row(scale, cx));
        let quick_action = self.quick_action_rows(scale, cx);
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
                    .child("Так будут выглядеть сообщения"),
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
            choice(id, label, layout.ctrl_enter == ctrl)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(|layout| layout.ctrl_enter = ctrl, cx)
                }))
                .into_any_element()
        };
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
            font.into_any_element(),
            gap().into_any_element(),
            head(t("lng_settings_section_background")).into_any_element(),
        ]);
        body.extend(backdrop);
        body.extend([
            gap().into_any_element(),
            head("Размер текста сообщений").into_any_element(),
            sizes.into_any_element(),
            sample.into_any_element(),
            gap().into_any_element(),
            head("Отправка сообщений").into_any_element(),
            send("send-enter", "Enter, новая строка – Shift+Enter", false),
            send("send-ctrl", "Ctrl+Enter, новая строка – Enter", true),
            gap().into_any_element(),
            head("Двойной клик по сообщению").into_any_element(),
            double("double-reply", "Ответить", false),
            double("double-react", "Поставить реакцию", true),
            row("quick-reaction", "Быстрая реакция", String::new())
                .child(quick)
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::Quick, window, cx)))
                .into_any_element(),
        ]);
        body.extend(quick_action);
        body.extend([
            gap().into_any_element(),
            toggle("moving", "Анимации интерфейса", !layout.still)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.still = !layout.still, cx)
                }))
                .into_any_element(),
        ]);
        body
    }

    pub fn set_text_size(&mut self, size: u32, cx: &mut Context<Self>) {
        if SIZES.contains(&size) {
            self.change_layout(|layout| layout.text = Some(size), cx);
        }
    }

    pub fn folders_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = vec![head("Мои папки").into_any_element()];
        for folder in self.folders.iter().filter(|folder| folder.id != model::ALL) {
            let id = folder.id;
            let count = self.chats.iter().filter(|chat| chat.lists.contains_key(&id)).count();
            let count = format!("{count} {}", plural(count as i32, ["чат", "чата", "чатов"]));
            body.push(
                plain_row(format!("settings-folder-{id}"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .min_w_0()
                            .child(icon(folder.icon, c("menuIconFg"), scale))
                            .child(div().min_w_0().truncate().child(emoji::text(&folder.name))),
                    )
                    .child(div().flex_none().text_color(c("windowSubTextFg")).child(count))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_folder(id, window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.open_folder_menu(id, event.position, cx)
                        }),
                    )
                    .into_any_element(),
            );
        }
        body.push(
            plain_row("settings-new-folder")
                .text_color(c("windowActiveTextFg"))
                .child("Создать папку")
                .on_click(cx.listener(|this, _, window, cx| this.new_folder(None, window, cx)))
                .into_any_element(),
        );
        body.push(
            note("Правая кнопка мыши на папке – порядок и удаление.").into_any_element(),
        );
        body.push(gap().into_any_element());
        body.push(
            toggle("folder-tags", "Метки папок в списке чатов", self.folder_tags)
                .on_click(cx.listener(|this, _, _, cx| this.turn_folder_tags(cx)))
                .into_any_element(),
        );
        body.push(note("Работают только с Telegram Premium. Цвет выбирается в самой папке.").into_any_element());
        let offers = self.settings.as_ref().map_or(&[][..], |settings| &settings.offers);
        if !offers.is_empty() {
            body.push(gap().into_any_element());
            body.push(head("Рекомендованные").into_any_element());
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
                            .child("Добавить"),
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
