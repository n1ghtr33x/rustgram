//! The colours of a name and of a profile, with the icons of their patterns
//! and the emoji status of a chat. The user chooses them for the account, an
//! admin for a channel or a group. boxes/peers/edit_peer_color_box.cpp

use super::{Sheet, boost::Need};
use crate::{
    kit::{
        emoji,
        icons::icon,
        lang::{t, tn},
        scroll,
        theme::{self, c},
    },
    messages::reactions::pixels,
    people::tints,
    settings::window::{gap, note, plain_row},
    stars::sheet::{Bill, WIDE},
    stickers::{
        custom::{custom_cell, thing_picture},
        panel::EmojiRow,
        panel_find::{made_up_custom, want},
        status::custom_items,
    },
    telegram::model::StickerItem,
    ui::{Rustgram, strip_tab},
};
use gpui::{
    AnyElement, Background, Context, Div, FontWeight, Hsla, PathBuilder, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb,
};
use std::{future::Future, sync::RwLock};
use tdlib_rs::{
    enums::{self, EmojiStatusCustomEmojis, EmojiStatusType, Stickers},
    functions, types,
};

/// ponytail: so many emoji are drawn at once in a grid; a list as in
/// stickers/status.rs if more of them are ever to be shown.
const MOST: usize = 64;
/// How many circles stand in a row: of names and of profiles
const ROW: [usize; 2] = [7, 8];
/// settingsColorRadioMargin and settingsColorRadioSkip
const MARGIN: f32 = 17.;
const SKIP: f32 = 13.;

/// A colour that Telegram offers: for the day and for the night, and the level
/// that a group and a channel need for it. Those of the theme have no colours here.
#[derive(Clone, Debug, Default, PartialEq)]
struct Paint {
    id: i32,
    sides: [Vec<Hsla>; 2],
    levels: [i32; 2],
}

/// Of names and of profiles, in the order of Telegram
static OFFERED: RwLock<[Vec<Paint>; 2]> = RwLock::new([Vec::new(), Vec::new()]);

fn sides(light: &[i32], dark: &[i32]) -> [Vec<Hsla>; 2] {
    [light, dark].map(|side| side.iter().map(|color| rgb(*color as u32 & 0xff_ff_ff).into()).collect())
}

pub fn learn_names(u: &types::UpdateAccentColors) {
    theme::learn_accents(u.colors.iter().map(|color| (color.id, color.built_in_accent_color_id)));
    let paints = u.available_accent_color_ids.iter().map(|id| match u.colors.iter().find(|color| color.id == *id) {
        Some(color) => Paint {
            id: *id,
            sides: sides(&color.light_theme_colors, &color.dark_theme_colors),
            levels: [0, color.min_channel_chat_boost_level],
        },
        None => Paint { id: *id, ..Paint::default() },
    });
    OFFERED.write().unwrap()[0] = paints.collect();
    theme::learn_exact(u.colors.iter().filter_map(|color| {
        let [day, night] = sides(&color.light_theme_colors, &color.dark_theme_colors);
        Some((color.id, [*day.first()?, *night.first()?]))
    }));
}

pub fn learn_profiles(u: &types::UpdateProfileAccentColors) {
    tints::learn(&u.colors);
    let found = |id: &i32| {
        let color = u.colors.iter().find(|color| color.id == *id)?;
        let sides = sides(&color.light_theme_colors.palette_colors, &color.dark_theme_colors.palette_colors);
        let levels = [color.min_supergroup_chat_boost_level, color.min_channel_chat_boost_level];
        Some(Paint { id: *id, sides, levels })
    };
    OFFERED.write().unwrap()[1] = u.available_accent_color_ids.iter().filter_map(found).collect();
}

/// What is offered now. Before Telegram has told, the colours of the theme
fn offered(profile: bool) -> Vec<Paint> {
    let known = OFFERED.read().unwrap()[profile as usize].clone();
    if !profile && known.is_empty() {
        return (0..theme::ACCENTS as i32).map(|id| Paint { id, ..Paint::default() }).collect();
    }
    known
}

impl Paint {
    fn colors(&self) -> Vec<Hsla> {
        let side = &self.sides[theme::night() as usize];
        if side.is_empty() { vec![theme::accent_name(self.id.max(0) as usize)] } else { side.clone() }
    }
}

/// How a name and a profile look. No colour of a profile is -1, no emoji is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    name: i32,
    reply: i64,
    profile: i32,
    logo: i64,
    status: i64,
}

/// What can be chosen among emoji
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Reply,
    Logo,
    Status,
}

impl Look {
    fn emoji(&mut self, part: Part) -> &mut i64 {
        match part {
            Part::Reply => &mut self.reply,
            Part::Logo => &mut self.logo,
            Part::Status => &mut self.status,
        }
    }
}

/// What goes to Telegram, each with a request of its own
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Name,
    Profile,
    Status,
}

