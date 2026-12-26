//! The sticker sets in the settings: one's own, popular ones and the archive.

use crate::{
    kit::boxes::Dialog,
    kit::emoji, telegram::model,
    settings::window::{Page, note, plain_row},
    people::strangers::Set,
    telegram::td::{sticker_items, still_file},
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, ObjectFit, Pixels, Point, Stateful, Window,
    div, img, prelude::*, px,
};
use tdlib_rs::{
    enums::{StickerFormat, StickerSet, StickerSets, StickerType, TrendingStickerSets},
    functions, types,
};

const LIMIT: i32 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Mine,
    Popular,
    Archive,
    /// Those the user has made
    Own,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: i64,
    title: String,
    /// The short name, as in links
    name: String,
    size: i32,
    /// A picture of it, or zero
    cover: i32,
    /// Whether it is among the user's own
    mine: bool,
}

#[derive(Default)]
pub struct Sets {
    tab: Tab,
    rows: Vec<Row>,
    loading: bool,
    /// The place in the list and where its menu is open
    pub menu: Option<(usize, Point<Pixels>)>,
}

/// What can be drawn of a sticker without moving
fn picture(sticker: &types::Sticker) -> Option<&types::File> {
    let whole = Some(&sticker.sticker).filter(|_| sticker.format == StickerFormat::Webp);
    sticker.thumbnail.as_ref().and_then(still_file).or(whole)
}

fn cover(info: &types::StickerSetInfo) -> i32 {
    let own = info.thumbnail.as_ref().and_then(still_file);
    own.or_else(|| info.covers.iter().find_map(picture)).map_or(0, |file| file.id)
}

fn step(len: usize, at: usize, by: isize) -> Option<usize> {
    at.checked_add_signed(by).filter(|to| *to < len && at < len)
}

fn demo(tab: Tab) -> Vec<Row> {
    let row = |id, title: &str, size| Row {
        id,
        title: title.into(),
        name: id.to_string(),
        size,
        cover: 2,
        mine: matches!(tab, Tab::Mine | Tab::Own),
    };
    match tab {
        Tab::Mine => vec![row(1, "Котики", 24), row(2, "Рыжие и грустные", 31), row(3, "Праздники 🎄", 12)],
        Tab::Popular => vec![row(4, "Весёлые лисы", 40), row(5, "Рабочие будни", 18)],
        Tab::Archive => vec![row(6, "Старые мемы", 55)],
        Tab::Own => vec![row(7, "Мои рисунки", 5)],
    }
}

impl Sets {
    pub fn add_demo(&mut self, set: Option<(String, String)>, title: String, count: i32) {
        match set {
            Some((name, _)) => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.name == name) {
                    row.size += count;
                }
            }
            None => {
                let id = 100 + self.rows.len() as i64;
                let name = id.to_string();
                self.rows.insert(0, Row { id, title, name, size: count, cover: 2, mine: true });
            }
        }
    }

    pub fn rename_demo(&mut self, name: &str, title: String) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.name == name) {
            row.title = title;
        }
    }

    pub fn titles(&self) -> impl Iterator<Item = (i64, String)> {
        let mine = self.rows.iter().filter(|_| self.tab == Tab::Mine);
        mine.map(|row| (row.id, row.title.clone()))
    }

    pub fn title_of(&self, set: i64) -> Option<String> {
        self.rows.iter().find(|row| row.id == set).map(|row| row.title.clone())
    }

    pub fn drop_demo(&mut self, name: &str) {
        self.rows.retain(|row| row.name != name);
    }
}

impl Rustgram {
    pub fn show_own_sets(&mut self, cx: &mut Context<Self>) {
        if self.sets.tab != Tab::Mine {
            self.sets.rows.clear();
        }
        self.sets.tab = Tab::Mine;
        self.load_sets(cx);
    }

