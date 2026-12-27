//! The pages of the box where a group or channel is run.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::TextInput,
    messages::later::small,
    telegram::model::{self, ChatKind},
    settings::window::{danger, row, toggle},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    ClipboardItem, Context, Div, Entity, Stateful, div, px,
};
use tdlib_rs::{
    enums::ChatMemberStatus as Status,
    types::ChatAdministratorRights as Rights,
};

impl Rustgram {
    /// The title and the main button
    pub fn manage_words(&self, manage: &Manage) -> (&'static str, &'static str) {
        let channel = self.is_channel(manage.chat);
        match manage.page {
            Page::Create { channel: true } => ("Новый канал", "Создать"),
            Page::Create { channel: false } => ("Новая группа", "Создать"),
            Page::Add => ("Добавить участников", if manage.people.is_empty() { "" } else { "Добавить" }),
            Page::Main => (
                if channel { "Управление каналом" } else { "Управление группой" },
                if self.chat(manage.chat).is_some_and(|chat| chat.power.info) { "Сохранить" } else { "" },
            ),
            Page::Public => ("Публичная ссылка", "Сохранить"),
            Page::Slow => ("Медленный режим", ""),
            Page::Reactions => ("Реакции", "Сохранить"),
            Page::Discussion => ("Обсуждение", ""),
            Page::Stickers => ("Стикеры группы", ""),
            Page::Permissions => ("Разрешения участников", "Сохранить"),
            Page::Admin(_) => ("Права админа", "Сохранить"),
            Page::Limit(_) => ("Ограничения участника", "Сохранить"),
            Page::Removed => ("Удалённые пользователи", ""),
            Page::Links => ("Пригласительные ссылки", ""),
            Page::Requests => ("Заявки на вступление", ""),
            Page::Topic(None) => ("Новая тема", "Создать"),
            Page::Topic(Some(_)) => ("Название темы", "Сохранить"),
        }
    }

    pub fn manage_box(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let error = manage.error.as_deref().map(error_line);
        let busy = manage.busy.then(|| {
            div().mt(px(12.)).text_color(c("windowSubTextFg")).child("Подождите...")
        });
        let chat = manage.chat;
        let back = matches!(
            manage.page,
            Page::Public | Page::Slow | Page::Reactions | Page::Discussion | Page::Stickers | Page::Permissions | Page::Removed | Page::Links | Page::Requests
        )
        .then(|| {
            div().mb(px(8.)).child(small("manage-back", "‹ Назад", "windowActiveTextFg").on_click(
                cx.listener(move |this, _, window, cx| {
                    this.ask_manage(chat, Page::Main, window, cx)
                }),
            ))
        });
        let known = self.known.get(&chat);
        let waiting = chat != 0
            && !known.is_some_and(|known| known.ready)
            && !matches!(manage.page, Page::Add | Page::Topic(_));
        let body = if waiting {
            div().text_color(c("windowSubTextFg")).child("Загружаем...")
        } else {
            self.manage_page(manage, cx)
        };
        div().children(back).child(body).children(error).children(busy)
    }