fn changes(was: &Look, look: &Look) -> Vec<Change> {
    let differs = [
        (Change::Name, (was.name, was.reply) != (look.name, look.reply)),
        (Change::Profile, (was.profile, was.logo) != (look.profile, look.logo)),
        (Change::Status, was.status != look.status),
    ];
    differs.into_iter().filter(|(_, differs)| *differs).map(|(change, _)| change).collect()
}

/// What the level of a chat does not allow yet, as Apply looks for it
fn lacks(level: i32, look: &Look, sent: &[Change], group: bool, features: &types::ChatBoostFeatures) -> Option<Need> {
    let color = |profile: bool, id: i32| {
        let paint = offered(profile).into_iter().find(|paint| paint.id == id);
        paint.map_or(0, |paint| paint.levels[!group as usize])
    };
    let (mut status, mut sign, mut paint) = (0, 0, 0);
    for change in sent {
        match change {
            Change::Name => {
                paint = paint.max(color(false, look.name));
                sign = sign.max(if look.reply != 0 { features.min_background_custom_emoji_boost_level } else { 0 });
            }
            Change::Profile => {
                paint = paint.max(color(true, look.profile));
                sign = sign.max(if look.logo != 0 { features.min_profile_background_custom_emoji_boost_level } else { 0 });
            }
            Change::Status if look.status != 0 => status = features.min_emoji_status_boost_level,
            Change::Status => {}
        }
    }
    let all = [(status, Need::Status), (sign, Need::Color(sign)), (paint, Need::Color(paint))];
    all.into_iter().find(|(needed, _)| level < *needed).map(|(_, need)| need)
}

