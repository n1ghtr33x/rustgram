//! The topics of a group or of a bot as tabs beside its messages, and whether
//! a group is shown as topics or as one chat:
//! history_view_subsection_tabs.cpp and subsection_tabs_slider.cpp.

use super::forum::{GENERAL, Topic, topic_icon};
use crate::{
    app::rooms::Kind as Room,
    kit::{anim, emoji, icons::icon, lang::t, theme::c},
    telegram::model::{Chat, ChatKind, Message},
    ui::{Row, RowContext, Rustgram, badge, menu_item, menu_more, plate, popup, strip_tab},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Hsla, MouseButton, MouseDownEvent, Pixels, Point, ScrollHandle,
    Stateful, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    path::Path,
};
use tdlib_rs::functions;

/// chatTabsSlider.height
pub const ACROSS: f32 = 36.;
/// chatTabsVertical.width
pub const DOWN: f32 = 64.;
/// boxRadius, for what lies behind the pinned topics
const PINNED: f32 = 8.;
/// Where the places of the tabs are kept, beside the settings
const FILE: &str = "topic-tabs.txt";

/// SubsectionTabsMode
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Top,
    Left,
    Bottom,
}

/// SubsectionTabsAppearance
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Face {
    #[default]
    Both,
    Text,
    Icons,
}

/// How the tabs of one chat stand
type Look = (Place, Face);

#[derive(Default)]
pub struct Tabs {
    /// The groups and the bots whose topics are tabs: useSubsectionTabs
    pub chats: HashSet<i64>,
    /// The groups that are shown as one chat: viewForumAsMessages
    pub whole: HashSet<i64>,
    /// The topic that was open last in each: activeSubsectionThread
    pub last: HashMap<i64, i32>,
    /// The bots whose topics only they create
    pub strict: HashSet<i64>,
    /// The chats whose topics were asked for
    pub begun: HashSet<i64>,
    /// Read when the first tabs are drawn
    looks: OnceCell<HashMap<i64, Look>>,
    pub scroll: ScrollHandle,
    /// Where the menu of «All» is open, and whether its looks are
    menu: Option<(Point<Pixels>, bool)>,
}

/// Every line is a chat with the place of its tabs and what they show.
fn read(text: &str) -> HashMap<i64, Look> {
    let line = |line: &str| {
        let mut words = line.split(' ');
        let chat = words.next()?.parse().ok()?;
        let place = match words.next()? {
            "left" => Place::Left,
            "bottom" => Place::Bottom,
            _ => Place::Top,
        };
        let face = match words.next()? {
            "text" => Face::Text,
            "icons" => Face::Icons,
            _ => Face::Both,
        };
        Some((chat, (place, face)))
    };
    text.lines().filter_map(line).collect()
}

fn written(looks: &HashMap<i64, Look>) -> String {
    let line = |(chat, (place, face)): (&i64, &Look)| {
        let place = match place {
            Place::Top => "top",
            Place::Left => "left",
            Place::Bottom => "bottom",
        };
        let face = match face {
            Face::Both => "both",
            Face::Text => "text",
            Face::Icons => "icons",
        };
        format!("{chat} {place} {face}\n")
    };
    looks.iter().map(line).collect()
}

fn load(folder: &Path) -> HashMap<i64, Look> {
    std::fs::read_to_string(folder.join(FILE)).map(|text| read(&text)).unwrap_or_default()
}

/// Whether a message begins another topic than the one above it:
/// Element::recountThreadBarInBlocks. Gives the topic then.
pub fn topic_begins(rows: &[Row], ix: usize) -> Option<i32> {
    let topic = |row: &Row| match row {
        Row::Message { message, .. } => Some((message.thread as i32).max(GENERAL)),
        _ => None,
    };
    let own = topic(rows.get(ix)?)?;
    let before = rows[..ix].iter().rev().find_map(topic);
    (before != Some(own)).then_some(own)
}

impl Rustgram {
    /// Whether the topics of a chat are tabs beside its messages.
    pub fn has_tabs(&self, chat: i64) -> bool {
        self.forums.tabs.chats.contains(&chat) && self.forums.listed(chat).next().is_some()
    }

    /// The open chat, when it has its tabs beside it.
    pub fn tabs_shown(&self) -> Option<&Chat> {
        let chat = self.selected.filter(|chat| self.has_tabs(*chat))?;
        let covered = self.thread.as_ref().is_some_and(|thread| thread.topic.is_none());
        self.chat(chat).filter(|_| !covered)
    }