    pub fn load_sets(&mut self, cx: &mut Context<Self>) {
        self.sets.menu = None;
        let tab = self.sets.tab;
        let Some(client) = self.client() else {
            self.sets.rows = demo(tab);
            cx.notify();
            return;
        };
        self.sets.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let kind = StickerType::Regular;
            let found = match tab {
                Tab::Mine => functions::get_installed_sticker_sets(kind, client)
                    .await
                    .map(|StickerSets::StickerSets(found)| found.sets),
                Tab::Popular => functions::get_trending_sticker_sets(kind, 0, LIMIT, client)
                    .await
                    .map(|TrendingStickerSets::TrendingStickerSets(found)| found.sets),
                Tab::Own => functions::get_owned_sticker_sets(0, LIMIT, client)
                    .await
                    .map(|StickerSets::StickerSets(found)| found.sets),
                Tab::Archive => functions::get_archived_sticker_sets(kind, 0, LIMIT, client)
                    .await
                    .map(|StickerSets::StickerSets(found)| found.sets),
            };
            let bare = this.update(cx, |this, cx| {
                if this.sets.tab != tab {
                    return Vec::new();
                }
                this.sets.loading = false;
                cx.notify();
                let found = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.sets.rows.clear();
                        this.notify_user("Не удалось загрузить наборы".into(), cx);
                        return Vec::new();
                    }
                };
                this.sets.rows = found
                    .iter()
                    .map(|info| Row {
                        id: info.id,
                        title: info.title.clone(),
                        name: info.name.clone(),
                        size: info.size,
                        cover: cover(info),
                        mine: info.is_installed && !info.is_archived,
                    })
                    .collect();
                let covers: Vec<i32> =
                    this.sets.rows.iter().map(|row| row.cover).filter(|file| *file != 0).collect();
                this.want_files(&covers, cx);
                let bare = this.sets.rows.iter().filter(|row| row.cover == 0);
                bare.map(|row| row.id).collect::<Vec<_>>()
            });
            // Some have no picture of their own, so their first sticker is taken.
            for id in bare.unwrap_or_default() {
                let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(id, client).await
                else {
                    continue;
                };
                let Some(file) = set.stickers.iter().find_map(picture).map(|file| file.id) else {
                    continue;
                };
                let goes_on = this.update(cx, |this, cx| {
                    if this.sets.tab == tab
                        && let Some(row) = this.sets.rows.iter_mut().find(|row| row.id == id)
                    {
                        row.cover = file;
                        this.want_files(&[file], cx);
                        cx.notify();
                    }
                    this.sets.tab == tab
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Shows a set in a box.
    pub fn present_set(&mut self, set: types::StickerSet, window: &mut Window, cx: &mut Context<Self>) {
        for sticker in &set.stickers {
            if let Some(file) = picture(sticker) {
                self.fetch(file, cx);
            }
        }
        let items = sticker_items(&set.stickers);
        let installed = set.is_installed && !set.is_archived;
        let set = Set { id: set.id, title: set.title, installed, items, owned: set.is_owned };
        self.ask(Dialog::Stickers(set), window, cx);
    }

    fn open_set(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.sets.rows.get(at).cloned() else { return };
        let Some(client) = self.client() else {
            let items = model::demo_stickers();
            let owned = self.sets.tab == Tab::Own;
            let set = Set { id: row.id, title: row.title, installed: row.mine, items, owned };
            return self.ask(Dialog::Stickers(set), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_sticker_set(row.id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(StickerSet::StickerSet(set)) => this.present_set(set, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось открыть набор".into(), cx);
                }
            });
        })
        .detach();
    }

    /// Reads the list again if it is on the screen.
    pub fn refresh_sets(&mut self, cx: &mut Context<Self>) {
        if self.client().is_some()
            && self.settings.as_ref().is_some_and(|settings| settings.page() == Page::Stickers)
        {
            self.load_sets(cx);
        }
    }

    fn move_set(&mut self, at: usize, by: isize, cx: &mut Context<Self>) {
        self.sets.menu = None;
        cx.notify();
        let Some(to) = step(self.sets.rows.len(), at, by) else { return };
        self.sets.rows.swap(at, to);
        let Some(client) = self.client() else { return };
        let ids = self.sets.rows.iter().map(|row| row.id).collect();
        cx.spawn(async move |this, cx| {
            let kind = StickerType::Regular;
            let done = functions::reorder_installed_sticker_sets(kind, ids, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.reload_stickers(cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                    this.refresh_sets(cx);
                }
            });
        })
        .detach();
    }

    /// Adds a set, puts it away or takes it out for good.
    fn change_set(&mut self, at: usize, keep: bool, archive: bool, cx: &mut Context<Self>) {
        self.sets.menu = None;
        cx.notify();
        let Some(id) = self.sets.rows.get(at).map(|row| row.id) else { return };
        let text = match (keep, archive) {
            (_, true) => "Набор в архиве",
            (true, _) => "Набор добавлен",
            _ => "Набор удалён",
        };
        let Some(client) = self.client() else {
            self.sets.rows.remove(at);
            return self.notify_user(text.into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let done = functions::change_sticker_set(id, keep, archive, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.notify_user(text.into(), cx);
                    this.reload_stickers(cx);
                    this.refresh_sets(cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    pub fn stickers_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sets = &self.sets;
        let tabs = [
            (Tab::Mine, "sets-mine", "Мои"),
            (Tab::Popular, "sets-popular", "Популярные"),
            (Tab::Archive, "sets-archive", "Архив"),
            (Tab::Own, "sets-own", "Созданные"),
        ]
        .map(|(tab, id, label)| {
            let on = sets.tab == tab;
            div()
                .id(id)
                .flex_1()
                .h(px(43.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .border_b_2()
                .border_color(if on { c("windowActiveTextFg") } else { c("windowBg").opacity(0.) })
                .text_color(c(if on { "windowActiveTextFg" } else { "windowSubTextFg" }))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.sets.tab != tab {
                        this.sets = Sets { tab, ..Sets::default() };
                        this.load_sets(cx);
                    }
                }))
        });
        let mut body = vec![div().flex_none().flex().px(px(12.)).children(tabs).into_any_element()];
        if sets.tab == Tab::Own {
            body.push(
                plain_row("set-new".to_string())
                    .child(div().text_color(c("windowActiveTextFg")).child("Создать набор"))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_stickers(None, window, cx)))
                    .into_any_element(),
            );
        }
        if sets.rows.is_empty() {
            let text = if sets.loading { "Загрузка..." } else { "Здесь пока ничего нет." };
            body.push(note(text).pt(px(12.)).into_any_element());
            return body;
        }
        for (at, row) in sets.rows.iter().enumerate() {
            let mine = row.mine;
            let cover = self.files.get(&row.cover).map(|path| {
                img(path.clone()).size_full().object_fit(ObjectFit::Contain)
            });
            let count = model::plural(row.size, ["стикер", "стикера", "стикеров"]);
            body.push(
                plain_row(format!("sticker-set-{at}"))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(div().flex_none().size(px(40.)).children(cover))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(emoji::text(&row.title)),
                                    )
                                    .child(
                                        div()
                                            .text_color(c("windowSubTextFg"))
                                            .child(format!("{} {count}", row.size)),
                                    ),
                            ),
                    )
                    .when(!mine, |el| {
                        let label = if sets.tab == Tab::Archive { "Вернуть" } else { "Добавить" };
                        el.child(
                            div()
                                .id(("set-add", at))
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("windowActiveTextFg"))
                                .child(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.change_set(at, true, false, cx)
                                })),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.open_set(at, window, cx)))
                    .when(matches!(sets.tab, Tab::Mine | Tab::Own), |el| {
                        el.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                this.sets.menu = Some((at, event.position));
                                cx.notify();
                            }),
                        )
                    })
                    .into_any_element(),
            );
        }
        if sets.tab == Tab::Mine {
            body.push(
                note("Правая кнопка мыши на наборе – порядок, архив и удаление.").into_any_element(),
            );
        }
        body
    }

    pub fn render_set_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, place) = self.sets.menu?;
        let count = self.sets.rows.len();
        let mut items: Vec<Stateful<Div>> = Vec::new();
        let view = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |this, cx| {
                this.sets.menu = None;
                cx.notify();
            });
        };
        if self.sets.tab == Tab::Own {
            let row = self.sets.rows.get(at)?;
            let (name, title) = (row.name.clone(), row.title.clone());
            let set = (name.clone(), title.clone());
            items.push(menu_item("set-grow", "menu_add", "Добавить стикеры", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.sets.menu = None;
                    this.pick_stickers(Some(set.clone()), window, cx);
                }),
            ));
            let old = (name.clone(), title.clone());
            items.push(menu_item("set-name", "menu_edit", "Переименовать", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.ask_set_name(old.0.clone(), old.1.clone(), window, cx)
                }),
            ));
            items.push(menu_item("set-drop", "menu_delete", "Удалить у всех", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.ask_drop_set(name.clone(), title.clone(), window, cx)
                }),
            ));
            return Some(popup(place, items, move |_, window, cx| close(window, cx)));
        }
        for (id, name, label, by) in
            [("set-up", "menu_move_up", "Выше", -1), ("set-down", "menu_move_down", "Ниже", 1)]
        {
            if step(count, at, by).is_some() {
                items.push(
                    menu_item(id, name, label, scale)
                        .on_click(cx.listener(move |this, _, _, cx| this.move_set(at, by, cx))),
                );
            }
        }
        items.push(
            menu_item("set-archive", "menu_archive", "В архив", scale)
                .on_click(cx.listener(move |this, _, _, cx| this.change_set(at, false, true, cx))),
        );
        items.push(
            menu_item("set-remove", "menu_delete", "Удалить", scale)
                .on_click(cx.listener(move |this, _, _, cx| this.change_set(at, false, false, cx))),
        );
        Some(popup(place, items, move |_, window, cx| close(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_move_only_within_the_list() {
        assert_eq!(step(3, 0, -1), None);
        assert_eq!(step(3, 0, 1), Some(1));
        assert_eq!(step(3, 2, 1), None);
        assert_eq!(step(0, 0, 1), None);
    }
}