/// Sends one change after another. One that Telegram has already is no reason
/// to leave out the next.
async fn each<F: Future<Output = Result<(), types::Error>>>(
    sent: Vec<Change>,
    send: impl Fn(Change) -> F,
) -> Result<(), types::Error> {
    for change in sent {
        match send(change).await {
            Err(error) if error.message != "CHAT_NOT_MODIFIED" => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

async fn send(chat: Option<i64>, look: Look, sent: Vec<Change>, client: i32) -> Result<(), types::Error> {
    each(sent, async |change| {
        match (change, chat) {
            (Change::Name, None) => functions::set_accent_color(look.name, look.reply, client).await?,
            (Change::Name, Some(chat)) => functions::set_chat_accent_color(chat, look.name, look.reply, client).await?,
            (Change::Profile, None) => functions::set_profile_accent_color(look.profile, look.logo, client).await?,
            (Change::Profile, Some(chat)) => {
                functions::set_chat_profile_accent_color(chat, look.profile, look.logo, client).await?
            }
            // The user's own status has a box of its own, with a time.
            (Change::Status, None) => {}
            (Change::Status, Some(chat)) => {
                let status = (look.status != 0).then_some(types::EmojiStatus {
                    r#type: EmojiStatusType::CustomEmoji(types::EmojiStatusTypeCustomEmoji { custom_emoji_id: look.status }),
                    expiration_date: 0,
                });
                functions::set_chat_emoji_status(chat, status, client).await?
            }
        }
        Ok(())
    })
    .await
}

async fn read(chat: Option<i64>, client: i32) -> Result<Look, types::Error> {
    let status = |status: &Option<types::EmojiStatus>| match status.as_ref().map(|status| &status.r#type) {
        Some(EmojiStatusType::CustomEmoji(emoji)) => emoji.custom_emoji_id,
        _ => 0,
    };
    Ok(match chat {
        None => {
            let enums::User::User(me) = functions::get_me(client).await?;
            Look {
                name: me.accent_color_id,
                reply: me.background_custom_emoji_id,
                profile: me.profile_accent_color_id,
                logo: me.profile_background_custom_emoji_id,
                status: status(&me.emoji_status),
            }
        }
        Some(chat) => {
            let enums::Chat::Chat(chat) = functions::get_chat(chat, client).await?;
            Look {
                name: chat.accent_color_id,
                reply: chat.background_custom_emoji_id,
                profile: chat.profile_accent_color_id,
                logo: chat.profile_background_custom_emoji_id,
                status: status(&chat.emoji_status),
            }
        }
    })
}

#[derive(Clone)]
pub struct Colors {
    /// A channel or a group; nothing is the user
    chat: Option<i64>,
    group: bool,
    /// The user has two tabs: the profile and the name
    profile: bool,
    /// What Telegram has now, and nothing until it has told
    was: Option<Look>,
    look: Look,
    features: Option<types::ChatBoostFeatures>,
    level: i32,
    /// To choose from: for the patterns and for the status
    icons: Vec<StickerItem>,
    statuses: Vec<StickerItem>,
    /// Those that are worn and may be none of the others
    worn: Vec<StickerItem>,
    open: Option<Part>,
}

enum End {
    Done,
    Lacks(Need),
    /// What Telegram has now, if something may have been sent
    Failed(types::Error, Option<Look>),
}

/// The circle of ColorSample: of one colour, of two halves, or of two halves
/// with a third colour between them
fn sample(colors: &[Hsla], side: f32) -> Div {
    let first = colors.first().copied().unwrap_or_default();
    let fill: Background = match colors.get(1) {
        Some(second) => linear_gradient(135., linear_color_stop(first, 0.5), linear_color_stop(*second, 0.5)),
        None => first.into(),
    };
    let middle = colors.get(2).copied().map(|third| {
        // settingsColorSampleCenter: 6 of 20, turned by half a right angle
        let half = side * 6. / 20. / 2. * std::f32::consts::SQRT_2;
        canvas(|_, _, _| (), move |bounds, _, window: &mut Window, _| {
            let center = bounds.center();
            let mut path = PathBuilder::fill();
            path.move_to(center + point(px(0.), px(-half)));
            path.line_to(center + point(px(half), px(0.)));
            path.line_to(center + point(px(0.), px(half)));
            path.line_to(center + point(px(-half), px(0.)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, third);
            }
        })
        .absolute()
        .inset_0()
    });
    div().relative().flex_none().size(px(side)).rounded_full().bg(fill).children(middle)
}

impl Rustgram {
    fn colors(&mut self, serial: u64) -> Option<&mut Colors> {
        match &mut self.star_bill(serial)?.page {
            crate::stars::sheet::Page::Premium(sheet) => match &mut **sheet {
                Sheet::Colors(colors) => Some(colors),
                _ => None,
            },
            _ => None,
        }
    }

    /// The box of the user, or of a channel or group that the user runs
    pub fn ask_colors(&mut self, chat: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let look = Look { name: 0, reply: 0, profile: -1, logo: 0, status: 0 };
        let mut colors = Colors {
            chat,
            group: chat.is_some_and(|chat| !self.is_channel(chat)),
            profile: true,
            was: None,
            look,
            features: None,
            level: 0,
            icons: Vec::new(),
            statuses: Vec::new(),
            worn: Vec::new(),
            open: None,
        };
        let client = self.client();
        if client.is_none() {
            let id = chat.unwrap_or(self.me);
            let usual = Look { name: theme::accent(id) as i32, profile: tints::worn(id).unwrap_or(-1), ..look };
            colors.look = self.premium.looks.get(&id).copied().unwrap_or(usual);
            colors.was = Some(colors.look);
            (colors.level, colors.features) = (2, Some(super::boost::made_up()));
            colors.icons = made_up_custom().into_iter().cycle().take(20).collect();
            colors.statuses = colors.icons.clone();
        }
        let serial = self.star_open(crate::stars::sheet::Page::Premium(Box::new(Sheet::Colors(colors))), window, cx);
        if let Some(client) = client {
            self.colors_load(serial, chat, client, cx);
        }
    }

    fn colors_load(&mut self, serial: u64, chat: Option<i64>, client: i32, cx: &mut Context<Self>) {
        let channel = chat.is_some_and(|chat| self.is_channel(chat));
        cx.spawn(async move |this, cx| {
            let look = read(chat, client).await;
            let worn = match &look {
                Ok(look) => custom_items(&[look.reply, look.logo, look.status], client).await,
                Err(_) => Vec::new(),
            };
            let mut level = 0;
            let mut features = None;
            if let Some(chat) = chat {
                if let Ok(enums::ChatBoostStatus::ChatBoostStatus(status)) = functions::get_chat_boost_status(chat, client).await {
                    level = status.level;
                }
                if let Ok(enums::ChatBoostFeatures::ChatBoostFeatures(found)) =
                    functions::get_chat_boost_features(channel, client).await
                {
                    features = Some(found);
                }
            }
            let open = this.update(cx, |this, cx| {
                match look {
                    Ok(look) => {
                        if let Some(colors) = this.colors(serial) {
                            (colors.was, colors.look, colors.worn) = (Some(look), look, worn);
                            (colors.level, colors.features) = (level, features);
                        }
                    }
                    Err(error) => this.star_unread(serial, &error, cx),
                }
                cx.notify();
                this.colors(serial).is_some()
            });
            if !open.unwrap_or(false) {
                return;
            }
            let icons = functions::get_default_background_custom_emoji_stickers(client).await;
            let icons = icons.map_or(Vec::new(), |Stickers::Stickers(found)| crate::telegram::td::sticker_items(&found.stickers));
            let mut ids: Vec<i64> = Vec::new();
            if chat.is_some() {
                let found = [
                    functions::get_themed_chat_emoji_statuses(client).await,
                    functions::get_default_chat_emoji_statuses(client).await,
                ];
                for EmojiStatusCustomEmojis::EmojiStatusCustomEmojis(found) in found.into_iter().flatten() {
                    ids.extend(found.custom_emoji_ids.into_iter().filter(|id| !ids.contains(id)).collect::<Vec<_>>());
                }
            }
            ids.truncate(MOST);
            let statuses = if ids.is_empty() { Vec::new() } else { custom_items(&ids, client).await };
            let _ = this.update(cx, |this, cx| {
                if let Some(colors) = this.colors(serial) {
                    colors.icons = icons.into_iter().take(MOST).collect();
                    colors.statuses = statuses;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Apply: what differs goes to Telegram. The level of a chat is asked for
    /// at this very moment.
    pub fn premium_color(&mut self, serial: u64, colors: Colors, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(was), look, chat) = (colors.was, colors.look, colors.chat) else { return };
        let sent = changes(&was, &look);
        if sent.is_empty() {
            return self.star_close(serial, window, cx);
        }
        if chat.is_none() && !self.may_have_status() {
            return self.premium_needed("peer_colors", t("lng_premium_summary_about_peer_colors").into(), cx);
        }
        let Some(client) = self.client() else {
            let lacks = colors.features.as_ref().filter(|_| chat.is_some());
            let end = match lacks.and_then(|features| lacks_of(&colors, &sent, features)) {
                Some(need) => End::Lacks(need),
                None => End::Done,
            };
            return self.colors_ended(serial, chat, look, &sent, end, window, cx);
        };
        let request = {
            let sent = sent.clone();
            async move {
                if let Some(chat) = chat {
                    let Some(features) = &colors.features else {
                        return End::Failed(types::Error { code: 400, message: t("own_could_not_change_the_color").into() }, None);
                    };
                    match functions::get_chat_boost_status(chat, client).await {
                        Ok(enums::ChatBoostStatus::ChatBoostStatus(status)) => {
                            if let Some(need) = lacks(status.level, &look, &sent, colors.group, features) {
                                return End::Lacks(need);
                            }
                        }
                        Err(error) => return End::Failed(error, None),
                    }
                }
                match send(chat, look, sent, client).await {
                    Ok(()) => End::Done,
                    // The button waits for what has become of it.
                    Err(error) => End::Failed(error, read(chat, client).await.ok()),
                }
            }
        };
        self.star_wait(serial, request, window, cx, move |this, end, window, cx| {
            this.colors_ended(serial, chat, look, &sent, end, window, cx)
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn colors_ended(
        &mut self,
        serial: u64,
        chat: Option<i64>,
        look: Look,
        sent: &[Change],
        end: End,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match end {
            End::Done => {
                let id = chat.unwrap_or(self.me);
                if self.client().is_none() {
                    self.premium.looks.insert(id, look);
                    theme::paint(id, look.name);
                    tints::wear(id, look.profile);
                }
                let words = match (chat, sent.contains(&Change::Name)) {
                    (None, true) => "lng_settings_color_changed",
                    (None, false) => "lng_settings_color_changed_profile",
                    (Some(_), true) => "lng_settings_color_changed_channel",
                    (Some(_), false) => "lng_settings_color_changed_profile_channel",
                };
                self.notify_user(t(words).into(), cx);
                self.star_close(serial, window, cx);
            }
            // It lies over this box, where the choice stays as it was.
            End::Lacks(need) => {
                if let (Some(chat), true) = (chat, self.colors(serial).is_some()) {
                    self.boost_need(chat, need, window, cx);
                }
            }
            // The choice stays, and the next press sends what is still missing.
            End::Failed(error, now) => {
                self.premium_failed(serial, &error, cx);
                if let (Some(colors), Some(now)) = (self.colors(serial), now) {
                    colors.was = Some(now);
                }
            }
        }
        cx.notify();
    }

    /// What is on its way does not change any more.
    fn colors_change(&mut self, serial: u64, cx: &mut Context<Self>, change: impl FnOnce(&mut Colors)) {
        if self.star_bill(serial).is_none_or(|bill| bill.busy.is_some()) {
            return;
        }
        if let Some(colors) = self.colors(serial) {
            change(colors);
        }
        cx.notify();
    }

    pub fn colors_box(&self, bill: &Bill, colors: &Colors, cx: &mut Context<Self>) -> Div {
        let (serial, own) = (bill.serial, colors.chat.is_none());
        let title = if own { "lng_settings_color_title" } else { "lng_edit_channel_color" };
        let sheet = self.star_plain(bill, t(title), cx);
        if colors.was.is_none() {
            let wait = crate::kit::anim::infinite_radial("colors-wait", 32., 3., c("windowActiveTextFg"));
            let body = match &bill.told {
                Some(told) => div().px(px(22.)).text_color(c("attentionButtonFg")).child(told.clone()),
                None => div().child(wait),
            };
            return sheet.child(div().h(px(200.)).flex().items_center().justify_center().child(body));
        }
        let tabs = own.then(|| {
            let tabs = [(true, "lng_settings_color_tab_profile"), (false, "lng_settings_color_tab_name")];
            let tabs = tabs.map(|(profile, words)| {
                strip_tab("color-tabs", profile as u64, colors.profile == profile, 9.).child(t(words)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.colors_change(serial, cx, |colors| (colors.profile, colors.open) = (profile, None))
                    },
                ))
            });
            div().flex().px(px(13.)).border_b_1().border_color(c("shadowFg")).children(tabs)
        });
        let mut body = Vec::new();
        if !own && !colors.group || own && !colors.profile {
            body.extend(self.name_part(serial, colors, cx));
        }
        if let (Some(chat), false) = (colors.chat, colors.group) {
            body.extend(self.wallpaper_part(chat, colors, cx));
        }
        if !own || colors.profile {
            body.extend(self.profile_part(serial, colors, cx));
        }
        if let (Some(chat), true) = (colors.chat, colors.group) {
            body.extend(self.wallpaper_part(chat, colors, cx));
        }
        let around = if tabs.is_some() { 200. } else { 150. };
        let list = div().id("colors").max_h(px(crate::ui::list_room(around, 560.))).overflow_y_scroll().children(body);
        let bar = scroll::scrolled("colors-scroll", list, |bar| bar.solid());
        sheet.children(tabs).child(bar).child(self.star_button(bill, t("lng_settings_color_apply"), cx))
    }

    /// The name, replies and links, with the colours and the icon for them
    fn name_part(&self, serial: u64, colors: &Colors, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = colors.chat.is_none();
        let paints = offered(false);
        let worn = paints.iter().find(|paint| paint.id == colors.look.name).cloned();
        let shown = worn.unwrap_or(Paint { id: colors.look.name, ..Paint::default() }).colors();
        vec![
            self.name_preview(colors, &shown).into_any_element(),
            circles(serial, false, &paints, colors.look.name, cx).into_any_element(),
            note(t(if own { "lng_settings_color_about" } else { "lng_settings_color_about_channel" })).into_any_element(),
            gap().into_any_element(),
        ]
        .into_iter()
        .chain(self.emoji_part(serial, colors, Part::Reply, cx))
        .chain([note(t(if own { "lng_settings_color_emoji_about" } else { "lng_settings_color_emoji_about_channel" }))
            .into_any_element()])
        .collect()
    }

    fn profile_part(&self, serial: u64, colors: &Colors, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = colors.chat.is_none();
        let mut rows = vec![
            self.profile_preview(colors).into_any_element(),
            circles(serial, true, &offered(true), colors.look.profile, cx).into_any_element(),
        ];
        rows.extend(self.emoji_part(serial, colors, Part::Logo, cx));
        if colors.look.profile >= 0 {
            let reset = plain_row("color-reset").text_color(c("lightButtonFg")).child(t("lng_settings_color_reset"));
            rows.push(
                reset
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.colors_change(serial, cx, |colors| (colors.look.profile, colors.look.logo) = (-1, 0))
                    }))
                    .into_any_element(),
            );
        }
        if !own {
            let choose = if colors.group { "lng_settings_color_choose_group" } else { "lng_settings_color_choose_channel" };
            rows.extend([note(t(choose)).into_any_element(), gap().into_any_element()]);
            rows.extend(self.emoji_part(serial, colors, Part::Status, cx));
            let about = if colors.group { "lng_edit_channel_status_about_group" } else { "lng_edit_channel_status_about" };
            rows.push(note(t(about)).into_any_element());
        }
        rows
    }

    fn wallpaper_part(&self, chat: i64, colors: &Colors, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (words, about) = match colors.group {
            true => ("lng_edit_channel_wallpaper_group", "lng_edit_channel_wallpaper_about_group"),
            false => ("lng_edit_channel_wallpaper", "lng_edit_channel_wallpaper_about"),
        };
        let needed = colors.features.as_ref().map_or(0, |features| features.min_custom_background_boost_level);
        let locked = colors.level < needed;
        let row = plain_row("color-wallpaper").child(t(words)).children(locked.then(|| level_badge(needed)));
        let row = row.on_click(cx.listener(move |this, _, window, cx| match locked {
            true => this.boost_need(chat, Need::Wallpaper, window, cx),
            false => this.wallpapers_ask(Some(chat), window, cx),
        }));
        vec![gap().into_any_element(), row.into_any_element(), note(t(about)).into_any_element(), gap().into_any_element()]
    }

    fn worn_picture(&self, colors: &Colors, id: i64, side: f32) -> Option<gpui::Img> {
        let all = [&colors.icons, &colors.statuses, &colors.worn];
        let item = all.into_iter().flatten().find(|item| item.custom == id)?;
        let motions = self.motions.of(crate::media::power::EMOJI_PANEL);
        thing_picture(item, side, self.chat_list.scale, &self.files, &motions)
    }

    /// A row with the emoji that is chosen, and below it all of them
    fn emoji_part(&self, serial: u64, colors: &Colors, part: Part, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let chosen = *colors.look.clone().emoji(part);
        let words = match (part, colors.chat.is_some(), colors.group) {
            (Part::Reply, ..) => "lng_settings_color_emoji",
            (Part::Logo, true, _) => "lng_settings_color_profile_emoji_channel",
            (Part::Logo, false, _) => "lng_settings_color_profile_emoji",
            (Part::Status, _, true) => "lng_edit_channel_status_group",
            (Part::Status, _, false) => "lng_edit_channel_status",
        };
        let needed = colors.features.as_ref().filter(|_| colors.chat.is_some()).map_or(0, |features| match part {
            Part::Reply => features.min_background_custom_emoji_boost_level,
            Part::Logo => features.min_profile_background_custom_emoji_boost_level,
            Part::Status => features.min_emoji_status_boost_level,
        });
        let open = colors.open == Some(part);
        let value = div().flex_none().text_color(c("windowActiveTextFg")).map(|value| match chosen {
            0 => value.child(t("lng_settings_color_emoji_off")),
            id => value.children(self.worn_picture(colors, id, 24.)),
        });
        let label = div().flex().items_center().gap(px(6.)).child(t(words));
        let label = label.children((colors.level < needed).then(|| level_badge(needed)));
        let row = plain_row(words).child(label).child(value).on_click(cx.listener(move |this, _, _, cx| {
            this.colors_change(serial, cx, |colors| colors.open = (!open).then_some(part))
        }));
        let mut rows = vec![row.into_any_element()];
        if !open {
            return rows;
        }
        let items = if part == Part::Status { &colors.statuses } else { &colors.icons };
        let view = cx.weak_entity();
        want(Some(&EmojiRow::Custom(items.clone())), &self.files, &view, cx);
        let motions = self.motions.of(crate::media::power::EMOJI_PANEL);
        let side = ((WIDE - 2. * MARGIN) / 8.).floor();
        let put = move |id: i64| {
            move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                if !this.panel_looked() {
                    this.colors_change(serial, cx, |colors| (*colors.look.emoji(part), colors.open) = (id, None))
                }
            }
        };
        let off = div()
            .id("color-emoji-off")
            .flex()
            .items_center()
            .justify_center()
            .size(px(side))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(icon("menu_cancel", c("menuIconFg"), pixels()))
            .on_click(cx.listener(put(0)));
        let cells = items.iter().enumerate().map(|(at, item)| {
            custom_cell(("color-emoji", at), item, (side, side), self.chat_list.scale, (&self.files, &motions), &view)
                .when(item.custom == chosen, |el| el.bg(c("windowBgOver")))
                .on_click(cx.listener(put(item.custom)))
        });
        let grid = div().px(px(MARGIN)).pb(px(8.)).flex().flex_wrap().child(off).children(cells);
        // One that is held is shown large until the mouse lets go.
        let grid = grid
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.panel_release(cx)))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.panel_release(cx)));
        rows.push(grid.into_any_element());
        rows
    }

    /// PreviewWrap: a message with a reply and a link, as others see it
    fn name_preview(&self, colors: &Colors, shown: &[Hsla]) -> Div {
        let own = colors.chat.is_none();
        let (id, color) = (colors.chat.unwrap_or(self.me), shown.first().copied().unwrap_or_default());
        let name = self.name_seen(id);
        let words = |own_words, other| t(if own { own_words } else { other });
        // Up to three colours one under another, as in the dashes of a reply
        let bar = |id: &'static str| {
            let dashes = (0..shown.len().max(1) * 2).map(|at| div().flex_1().bg(shown[at % shown.len()]));
            div().id(id).absolute().left_0().top_0().h_full().w(px(3.)).flex().flex_col().children(dashes)
        };
        let block = |id: &'static str| {
            div().relative().my(px(4.)).rounded(px(5.)).overflow_hidden().bg(color.opacity(0.12)).pl(px(11.)).pr(px(8.)).py(px(3.)).child(bar(id))
        };
        // The places and strengths of DrawBackgroundEmoji, from the right edge
        let marks = [(4., 2., 18., 0.5), (28., 14., 14., 0.35), (48., 1., 12., 0.3), (10., 22., 13., 0.35), (70., 16., 10., 0.2)];
        let marks = marks.into_iter().filter_map(|(right, top, side, strong)| {
            let picture = self.worn_picture(colors, colors.look.reply, side)?;
            Some(div().absolute().right(px(right)).top(px(top)).opacity(strong).child(picture))
        });
        let named = |words: String| div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(color).child(emoji::text(&words));
        let reply = block("color-reply")
            .children(marks)
            .child(named(name.clone()))
            .child(div().truncate().child(words("lng_settings_color_reply", "lng_settings_color_reply_channel")));
        let link = block("color-link")
            .child(named(t("lng_settings_color_link_name").into()))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("lng_settings_color_link_title")))
            .child(t("lng_settings_color_link_description"));
        let bubble = div()
            .max_w(px(300.))
            .rounded(px(12.))
            .bg(c("msgInBg"))
            .text_color(c("historyTextInFg"))
            .px(px(11.))
            .py(px(7.))
            .text_size(px(13.))
            .child(named(name))
            .child(reply)
            .child(words("lng_settings_color_text", "lng_settings_color_text_channel"))
            .child(link);
        div().bg(c("boxDividerBg")).px(px(16.)).py(px(14.)).child(bubble)
    }

    /// CreateProfilePreview: the cover of a profile
    fn profile_preview(&self, colors: &Colors) -> Div {
        let id = colors.chat.unwrap_or(self.me);
        let tint = tints::fill_of(colors.look.profile);
        let tinted = tint.is_some();
        let (fg, dim) = match tinted {
            true => (c("windowFgActive"), c("windowFgActive").opacity(0.7)),
            false => (c("windowBoldFg"), c("windowSubTextFg")),
        };
        // ponytail: two rings of icons around the photo, and not the exact
        // places of PaintPatternIcons
        let marks = (0..16).filter_map(|at| {
            let (ring, turn) = if at < 6 { (62., at as f32 / 6. + 0.08) } else { (104., (at - 6) as f32 / 10.) };
            let (y, x) = (turn * std::f32::consts::TAU).sin_cos();
            let side = if at < 6 { 20. } else { 16. };
            let picture = self.worn_picture(colors, colors.look.logo, side)?;
            let left = WIDE / 2. + x * ring * 1.3 - side / 2.;
            let top = 62. + y * ring * 0.75 - side / 2.;
            Some(div().absolute().left(px(left)).top(px(top)).opacity(if at < 6 { 0.35 } else { 0.18 }).child(picture))
        });
        let status = match colors.chat {
            None => t("lng_status_online").to_string(),
            Some(chat) => self.chat(chat).map(|chat| chat.status.clone()).unwrap_or_default(),
        };
        let worn = self.worn_picture(colors, colors.look.status, 20.).filter(|_| colors.chat.is_some());
        let name = div().flex().items_center().gap(px(4.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(fg);
        div()
            .relative()
            .overflow_hidden()
            .h(px(184.))
            .pt(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .map(|cover| match tint {
                Some(tint) => cover.bg(tint),
                None => cover.bg(c("boxDividerBg")),
            })
            .children(marks)
            .child(self.speaker_face(id, 80.))
            .child(name.mt(px(12.)).child(emoji::text(&self.name_seen(id))).children(worn))
            .child(div().mt(px(2.)).text_size(px(13.)).text_color(dim).child(status))
    }
}

fn lacks_of(colors: &Colors, sent: &[Change], features: &types::ChatBoostFeatures) -> Option<Need> {
    lacks(colors.level, &colors.look, sent, colors.group, features)
}

/// LevelBadge: what is allowed only from this level on
fn level_badge(level: i32) -> Div {
    div()
        .flex_none()
        .px(px(8.)) // settingsColorSamplePadding
        .py(px(2.))
        .rounded_full()
        .bg(linear_gradient(
            90.,
            linear_color_stop(c("premiumButtonBg1"), 0.),
            linear_color_stop(c("premiumButtonBg2"), 1.),
        ))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("premiumButtonFg"))
        .child(tn("lng_boost_level", level.into(), &[]))
}

/// ColorSelector
fn circles(serial: u64, profile: bool, paints: &[Paint], chosen: i32, cx: &mut Context<Rustgram>) -> Div {
    let columns = ROW[profile as usize];
    let side = (WIDE - 2. * MARGIN - SKIP * (columns - 1) as f32) / columns as f32;
    let all = paints.iter().map(|paint| {
        let id = paint.id;
        // settingsColorRadioStroke: a ring of the colour of the box
        let ring = (id == chosen).then(|| div().absolute().inset(px(2.)).rounded_full().border_2().border_color(c("boxBg")));
        div()
            .id((if profile { "profile-color" } else { "name-color" }, id.unsigned_abs() as usize))
            .cursor_pointer()
            .child(sample(&paint.colors(), side).children(ring))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.colors_change(serial, cx, |colors| match profile {
                    true => colors.look.profile = id,
                    false => colors.look.name = id,
                })
            }))
    });
    div().px(px(MARGIN)).py(px(SKIP)).flex().flex_wrap().gap(px(SKIP)).children(all)
}