    /// Whether the messages of the open chat tell their topics apart: it
    /// shows all of them, and its topics are tabs.
    pub fn topics_barred(&self) -> bool {
        self.thread.is_none() && self.tabs_shown().is_some()
    }

    fn tabs_look(&self, chat: i64) -> Look {
        let looks = self.forums.tabs.looks.get_or_init(|| load(&self.layout.folder()));
        looks.get(&chat).copied().unwrap_or_default()
    }

    // ponytail: another window learns of it when it is opened anew.
    fn tabs_set(&mut self, chat: i64, look: Look, cx: &mut Context<Self>) {
        let folder = self.layout.folder();
        let mut looks = load(&folder);
        looks.insert(chat, look);
        if let Err(error) = std::fs::write(folder.join(FILE), written(&looks)) {
            eprintln!("{FILE}: {error}");
        }
        self.forums.tabs.looks = looks.into();
        cx.notify();
    }

    /// updateChatViewAsTopics, and what a new chat tells
    pub fn on_view_as_topics(&mut self, chat: i64, topics: bool) {
        match topics {
            true => self.forums.tabs.whole.remove(&chat),
            false => self.forums.tabs.whole.insert(chat),
        };
    }

    /// Whether the topics of a chat are tabs, as Telegram tells it of the
    /// group or of the bot. The list of the topics closes when they become
    /// tabs: closeAndShowHistory.
    pub fn on_tabs(&mut self, chat: i64, tabs: bool) {
        match tabs {
            true if self.forums.tabs.chats.insert(chat) => self.forums.open = self.forums.open.filter(|open| *open != chat),
            true => {}
            false => _ = self.forums.tabs.chats.remove(&chat),
        }
    }

    /// saveViewAsMessages: the group opens this way from now on.
    pub fn view_as_topics(&mut self, chat: i64, topics: bool, cx: &mut Context<Self>) {
        if self.forums.tabs.whole.contains(&chat) != topics {
            return;
        }
        self.on_view_as_topics(chat, topics);
        let Some(client) = self.client() else { return };
        self.request(cx, functions::toggle_chat_view_as_topics(chat, topics, client));
    }

    /// Opens a chat with tabs where it was left: at one of its topics or at
    /// all the messages.
    pub fn open_tabbed(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.forums.tabs.last.get(&chat).copied();
        match last.filter(|id| self.forums.topic(chat, *id).is_some()) {
            Some(id) => self.open_topic(chat, id, 0, window, cx),
            None => self.open_whole(chat, window, cx),
        }
    }

    /// The tabs are there from the first moment on, so the topics are asked
    /// for with the chat.
    pub fn tabs_follow(&mut self, chat: i64, topic: Option<i32>, cx: &mut Context<Self>) {
        if !self.forums.tabs.chats.contains(&chat) {
            return;
        }
        match topic {
            Some(id) => self.forums.tabs.last.insert(chat, id),
            None => self.forums.tabs.last.remove(&chat),
        };
        if self.forums.tabs.begun.insert(chat) {
            self.forums.next.insert(chat, (0, 0, 0));
            self.load_topics(chat, cx);
        }
        let at = topic.and_then(|id| self.forums.listed(chat).position(|topic| topic.id == id));
        self.forums.tabs.scroll.scroll_to_item(at.map_or(0, |at| at + 1));
    }