    pub fn manage_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let hint = |text: &'static str| {
            div().mt(px(10.)).text_color(c("windowSubTextFg")).text_size(px(12.)).child(text)
        };
        let scroll = |id: &'static str, height: f32| {
            div().id(id).mx(px(-24.)).max_h(px(height)).overflow_y_scroll()
        };
        match manage.page {
            Page::Create { channel: true } => div()
                .child(line(&manage.first))
                .child(line(&manage.second))
                .child(hint("Канал будет закрытым. Публичную ссылку можно задать в управлении.")),
            Page::Create { channel: false } => div()
                .child(line(&manage.first))
                .child(
                    div().mx(px(-24.)).mt(px(6.)).child(
                        toggle("new-topics", "С темами", manage.topics).on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(manage) = this.manage() {
                                    manage.topics = !manage.topics;
                                }
                                cx.notify();
                            },
                        )),
                    ),
                )
                .child(line(&manage.second))
                .child(self.people_list(manage, &manage.second, 230., cx)),
            Page::Add => div()
                .child(line(&manage.first))
                .child(self.people_list(manage, &manage.first, 320., cx)),
            Page::Main => self.manage_main(manage, cx),
            Page::Public => div()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().flex_none().text_color(c("windowSubTextFg")).child("t.me/"))
                        .child(div().flex_1().min_w_0().child(manage.first.clone())),
                )
                .child(hint("С публичной ссылкой чат найдёт и откроет кто угодно. Пустое поле сделает его закрытым.")),
            Page::Slow => {
                let now = self.known.get(&chat).map_or(0, |known| known.slow);
                div()
                    .child(hint("Сколько участник ждёт перед следующим сообщением. Админов это не касается."))
                    .child(scroll("slow", 330.).mt(px(8.)).children(SLOW.map(|(delay, label)| {
                        let mark = if delay == now { "✓" } else { "" };
                        row(label, label, mark.into()).on_click(cx.listener(
                            move |this, _, window, cx| this.set_slow(chat, delay, window, cx),
                        ))
                    })))
            }
            Page::Permissions | Page::Limit(_) => {
                let forum = self.chat(chat).is_some_and(|chat| chat.forum);
                let mut permissions = manage.permissions.clone();
                let mut usual = everything();
                if let (Page::Limit(_), Some(known)) = (manage.page, self.known.get(&chat)) {
                    usual = known.permissions.clone();
                }
                let rows = PERMISSIONS
                    .iter()
                    .filter(|(label, _)| forum || *label != "Создавать темы")
                    // Nobody is allowed what the whole group is not.
                    .filter(|(_, flag)| *flag(&mut usual))
                    .map(|(label, flag)| {
                        let flag = *flag;
                        toggle(label, label, *flag(&mut permissions)).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(manage) = this.manage() {
                                    let on = flag(&mut manage.permissions);
                                    *on = !*on;
                                }
                                cx.notify();
                            },
                        ))
                    });
                let rows: Vec<_> = rows.collect();
                let list = scroll("permissions", 340.).children(rows);
                let Page::Limit(id) = manage.page else { return div().child(list) };
                let name = self.chat_name(id);
                div()
                    .child(div().mb(px(8.)).child(emoji::text(&name)))
                    .child(list)
                    .child(self.choices("На сколько", &SPANS, manage.span, |m, v| m.span = v, cx))
            }
            Page::Admin(id) => {
                let channel = self.is_channel(chat);
                let known = self.known.get(&chat);
                // An admin can only give what they have.
                let mut own = match known.and_then(|known| known.statuses.get(&self.me)) {
                    Some(Status::Administrator(admin)) => Some(admin.rights.clone()),
                    _ => None,
                };
                let table: &[Flag<Rights>] = if channel { &CHANNEL_RIGHTS } else { &GROUP_RIGHTS };
                let mut rights = manage.rights.clone();
                let rows: Vec<_> = table
                    .iter()
                    .filter(|(_, flag)| own.as_mut().is_none_or(|own| *flag(own)))
                    .map(|(label, flag)| {
                        let flag = *flag;
                        toggle(label, label, *flag(&mut rights)).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(manage) = this.manage() {
                                    let on = flag(&mut manage.rights);
                                    *on = !*on;
                                }
                                cx.notify();
                            },
                        ))
                    })
                    .collect();
                div()
                    .child(div().mb(px(8.)).child(emoji::text(&self.chat_name(id))))
                    .child(scroll("rights", 340.).children(rows))
                    .when(!channel, |el| el.child(line(&manage.first)))
            }
            Page::Removed => {
                let removed = self.known.get(&chat).map(|known| known.removed.clone());
                let removed = removed.unwrap_or_default();
                if removed.is_empty() {
                    return div().text_color(c("windowSubTextFg")).child("Здесь пока никого нет");
                }
                div()
                    .child(hint("Вернуться по ссылке они не могут. Нажмите, чтобы разрешить."))
                    .child(scroll("removed", 320.).mt(px(8.)).children(removed.into_iter().map(|id| {
                        row(format!("removed-{id}"), self.chat_name(id), "Разрешить".into()).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.set_member(chat, id, Status::Left, Page::Removed, window, cx)
                            }),
                        )
                    })))
            }
            Page::Links => self.links_page(manage, cx),
            Page::Reactions => self.reactions_page(manage, cx),
            Page::Discussion => self.discussion_page(chat, cx),
            Page::Stickers => self.group_sets_page(chat, cx),
            Page::Requests => self.asks_page(chat, cx),
            Page::Topic(id) => div().child(line(&manage.first)).when(id.is_none(), |el| {
                el.child(div().mt(px(16.)).flex().gap(px(12.)).children(COLORS.map(|color| {
                    let chosen = manage.color == color;
                    div()
                        .id(("topic-color", color as u32))
                        .p(px(3.))
                        .rounded_full()
                        .border_2()
                        .border_color(if chosen {
                            c("windowActiveTextFg")
                        } else {
                            gpui::transparent_black()
                        })
                        .cursor_pointer()
                        .child(div().size(px(24.)).rounded_full().bg(gpui::rgb(color as u32)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(manage) = this.manage() {
                                manage.color = color;
                            }
                            cx.notify();
                        }))
                })))
            }),
        }
    }

    /// Small buttons, one of which is chosen
    pub fn choices(
        &self,
        head: &'static str,
        all: &'static [(i32, &'static str)],
        now: i32,
        set: fn(&mut Manage, i32),
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .mt(px(14.))
            .child(div().text_color(c("windowSubTextFg")).child(head))
            .child(div().mt(px(6.)).flex().flex_wrap().gap_x(px(14.)).gap_y(px(4.)).children(
                all.iter().map(|&(value, label)| {
                    let color = if value == now { "windowActiveTextFg" } else { "windowSubTextFg" };
                    small(label, label, color).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(manage) = this.manage() {
                            set(manage, value);
                        }
                        cx.notify();
                    }))
                }),
            ))
    }

    pub fn discussion_page(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let linked = self.known.get(&chat).map_or(0, |known| known.extra.linked);
        if linked != 0 {
            let text = "Под записями канала есть комментарии. Все они попадают в эту группу.";
            return div()
                .child(div().text_color(c("windowSubTextFg")).child(text))
                .child(div().mt(px(12.)).font_weight(gpui::FontWeight::SEMIBOLD).child(
                    emoji::text(&self.chat_name(linked)),
                ))
                .child(div().mt(px(8.)).mx(px(-24.)).child(
                    danger("discussion-none", "Отвязать группу").on_click(cx.listener(
                        move |this, _, window, cx| this.set_discussion(chat, 0, window, cx),
                    )),
                ));
        }
        let text = "Выберите группу, и под записями появятся комментарии. Новые участники группы \
                    будут видеть её старые сообщения.";
        let body = div().child(div().text_color(c("windowSubTextFg")).child(text));
        match &self.discussions {
            None => body.child(div().mt(px(12.)).child("Загрузка...")),
            Some(groups) if groups.is_empty() => {
                body.child(div().mt(px(12.)).child("Подходящих групп нет. Сначала создайте группу."))
            }
            Some(groups) => body.child(div().id("discussions").mt(px(8.)).mx(px(-24.)).max_h(px(330.)).overflow_y_scroll().children(
                groups.iter().map(|&group| {
                    crate::settings::window::choice(format!("group-{group}"), self.chat_name(group), false)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_discussion(chat, group, window, cx)
                        }))
                }),
            )),
        }
    }

    pub fn manage_main(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let Some(found) = self.chat(chat) else { return div() };
        let (power, channel) = (found.power, found.kind == ChatKind::Channel);
        let known = self.known.get(&chat);
        let mut rows: Vec<Stateful<Div>> = Vec::new();
        let mut open = |label: &'static str, value: String, page: Page| {
            rows.push(row(label, label, value).on_click(cx.listener(move |this, _, window, cx| {
                this.ask_manage(chat, page, window, cx)
            })));
        };
        if power.owner {
            let name = self.public_link(chat);
            let value = if name.is_empty() { "Нет".into() } else { format!("@{name}") };
            open("Публичная ссылка", value, Page::Public);
        }
        if power.invite {
            let count = known.map_or(0, |known| known.links.len());
            open("Пригласительные ссылки", count.to_string(), Page::Links);
            if found.requests > 0 {
                open("Заявки на вступление", found.requests.to_string(), Page::Requests);
            }
            open("Добавить участников", String::new(), Page::Add);
        }
        if power.ban {
            if !channel {
                let mut permissions =
                    known.map(|known| known.permissions.clone()).unwrap_or_default();
                let on = PERMISSIONS.iter().filter(|(_, flag)| *flag(&mut permissions)).count();
                open("Разрешения", format!("{on}/{}", PERMISSIONS.len()), Page::Permissions);
                let slow = known.map_or(0, |known| known.slow);
                let slow = SLOW.iter().find(|(delay, _)| *delay == slow);
                open("Медленный режим", slow.map_or("", |(_, l)| l).into(), Page::Slow);
            }
            let count = known.map_or(0, |known| known.removed.len());
            open("Удалённые пользователи", count.to_string(), Page::Removed);
        }
        if power.info {
            rows.insert(
                0,
                row("Фото", "Фото", "Выбрать".into()).on_click(cx.listener(
                    move |this, _, window, cx| this.pick_picture(chat, window, cx),
                )),
            );
        }
        if power.info && channel {
            let linked = known.map_or(0, |known| known.extra.linked);
            let name = if linked == 0 { "Нет".into() } else { self.chat_name(linked) };
            let name = if name.is_empty() { "Есть".into() } else { name };
            rows.push(row("discussion", "Обсуждение", name).on_click(cx.listener(
                move |this, _, window, cx| this.ask_manage(chat, Page::Discussion, window, cx),
            )));
        }
        if power.owner && !channel {
            let forum = found.forum;
            rows.push(toggle("forum", "Темы", forum).on_click(cx.listener(
                move |this, _, window, cx| this.set_forum(chat, !forum, window, cx),
            )));
        }
        if power.owner && !channel && !self.public_link(chat).is_empty() {
            let approval = known.is_some_and(|known| known.approval);
            rows.push(toggle("approval", "Вступление по заявке", approval).on_click(cx.listener(
                move |this, _, window, cx| this.set_approval(chat, !approval, window, cx),
            )));
        }
        if power.info && channel {
            let signs = known.is_some_and(|known| known.signs);
            rows.push(toggle("signs", "Подписывать записи", signs).on_click(cx.listener(
                move |this, _, window, cx| this.set_signs(chat, !signs, window, cx),
            )));
        }
        rows.extend(self.extra_rows(chat, known, cx));
        if power.owner {
            let label = if channel { "Удалить канал" } else { "Удалить группу" };
            rows.push(danger("drop-chat", label).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.ask(Dialog::Sure(Sure::DropChat { chat }), window, cx)
                },
            )));
        }
        div()
            .when(power.info, |el| el.child(line(&manage.first)).child(line(&manage.second)))
            .child(
                div()
                    .id("manage")
                    .mt(px(10.))
                    .mx(px(-24.))
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    /// People to choose from: those one has talked to and contacts
    pub fn people_list(
        &self,
        manage: &Manage,
        find: &Entity<TextInput>,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let query = find.read(cx).text().trim().to_lowercase();
        let statuses = self.known.get(&manage.chat).map(|known| &known.statuses);
        let mut people: Vec<(i64, String)> = self
            .people
            .iter()
            .filter(|(id, person)| {
                let talks = self.chats.iter().any(|chat| chat.peer == **id && !chat.lists.is_empty());
                **id != self.me && (person.contact || talks)
            })
            .filter(|(id, _)| {
                statuses.and_then(|all| all.get(id)).is_none_or(|status| !is_member(status))
            })
            .map(|(id, person)| (*id, person.name.clone()))
            .filter(|(_, name)| name.to_lowercase().contains(&query))
            .collect();
        people.sort_by_key(|(id, name)| (!manage.people.contains(id), name.to_lowercase(), *id));
        let empty = people.is_empty();
        let rows = people.into_iter().map(|(id, name)| {
            let photo = self.people.get(&id).and_then(|person| self.files.get(&person.photo));
            let on = manage.people.contains(&id);
            div()
                .id(("choose-person", id as u64))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(id, &name, photo, 32.))
                .child(div().flex_1().min_w_0().truncate().child(emoji::text(&name)))
                .when(on, |el| el.child(mark()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(manage) = this.manage() {
                        match manage.people.iter().position(|other| *other == id) {
                            Some(at) => drop(manage.people.remove(at)),
                            None => manage.people.push(id),
                        }
                    }
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id("people")
            .mt(px(8.))
            .mx(px(-24.))
            .h(px(height))
            .overflow_y_scroll()
            .children(rows)
            .when(empty, |el| {
                let text = "Никого не найдено";
                el.child(div().p(px(24.)).text_color(c("windowSubTextFg")).child(text))
            })
    }

    pub fn links_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let links = self.known.get(&chat).map(|known| known.links.as_slice()).unwrap_or_default();
        let rows: Vec<_> = links
            .iter()
            .enumerate()
            .map(|(i, link)| {
                let (url, primary) = (link.url.clone(), link.primary);
                let mut notes = vec![if primary { "Основная" } else { "Дополнительная" }.to_string()];
                if link.until > 0 {
                    notes.push(format!("до {}", model::exact(link.until)));
                }
                if link.asks {
                    notes.push("по заявке".into());
                }
                notes.push(match link.limit {
                    0 => format!("вступили: {}", link.used),
                    limit => format!("вступили: {} из {limit}", link.used),
                });
                let copied = url.clone();
                let (came, changed) = (url.clone(), url.clone());
                let (until, limit, asks) = (link.until, link.limit, link.asks);
                div()
                    .px(px(24.))
                    .py(px(8.))
                    .child(div().truncate().child(url.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c("windowSubTextFg"))
                            .child(notes.join(", ")),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .flex()
                            .gap(px(16.))
                            .child(
                                small(("link-copy", i), "Копировать", "windowActiveTextFg").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        crate::app::hidden::copy(cx, ClipboardItem::new_string(copied.clone()));
                                        this.notify_user("Ссылка скопирована".into(), cx);
                                    }),
                                ),
                            )
                            .when(link.used > 0, |el| {
                                el.child(small(("link-came", i), "Кто вступил", "windowActiveTextFg").on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.show_came(chat, came.clone(), window, cx)
                                    }),
                                ))
                            })
                            .when(!primary, |el| {
                                el.child(small(("link-edit", i), "Изменить", "windowActiveTextFg").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(manage) = this.manage() {
                                            manage.editing = Some(changed.clone());
                                            manage.span = span_of(until, model::now());
                                            manage.uses = limit;
                                            manage.ask = asks;
                                        }
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(
                                small(("link-revoke", i), "Отозвать", "attentionButtonFg").on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        let link = url.clone();
                                        let sure = Sure::Revoke { chat, link, primary };
                                        this.ask(Dialog::Sure(sure), window, cx)
                                    }),
                                ),
                            ),
                    )
            })
            .collect();
        div()
            .child(
                crate::kit::scroll::scrolled("links-scroll", div().id("links").mx(px(-24.)).max_h(px(230.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
            )
            .children(self.revoked_links(chat, cx))
            .children(manage.editing.as_ref().map(|url| {
                div()
                    .mt(px(14.))
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Изменение {url}"))
            }))
            .child(self.choices(
                if manage.editing.is_some() { "Действует с этого момента" } else { "Новая ссылка действует" },
                &SPANS,
                manage.span,
                |m, v| m.span = v,
                cx,
            ))
            // Telegram has no such limit where everybody is let in by hand.
            .when(!manage.ask, |el| {
                el.child(self.choices("По ней вступят", &USES, manage.uses, |m, v| m.uses = v, cx))
            })
            .child(div().mx(px(-24.)).mt(px(8.)).child(
                toggle("link-asks", "Вступление по заявке", manage.ask).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(manage) = this.manage() {
                            manage.ask = !manage.ask;
                        }
                        cx.notify();
                    },
                )),
            ))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(16.))
                    .child(
                        small(
                            "new-link",
                            if manage.editing.is_some() { "Сохранить ссылку" } else { "Создать ссылку" },
                            "windowActiveTextFg",
                        )
                        .on_click(cx.listener(move |this, _, window, cx| this.create_link(window, cx))),
                    )
                    .when(manage.editing.is_some(), |el| {
                        el.child(small("keep-link", "Не менять", "windowSubTextFg").on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(manage) = this.manage() {
                                    manage.editing = None;
                                    (manage.span, manage.uses, manage.ask) = (0, 0, false);
                                }
                                cx.notify();
                            },
                        )))
                    }),
            )
    }
}