/// The colours of the example, some of those that Telegram has
pub fn make_up() {
    let names: [(i32, &[i32]); 7] = [
        (8, &[0xE0802B, 0xFAC534]),
        (9, &[0xA05FF3, 0xF48FFF]),
        (10, &[0x27A910, 0xA7DC57]),
        (11, &[0x27ACCE, 0x82E8D6]),
        (13, &[0xDD4371, 0xFFBE9F]),
        (15, &[0x3391D4, 0xE15052, 0xFFFFFF]),
        (17, &[0xE8A10E, 0x4CAF50, 0xFFFFFF]),
    ];
    let accent = |(id, colors): (i32, &[i32])| types::AccentColor {
        id,
        built_in_accent_color_id: id % 7,
        light_theme_colors: colors.into(),
        dark_theme_colors: colors.into(),
        min_channel_chat_boost_level: if colors.len() > 2 { 5 } else { 1 },
    };
    learn_names(&types::UpdateAccentColors {
        colors: names.map(accent).into(),
        available_accent_color_ids: (0..7).chain(names.map(|(id, _)| id)).collect(),
    });
    let tints = [
        (0xBA5650, 0xC27C3E),
        (0xB48B3D, 0xA9A133),
        (0x49A355, 0x3F8644),
        (0x9F55A6, 0xD45393),
        (0x4A7FB5, 0x3E9FC1),
        (0x6C7B8B, 0x4E5A66),
        (0xC0585B, 0xE0A35C),
        (0x3E9A8E, 0x5DB36A),
    ];
    let side = |(from, to): (i32, i32)| types::ProfileAccentColors {
        palette_colors: vec![from, to],
        background_colors: vec![from, to],
        story_colors: vec![from, to],
    };
    let tint = |(id, colors): (usize, (i32, i32))| types::ProfileAccentColor {
        id: id as i32,
        light_theme_colors: side(colors),
        dark_theme_colors: side(colors),
        min_supergroup_chat_boost_level: 3,
        min_channel_chat_boost_level: if id > 5 { 7 } else { 2 },
    };
    learn_profiles(&types::UpdateProfileAccentColors {
        colors: tints.into_iter().enumerate().map(tint).collect(),
        available_accent_color_ids: (0..8).collect(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Look = Look { name: 3, reply: 0, profile: -1, logo: 0, status: 0 };

    #[test]
    fn what_telegram_has_already_does_not_stop_the_rest() {
        let run = |answers: [&'static str; 3]| {
            let asked = std::cell::RefCell::new(Vec::new());
            let end = futures::executor::block_on(each(vec![Change::Name, Change::Profile, Change::Status], |change| {
                asked.borrow_mut().push(change);
                let message = answers[asked.borrow().len() - 1].to_string();
                async move { if message.is_empty() { Ok(()) } else { Err(types::Error { code: 400, message }) } }
            }));
            (asked.into_inner().len(), end.map_err(|error| error.message))
        };
        assert_eq!(run(["CHAT_NOT_MODIFIED", "", ""]), (3, Ok(())));
        assert_eq!(run(["CHAT_NOT_MODIFIED", "FLOOD", ""]), (2, Err("FLOOD".into())));
    }

    #[test]
    fn only_what_differs_is_sent() {
        assert!(changes(&LOOK, &LOOK).is_empty());
        let look = Look { reply: 7, status: 9, ..LOOK };
        assert_eq!(changes(&LOOK, &look), [Change::Name, Change::Status]);
        assert_eq!(changes(&LOOK, &Look { logo: 1, ..LOOK }), [Change::Profile]);
    }

    #[test]
    fn a_chat_needs_a_level_for_what_it_changes() {
        make_up();
        let features = super::super::boost::made_up();
        let sign = features.min_profile_background_custom_emoji_boost_level;
        let status = features.min_emoji_status_boost_level;
        let ask = |level, look: Look, sent: &[Change]| lacks(level, &look, sent, false, &features);
        // A colour beyond those of the theme needs its own level.
        let look = Look { name: 15, ..LOOK };
        assert_eq!(ask(4, look, &[Change::Name]), Some(Need::Color(5)));
        assert_eq!(ask(5, look, &[Change::Name]), None);
        // What is not sent needs nothing.
        assert_eq!(ask(0, look, &[Change::Profile]), None);
        let look = Look { logo: 5, status: 6, ..LOOK };
        assert_eq!(ask(0, look, &[Change::Profile, Change::Status]), Some(Need::Status));
        assert_eq!(ask(sign - 1, look, &[Change::Profile]), Some(Need::Color(sign)));
        // A status is taken off at any level.
        assert_eq!(ask(0, LOOK, &[Change::Status]), None);
        assert_eq!(ask(status, look, &[Change::Status]), None);
        // A group has levels of its own.
        let look = Look { profile: 7, ..LOOK };
        assert_eq!(lacks(3, &look, &[Change::Profile], true, &features), None);
        assert_eq!(ask(3, look, &[Change::Profile]), Some(Need::Color(7)));
    }
}