    /// The strip of the tabs, if this is where it stands.
    pub fn topic_tabs(&self, place: Place, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.tabs_shown()?;
        let (id, manages) = (chat.id, chat.manages);
        let (now, face) = self.tabs_look(id);
        if now != place {
            return None;
        }
        let down = place == Place::Left;
        let active = self.thread.as_ref().and_then(|thread| thread.topic);
        let topics: Vec<&Topic> = self.forums.listed(id).filter(|topic| !topic.hidden || manages).collect();
        let pinned = topics.iter().filter(|topic| topic.pinned).count();
        let all = self.all_tab(id, active.is_none(), down, scale, cx);
        let tabs = topics.into_iter().enumerate().map(|(ix, topic)| {
            let key = topic.id;
            let chosen = active == Some(key);
            let tab = match down {
                true => self.tab_down(chat, topic, chosen, ix == 0, scale),
                false => self.tab_across(chat, topic, chosen, face, topic.pinned && ix + 1 == pinned, scale),
            };
            let round = |ends: bool| if ends { PINNED } else { 0. };
            let (first, last) = (round(ix == 0), round(ix + 1 == pinned));
            let tab = tab
                .when(topic.pinned, |el| {
                    let el = el.bg(c("shadowFg")).rounded_tl(px(first)).rounded_br(px(last));
                    if down { el.rounded_tr(px(first)).rounded_bl(px(last)) } else { el.rounded_bl(px(first)).rounded_tr(px(last)) }
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    match event.modifiers().control {
                        true => this.room_ask(Room::Topic(id, key), window, cx),
                        false => this.open_topic(id, key, 0, window, cx),
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.menu = None;
                        this.chat_menu = None;
                        this.mute_forget();
                        this.forums.menu = Some((id, key, event.position));
                        cx.notify();
                    }),
                );
            // With one pinned topic there is nothing to put in order.
            if topic.pinned && pinned > 1 && manages {
                self.movable_topic(tab, (id, key as i64), topic.name.clone(), 160., !down, cx)
            } else {
                tab
            }
        });
        let tabs: Vec<_> = tabs.collect();
        // The switch of the places: chatTabsToggle
        let (sign, next) = match place {
            Place::Top => ("chat_menu_sidebar2", Place::Bottom),
            Place::Bottom => ("chat_menu_sidebar1", Place::Left),
            Place::Left => ("chat_menu_sidebar3", Place::Top),
        };
        let toggle = div()
            .id("tabs-place")
            .flex_none()
            .w(px(DOWN))
            .h(px(ACROSS))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(sign, c("menuIconFg"), scale))
            .on_click(cx.listener(move |this, _, _, cx| this.tabs_set(id, (next, face), cx)));
        let strip = div()
            .id("topic-tabs")
            .track_scroll(&self.forums.tabs.scroll)
            .size_full()
            .flex()
            .on_drop(cx.listener(|this, drag: &super::tidy::DragTopic, _, cx| this.drop_topic_here(drag, cx)))
            .child(all)
            .children(tabs);
        let strip = if down { strip.flex_col().overflow_y_scroll() } else { strip.overflow_x_scroll() };
        // The shadow stands where something is scrolled away.
        let scrolled = {
            let at = self.forums.tabs.scroll.offset();
            (if down { at.y } else { at.x }) < px(0.)
        };
        let shade = div().absolute().left_0().top_0().bg(c("shadowFg"));
        let shade = if down { shade.w_full().h(px(1.)) } else { shade.h_full().w(px(1.)) };
        let room = div().relative().flex_1().min_w_0().min_h_0().child(strip).children(scrolled.then_some(shade));
        let bar = div().flex_none().flex().bg(c("windowBg")).border_color(c("shadowFg")).child(toggle).child(room);
        Some(match place {
            Place::Left => bar.flex_col().w(px(DOWN + 1.)).h_full().border_r_1(),
            Place::Top => bar.w_full().h(px(ACROSS)).border_b_1(),
            Place::Bottom => bar.w_full().h(px(ACROSS)).border_b_1().border_t_1(),
        })
    }

    /// lng_filters_all_short: the messages of all topics
    fn all_tab(&self, id: i64, chosen: bool, down: bool, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let words = t("lng_filters_all_short");
        let tab = match down {
            true => {
                let color = c(if chosen { "windowActiveTextFg" } else { "windowSubTextFg" });
                // foldersAll in the place of a photo
                let sign = icon("folders_folders_all", color, scale * 28. / 36.).size(px(28.));
                down_tab(0, chosen, sign.into_any_element(), words)
            }
            false => strip_tab("topic-tabs", 0, chosen, 9.).h_full().child(words),
        };
        tab.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            match event.modifiers().control {
                true => this.room_ask(Room::Chat(id), window, cx),
                false => this.open_whole(id, window, cx),
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.forums.tabs.menu = Some((event.position, false));
                this.open_chat_menu(id, event.position, cx)
            }),
        )
    }

    fn tab_count(&self, chat: &Chat, topic: &Topic) -> Option<Div> {
        let muted = topic.muted.unwrap_or(chat.muted);
        let bg = if muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
        (topic.unread > 0).then(|| badge(topic.unread.to_string(), c(bg), c("dialogsUnreadFg"), 19.).px(px(5.)))
    }

    /// HorizontalButton. TopicTabText: a topic without an emoji of its own has
    /// its bubble only when the tabs show nothing but icons.
    fn tab_across(&self, chat: &Chat, topic: &Topic, chosen: bool, face: Face, pin: bool, scale: f32) -> Stateful<Div> {
        let general = topic.id == GENERAL;
        let sign = match face {
            Face::Text => None,
            _ if general => Some(div().child("#")),
            Face::Both if topic.emoji == 0 => None,
            _ => Some(topic_icon(topic, self.topic_emoji(topic.emoji, 18., scale), &self.custom, false, 18.)),
        };
        strip_tab("topic-tabs", topic.id as u64, chosen, 9.)
            .h_full()
            .gap(px(4.))
            .children(sign)
            .when(face != Face::Icons, |el| el.child(emoji::text(&topic.name)))
            .children(self.tab_count(chat, topic))
            // kHorizontalPinScale
            .when(pin, |el| {
                el.child(icon("dialogs_dialogs_pinned", c("dialogsUnreadBgMuted"), scale * 0.75).size(px(15.)))
            })
    }

    /// VerticalButton
    fn tab_down(&self, chat: &Chat, topic: &Topic, chosen: bool, first: bool, scale: f32) -> Stateful<Div> {
        let picture = topic_icon(topic, self.topic_emoji(topic.emoji, 28., scale), &self.custom, false, 28.);
        down_tab(topic.id as u64, chosen, picture.into_any_element(), &topic.name)
            .children(self.tab_count(chat, topic).map(|count| count.absolute().top(px(4.)).right(px(5.))))
            // kVerticalPinScale
            .when(topic.pinned && first, |el| {
                let pin = icon("dialogs_dialogs_pinned", c("dialogsUnreadBgMuted"), scale * 0.6).size(px(12.));
                el.child(pin.absolute().left(px(3.)).top(px(3.)))
            })
    }

    /// The entry of the menu of «All» that leads to the looks
    pub fn tabs_look_item(&self, chat: i64, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.forums.tabs.menu != Some((at, false)) || self.tabs_look(chat).0 == Place::Left {
            return None;
        }
        let words = t("lng_filters_tabs_subtitle");
        let item = menu_item("tabs-look", "menu_customize", words, scale);
        Some(menu_more(item, scale, cx, move |this, _| this.forums.tabs.menu = Some((at, true))))
    }

    pub fn tabs_look_back(&mut self) -> bool {
        let at = self.chat_menu.map(|(_, at)| at);
        let menu = self.forums.tabs.menu.as_mut().filter(|menu| menu.1 && Some(menu.0) == at);
        menu.map(|menu| menu.1 = false).is_some()
    }

    /// fillAppearanceMenu
    pub fn tabs_look_menu(&self, chat: i64, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.forums.tabs.menu.filter(|menu| *menu == (at, true))?;
        let (place, now) = self.tabs_look(chat);
        let faces = [
            (Face::Text, "lng_filters_tabs_text"),
            (Face::Both, "lng_filters_tabs_text_icons"),
            (Face::Icons, "lng_filters_tabs_icons"),
        ];
        let items = faces.map(|(face, words)| {
            let check = icon("player_player_check", c("mediaPlayerActiveFg"), scale);
            // The check stands in the place of an icon.
            let item = div().id(words).pl(px(54.)).pr(px(17.)).py(px(8.)).relative().cursor_pointer();
            item.hover(|s| s.bg(c("windowBgOver")))
                .child(anim::ripple("ripple", None))
                .children((face == now).then(|| check.absolute().left(px(15.)).top(px(5.))))
                .child(t(words))
                .on_click(cx.listener(move |this, _, _, cx| {
                this.chat_menu = None;
                this.forums.tabs.menu = None;
                this.tabs_set(chat, (place, face), cx);
            }))
        });
        Some(popup(at, items.into(), cx.listener(|this, _, _, cx| {
            this.chat_menu = None;
            this.forums.tabs.menu = None;
            cx.notify();
        })))
    }

    /// The topics of the messages of a group that is shown as one chat, and
    /// not as tabs: Message::refreshTopicButton
    pub fn rows_topics(&self) -> HashMap<i64, Topic> {
        let shown = self.selected.filter(|_| self.thread.is_none()).and_then(|id| self.chat(id));
        let Some(chat) = shown.filter(|chat| chat.forum && !self.forums.tabs.chats.contains(&chat.id)) else {
            return HashMap::new();
        };
        let ids: HashSet<i64> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Message { message, .. } => Some(message.thread),
                _ => None,
            })
            .collect();
        ids.into_iter().filter_map(|id| Some((id, self.forums.topic(chat.id, id as i32)?.clone()))).collect()
    }

    /// ForumThreadBar: the plate with the name of a topic, which leads there.
    pub fn topic_plate(&self, id: i32, scale: f32) -> Option<Div> {
        let topic = self.forums.topic(self.selected?, id)?;
        // titleWithIconOrLogo
        let sign = match id {
            GENERAL => div().child("#"),
            _ => topic_icon(topic, self.topic_emoji(topic.emoji, 18., scale), &self.custom, false, 18.),
        };
        // topicButtonArrowSkip and topicButtonArrowPosition
        let arrow = icon("dialogs_dialogs_topic_arrow", c("msgServiceFg"), scale).mt(px(1.));
        let name = div().min_w_0().truncate().child(emoji::text(&topic.name));
        Some(plate().max_w_full().flex().items_center().gap(px(4.)).pr(px(9.)).child(sign).child(name).child(arrow))
    }
}

/// topicButtonPadding, and topicButtonArrowSkip after the name
pub const BUTTON: f32 = 6. + 22. + 8. + 8.;

/// Message::paintTopicButton: the topic of a message under the name of its
/// author. A click goes to the message there.
pub fn topic_button(message: &Message, topic: &Topic, fg: Hsla, context: &RowContext) -> Stateful<Div> {
    let sign = match topic.id {
        GENERAL => div().w(px(18.)).child("#"),
        _ => topic_icon(topic, context.custom_picture(topic.emoji, 18.), &context.custom, false, 18.),
    };
    let arrow = icon("dialogs_dialogs_topic_arrow", fg, context.scale).absolute().right(px(8.)).top(px(6.));
    let (view, chat, id, at) = (context.view.clone(), context.chat, topic.id, message.id);
    div()
        .id(("topic-button", message.id as u64))
        .relative()
        .self_start()
        .max_w_full()
        .my(px(3.)) // topicButtonSkip
        .h(px(24.))
        .pl(px(6.))
        .pr(px(16.))
        .rounded_full()
        .bg(Hsla { a: fg.a / 8., ..fg })
        .flex()
        .items_center()
        .gap(px(4.))
        .text_color(fg)
        .cursor_pointer()
        .child(sign)
        .child(div().min_w_0().truncate().child(emoji::text(&topic.name)))
        .child(arrow)
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.open_topic(chat, id, at, window, cx));
        })
}

/// chatTabsVertical
fn down_tab(number: u64, chosen: bool, picture: AnyElement, name: &str) -> Stateful<Div> {
    let (fg, over) = if chosen { ("lightButtonFg", "lightButtonBgOver") } else { ("windowSubTextFg", "windowBgOver") };
    div()
        .id(("topic-tab", number))
        .relative()
        .flex_none()
        .w_full()
        .pt(px(8.)) // userpicTop
        .pb(px(8.))
        .flex()
        .flex_col()
        .items_center()
        .cursor_pointer()
        .text_color(c(fg))
        .child(anim::ripple_of("ripple", anim::Shape::Rect, over))
        .child(picture)
        .child(
            div()
                .mt(px(6.)) // nameTop
                .w(px(54.))
                .text_center()
                .text_size(px(10.))
                .line_height(px(13.))
                .line_clamp(3)
                .child(emoji::text(name)),
        )
        // ponytail: the line does not slide from tab to tab as the one of
        // the tabs in a row does.
        .when(chosen, |el| {
            let line = div().absolute().left_0().top(px(8.)).bottom(px(8.)).w(px(4.));
            el.child(line.rounded_r(px(4.)).bg(c("sliderBgActive")))
        })
}

/// The dashes on both sides of a plate that stands in its own place
pub fn dashes() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = crate::kit::backdrop::service_bg();
            // monoforumBarUserpicSkip is the width of the line, and a dash is
            // as long as two of them with its round ends.
            let (wide, step) = (px(2.), px(8.));
            let mut left = bounds.left();
            while left < bounds.right() {
                let dash = gpui::Bounds::new(point(left, bounds.top()), size(px(6.), wide));
                window.paint_quad(fill(dash, color).corner_radii(px(1.)));
                left += step;
            }
        },
    )
    .flex_1()
    .h(px(2.))
}

impl Rustgram {
    /// A group and a bot whose topics are tabs: `--demo=9400` and `--demo=9401`
    pub fn add_demo_tabs(&mut self) {
        const GROUP: i64 = 9400;
        const BOT: i64 = 9401;
        let mut group = Chat::new(GROUP, ChatKind::Group, "Темы вкладками");
        group.status = "318 участников".into();
        (group.forum, group.manages) = (true, true);
        group.power = crate::groups::manage::Power::ALL;
        let said = [
            (1, 47, "Тимур", "Всем привет! Тут темы стоят вкладками", 900),
            (2, 21, "Кирилл", "Где почитать про времена жизни?", 860),
            (2, 33, "Лена Соколова", "В книге, четвёртая глава", 850),
            (3, 33, "Лена Соколова", "Вышла новая версия клиента", 700),
            (3, 1, "Вы", "Обновляюсь 🚀", 690),
            (1, 47, "Тимур", "А когда встреча?", 640),
            (4, 21, "Кирилл", "Кто на выходных за город?", 500),
            (4, 47, "Тимур", "Я за, погода обещает быть хорошей", 490),
            (4, 1, "Вы", "И я поеду", 480),
        ];
        group.messages = said_in(&said);
        group.unread = 15;
        self.forums.add_demo(&group);
        let more = ["Сборка и выпуск", "Вопросы по async и потокам", "Книги", "Вакансии", "Встречи", "Железо"];
        for (name, color) in more.into_iter().zip([0xFFD67E, 0xCB86DB, 0xFF93B2, 0x6FB9F0, 0xFB6F5F, 0x8EEE98]) {
            self.forums.make_up(GROUP, None, name.into(), color);
        }
        for id in [2, 3] {
            if let Some(topic) = self.forums.topic_mut(GROUP, id) {
                topic.pinned = true;
            }
        }
        self.forums.put_in_order(GROUP, &[1, 3, 2]);
        let mut bot = Chat::new(BOT, ChatKind::Private, "Помощник с темами");
        (bot.status, bot.bot) = (t("lng_status_bot").into(), true);
        let said = [
            (2, 1, "Вы", "Придумай название для кофейни", 800),
            (2, BOT, "Помощник с темами", "«Третья чашка»", 790),
            (3, 1, "Вы", "Сколько будет 17 на 24?", 400),
            (3, BOT, "Помощник с темами", "408", 390),
        ];
        bot.messages = said_in(&said);
        for (name, color) in [("Кофейня", 0xFFD67E), ("Счёт в уме", 0x6FB9F0)] {
            self.forums.make_up(BOT, None, name.into(), color);
        }
        self.people.insert(BOT, crate::people::profile::Person { name: bot.title.clone(), bot: true, ..Default::default() });
        for mut chat in [group, bot] {
            self.on_tabs(chat.id, true);
            (chat.loaded, chat.complete, chat.start) = (true, true, 0);
            chat.place(crate::telegram::model::ALL, 1, false);
            chat.last = chat.messages.last().cloned();
            self.chats.push(chat);
        }
    }
}

fn said_in(said: &[(i64, i64, &str, &str, i64)]) -> Vec<Message> {
    let message = |(id, &(thread, sender_id, sender, text, ago)): (i64, &(i64, i64, &str, &str, i64))| Message {
        id,
        thread,
        sender_id,
        sender: sender.into(),
        text: text.into(),
        out: sender_id == 1,
        date: crate::telegram::model::now() - ago * 60,
        ..Message::default()
    };
    (1..).zip(said).map(message).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_of_the_tabs_are_kept() {
        let looks = HashMap::from([(-100, (Place::Left, Face::Icons)), (7, (Place::Bottom, Face::Both))]);
        assert_eq!(read(&written(&looks)), looks);
        assert_eq!(read("12 top text\nnonsense\n13"), HashMap::from([(12, (Place::Top, Face::Text))]));
    }

    #[test]
    fn a_bar_stands_where_another_topic_begins() {
        let row = |thread: i64| Row::Message {
            message: Message { thread, ..Message::default() },
            first: true,
            last: true,
            read: true,
            face: None,
            album: Vec::new(),
        };
        let rows = [Row::Day("day".into()), row(0), row(1), row(5), Row::Day("next".into()), row(5), Row::Unread, row(2)];
        let bars: Vec<_> = (0..rows.len()).map(|ix| topic_begins(&rows, ix)).collect();
        assert_eq!(bars, [None, Some(1), None, Some(5), None, None, None, Some(2)]);
    }
}
